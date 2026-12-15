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

/// The XDG data directory: `$XDG_DATA_HOME` or `$HOME/.local/share` (R-153).
///
/// A `Some` value gives the data directory directly. A `None` value reads
/// `$XDG_DATA_HOME`. A missing or empty value falls back to
/// `$HOME/.local/share`. A missing or empty `$HOME` falls back to `/`.
pub fn data_home(data_home: Option<PathBuf>) -> PathBuf {
    if let Some(dir) = data_home {
        return dir;
    }
    if let Some(value) = std::env::var_os("XDG_DATA_HOME").filter(|value| !value.is_empty()) {
        return PathBuf::from(value);
    }
    let home = std::env::var_os("HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/"));
    home.join(".local").join("share")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsString;
    use std::sync::Mutex;

    // Tests that change or read the environment hold this lock.
    static ENV_LOCK: Mutex<()> = Mutex::new(());

    // Restores one environment variable when the test ends.
    struct EnvRestore {
        key: &'static str,
        previous: Option<OsString>,
    }

    impl EnvRestore {
        fn set(key: &'static str, value: &str) -> Self {
            let previous = std::env::var_os(key);
            // SAFETY: the caller holds ENV_LOCK during the environment change.
            unsafe { std::env::set_var(key, value) };
            Self { key, previous }
        }

        fn remove(key: &'static str) -> Self {
            let previous = std::env::var_os(key);
            // SAFETY: the caller holds ENV_LOCK during the environment change.
            unsafe { std::env::remove_var(key) };
            Self { key, previous }
        }
    }

    impl Drop for EnvRestore {
        fn drop(&mut self) {
            // SAFETY: the caller holds ENV_LOCK during the environment restore.
            unsafe {
                match &self.previous {
                    Some(value) => std::env::set_var(self.key, value),
                    None => std::env::remove_var(self.key),
                }
            }
        }
    }

    fn env_lock() -> std::sync::MutexGuard<'static, ()> {
        ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner())
    }

    #[test]
    fn a_given_state_home_is_kept() {
        assert_eq!(
            state_home(Some(PathBuf::from("/state"))),
            PathBuf::from("/state")
        );
    }

    #[test]
    fn a_missing_state_home_reads_the_environment() {
        let _lock = env_lock();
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

    #[test]
    fn a_given_data_home_is_kept() {
        assert_eq!(
            data_home(Some(PathBuf::from("/data"))),
            PathBuf::from("/data")
        );
    }

    #[test]
    fn a_data_home_reads_xdg_data_home() {
        let _lock = env_lock();
        let _home = EnvRestore::set("HOME", "/home/ada");
        let _xdg = EnvRestore::set("XDG_DATA_HOME", "/data");
        assert_eq!(data_home(None), PathBuf::from("/data"));
    }

    #[test]
    fn a_missing_data_home_falls_back_to_home() {
        let _lock = env_lock();
        let _home = EnvRestore::set("HOME", "/home/ada");
        let _xdg = EnvRestore::remove("XDG_DATA_HOME");
        assert_eq!(data_home(None), PathBuf::from("/home/ada/.local/share"));
    }
}
