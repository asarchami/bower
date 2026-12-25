//! The notification area (R-41, design section 13).
//!
//! One `Notice` records one recoverable error or one finished task. The
//! `Notifier` keeps the list of notices. A poisoned lock gives its inner
//! value, so one panic never stops the notification area.

use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// The source of one notice (R-41).
pub enum NoticeKind {
    Info,
    Error,
    Task,
}

#[derive(Clone, Debug, PartialEq, Eq)]
/// One row of the notification area (R-41).
pub struct Notice {
    pub kind: NoticeKind,
    pub text: String,
    /// The name of the action, for example `Retry` or `Open log`.
    pub action: Option<String>,
}

/// The list of notices (R-41, design section 13).
///
/// Every view reads the list through `snapshot`, so a draw holds a copy and
/// takes no lock.
pub struct Notifier {
    entries: Mutex<Vec<(Instant, Notice)>>,
}

impl Notifier {
    /// One notifier with an empty list.
    pub fn new() -> Self {
        Self {
            entries: Mutex::new(Vec::new()),
        }
    }

    /// Add one notice to the end of the list.
    ///
    /// An error notice also writes one line to stderr, so a terminal run
    /// shows the error (R-16).
    pub fn push(&self, notice: Notice) {
        if let Some(line) = terminal_error_line(&notice) {
            eprintln!("{line}");
        }
        lock(&self.entries).push((Instant::now(), notice));
    }

    /// A copy of the current list.
    pub fn snapshot(&self) -> Vec<Notice> {
        lock(&self.entries)
            .iter()
            .map(|(_, notice)| notice.clone())
            .collect()
    }

    /// Remove each `Info` or `Task` notice that is older than `ttl`.
    ///
    /// An `Error` notice stays until a clear call removes it.
    pub fn expire(&self, ttl: Duration) {
        let now = Instant::now();
        lock(&self.entries).retain(|(at, notice)| {
            matches!(notice.kind, NoticeKind::Error) || now.saturating_duration_since(*at) <= ttl
        });
    }

    /// Remove the notice at `index` (R-180).
    ///
    /// An out-of-range index changes nothing.
    pub fn dismiss(&self, index: usize) {
        let mut entries = lock(&self.entries);
        if index < entries.len() {
            entries.remove(index);
        }
    }

    /// Remove every notice.
    pub fn clear(&self) {
        lock(&self.entries).clear();
    }

    /// The number of notices.
    pub fn len(&self) -> usize {
        lock(&self.entries).len()
    }

    /// True when the list holds no notice.
    pub fn is_empty(&self) -> bool {
        lock(&self.entries).is_empty()
    }
}

impl Default for Notifier {
    fn default() -> Self {
        Self::new()
    }
}

/// Give the stderr line of one error notice (R-16).
///
/// An info or task notice gives `None`.
fn terminal_error_line(notice: &Notice) -> Option<String> {
    matches!(notice.kind, NoticeKind::Error).then(|| format!("bower error: {}", notice.text))
}

/// Lock one mutex. A poisoned lock gives its inner value.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|error| error.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn notice(text: &str) -> Notice {
        Notice {
            kind: NoticeKind::Task,
            text: text.to_string(),
            action: None,
        }
    }

    #[test]
    fn one_push_adds_one_notice() {
        let notifier = Notifier::new();
        assert!(notifier.is_empty());
        notifier.push(notice("the copy ends"));
        assert_eq!(notifier.len(), 1);
        assert_eq!(notifier.snapshot(), vec![notice("the copy ends")]);
    }

    #[test]
    fn an_error_notice_gives_one_terminal_line() {
        let error = Notice {
            kind: NoticeKind::Error,
            text: "the ssh connection fails".to_string(),
            action: None,
        };
        assert_eq!(
            terminal_error_line(&error).as_deref(),
            Some("bower error: the ssh connection fails")
        );
        assert_eq!(terminal_error_line(&notice("the copy ends")), None);
    }

    #[test]
    fn a_snapshot_is_a_copy() {
        let notifier = Notifier::new();
        notifier.push(notice("the copy fails"));
        let mut copy = notifier.snapshot();
        copy.clear();
        assert_eq!(notifier.len(), 1);
        assert_eq!(notifier.snapshot()[0].text, "the copy fails");
    }

    #[test]
    fn an_expire_drops_old_info_and_task_notices_and_keeps_errors() {
        let notifier = Notifier::new();
        notifier.push(Notice {
            kind: NoticeKind::Info,
            text: "one".to_string(),
            action: None,
        });
        notifier.push(notice("two"));
        notifier.push(Notice {
            kind: NoticeKind::Error,
            text: "three".to_string(),
            action: None,
        });
        notifier.expire(Duration::from_secs(60));
        assert_eq!(notifier.len(), 3, "a fresh notice stays");
        std::thread::sleep(Duration::from_millis(20));
        notifier.expire(Duration::from_millis(5));
        let left = notifier.snapshot();
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].kind, NoticeKind::Error);
        assert_eq!(left[0].text, "three");
    }

    #[test]
    fn a_dismiss_removes_only_the_indexed_notice() {
        let notifier = Notifier::new();
        notifier.push(notice("one"));
        notifier.push(notice("two"));
        notifier.push(notice("three"));
        notifier.dismiss(1);
        assert_eq!(notifier.snapshot(), vec![notice("one"), notice("three")]);
    }

    #[test]
    fn an_out_of_range_dismiss_changes_nothing() {
        let notifier = Notifier::new();
        notifier.push(notice("one"));
        notifier.push(notice("two"));
        notifier.dismiss(5);
        assert_eq!(notifier.snapshot(), vec![notice("one"), notice("two")]);
    }

    #[test]
    fn a_dismiss_on_an_empty_list_keeps_it_empty() {
        let notifier = Notifier::new();
        notifier.dismiss(0);
        assert!(notifier.is_empty());
    }

    #[test]
    fn a_clear_removes_every_notice() {
        let notifier = Notifier::new();
        notifier.push(notice("one"));
        notifier.push(notice("two"));
        assert_eq!(notifier.len(), 2);
        notifier.clear();
        assert!(notifier.is_empty());
        assert!(notifier.snapshot().is_empty());
    }
}
