//! The sort keys of a pane (R-32).
//!
//! The sort is stable. A caller sorts a slice of `Entry` in place.

use std::cmp::Ordering;
use std::ffi::OsStr;
use std::path::Path;
use std::time::SystemTime;

use bower_shared::Entry;

/// The sort key of one pane.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortKey {
    /// Sort by the entry name.
    Name,
    /// Sort by the entry size.
    Size,
    /// Sort by the modification time.
    Mtime,
    /// Sort by the lowercased extension, then by the name.
    Ext,
}

/// Sort the entries in place.
///
/// The sort is stable, so equal rows keep their order. `reverse` flips the
/// comparison, and equal rows stay in place.
pub fn sort_entries(entries: &mut [Entry], key: SortKey, reverse: bool) {
    entries.sort_by(|a, b| {
        let order = compare(a, b, key);
        if reverse { order.reverse() } else { order }
    });
}

/// Compare two entries on one key.
fn compare(a: &Entry, b: &Entry, key: SortKey) -> Ordering {
    match key {
        SortKey::Name => compare_name(a, b),
        SortKey::Size => a.size.cmp(&b.size),
        SortKey::Mtime => compare_mtime(a.modified, b.modified),
        SortKey::Ext => compare_ext(a, b).then_with(|| compare_name(a, b)),
    }
}

/// Compare the name bytes. Case matters.
fn compare_name(a: &Entry, b: &Entry) -> Ordering {
    a.name.as_encoded_bytes().cmp(b.name.as_encoded_bytes())
}

/// Compare two times. A missing time sorts after a time.
fn compare_mtime(a: Option<SystemTime>, b: Option<SystemTime>) -> Ordering {
    match (a, b) {
        (Some(a), Some(b)) => a.cmp(&b),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    }
}

/// Compare the lowercased extension. A name without an extension gives an
/// empty string.
fn compare_ext(a: &Entry, b: &Entry) -> Ordering {
    extension(&a.name).cmp(&extension(&b.name))
}

/// The lowercased extension of one name.
fn extension(name: &OsStr) -> String {
    match Path::new(name).extension() {
        Some(ext) => ext.to_string_lossy().to_lowercase(),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    fn at(seconds: u64) -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(seconds)
    }

    fn names(entries: &[Entry]) -> Vec<String> {
        entries
            .iter()
            .map(|entry| entry.name.to_string_lossy().into_owned())
            .collect()
    }

    fn sized(name: &str, size: u64) -> Entry {
        let mut entry = Entry::file(name);
        entry.size = size;
        entry
    }

    #[test]
    fn name_sort_is_case_sensitive() {
        let mut entries = vec![
            Entry::file("b"),
            Entry::file("A"),
            Entry::file("a"),
            Entry::file("B"),
        ];
        sort_entries(&mut entries, SortKey::Name, false);
        assert_eq!(names(&entries), ["A", "B", "a", "b"]);
    }

    #[test]
    fn size_sort_counts_up() {
        let mut entries = vec![sized("big", 3), sized("small", 1), sized("mid", 2)];
        sort_entries(&mut entries, SortKey::Size, false);
        assert_eq!(names(&entries), ["small", "mid", "big"]);
    }

    #[test]
    fn mtime_sort_puts_a_missing_time_last() {
        let mut early = Entry::file("early");
        early.modified = Some(at(10));
        let mut late = Entry::file("late");
        late.modified = Some(at(20));
        let mut entries = vec![late.clone(), Entry::file("none"), early];
        sort_entries(&mut entries, SortKey::Mtime, false);
        assert_eq!(names(&entries), ["early", "late", "none"]);
    }

    #[test]
    fn ext_sort_lowercases_the_extension_then_the_name() {
        let mut entries = vec![
            Entry::file("b.TXT"),
            Entry::file("c.rs"),
            Entry::file("a.txt"),
            Entry::file("plain"),
        ];
        sort_entries(&mut entries, SortKey::Ext, false);
        assert_eq!(names(&entries), ["plain", "c.rs", "a.txt", "b.TXT"]);
    }

    #[test]
    fn reverse_flips_the_order() {
        let mut entries = vec![Entry::file("a"), Entry::file("b"), Entry::file("c")];
        sort_entries(&mut entries, SortKey::Name, true);
        assert_eq!(names(&entries), ["c", "b", "a"]);
    }

    #[test]
    fn reverse_keeps_equal_rows_in_order() {
        let mut entries = vec![sized("first", 1), sized("second", 1), sized("third", 1)];
        sort_entries(&mut entries, SortKey::Size, true);
        assert_eq!(names(&entries), ["first", "second", "third"]);
    }

    #[test]
    fn extension_is_empty_for_a_dot_name() {
        assert_eq!(extension(OsStr::new(".bashrc")), "");
        assert_eq!(extension(OsStr::new("A.TXT")), "txt");
    }
}
