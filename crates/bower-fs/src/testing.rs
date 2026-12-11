//! In-memory fixtures for the performance gates (design section 15).
//!
//! The fixture holds no disk path. A stress test builds the rows in memory and
//! reads no directory (N-2, N-4, N-6).

use std::ffi::OsString;
use std::io;
use std::time::{Duration, SystemTime};

use bower_shared::{Entry, Perms};

/// The time of the first fixture row (2023-11-14).
const BASE_TIME: u64 = 1_700_000_000;

/// Build `count` file entries named `file000000.txt` and so on.
///
/// Every row carries a size, a modification time, and the mode 0644. The
/// caller gets the rows in name order. The function reads no file and writes
/// no file, so the 100 000 row fixture of design section 15 costs no disk.
pub fn fixture_dir(count: usize) -> io::Result<Vec<Entry>> {
    let base = SystemTime::UNIX_EPOCH + Duration::from_secs(BASE_TIME);
    let mut entries = Vec::with_capacity(count);
    for index in 0..count {
        let name = OsString::from(format!("file{index:06}.txt"));
        let mut entry = Entry::file(name);
        entry.size = (index as u64) * 16;
        entry.modified = Some(base + Duration::from_secs(index as u64));
        entry.perms = Some(Perms::new(0o644));
        entries.push(entry);
    }
    Ok(entries)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fixture_names_each_row_in_order() {
        let entries = fixture_dir(3).expect("the in-memory fixture");
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0].name_lossy(), "file000000.txt");
        assert_eq!(entries[2].name_lossy(), "file000002.txt");
        assert_eq!(entries[2].size, 32);
        assert_eq!(entries[0].perms, Some(Perms::new(0o644)));
        assert!(entries[1].modified.is_some());
        assert!(!entries[0].hidden);
    }

    #[test]
    fn an_empty_fixture_holds_no_row() {
        assert!(fixture_dir(0).expect("the in-memory fixture").is_empty());
    }
}
