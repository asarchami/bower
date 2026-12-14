//! The total size of one directory tree (R-126).
//!
//! The walk reads each directory through `Storage::read_dir`. The walk counts
//! a symlink and does not enter it, so a loop cannot recur.

use bower_shared::{Kind, Location, Result};

use crate::storage::Storage;

/// Compute the total size of the entries below one directory (R-126).
///
/// The call counts the size of each entry that is not a directory. A
/// directory adds the sizes of its children, and its own size stays out of
/// the total. The walk never enters a symlink, so a loop cannot recur. An
/// entry that is not a directory answers its own size.
pub fn folder_size(storage: &dyn Storage, at: &Location) -> Result<u64> {
    let root = storage.stat(at)?;
    if root.kind != Kind::Dir {
        return Ok(root.size);
    }
    let mut total = 0u64;
    let mut stack = vec![at.clone()];
    while let Some(dir) = stack.pop() {
        let listing = storage.read_dir(&dir)?;
        if !listing.readable {
            continue;
        }
        for entry in listing.entries.iter() {
            if entry.kind == Kind::Dir {
                stack.push(dir.join(&entry.name));
            } else {
                total = total.saturating_add(entry.size);
            }
        }
    }
    Ok(total)
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::symlink;

    use bower_shared::Location;

    use super::folder_size;
    use crate::local::Local;
    use crate::storage::Storage;

    fn write(dir: &tempfile::TempDir, name: &str, data: &[u8]) -> Location {
        let at = Location::new_local(dir.path().join(name));
        if let Some(parent) = at.path.parent() {
            fs::create_dir_all(parent).expect("the folder call succeeds");
        }
        Local::new()
            .write(&at, data)
            .expect("the write call succeeds");
        at
    }

    #[test]
    fn a_tree_reports_the_total_of_its_files() {
        let dir = tempfile::tempdir().expect("the test directory");
        write(&dir, "a.bin", &[1u8; 5]);
        write(&dir, "sub/b.bin", &[2u8; 7]);
        write(&dir, "sub/deep/c.bin", &[3u8; 3]);
        let at = Location::new_local(dir.path());
        let total = folder_size(&Local::new(), &at).expect("the size call succeeds");
        assert_eq!(total, 15, "the total holds the file bytes only");
    }

    #[test]
    fn a_symlink_to_the_parent_does_not_loop() {
        let dir = tempfile::tempdir().expect("the test directory");
        write(&dir, "sub/data.bin", &[4u8; 4]);
        let loop_at = dir.path().join("sub").join("loop");
        symlink("..", &loop_at).expect("the symlink call succeeds");
        let link_size = fs::symlink_metadata(&loop_at)
            .expect("the link metadata")
            .len();
        let at = Location::new_local(dir.path());
        let total = folder_size(&Local::new(), &at).expect("the size call succeeds");
        assert_eq!(
            total,
            4 + link_size,
            "the walk counts the link and does not enter it"
        );
    }
}
