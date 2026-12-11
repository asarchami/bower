//! The crash log at `$XDG_STATE_HOME/bower/crash.log` (design section 13,
//! D-26).
//!
//! A panic on the UI thread writes one line to the log and exits. The next
//! start reports the last line.

use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// The crash log path: `<state_home>/bower/crash.log` (D-26).
///
/// A `None` value reads `$XDG_STATE_HOME`. A missing value falls back to
/// `$HOME/.local/state`. The rule matches `session::session_path`.
pub fn log_path(state_home: Option<PathBuf>) -> PathBuf {
    let home = state_home.unwrap_or_else(state_home_from_env);
    home.join("bower").join("crash.log")
}

/// The state directory from the environment (D-26).
fn state_home_from_env() -> PathBuf {
    match std::env::var_os("XDG_STATE_HOME") {
        Some(value) if !value.is_empty() => PathBuf::from(value),
        _ => user_home().join(".local").join("state"),
    }
}

/// The user home directory from the environment.
fn user_home() -> PathBuf {
    match std::env::var_os("HOME") {
        Some(value) if !value.is_empty() => PathBuf::from(value),
        _ => PathBuf::from("/"),
    }
}

/// Add one line with `reason` to the crash log.
///
/// The call creates the parent directory first. A reason with a line break
/// stays on one line.
pub fn write(reason: &str, path: &Path) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut line = reason.replace(['\n', '\r'], " ");
    line.push('\n');
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?;
    file.write_all(line.as_bytes())
}

/// The last line of the crash log.
///
/// A missing file gives `None`. A file without a line gives `None`.
pub fn read_last(path: &Path) -> Option<String> {
    let text = std::fs::read_to_string(path).ok()?;
    text.lines()
        .rev()
        .find(|line| !line.trim().is_empty())
        .map(str::to_string)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn one_write_gives_one_log_entry() {
        let dir = tempfile::tempdir().expect("the test directory");
        let path = log_path(Some(dir.path().to_path_buf()));
        assert_eq!(path, dir.path().join("bower").join("crash.log"));
        write("the UI thread panicked", &path).expect("the crash write");
        let text = fs::read_to_string(&path).expect("the crash log");
        assert_eq!(text.lines().count(), 1);
        assert_eq!(read_last(&path).as_deref(), Some("the UI thread panicked"));
    }

    #[test]
    fn a_missing_file_gives_no_entry() {
        let dir = tempfile::tempdir().expect("the test directory");
        let path = log_path(Some(dir.path().to_path_buf()));
        assert_eq!(read_last(&path), None);
    }
}
