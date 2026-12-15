//! Path helpers shared by the crates.
//!
//! The helpers build paths and hold no file system call.

use std::path::PathBuf;

/// The XDG state directory: `$XDG_STATE_HOME` or `$HOME/.local/state` (D-26).
///
/// A `Some` value gives the state directory directly. A `None` value reads
/// `$XDG_STATE_HOME`. A missing or empty value falls back to
/// `$HOME/.local/state`. A missing or empty `$HOME` falls back to `/`.
pub fn state_home(state_home: Option<PathBuf>) -> PathBuf {
    if let Some(dir) = state_home {
        return dir;
    }
    if let Some(value) = std::env::var_os("XDG_STATE_HOME").filter(|value| !value.is_empty()) {
        return PathBuf::from(value);
    }
    let home = std::env::var_os("HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/"));
    home.join(".local").join("state")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_given_state_home_is_kept() {
        assert_eq!(
            state_home(Some(PathBuf::from("/state"))),
            PathBuf::from("/state")
        );
    }

    #[test]
    fn a_missing_state_home_reads_the_environment() {
        let expected = match std::env::var_os("XDG_STATE_HOME") {
            Some(value) if !value.is_empty() => PathBuf::from(value),
            _ => match std::env::var_os("HOME") {
                Some(value) if !value.is_empty() => {
                    PathBuf::from(value).join(".local").join("state")
                }
                _ => PathBuf::from("/").join(".local").join("state"),
            },
        };
        assert_eq!(state_home(None), expected);
    }
}
