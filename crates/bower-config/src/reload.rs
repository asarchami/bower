//! Hot reload of the three config files (R-49).
//!
//! A change builds a new `Loaded` value and swaps it in. A failure keeps the
//! last good value and returns the error.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::Duration;

use arc_swap::ArcSwap;
use notify::Watcher;

use crate::{ConfigError, Loaded, load_dir};

/// The quiet period after the last file event (design section 10, step 3).
pub const DEBOUNCE: Duration = Duration::from_millis(200);

/// The last good value of the three files.
///
/// A reader takes one `Arc` for one frame.
pub struct Reloader {
    current: ArcSwap<Loaded>,
}

impl Reloader {
    /// Build a reloader around one loaded value.
    pub fn new(initial: Loaded) -> Self {
        Self {
            current: ArcSwap::from_pointee(initial),
        }
    }

    /// The value that a reader sees now.
    pub fn current(&self) -> Arc<Loaded> {
        self.current.load_full()
    }

    /// Read the three files again, then store the new value (R-49).
    ///
    /// A failed read keeps the old value and returns the error.
    pub fn apply(&self, dir: &Path) -> Result<(), ConfigError> {
        let next = load_dir(dir)?;
        self.current.store(Arc::new(next));
        Ok(())
    }
}

/// The result of one reload attempt.
#[derive(Debug)]
pub enum ReloadEvent {
    /// The reload stored the new value.
    Applied,
    /// The reload kept the old value and reports the error.
    Failed(ConfigError),
}

/// The live watch. A drop stops the watch.
pub struct ReloaderHandle(
    /// Held for its drop only.
    #[allow(dead_code)]
    notify::RecommendedWatcher,
);

/// Watch one directory, then apply a change after one quiet period (R-49).
///
/// The watch is not recursive. The sink runs on the watch thread.
pub fn watch(
    dir: &Path,
    reloader: Arc<Reloader>,
    sink: impl Fn(ReloadEvent) + Send + Sync + 'static,
) -> Result<ReloaderHandle, ConfigError> {
    let (sender, events) = std::sync::mpsc::channel::<()>();
    let mut watcher = notify::recommended_watcher(move |result: notify::Result<notify::Event>| {
        if result.is_ok() {
            let _ = sender.send(());
        }
    })
    .map_err(|error| watch_error(dir, &error))?;
    watcher
        .watch(dir, notify::RecursiveMode::NonRecursive)
        .map_err(|error| watch_error(dir, &error))?;
    let path = dir.to_path_buf();
    let reloader = Arc::clone(&reloader);
    let _thread = std::thread::Builder::new()
        .name("bower-config-watch".to_string())
        .spawn(move || drain(path, reloader, events, sink))
        .map_err(|error| watch_error(dir, &error))?;
    Ok(ReloaderHandle(watcher))
}

/// Make one error that names the watched directory.
fn watch_error(dir: &Path, error: &impl std::fmt::Display) -> ConfigError {
    ConfigError::new(
        dir.to_path_buf(),
        None,
        format!("cannot watch the directory: {error}"),
    )
}

/// Apply one change after each quiet period.
///
/// The thread stops when the channel closes. The channel closes when the
/// handle drops.
fn drain(dir: PathBuf, reloader: Arc<Reloader>, events: Receiver<()>, sink: impl Fn(ReloadEvent)) {
    while events.recv().is_ok() {
        loop {
            match events.recv_timeout(DEBOUNCE) {
                Ok(()) => continue,
                Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => break,
            }
        }
        let event = match reloader.apply(&dir) {
            Ok(()) => ReloadEvent::Applied,
            Err(error) => ReloadEvent::Failed(error),
        };
        sink(event);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn defaults_dir() -> tempfile::TempDir {
        let dir = tempfile::tempdir().expect("a temp directory");
        crate::write_defaults(dir.path()).expect("the default files");
        dir
    }

    fn defaults_reloader(dir: &Path) -> Reloader {
        Reloader::new(load_dir(dir).expect("the default files load"))
    }

    fn current_shadow(reloader: &Reloader) -> crate::theme::ShadowOverrides {
        reloader
            .current()
            .theme
            .metrics
            .shadow
            .clone()
            .expect("the shadow table")
    }

    #[test]
    fn an_apply_stores_the_new_value() {
        let dir = defaults_dir();
        let reloader = defaults_reloader(dir.path());
        let path = dir.path().join(crate::defaults::CONFIG_FILE);
        let text = std::fs::read_to_string(&path).expect("the config text");
        let text = text.replace("show_hidden     = false", "show_hidden     = true");
        assert!(text.contains("show_hidden     = true"));
        std::fs::write(&path, text).expect("the config write");

        reloader.apply(dir.path()).expect("a valid file applies");

        assert!(reloader.current().config.general.show_hidden);
    }

    #[test]
    fn a_syntax_error_keeps_the_last_good_value() {
        let dir = defaults_dir();
        let reloader = defaults_reloader(dir.path());
        let path = dir.path().join(crate::defaults::CONFIG_FILE);
        std::fs::write(&path, "[general]\nshow_hidden = true\n").expect("the config write");
        reloader.apply(dir.path()).expect("a valid file applies");
        assert!(reloader.current().config.general.show_hidden);

        std::fs::write(&path, "[general]\nshow_hidden = false\nbad key here\n")
            .expect("the config write");
        let error = reloader
            .apply(dir.path())
            .expect_err("a syntax error must fail");

        assert_eq!(error.file_name(), "config.toml");
        assert_eq!(error.line, Some(3));
        assert!(reloader.current().config.general.show_hidden);
    }

    #[test]
    fn a_bad_shadow_value_keeps_the_old_theme() {
        let dir = defaults_dir();
        let reloader = defaults_reloader(dir.path());
        let path = dir.path().join(crate::defaults::THEME_FILE);
        let good =
            "[palette]\nbg = \"#14161a\"\n\n[metrics.shadow]\ncolor = \"#000000ff\"\nblur = 4.0\n";
        std::fs::write(&path, good).expect("the theme write");
        reloader.apply(dir.path()).expect("a valid theme applies");
        assert_eq!(current_shadow(&reloader).blur, Some(4.0));

        let bad =
            "[palette]\nbg = \"#14161a\"\n\n[metrics.shadow]\ncolor = \"#000000ff\"\nblur = -1.0\n";
        std::fs::write(&path, bad).expect("the theme write");
        let error = reloader
            .apply(dir.path())
            .expect_err("a negative blur must fail");

        assert_eq!(error.file_name(), "theme.toml");
        assert_eq!(error.line, Some(6));
        assert!(
            error.message.contains("metrics.shadow.blur"),
            "{}",
            error.message
        );
        let shadow = current_shadow(&reloader);
        assert_eq!(shadow.blur, Some(4.0));
        assert_eq!(shadow.color.as_deref(), Some("#000000ff"));
    }
}
