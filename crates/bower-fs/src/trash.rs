//! The trash call and the `send_with` helper (D-6, design section 3.2, R-130).
//!
//! The freedesktop trash takes a file through the `trash` crate. A backend
//! that holds no trash fails the call, and the entry stays in place (R-130).
//! `send_with` keeps the old fallback for its tests only.
//!
//! The root-path helpers below read one trash folder and match the marks of a
//! restore (R-115, R-130). The `trash` crate holds no call that takes a trash
//! root, so these helpers serve a caller that names the folder.

use std::ffi::{OsStr, OsString};
use std::os::unix::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use bower_shared::{BowerError, ErrorKind, Location, Result};

use crate::storage::{Mount, TrashItem};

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

/// Send one local entry to the freedesktop trash (R-130).
///
/// A failed trash call returns its error and leaves the entry in place.
pub fn send(at: &Location) -> Result<TrashOutcome> {
    send_required(at, &FreedesktopTrash)
}

/// Send one entry to the trash through `backend`, with no fallback (R-130).
///
/// The error keeps the message and the `ErrorKind` of the backend failure.
fn send_required(at: &Location, backend: &dyn TrashBackend) -> Result<TrashOutcome> {
    match backend.delete(&at.path) {
        Ok(()) => Ok(TrashOutcome::Trashed),
        Err(error) => {
            let mut mapped = BowerError::from(error);
            mapped.at = Some(at.clone());
            Err(mapped)
        }
    }
}

/// The mount top folder of one per-mount Trash root, when known.
fn trash_mount_root(trash_root: &Path) -> Option<&Path> {
    if trash_root
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.starts_with(".Trash-"))
    {
        return trash_root.parent();
    }
    if trash_root
        .parent()
        .and_then(|parent| parent.file_name())
        .and_then(|name| name.to_str())
        == Some(".Trash")
    {
        return trash_root.parent()?.parent();
    }
    None
}

/// List every item of one trash folder (R-115).
///
/// An item sits in `<root>/files/`, and its record sits in
/// `<root>/info/<name>.trashinfo`. An item with no readable record keeps no
/// original path, so a restore refuses it. A folder with no `files` folder
/// holds no item.
pub fn list_at(trash_root: &Path) -> Result<Vec<TrashItem>> {
    let files = trash_root.join("files");
    let fail = |error: std::io::Error| {
        BowerError::at(
            ErrorKind::Io,
            error.to_string(),
            Location::new_local(&files),
        )
    };
    let rows = match std::fs::read_dir(&files) {
        Ok(rows) => rows,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(fail(error)),
    };
    let mut items = Vec::new();
    for row in rows {
        let name = row.map_err(fail)?.file_name();
        let (original_path, deleted_at) =
            std::fs::read_to_string(trash_root.join("info").join(record_name(&name)))
                .map_or((None, None), |text| parse_trashinfo_raw(&text));
        let original = original_path.map(|path| {
            if path.is_absolute() {
                Location::new_local(path)
            } else if let Some(root) = trash_mount_root(trash_root) {
                Location::new_local(root.join(path))
            } else {
                Location::new_local(path)
            }
        });
        items.push(TrashItem {
            path: Location::new_local(files.join(&name)),
            original,
            deleted_at,
        });
    }
    Ok(items)
}

/// List the trash folders of the home trash and every mount (R-9).
///
/// The answer holds the home trash folder and the per-mount `.Trash-{uid}` and
/// `.Trash/{uid}` folders that exist and are readable. A missing or unreadable
/// folder is skipped silently.
pub fn trash_roots(mounts: &[Mount], xdg_trash: &Path, uid: u32) -> Vec<PathBuf> {
    let mut roots = Vec::new();
    push_root(&mut roots, xdg_trash);
    for mount in mounts {
        let base = &mount.at.path;
        push_root(&mut roots, &base.join(format!(".Trash-{uid}")));
        push_root(&mut roots, &base.join(".Trash").join(uid.to_string()));
    }
    roots
}

/// Add one readable trash folder to the answer when it is new.
fn push_root(roots: &mut Vec<PathBuf>, path: &Path) {
    if !path.is_dir() || std::fs::read_dir(path).is_err() {
        return;
    }
    if roots.iter().any(|root| root == path) {
        return;
    }
    roots.push(path.to_path_buf());
}

/// Find the trash item that one mark names (R-115).
///
/// The mark names an item when it holds the path inside `files/` or the path
/// that the record kept. A mark of another scheme names no local item.
pub fn match_mark(mark: &Location, items: &[TrashItem]) -> Option<TrashItem> {
    items
        .iter()
        .find(|item| item.path == *mark || item.original.as_ref() == Some(mark))
        .cloned()
}

/// Restore the items that `marks` name and answer the count (R-115).
///
/// A mark with no match fails the call with `NotFound`, and no file changes.
/// A mark whose target path exists fails the call with `Conflict`, and the
/// trash item stays.
pub fn restore_at(trash_root: &Path, marks: &[Location]) -> Result<usize> {
    let items = list_at(trash_root)?;
    let mut pairs = Vec::with_capacity(marks.len());
    for mark in marks {
        let item = match_mark(mark, &items).ok_or_else(|| {
            BowerError::at(
                ErrorKind::NotFound,
                "the mark names no trash item",
                mark.clone(),
            )
        })?;
        let original = item.original.clone().ok_or_else(|| {
            BowerError::at(
                ErrorKind::NotFound,
                "the trash record names no original path",
                mark.clone(),
            )
        })?;
        pairs.push((item, original));
    }
    // Refuse every used target before the first move, so a refusal keeps the
    // whole set in the trash.
    for (_item, original) in &pairs {
        match std::fs::symlink_metadata(&original.path) {
            Ok(_) => {
                return Err(BowerError::at(
                    ErrorKind::Conflict,
                    "the restore target exists",
                    original.clone(),
                ));
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(fail_at(original, error)),
        }
    }
    let mut count = 0;
    for (item, original) in &pairs {
        restore_one(trash_root, item, original)?;
        count += 1;
    }
    Ok(count)
}

/// Move one trash item to its original path and drop its record.
fn restore_one(trash_root: &Path, item: &TrashItem, original: &Location) -> Result<()> {
    if let Some(parent) = original.path.parent() {
        std::fs::create_dir_all(parent).map_err(|error| fail_at(original, error))?;
    }
    std::fs::rename(&item.path.path, &original.path).map_err(|error| fail_at(original, error))?;
    remove_record(trash_root, &item.path)
}

/// Remove every item of one trash folder and answer the count (R-115).
pub fn empty_at(trash_root: &Path) -> Result<usize> {
    let items = list_at(trash_root)?;
    let mut count = 0;
    for item in &items {
        let meta = std::fs::symlink_metadata(&item.path.path)
            .map_err(|error| fail_at(&item.path, error))?;
        let removed = if meta.is_dir() {
            std::fs::remove_dir_all(&item.path.path)
        } else {
            std::fs::remove_file(&item.path.path)
        };
        removed.map_err(|error| fail_at(&item.path, error))?;
        remove_record(trash_root, &item.path)?;
        count += 1;
    }
    Ok(count)
}

/// Remove the record of one trash item.
///
/// An item with no name keeps no record, and the answer holds no error.
fn remove_record(trash_root: &Path, item: &Location) -> Result<()> {
    let Some(name) = item.file_name() else {
        return Ok(());
    };
    std::fs::remove_file(trash_root.join("info").join(record_name(name)))
        .map_err(|error| fail_at(item, error))
}

/// The record file name of one item name.
fn record_name(name: &OsStr) -> OsString {
    let mut file = OsString::from(name);
    file.push(".trashinfo");
    file
}

/// Read the original path and deletion time from one `.trashinfo` record.
///
/// The first line holds `[Trash Info]`. Later lines hold one `key=value` pair,
/// and the first `Path` and `DeletionDate` keys win. A path with no leading `/`
/// answers `None`, because the mount top directory is unknown here. A malformed
/// deletion date answers `None` and does not change the original path.
#[cfg(test)]
fn parse_trashinfo(text: &str) -> (Option<Location>, Option<SystemTime>) {
    let (path, deleted_at) = parse_trashinfo_raw(text);
    (path.map(Location::new_local), deleted_at)
}

/// Read the raw path and deletion time from one `.trashinfo` record.
fn parse_trashinfo_raw(text: &str) -> (Option<PathBuf>, Option<SystemTime>) {
    let mut lines = text.lines();
    if lines.next().map(str::trim) != Some("[Trash Info]") {
        return (None, None);
    }
    let mut original = None;
    let mut deleted_at = None;
    let mut path_seen = false;
    let mut date_seen = false;
    for line in lines {
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        match key.trim() {
            "Path" if !path_seen => {
                path_seen = true;
                original = decode_percent(value.trim());
            }
            "DeletionDate" if !date_seen => {
                date_seen = true;
                deleted_at = parse_deletion_date(value.trim());
            }
            _ => {}
        }
    }
    (original, deleted_at)
}

/// Convert one `DeletionDate` stamp into a system time (R-9).
///
/// The parser accepts `YYYY-MM-DDTHH:MM:SS` with an optional fractional second
/// and an optional `Z` or `+HH:MM`/`-HH:MM` offset. A stamp with no zone is UTC.
fn parse_deletion_date(value: &str) -> Option<SystemTime> {
    let (date, rest) = value.split_once('T')?;
    let (year, month, day) = parse_date(date)?;
    let (time, offset) = split_offset(rest)?;
    let (hour, minute, second, nanos) = parse_time(time)?;
    let days = days_from_civil(year, month, day);
    let seconds = days
        .checked_mul(86_400)?
        .checked_add(i64::from(hour) * 3_600 + i64::from(minute) * 60 + i64::from(second))?
        .checked_sub(offset)?;
    system_time(seconds, nanos)
}

/// Parse one `YYYY-MM-DD` date after the calendar checks.
fn parse_date(text: &str) -> Option<(i64, u32, u32)> {
    if text.len() != 10 {
        return None;
    }
    let bytes = text.as_bytes();
    if bytes[4] != b'-' || bytes[7] != b'-' {
        return None;
    }
    let year = i64::from(parse_digits(&text[0..4])?);
    let month = parse_digits(&text[5..7])?;
    let day = parse_digits(&text[8..10])?;
    if !(1..=12).contains(&month) || day == 0 || day > days_in_month(year, month) {
        return None;
    }
    Some((year, month, day))
}

/// The count of days of one month.
fn days_in_month(year: i64, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap_year(year) => 29,
        2 => 28,
        _ => 0,
    }
}

/// True when one year holds a leap day.
fn is_leap_year(year: i64) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

/// Split the optional zone of one time from the time text.
fn split_offset(rest: &str) -> Option<(&str, i64)> {
    if let Some(time) = rest.strip_suffix('Z').or_else(|| rest.strip_suffix('z')) {
        return Some((time, 0));
    }
    if let Some(index) = rest.find(['+', '-']) {
        let (time, zone) = rest.split_at(index);
        let sign = if zone.starts_with('+') { 1 } else { -1 };
        let offset = parse_offset(&zone[1..])?;
        return Some((time, sign * offset));
    }
    Some((rest, 0))
}

/// Parse one zone offset text into seconds.
fn parse_offset(text: &str) -> Option<i64> {
    let (hours, minutes) = if let Some((hours, minutes)) = text.split_once(':') {
        (hours, minutes)
    } else if text.len() == 4 {
        (&text[..2], &text[2..])
    } else {
        return None;
    };
    if hours.len() != 2 || minutes.len() != 2 {
        return None;
    }
    let hours = parse_digits(hours)?;
    let minutes = parse_digits(minutes)?;
    if hours > 23 || minutes > 59 {
        return None;
    }
    Some(i64::from(hours) * 3_600 + i64::from(minutes) * 60)
}

/// Parse one `HH:MM:SS` time and its optional fraction.
fn parse_time(text: &str) -> Option<(u32, u32, u32, u32)> {
    let (main, fraction) = match text.split_once('.') {
        Some((main, fraction)) => (main, Some(fraction)),
        None => (text, None),
    };
    if main.len() != 8 {
        return None;
    }
    let bytes = main.as_bytes();
    if bytes[2] != b':' || bytes[5] != b':' {
        return None;
    }
    let hour = parse_digits(&main[0..2])?;
    let minute = parse_digits(&main[3..5])?;
    let second = parse_digits(&main[6..8])?;
    if hour > 23 || minute > 59 || second > 59 {
        return None;
    }
    let nanos = match fraction {
        Some(fraction) => parse_fraction(fraction)?,
        None => 0,
    };
    Some((hour, minute, second, nanos))
}

/// Parse the fractional second text of one time into nanoseconds.
fn parse_fraction(text: &str) -> Option<u32> {
    if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let mut nanos = 0u32;
    let mut scale = 100_000_000u32;
    for byte in text.bytes().take(9) {
        nanos += u32::from(byte - b'0') * scale;
        scale /= 10;
    }
    Some(nanos)
}

/// Parse one ASCII digit run.
fn parse_digits(text: &str) -> Option<u32> {
    if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

/// Convert a civil date into days since 1970-01-01.
fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let yoe = year - era * 400;
    let mp = (i64::from(month) + 9) % 12;
    let doy = (153 * mp + 2) / 5 + i64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Convert one second count and nanosecond fraction into a system time.
fn system_time(seconds: i64, nanos: u32) -> Option<SystemTime> {
    if seconds >= 0 {
        Some(UNIX_EPOCH + Duration::new(seconds as u64, nanos))
    } else if nanos == 0 {
        Some(UNIX_EPOCH - Duration::from_secs(seconds.unsigned_abs()))
    } else {
        Some(UNIX_EPOCH - Duration::new(seconds.unsigned_abs() - 1, 1_000_000_000 - nanos))
    }
}

/// Decode one percent-encoded path from a record.
///
/// A `%` that two hexadecimal digits do not follow stays a literal `%`. A path
/// with a NUL byte answers `None`. A relative path stays relative for the
/// per-mount resolver in `list_at`.
fn decode_percent(value: &str) -> Option<PathBuf> {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] != b'%' {
            out.push(bytes[index]);
            index += 1;
            continue;
        }
        match (bytes.get(index + 1), bytes.get(index + 2)) {
            (Some(high), Some(low)) => match (hex_digit(*high), hex_digit(*low)) {
                (Some(high), Some(low)) => {
                    out.push(high << 4 | low);
                    index += 3;
                }
                _ => {
                    out.push(b'%');
                    index += 1;
                }
            },
            _ => {
                out.push(b'%');
                index += 1;
            }
        }
    }
    if out.contains(&0) {
        return None;
    }
    Some(PathBuf::from(OsString::from_vec(out)))
}

fn hex_digit(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn fail_at(at: &Location, error: std::io::Error) -> BowerError {
    let kind = match error.kind() {
        std::io::ErrorKind::NotFound => ErrorKind::NotFound,
        std::io::ErrorKind::PermissionDenied => ErrorKind::Denied,
        _ => ErrorKind::Io,
    };
    BowerError::at(kind, error.to_string(), at.clone())
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::os::unix::ffi::OsStrExt;
    use std::path::Path;
    use std::time::{Duration, SystemTime};

    use bower_shared::{BowerError, ErrorKind, Location};

    use super::{
        TrashBackend, TrashOutcome, empty_at, list_at, parse_trashinfo, restore_at, send_required,
        send_with, trash_roots,
    };
    use crate::local::Local;
    use crate::storage::{Mount, Storage};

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

    /// A backend whose trash call is denied.
    struct Denied;

    impl TrashBackend for Denied {
        fn delete(&self, _path: &Path) -> std::io::Result<()> {
            Err(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                "the trash backend refused the entry",
            ))
        }
    }

    #[test]
    fn a_failed_trash_keeps_the_entry_in_place() {
        let dir = tempfile::tempdir().expect("the test directory");
        let local = Local::new();
        let at = Location::new_local(dir.path().join("entry.txt"));
        local.write(&at, b"data").expect("the write call succeeds");
        let error = send_required(&at, &Denied).expect_err("the trash failure comes back");
        assert_eq!(error.kind, ErrorKind::Denied);
        assert_eq!(error.message, "the trash backend refused the entry");
        assert_eq!(error.at, Some(at.clone()));
        assert!(at.path.exists(), "the entry stays at its path");
        assert_eq!(
            std::fs::read(&at.path).expect("the entry bytes"),
            b"data",
            "the entry keeps its bytes"
        );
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

    /// Make one trash folder with a `files` folder and an `info` folder.
    fn trash_dir() -> tempfile::TempDir {
        let dir = tempfile::tempdir().expect("the test directory");
        std::fs::create_dir_all(dir.path().join("files")).expect("the files folder");
        std::fs::create_dir_all(dir.path().join("info")).expect("the info folder");
        dir
    }

    /// Put one entry into the trash folder with its record.
    fn put_item(root: &Path, name: &str, original: &Path) {
        std::fs::write(root.join("files").join(name), b"data").expect("the trash entry");
        let text = format!(
            "[Trash Info]\nPath={}\nDeletionDate=2026-02-03T04:05:06\n",
            encode(original)
        );
        std::fs::write(root.join("info").join(format!("{name}.trashinfo")), text)
            .expect("the trash record");
    }

    /// Percent-encode one path for a record.
    fn encode(path: &Path) -> String {
        let mut out = String::new();
        for &byte in path.as_os_str().as_bytes() {
            let plain =
                byte.is_ascii_alphanumeric() || matches!(byte, b'/' | b'-' | b'.' | b'_' | b'~');
            if plain {
                out.push(char::from(byte));
            } else {
                out.push_str(&format!("%{byte:02X}"));
            }
        }
        out
    }

    #[test]
    fn a_matched_mark_returns_to_its_original_path() {
        let trash = trash_dir();
        let home = tempfile::tempdir().expect("the home directory");
        let original = home.path().join("my file.txt");
        put_item(trash.path(), "my file.txt.2", &original);
        let count = restore_at(trash.path(), &[Location::new_local(&original)])
            .expect("the restore call succeeds");
        assert_eq!(count, 1, "the restore call answers one item");
        assert_eq!(
            std::fs::read(&original).expect("the restored entry"),
            b"data",
            "the entry returns with its data"
        );
        assert!(
            !trash.path().join("files").join("my file.txt.2").exists(),
            "the item leaves the trash"
        );
        assert!(
            !trash
                .path()
                .join("info")
                .join("my file.txt.2.trashinfo")
                .exists(),
            "the record leaves the trash"
        );
    }

    #[test]
    fn a_mark_inside_files_names_its_item() {
        let trash = trash_dir();
        let home = tempfile::tempdir().expect("the home directory");
        let original = home.path().join("entry.txt");
        put_item(trash.path(), "entry.txt", &original);
        let items = list_at(trash.path()).expect("the trash list call succeeds");
        let item = items.first().expect("the trash holds one item");
        let count = restore_at(trash.path(), std::slice::from_ref(&item.path))
            .expect("the restore call succeeds");
        assert_eq!(count, 1, "the restore call answers one item");
        assert!(original.exists(), "the entry returns to its original path");
    }

    #[test]
    fn an_unknown_mark_changes_no_file() {
        let trash = trash_dir();
        let home = tempfile::tempdir().expect("the home directory");
        let original = home.path().join("entry.txt");
        put_item(trash.path(), "entry.txt", &original);
        let other = Location::new_local(home.path().join("other.txt"));
        let marks = [Location::new_local(&original), other.clone()];
        let error = restore_at(trash.path(), &marks).expect_err("the restore call fails");
        assert_eq!(error.kind, ErrorKind::NotFound);
        assert_eq!(error.message, "the mark names no trash item");
        assert_eq!(error.at, Some(other.clone()));
        assert!(
            trash.path().join("files").join("entry.txt").exists(),
            "the item stays in the trash"
        );
        assert!(
            trash
                .path()
                .join("info")
                .join("entry.txt.trashinfo")
                .exists(),
            "the record stays in the trash"
        );
        assert!(!original.exists(), "the matched entry stays in the trash");
        assert!(!other.path.exists(), "the unknown mark names no file");
    }

    #[test]
    fn an_existing_target_stays_in_the_trash() {
        let trash = trash_dir();
        let home = tempfile::tempdir().expect("the home directory");
        let original = home.path().join("entry.txt");
        std::fs::write(&original, b"kept").expect("the target entry");
        put_item(trash.path(), "entry.txt", &original);
        let error = restore_at(trash.path(), &[Location::new_local(&original)])
            .expect_err("the restore call fails");
        assert_eq!(error.kind, ErrorKind::Conflict);
        assert_eq!(error.at, Some(Location::new_local(&original)));
        assert_eq!(
            std::fs::read(&original).expect("the target entry"),
            b"kept",
            "the target keeps its data"
        );
        assert!(
            trash.path().join("files").join("entry.txt").exists(),
            "the item stays in the trash"
        );
    }

    #[test]
    fn an_empty_trash_answers_its_count() {
        let trash = trash_dir();
        let home = tempfile::tempdir().expect("the home directory");
        put_item(trash.path(), "one.txt", &home.path().join("one.txt"));
        put_item(trash.path(), "two.txt", &home.path().join("two.txt"));
        assert_eq!(
            empty_at(trash.path()).expect("the empty call succeeds"),
            2,
            "the empty call answers both items"
        );
        assert_eq!(
            std::fs::read_dir(trash.path().join("files"))
                .expect("the files folder")
                .count(),
            0,
            "the trash holds no item"
        );
        assert_eq!(
            std::fs::read_dir(trash.path().join("info"))
                .expect("the info folder")
                .count(),
            0,
            "the trash holds no record"
        );
        assert_eq!(
            empty_at(trash.path()).expect("the second empty call succeeds"),
            0,
            "an empty trash answers zero"
        );
    }

    #[test]
    fn parse_trashinfo_reads_path_and_deletion_date() {
        let text =
            "[Trash Info]\nPath=/home/user/My%20File.txt\nDeletionDate=2026-02-03T04:05:06\n";
        let (original, deleted_at) = parse_trashinfo(text);
        assert_eq!(
            original,
            Some(Location::new_local("/home/user/My File.txt")),
            "the record decodes the original path"
        );
        assert_eq!(
            deleted_at,
            Some(SystemTime::UNIX_EPOCH + Duration::from_secs(1_770_091_506)),
            "the record parses the deletion date"
        );
    }

    #[test]
    fn a_per_mount_relative_path_resolves_against_the_mount_root() {
        let mount = tempfile::tempdir().expect("the mount directory");
        let trash_root = mount.path().join(".Trash-1000");
        std::fs::create_dir_all(trash_root.join("files")).expect("the trash files folder");
        std::fs::create_dir_all(trash_root.join("info")).expect("the trash info folder");
        std::fs::write(trash_root.join("files").join("entry.txt"), b"data")
            .expect("the trash entry");
        std::fs::write(
            trash_root.join("info").join("entry.txt.trashinfo"),
            "[Trash Info]\nPath=docs/entry.txt\nDeletionDate=2026-02-03T04:05:06\n",
        )
        .expect("the trash record");
        let items = list_at(&trash_root).expect("the trash list call succeeds");
        let item = items.first().expect("the trash holds one item");
        assert_eq!(
            item.original,
            Some(Location::new_local(mount.path().join("docs/entry.txt")))
        );
    }

    #[test]
    fn parse_trashinfo_accepts_a_zone_offset() {
        let text = "[Trash Info]\nPath=/tmp/entry.txt\nDeletionDate=2026-02-03T06:05:06+02:00\n";
        let (original, deleted_at) = parse_trashinfo(text);
        assert_eq!(
            original,
            Some(Location::new_local("/tmp/entry.txt")),
            "the record decodes the original path"
        );
        assert_eq!(
            deleted_at,
            Some(SystemTime::UNIX_EPOCH + Duration::from_secs(1_770_091_506)),
            "the zone offset changes the stored instant"
        );
    }

    #[test]
    fn malformed_deletion_date_answers_none() {
        let dates = [
            "",
            "not-a-date",
            "2026-13-03T04:05:06",
            "2026-02-30T04:05:06",
            "2026-02-03T25:05:06",
            "2026-02-03T04:05:06+99:00",
            "2026-02-03T04:05:06junk",
        ];
        for date in dates {
            let text = format!("[Trash Info]\nPath=/tmp/entry.txt\nDeletionDate={date}\n");
            let (original, deleted_at) = parse_trashinfo(&text);
            assert_eq!(
                original,
                Some(Location::new_local("/tmp/entry.txt")),
                "a malformed date keeps the original path"
            );
            assert_eq!(deleted_at, None, "the malformed date '{date}' answers none");
        }
    }

    #[test]
    fn list_at_reads_the_deletion_date_of_each_item() {
        let trash = trash_dir();
        let home = tempfile::tempdir().expect("the home directory");
        put_item(trash.path(), "entry.txt", &home.path().join("entry.txt"));
        let items = list_at(trash.path()).expect("the trash list call succeeds");
        let item = items.first().expect("the trash holds one item");
        assert_eq!(
            item.deleted_at,
            Some(SystemTime::UNIX_EPOCH + Duration::from_secs(1_770_091_506)),
            "the list call keeps the deletion date"
        );
    }

    #[test]
    fn trash_roots_discovers_per_mount_folders() {
        let dir = tempfile::tempdir().expect("the test directory");
        let xdg_trash = dir.path().join("Trash");
        std::fs::create_dir(&xdg_trash).expect("the home trash folder");
        let mount_a = dir.path().join("mount-a");
        let user_trash = mount_a.join(".Trash-1000");
        std::fs::create_dir_all(&user_trash).expect("the per-mount user trash");
        let mount_b = dir.path().join("mount-b");
        let shared_trash = mount_b.join(".Trash").join("1000");
        std::fs::create_dir_all(&shared_trash).expect("the shared per-mount trash");
        let mount_c = dir.path().join("mount-c");
        std::fs::create_dir(&mount_c).expect("the empty mount");
        let mount_file = dir.path().join("mount-d");
        std::fs::create_dir(&mount_file).expect("the file mount");
        std::fs::write(mount_file.join(".Trash-1000"), b"data").expect("the plain file");
        let mounts: Vec<Mount> = [&mount_a, &mount_b, &mount_c, &mount_file]
            .iter()
            .map(|path| Mount {
                at: Location::new_local(path),
                name: "test".to_string(),
                free: None,
            })
            .collect();
        let roots = trash_roots(&mounts, &xdg_trash, 1000);
        assert_eq!(
            roots,
            vec![xdg_trash, user_trash, shared_trash],
            "the answer holds the home trash and the readable per-mount folders"
        );
    }
}
