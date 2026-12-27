//! The sort keys of a pane (R-32).
//!
//! The sort is stable. A caller sorts a slice of `Entry` in place.

use std::borrow::Cow;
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
    /// Sort by the permission bits.
    Permissions,
    /// Sort by the owner id.
    Owner,
    /// Sort by the group id.
    Group,
    /// Sort by the entry type.
    Type,
}

/// The optional sort behaviours of one pane.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SortOptions {
    /// Group directories before non-directories.
    pub dirs_first: bool,
    /// Compare decimal digit runs by numeric value.
    pub natural: bool,
    /// Compare names without case.
    pub case_insensitive: bool,
}

/// Sort the entries in place.
///
/// The sort is stable, so equal rows keep their order. `reverse` flips the
/// comparison, and equal rows stay in place.
pub fn sort_entries(entries: &mut [Entry], key: SortKey, reverse: bool) {
    sort_entries_with(entries, key, reverse, SortOptions::default());
}

/// Sort the entries in place with the given options.
///
/// The sort is stable, so equal rows keep their order. `reverse` flips the
/// comparison, and equal rows stay in place. The `dirs_first` group keeps
/// directories before other entries in both directions.
pub fn sort_entries_with(entries: &mut [Entry], key: SortKey, reverse: bool, options: SortOptions) {
    entries.sort_by(|a, b| compare_with(a, b, key, reverse, options));
}

/// Compare two entries on one key with the sort options.
fn compare_with(
    a: &Entry,
    b: &Entry,
    key: SortKey,
    reverse: bool,
    options: SortOptions,
) -> Ordering {
    if options.dirs_first {
        let a_dir = a.kind.is_dir();
        let b_dir = b.kind.is_dir();
        if a_dir != b_dir {
            return if a_dir {
                Ordering::Less
            } else {
                Ordering::Greater
            };
        }
    }
    let order = compare(a, b, key, options);
    if reverse { order.reverse() } else { order }
}

/// Compare two entries on one key.
fn compare(a: &Entry, b: &Entry, key: SortKey, options: SortOptions) -> Ordering {
    match key {
        SortKey::Name => compare_name(a, b, options),
        SortKey::Size => a.size.cmp(&b.size),
        SortKey::Mtime => compare_mtime(a.modified, b.modified),
        SortKey::Ext => compare_ext(a, b, options).then_with(|| compare_name(a, b, options)),
        SortKey::Permissions => a
            .perms
            .map(|perms| perms.mode)
            .cmp(&b.perms.map(|perms| perms.mode)),
        SortKey::Owner => a.uid.cmp(&b.uid),
        SortKey::Group => a.gid.cmp(&b.gid),
        SortKey::Type => a.kind.label().cmp(b.kind.label()),
    }
}

/// Compare the names with the selected text options.
fn compare_name(a: &Entry, b: &Entry, options: SortOptions) -> Ordering {
    if !options.natural && !options.case_insensitive {
        return a.name.as_encoded_bytes().cmp(b.name.as_encoded_bytes());
    }
    compare_text(
        &a.name.to_string_lossy(),
        &b.name.to_string_lossy(),
        options,
    )
}

/// Compare two names as text with the selected options.
fn compare_text(a: &str, b: &str, options: SortOptions) -> Ordering {
    let a = fold(a, options.case_insensitive);
    let b = fold(b, options.case_insensitive);
    if options.natural {
        compare_natural(a.as_bytes(), b.as_bytes())
    } else {
        a.as_bytes().cmp(b.as_bytes())
    }
}

/// Lowercase one name when `case_insensitive` is true.
fn fold(text: &str, case_insensitive: bool) -> Cow<'_, str> {
    if case_insensitive {
        Cow::Owned(text.to_lowercase())
    } else {
        Cow::Borrowed(text)
    }
}

/// Compare two byte strings with decimal digit runs ordered by value.
fn compare_natural(a: &[u8], b: &[u8]) -> Ordering {
    let mut i = 0;
    let mut j = 0;
    while i < a.len() && j < b.len() {
        if a[i].is_ascii_digit() && b[j].is_ascii_digit() {
            let start_a = i;
            let start_b = j;
            while i < a.len() && a[i].is_ascii_digit() {
                i += 1;
            }
            while j < b.len() && b[j].is_ascii_digit() {
                j += 1;
            }
            let order = compare_digit_runs(&a[start_a..i], &b[start_b..j]);
            if order != Ordering::Equal {
                return order;
            }
        } else {
            let order = a[i].cmp(&b[j]);
            if order != Ordering::Equal {
                return order;
            }
            i += 1;
            j += 1;
        }
    }
    a.len().cmp(&b.len())
}

/// Compare two decimal digit runs by numeric value, then length and bytes.
fn compare_digit_runs(a: &[u8], b: &[u8]) -> Ordering {
    let a_significant = significant_digits(a);
    let b_significant = significant_digits(b);
    a_significant
        .len()
        .cmp(&b_significant.len())
        .then_with(|| a_significant.cmp(b_significant))
        .then_with(|| a.len().cmp(&b.len()))
        .then_with(|| a.cmp(b))
}

/// The digits of one run without leading zeroes.
fn significant_digits(run: &[u8]) -> &[u8] {
    let start = run
        .iter()
        .position(|byte| *byte != b'0')
        .unwrap_or(run.len());
    &run[start..]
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
fn compare_ext(a: &Entry, b: &Entry, options: SortOptions) -> Ordering {
    compare_text(&extension(&a.name), &extension(&b.name), options)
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

    use bower_shared::Kind;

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

    fn dir(name: &str) -> Entry {
        let mut entry = Entry::file(name);
        entry.kind = Kind::Dir;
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
    fn permissions_owner_group_and_type_sort_on_their_fields() {
        let mut a = Entry::file("a");
        a.perms = Some(bower_shared::Perms::new(0o600));
        a.uid = 2;
        a.gid = 2;
        let mut b = Entry::file("b");
        b.perms = Some(bower_shared::Perms::new(0o755));
        b.uid = 1;
        b.gid = 1;
        let mut c = Entry::file("c");
        c.kind = Kind::Dir;
        c.perms = Some(bower_shared::Perms::new(0o644));
        c.uid = 3;
        c.gid = 3;
        let mut entries = vec![a.clone(), b.clone(), c.clone()];
        sort_entries(&mut entries, SortKey::Permissions, false);
        assert_eq!(names(&entries), ["a", "c", "b"]);
        let mut entries = vec![a.clone(), b.clone(), c.clone()];
        sort_entries(&mut entries, SortKey::Owner, false);
        assert_eq!(names(&entries), ["b", "a", "c"]);
        let mut entries = vec![a.clone(), b.clone(), c.clone()];
        sort_entries(&mut entries, SortKey::Group, false);
        assert_eq!(names(&entries), ["b", "a", "c"]);
        let mut entries = vec![a, b, c];
        sort_entries(&mut entries, SortKey::Type, false);
        assert_eq!(names(&entries), ["c", "a", "b"]);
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
    fn natural_sort_orders_number_runs_by_value() {
        let mut entries = vec![
            Entry::file("file10"),
            Entry::file("file2"),
            Entry::file("file1"),
            Entry::file("v1.10"),
            Entry::file("v1.2"),
        ];
        let options = SortOptions {
            natural: true,
            ..SortOptions::default()
        };
        sort_entries_with(&mut entries, SortKey::Name, false, options);
        assert_eq!(
            names(&entries),
            ["file1", "file2", "file10", "v1.2", "v1.10"]
        );
    }

    #[test]
    fn natural_sort_uses_length_then_bytes_for_equal_values() {
        let mut entries = vec![Entry::file("file02"), Entry::file("file2")];
        let options = SortOptions {
            natural: true,
            ..SortOptions::default()
        };
        sort_entries_with(&mut entries, SortKey::Name, false, options);
        assert_eq!(names(&entries), ["file2", "file02"]);
    }

    #[test]
    fn case_insensitive_sort_folds_names() {
        let mut entries = vec![
            Entry::file("b"),
            Entry::file("A"),
            Entry::file("a"),
            Entry::file("B"),
        ];
        let options = SortOptions {
            case_insensitive: true,
            ..SortOptions::default()
        };
        sort_entries_with(&mut entries, SortKey::Name, false, options);
        assert_eq!(names(&entries), ["A", "a", "b", "B"]);
    }

    #[test]
    fn case_insensitive_sort_keeps_equal_rows_in_order() {
        let mut entries = vec![Entry::file("A"), Entry::file("a"), Entry::file("B")];
        let options = SortOptions {
            case_insensitive: true,
            ..SortOptions::default()
        };
        sort_entries_with(&mut entries, SortKey::Name, true, options);
        assert_eq!(names(&entries), ["B", "A", "a"]);
    }

    #[test]
    fn dirs_first_groups_directories_before_files() {
        let mut entries = vec![Entry::file("a"), dir("z"), Entry::file("m"), dir("b")];
        let options = SortOptions {
            dirs_first: true,
            ..SortOptions::default()
        };
        sort_entries_with(&mut entries, SortKey::Name, false, options);
        assert_eq!(names(&entries), ["b", "z", "a", "m"]);
    }

    #[test]
    fn dirs_first_keeps_directories_first_when_reversed() {
        let mut entries = vec![Entry::file("a"), dir("z"), Entry::file("m"), dir("b")];
        let options = SortOptions {
            dirs_first: true,
            ..SortOptions::default()
        };
        sort_entries_with(&mut entries, SortKey::Name, true, options);
        assert_eq!(names(&entries), ["z", "b", "m", "a"]);
    }

    #[test]
    fn natural_case_insensitive_sort_combines_both_options() {
        let mut entries = vec![
            Entry::file("File10"),
            Entry::file("file2"),
            Entry::file("FILE1"),
        ];
        let options = SortOptions {
            natural: true,
            case_insensitive: true,
            ..SortOptions::default()
        };
        sort_entries_with(&mut entries, SortKey::Name, false, options);
        assert_eq!(names(&entries), ["FILE1", "file2", "File10"]);
    }

    #[test]
    fn options_keep_equal_rows_in_order() {
        let mut entries = vec![sized("First", 1), sized("first", 1), sized("FIRST", 1)];
        let options = SortOptions {
            case_insensitive: true,
            ..SortOptions::default()
        };
        sort_entries_with(&mut entries, SortKey::Size, true, options);
        assert_eq!(names(&entries), ["First", "first", "FIRST"]);
    }

    #[test]
    fn extension_is_empty_for_a_dot_name() {
        assert_eq!(extension(OsStr::new(".bashrc")), "");
        assert_eq!(extension(OsStr::new("A.TXT")), "txt");
    }
}
