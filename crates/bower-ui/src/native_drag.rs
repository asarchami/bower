//! The native drag out, the drag in, and the payload of each (design section
//! 17, R-39, R-65, R-66).
//!
//! A drag that leaves the window gives the entry list to the desktop as a
//! `text/uri-list` payload (R-66). `uri_list` builds the payload and
//! `uri_to_path` reads one `file://` line from another app (R-39).
//! `NativeDrag` holds the payload and the cancel state, and `drag:cancel` ends
//! the drag with no task (R-65).
//!
//! `gpui-pre` exposes the native drag hook. `external_drag_payload` builds the
//! `ExternalDragPayload::Files` value for that hook. A test reads the payload
//! as text and needs no window.

use std::path::PathBuf;

use bower_shared::uri::{file_uri, percent_decode};
use bower_shared::{Location, Scheme};

use crate::gpui_prelude::{ExternalDragPayload, FileDragPaths};

/// The one message of a native drag that starts in an archive (R-122, D-133).
pub const ARCHIVE_NATIVE_DRAG_MESSAGE: &str = "a native drag out of an archive is rejected";

/// The one message of a native drag that starts in an ssh pane (R-5).
pub const SSH_NATIVE_DRAG_MESSAGE: &str = "a native drag out of an ssh pane is rejected";

/// The `text/uri-list` payload of one native drag out (R-66).
///
/// Each local entry gives one `file://` line, and the line ends with `\r\n`,
/// because the drag protocol reads that form. An entry of another scheme gives
/// no line.
pub fn uri_list(entries: &[Location]) -> String {
    let mut out = String::new();
    for entry in entries {
        if let Some(uri) = file_uri(entry) {
            out.push_str(&uri);
            out.push_str("\r\n");
        }
    }
    out
}

/// The path of one URI from a drag in (R-39).
///
/// A URI that does not start with `file:` gives `None`. A malformed `%XX`
/// group gives `None`.
pub fn uri_to_path(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file:")?;
    let rest = match rest.strip_prefix("//") {
        Some(after) => match after.find('/') {
            Some(index) => &after[index..],
            None => "/",
        },
        None => rest,
    };
    if rest.is_empty() {
        return None;
    }
    Some(path_from_bytes(percent_decode(rest)?))
}

/// The native drag payload for one list of entries.
///
/// An empty list gives `None`. An entry of a non-local scheme gives `None`.
/// A local entry gives its path and its directory flag (R-5, D-1).
pub fn external_drag_payload(entries: &[(Location, bool)]) -> Option<ExternalDragPayload> {
    if entries.is_empty() || entries.iter().any(|(at, _)| at.scheme != Scheme::Local) {
        return None;
    }
    let paths = entries
        .iter()
        .map(|(at, is_dir)| (at.path.clone(), *is_dir));
    Some(ExternalDragPayload::Files(FileDragPaths::new(paths)))
}

/// Build one path from a decoded byte list.
fn path_from_bytes(bytes: Vec<u8>) -> PathBuf {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStringExt;
        PathBuf::from(std::ffi::OsString::from_vec(bytes))
    }
    #[cfg(not(unix))]
    {
        PathBuf::from(String::from_utf8_lossy(&bytes).into_owned())
    }
}

/// One drag out of the window while the pointer is over the desktop (R-66).
///
/// The hook reads `payload` and gives the text to the desktop. `Esc` runs
/// `drag:cancel`, and the payload gives nothing after that (R-65).
pub struct NativeDrag {
    entries: Vec<Location>,
    cancelled: bool,
    message: Option<String>,
}

impl NativeDrag {
    /// Start the drag with the entry list.
    ///
    /// A drag with an archive entry or an ssh entry is rejected with one
    /// message, because the entry has no local path (R-122, R-5, D-133).
    pub fn start(entries: Vec<Location>) -> Self {
        let message = entries
            .iter()
            .find_map(|entry| match &entry.scheme {
                Scheme::Archive { .. } => Some(ARCHIVE_NATIVE_DRAG_MESSAGE),
                Scheme::Ssh { .. } => Some(SSH_NATIVE_DRAG_MESSAGE),
                Scheme::Local => None,
            })
            .map(str::to_string);
        Self {
            entries,
            cancelled: false,
            message,
        }
    }

    /// The one message of a rejected native drag (R-122, D-133).
    pub fn message(&self) -> Option<&str> {
        self.message.as_deref()
    }

    /// The `text/uri-list` payload of the live drag (R-66).
    ///
    /// The call gives `None` after a cancel or a rejection. The hook then
    /// gives the desktop no payload.
    pub fn payload(&self) -> Option<String> {
        if self.cancelled || self.message.is_some() {
            return None;
        }
        Some(uri_list(&self.entries))
    }

    /// End the drag before the drop (R-65).
    ///
    /// The `drag:cancel` command calls this, and the task engine gets no plan.
    pub fn cancel(&mut self) {
        self.cancelled = true;
    }

    /// True after one `cancel` call (R-65).
    pub fn is_cancelled(&self) -> bool {
        self.cancelled
    }

    /// The entries that the drag holds.
    pub fn entries(&self) -> &[Location] {
        &self.entries
    }
}

#[cfg(test)]
mod tests {
    use bower_core::{DragOrigin, DragSession, DropZone, plan_of};

    use super::*;

    fn entry(name: &str) -> Location {
        Location::new_local("/src").join(name)
    }

    fn ssh_entry(destination: &str, name: &str) -> Location {
        Location::from_parts(
            Scheme::Ssh {
                destination: destination.to_string(),
                session: bower_shared::UNBOUND,
            },
            PathBuf::from("/remote").join(name),
        )
    }

    #[test]
    fn two_entries_give_two_file_lines_that_end_with_crlf() {
        let list = uri_list(&[entry("a.txt"), entry("b.txt")]);
        assert_eq!(list, "file:///src/a.txt\r\nfile:///src/b.txt\r\n");
        assert_eq!(list.lines().count(), 2);
    }

    #[test]
    fn a_path_with_a_space_gives_percent20_and_reads_back() {
        let list = uri_list(&[entry("a b.txt")]);
        assert_eq!(list, "file:///src/a%20b.txt\r\n");
        let first = list.lines().next().expect("one line");
        assert_eq!(uri_to_path(first), Some(PathBuf::from("/src/a b.txt")));
        assert_eq!(uri_to_path("https://example.com/x"), None);
    }

    #[test]
    fn archive_native_drag_out_of_an_archive_is_rejected_with_one_message() {
        let archive = Location::from_parts(
            Scheme::Archive {
                container: "/tmp/a.zip".into(),
            },
            "/inner".into(),
        );
        let drag = NativeDrag::start(vec![archive.join("a.txt")]);
        assert_eq!(drag.message(), Some(ARCHIVE_NATIVE_DRAG_MESSAGE));
        assert!(drag.message().is_some_and(|text| text.contains("archive")));
        assert_eq!(drag.payload(), None);
    }

    #[test]
    fn ssh_native_drag_out_of_an_ssh_pane_is_rejected_with_one_message() {
        let drag = NativeDrag::start(vec![entry("a.txt"), ssh_entry("host", "a.txt")]);
        assert_eq!(drag.message(), Some(SSH_NATIVE_DRAG_MESSAGE));
        assert!(drag.message().is_some_and(|text| text.contains("ssh")));
        assert_eq!(drag.payload(), None);
    }

    #[test]
    fn external_drag_payload_holds_local_files_and_dirs() {
        let entries = [
            (Location::new_local("/src/a.txt"), false),
            (Location::new_local("/src/dir"), true),
        ];
        assert_eq!(
            external_drag_payload(&entries),
            Some(ExternalDragPayload::Files(FileDragPaths::new([
                (PathBuf::from("/src/a.txt"), false),
                (PathBuf::from("/src/dir"), true),
            ])))
        );
    }

    #[test]
    fn external_drag_payload_refuses_empty_and_non_local_lists() {
        assert_eq!(external_drag_payload(&[]), None);

        let archive = Location::from_parts(
            Scheme::Archive {
                container: "/tmp/a.zip".into(),
            },
            "/inner/a.txt".into(),
        );
        let ssh = ssh_entry("host", "a.txt");
        let local = Location::new_local("/src/a.txt");
        assert_eq!(external_drag_payload(&[(archive.clone(), false)]), None);
        assert_eq!(external_drag_payload(&[(ssh.clone(), false)]), None);
        assert_eq!(external_drag_payload(&[(local, false), (ssh, false)]), None);
    }

    #[test]
    fn a_cancelled_drag_gives_no_payload_and_no_plan_item() {
        let mut drag = NativeDrag::start(vec![entry("a.txt"), entry("b.txt")]);
        assert!(!drag.is_cancelled());
        assert_eq!(drag.payload(), Some(uri_list(drag.entries())));
        drag.cancel();
        assert!(drag.is_cancelled());
        assert_eq!(drag.payload(), None);
        let received: Vec<Location> = drag
            .payload()
            .map(|text| {
                text.lines()
                    .filter_map(uri_to_path)
                    .map(Location::new_local)
                    .collect()
            })
            .unwrap_or_default();
        assert!(received.is_empty());
        let session = DragSession::new(received, DragOrigin::Pane, (0.0, 0.0));
        let zone = DropZone {
            target: Location::new_local("/dst"),
            accepts: true,
        };
        let plan = plan_of(&session, &zone).expect("the zone accepts");
        assert_eq!(plan.len(), 0);
    }
}
