//! The atomic text write (design section 2, R-152, R-155, N-30, D-153).
//!
//! A write goes to a sibling temporary file. A rename swaps the whole file.
//! A failed write keeps the old file and removes the temporary file.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// Write `text` to `path` with a sibling temporary file and a rename.
///
/// The call creates the parent directory first. The temporary name holds the
/// process id, and `create_new` blocks an existing temporary file. A failure
/// keeps the old target and removes the temporary file (R-152, N-30, D-153).
pub fn write_atomic(path: &Path, text: &str) -> io::Result<()> {
    let parent = parent_dir(path);
    let temp = temp_path(path, parent)?;
    fs::create_dir_all(parent)?;
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp)?;
    let written = file
        .write_all(text.as_bytes())
        .and_then(|()| file.sync_all());
    drop(file);
    let result = written.and_then(|()| fs::rename(&temp, path));
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

/// The parent directory of `path`, or `.` for a bare file name.
fn parent_dir(path: &Path) -> &Path {
    path.parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
}

/// The temporary sibling of `path`.
fn temp_path(path: &Path, parent: &Path) -> io::Result<PathBuf> {
    let name = path.file_name().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("the path {} has no file name", path.display()),
        )
    })?;
    let mut temp_name = name.to_os_string();
    temp_name.push(format!(".tmp.{}", std::process::id()));
    Ok(parent.join(temp_name))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    /// The entry names of `dir` in sorted order.
    fn entry_names(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(dir)
            .expect("the directory")
            .map(|entry| {
                entry
                    .expect("the entry")
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        names.sort();
        names
    }

    #[test]
    fn write_atomic_creates_a_new_file_and_its_parent() {
        let dir = tempfile::tempdir().expect("a temp directory");
        let parent = dir.path().join("nested").join("bower");
        let path = parent.join("session.toml");
        write_atomic(&path, "tabs = []\n").expect("the atomic write");
        assert_eq!(fs::read_to_string(&path).expect("the text"), "tabs = []\n");
        assert_eq!(entry_names(&parent), vec!["session.toml".to_string()]);
    }

    #[test]
    fn write_atomic_replaces_an_old_file_whole() {
        let dir = tempfile::tempdir().expect("a temp directory");
        let path = dir.path().join("session.toml");
        fs::write(&path, "old text that must not stay").expect("the old file");
        write_atomic(&path, "new").expect("the atomic write");
        assert_eq!(fs::read_to_string(&path).expect("the text"), "new");
        assert_eq!(entry_names(dir.path()), vec!["session.toml".to_string()]);
    }

    #[test]
    fn a_write_in_a_read_only_parent_keeps_the_old_file() {
        let dir = tempfile::tempdir().expect("a temp directory");
        let path = dir.path().join("session.toml");
        fs::write(&path, "old").expect("the old file");
        let mode = fs::metadata(dir.path())
            .expect("the directory metadata")
            .permissions()
            .mode()
            & 0o7777;
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o555))
            .expect("the read-only parent");
        let result = write_atomic(&path, "new");
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(mode))
            .expect("the old parent mode");
        assert!(result.is_err(), "the write must fail");
        assert_eq!(fs::read_to_string(&path).expect("the old file"), "old");
        assert_eq!(entry_names(dir.path()), vec!["session.toml".to_string()]);
    }

    #[test]
    fn a_file_as_parent_gives_an_error_and_stays() {
        let dir = tempfile::tempdir().expect("a temp directory");
        let blocker = dir.path().join("blocker");
        fs::write(&blocker, "keep").expect("the parent file");
        let result = write_atomic(&blocker.join("session.toml"), "new");
        assert!(result.is_err(), "the write must fail");
        assert_eq!(
            fs::read_to_string(&blocker).expect("the parent file"),
            "keep"
        );
    }

    #[test]
    fn a_failed_rename_removes_the_temp_file() {
        let dir = tempfile::tempdir().expect("a temp directory");
        let path = dir.path().join("session.toml");
        fs::create_dir(&path).expect("the target directory");
        let result = write_atomic(&path, "new");
        assert!(result.is_err(), "the rename must fail");
        assert!(path.is_dir(), "the target directory stays");
        assert_eq!(entry_names(dir.path()), vec!["session.toml".to_string()]);
    }
}
