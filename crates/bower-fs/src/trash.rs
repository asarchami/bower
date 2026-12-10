//! The trash call and its `remove` fallback (D-6, design section 3.2).
//!
//! The freedesktop trash takes a file through the `trash` crate. A backend
//! that holds no trash fails the call, and this module runs `remove` in place
//! of the trash. The task list reports the substitution in W4-T4 (R-30).

use std::path::Path;

use bower_shared::{BowerError, ErrorKind, Location, Result};

/// What the send call did with one entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrashOutcome {
    /// The trash took the entry.
    Trashed,
    /// The trash failed, so `remove` deleted the entry.
    Removed,
}

/// The trash call that one backend gives.
pub trait TrashBackend: Send + Sync {
    /// Move one entry to the trash.
    fn delete(&self, path: &Path) -> std::io::Result<()>;
}

/// The freedesktop trash, through the `trash` crate (D-6).
#[derive(Clone, Copy, Debug, Default)]
pub struct FreedesktopTrash;

impl TrashBackend for FreedesktopTrash {
    fn delete(&self, path: &Path) -> std::io::Result<()> {
        trash::delete(path).map_err(|error| std::io::Error::other(error.to_string()))
    }
}

/// Send one entry to the trash, and fall back to `remove` on a failure.
///
/// This call ignores the trash error, because the fallback replaces its
/// effect. A failed `remove` returns its own error.
pub fn send_with(
    at: &Location,
    backend: &dyn TrashBackend,
    remove: impl FnOnce(&Location) -> Result<()>,
) -> Result<TrashOutcome> {
    match backend.delete(&at.path) {
        Ok(()) => Ok(TrashOutcome::Trashed),
        Err(_) => {
            remove(at)?;
            Ok(TrashOutcome::Removed)
        }
    }
}

/// Send one local entry to the freedesktop trash.
pub fn send(at: &Location) -> Result<TrashOutcome> {
    send_with(at, &FreedesktopTrash, remove_entry)
}

/// Delete one entry through `std::fs`. A directory goes with its tree.
fn remove_entry(at: &Location) -> Result<()> {
    let meta = std::fs::symlink_metadata(&at.path).map_err(|error| remove_fail(at, error))?;
    if meta.is_dir() {
        std::fs::remove_dir_all(&at.path).map_err(|error| remove_fail(at, error))
    } else {
        std::fs::remove_file(&at.path).map_err(|error| remove_fail(at, error))
    }
}

fn remove_fail(at: &Location, error: std::io::Error) -> BowerError {
    BowerError::at(ErrorKind::Io, error.to_string(), at.clone())
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::path::Path;

    use bower_shared::{BowerError, ErrorKind, Location};

    use super::{TrashBackend, TrashOutcome, send_with};
    use crate::local::Local;
    use crate::storage::Storage;

    /// A backend whose trash takes every entry.
    struct Accepts;

    impl TrashBackend for Accepts {
        fn delete(&self, _path: &Path) -> std::io::Result<()> {
            Ok(())
        }
    }

    /// A backend that holds no trash.
    struct Rejects;

    impl TrashBackend for Rejects {
        fn delete(&self, _path: &Path) -> std::io::Result<()> {
            Err(std::io::Error::other("the backend holds no trash"))
        }
    }

    #[test]
    fn a_backend_with_a_trash_keeps_the_remove_call() {
        let at = Location::new_local("/no/such/entry");
        let calls = Cell::new(0);
        let outcome = send_with(&at, &Accepts, |_at| {
            calls.set(calls.get() + 1);
            Ok(())
        })
        .expect("the send call succeeds");
        assert_eq!(outcome, TrashOutcome::Trashed);
        assert_eq!(calls.get(), 0, "the remove call stays unused");
    }

    #[test]
    fn a_backend_without_a_trash_falls_back_to_remove() {
        let at = Location::new_local("/no/such/entry");
        let calls = Cell::new(0);
        let outcome = send_with(&at, &Rejects, |_at| {
            calls.set(calls.get() + 1);
            Ok(())
        })
        .expect("the send call succeeds");
        assert_eq!(outcome, TrashOutcome::Removed);
        assert_eq!(calls.get(), 1, "the remove call runs one time");
    }

    #[test]
    fn a_failed_remove_returns_its_error() {
        let at = Location::new_local("/no/such/entry");
        let error = send_with(&at, &Rejects, |at| {
            Err(BowerError::at(
                ErrorKind::Denied,
                "no write access",
                at.clone(),
            ))
        })
        .expect_err("the remove failure comes back");
        assert_eq!(error.kind, ErrorKind::Denied);
        assert_eq!(error.at, Some(at));
    }

    #[test]
    fn a_tempfile_entry_leaves_its_path() {
        let dir = tempfile::tempdir().expect("the test directory");
        let local = Local::new();
        let at = Location::new_local(dir.path().join("entry.txt"));
        local.write(&at, b"data").expect("the write call succeeds");
        assert!(at.path.exists(), "the entry starts at its path");
        local.trash(&at).expect("the trash call succeeds");
        assert!(!at.path.exists(), "the entry leaves its path");
    }
}
