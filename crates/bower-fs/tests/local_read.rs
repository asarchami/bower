// A test tree needs the file system. The crate ban covers bower-core and
// bower-ui only (design section 2).
#![allow(clippy::disallowed_methods)]

use std::fs;

use bower_fs::{Local, Storage, WalkOptions, walk};
use bower_shared::{Kind, Location};

fn tree() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir(dir.path().join("sub")).unwrap();
    fs::write(dir.path().join("a.txt"), b"hello").unwrap();
    fs::write(dir.path().join(".hidden"), b"x").unwrap();
    fs::write(dir.path().join("sub/b.rs"), b"fn main() {}").unwrap();
    std::os::unix::fs::symlink(dir.path().join("a.txt"), dir.path().join("link")).unwrap();
    dir
}

#[test]
fn read_dir_reports_kinds_sizes_and_hidden_flags() {
    let dir = tree();
    let at = Location::new_local(dir.path());
    let listing = Local.read_dir(&at).unwrap();
    assert!(listing.readable);
    assert!(!listing.truncated);
    assert_eq!(listing.len(), 4);

    let by_name = |name: &str| {
        listing
            .entries
            .iter()
            .find(|entry| entry.name == name)
            .unwrap()
            .clone()
    };
    let file = by_name("a.txt");
    assert_eq!(file.kind, Kind::File);
    assert_eq!(file.size, 5);
    assert!(!file.hidden);
    assert!(by_name(".hidden").hidden);
    assert_eq!(by_name("sub").kind, Kind::Dir);
    let link = by_name("link");
    assert_eq!(link.kind, Kind::Symlink);
    assert!(link.link_to.is_some());
    assert!(file.perms.unwrap().symbols().starts_with('r'));
}

#[test]
fn stat_reads_one_entry() {
    let dir = tree();
    let at = Location::new_local(dir.path().join("a.txt"));
    let entry = Local.stat(&at).unwrap();
    assert_eq!(entry.kind, Kind::File);
    assert_eq!(entry.size, 5);
    assert_eq!(entry.name, "a.txt");
}

#[test]
fn a_missing_directory_is_not_found() {
    let at = Location::new_local("/nonexistent-bower-test");
    let error = Local.read_dir(&at).unwrap_err();
    assert_eq!(error.kind, bower_shared::ErrorKind::NotFound);
    assert!(error.at.is_some());
}

#[test]
fn read_prefix_stops_at_the_limit() {
    let dir = tree();
    let at = Location::new_local(dir.path().join("a.txt"));
    assert_eq!(Local.read_prefix(&at, 3).unwrap(), b"hel");
    assert_eq!(Local.read_prefix(&at, 100).unwrap(), b"hello");
}

#[test]
fn walk_lists_the_rows_below_and_keeps_the_depth() {
    let dir = tree();
    let root = Location::new_local(dir.path());
    let all = walk(&root, WalkOptions::default()).unwrap();
    assert_eq!(all.len(), 5);
    let shallow = walk(
        &root,
        WalkOptions {
            max_depth: 1,
            max_rows: 100,
        },
    )
    .unwrap();
    assert_eq!(shallow.len(), 4);
    let capped = walk(
        &root,
        WalkOptions {
            max_depth: 8,
            max_rows: 2,
        },
    )
    .unwrap();
    assert_eq!(capped.len(), 2);
    assert!(all.iter().all(|row| row.path.starts_with(&root.path)));
}
