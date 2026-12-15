//! Time helpers shared by the crates.
//!
//! The helpers hold no file system call.

use std::time::SystemTime;

use crate::Entry;

/// The mtime of one entry in nanoseconds since the Unix epoch (D-99).
///
/// A missing time or a time before the Unix epoch gives zero.
pub fn mtime_ns(entry: &Entry) -> i128 {
    entry
        .modified
        .and_then(|at| at.duration_since(SystemTime::UNIX_EPOCH).ok())
        .map(|since| since.as_nanos() as i128)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, UNIX_EPOCH};

    #[test]
    fn a_modified_time_reads_in_nanoseconds() {
        let mut entry = Entry::file("note.txt");
        entry.modified = Some(UNIX_EPOCH + Duration::from_secs(5) + Duration::from_nanos(7));
        assert_eq!(mtime_ns(&entry), 5_000_000_007);
    }

    #[test]
    fn a_missing_or_early_time_gives_zero() {
        let mut entry = Entry::file("note.txt");
        assert_eq!(mtime_ns(&entry), 0);
        entry.modified = Some(UNIX_EPOCH - Duration::from_secs(1));
        assert_eq!(mtime_ns(&entry), 0);
    }
}
