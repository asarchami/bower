//! The local file system backend (design section 3.2).

use std::ffi::OsString;
use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::ops::Range;
use std::os::unix::fs::{FileTypeExt, MetadataExt, PermissionsExt, chown, lchown};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use bower_shared::{
    BowerError, CancelToken, Entry, ErrorKind, Kind, Listing, Location, Perms, Result,
};

use crate::storage::{BoxReader, Mount, Progress, Storage, TrashItem, WatchSink, WatcherHandle};

/// The entry cap of one directory read.
pub const READ_CAP: usize = 100_000;

/// The optional system time of one call.
type TimeValue = Option<SystemTime>;

/// The local file system.
#[derive(Clone, Debug, Default)]
pub struct Local;

impl Local {
    /// Build the local backend.
    pub fn new() -> Self {
        Self
    }
}

impl Storage for Local {
    fn read_dir(&self, at: &Location) -> Result<Listing> {
        let read = match fs::read_dir(&at.path) {
            Ok(read) => read,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Err(fail(at, error));
            }
            Err(_) => return Ok(Listing::unreadable(at.clone(), 0)),
        };
        let (entries, truncated) = read_entries(at, read);
        Ok(Listing {
            at: at.clone(),
            entries: Arc::from(entries),
            generation: 0,
            readable: true,
            truncated,
        })
    }

    fn stat(&self, at: &Location) -> Result<Entry> {
        let meta = fs::symlink_metadata(&at.path).map_err(|error| fail(at, error))?;
        let name = at
            .file_name()
            .map(|name| name.to_os_string())
            .unwrap_or_default();
        let link_to = link_of(&meta, &at.path, &at.path);
        Ok(entry_of_meta(name, &meta, link_to))
    }

    fn read_prefix(&self, at: &Location, max: u64) -> Result<Vec<u8>> {
        let file = fs::File::open(&at.path).map_err(|error| fail(at, error))?;
        let mut buffer = Vec::new();
        file.take(max)
            .read_to_end(&mut buffer)
            .map_err(|error| fail(at, error))?;
        Ok(buffer)
    }

    fn read(&self, at: &Location, range: Range<u64>) -> Result<BoxReader> {
        let mut file = fs::File::open(&at.path).map_err(|error| fail(at, error))?;
        file.seek(SeekFrom::Start(range.start))
            .map_err(|error| fail(at, error))?;
        let len = range.end.saturating_sub(range.start);
        Ok(Box::new(file.take(len)))
    }

    fn write(&self, at: &Location, data: &[u8]) -> Result<()> {
        fs::write(&at.path, data).map_err(|error| fail(at, error))
    }

    fn create_dir(&self, at: &Location) -> Result<()> {
        fs::create_dir(&at.path).map_err(|error| fail(at, error))
    }

    fn create_file(&self, at: &Location) -> Result<()> {
        fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&at.path)
            .map(|_| ())
            .map_err(|error| fail(at, error))
    }

    fn remove(&self, at: &Location) -> Result<()> {
        let meta = fs::symlink_metadata(&at.path).map_err(|error| fail(at, error))?;
        if meta.is_dir() {
            fs::remove_dir_all(&at.path).map_err(|error| fail(at, error))
        } else {
            fs::remove_file(&at.path).map_err(|error| fail(at, error))
        }
    }

    fn trash(&self, at: &Location) -> Result<()> {
        // A failed trash call keeps the entry in place (R-130).
        crate::trash::send(at).map(|_outcome| ())
    }

    fn trash_items(&self) -> Result<Vec<TrashItem>> {
        let items = trash::os_limited::list().map_err(trash_fail)?;
        Ok(items.iter().filter_map(visible_trash_item).collect())
    }

    fn restore_trash(&self, items: &[Location]) -> Result<usize> {
        let listed = trash::os_limited::list().map_err(trash_fail)?;
        let mut matched = Vec::with_capacity(items.len());
        for at in items {
            // A mark in the trash names the trashed path, and an undo record
            // names the original path. Both match one item (R-115, R-128).
            matched.push(trash_match(&listed, at)?.clone());
        }
        let count = matched.len();
        // The crate keeps its own message, so a cross-device restore reads the
        // same text as the crate (R-115).
        trash::os_limited::restore_all(matched).map_err(|error| match items.first() {
            Some(at) => BowerError::at(ErrorKind::Io, error.to_string(), at.clone()),
            None => BowerError::new(ErrorKind::Io, error.to_string()),
        })?;
        Ok(count)
    }

    fn empty_trash(&self) -> Result<usize> {
        let listed = trash::os_limited::list().map_err(trash_fail)?;
        let count = listed.len();
        trash::os_limited::purge_all(&listed).map_err(trash_fail)?;
        Ok(count)
    }

    fn rename(&self, from: &Location, to: &Location) -> Result<()> {
        fs::rename(&from.path, &to.path).map_err(|error| fail(from, error))
    }

    fn copy(
        &self,
        from: &Location,
        to: &Location,
        watch: Progress,
        cancel: &CancelToken,
    ) -> Result<()> {
        let mut source = fs::File::open(&from.path).map_err(|error| fail(from, error))?;
        let mut target = fs::File::create(&to.path).map_err(|error| fail(to, error))?;
        crate::copy_stream::copy_chunked(&mut source, &mut target, cancel, &watch)?;
        Ok(())
    }

    fn write_stream(
        &self,
        at: &Location,
        reader: &mut dyn Read,
        _len: Option<u64>,
        watch: Progress,
        cancel: &CancelToken,
    ) -> Result<()> {
        let mut source = reader;
        let mut target = fs::File::create(&at.path).map_err(|error| fail(at, error))?;
        crate::copy_stream::copy_chunked(&mut source, &mut target, cancel, &watch)?;
        Ok(())
    }

    fn symlink(&self, target: &Location, at: &Location) -> Result<()> {
        std::os::unix::fs::symlink(&target.path, &at.path).map_err(|error| fail(at, error))
    }

    fn hard_link(&self, from: &Location, to: &Location) -> Result<()> {
        fs::hard_link(&from.path, &to.path).map_err(|error| fail(from, error))
    }

    fn set_perms(&self, at: &Location, mode: u32) -> Result<()> {
        fs::set_permissions(&at.path, fs::Permissions::from_mode(mode))
            .map_err(|error| fail(at, error))
    }

    fn set_owner(&self, at: &Location, uid: u32, gid: u32) -> Result<()> {
        let meta = fs::symlink_metadata(&at.path).map_err(|error| fail(at, error))?;
        // A symlink call changes the link, so the target keeps its owner.
        change_owner(&meta, &at.path, uid, gid).map_err(|error| fail(at, error))
    }

    fn set_times(&self, at: &Location, atime: TimeValue, mtime: TimeValue) -> Result<()> {
        open_for_times(&at.path)
            .map_err(|error| fail(at, error))?
            .set_times(file_times(atime, mtime))
            .map_err(|error| fail(at, error))
    }

    fn free_space(&self, at: &Location) -> Result<Option<u64>> {
        Err(later(at, "free space lands in W5-T1"))
    }

    fn mounts(&self) -> Result<Vec<Mount>> {
        Err(BowerError::new(
            ErrorKind::NotSupported,
            "the mount list lands in W5-T1",
        ))
    }

    fn watch(&self, at: &Location, _sink: WatchSink) -> Result<WatcherHandle> {
        Err(later(at, "the watch lands in W2-T8"))
    }
}

fn fail(at: &Location, error: std::io::Error) -> BowerError {
    let kind = match error.kind() {
        std::io::ErrorKind::NotFound => ErrorKind::NotFound,
        std::io::ErrorKind::PermissionDenied => ErrorKind::Denied,
        _ => ErrorKind::Io,
    };
    BowerError::at(kind, error.to_string(), at.clone())
}

fn later(at: &Location, what: &str) -> BowerError {
    BowerError::at(ErrorKind::NotSupported, what, at.clone())
}

/// Report one trash crate failure with the message of the crate (R-115).
fn trash_fail(error: trash::Error) -> BowerError {
    BowerError::new(ErrorKind::Io, error.to_string())
}

/// The path of one trash item inside its trash folder (R-115).
///
/// The crate names the `.trashinfo` file in the `info` folder. The item itself
/// sits in the `files` folder of the same trash folder.
fn trashed_path(info: &Path) -> Option<PathBuf> {
    let folder = info.parent()?.parent()?;
    Some(folder.join("files").join(info.file_stem()?))
}

/// One visible trash item from the trash crate item.
fn visible_trash_item(item: &trash::TrashItem) -> Option<TrashItem> {
    let path = trashed_path(Path::new(&item.id))?;
    Some(TrashItem {
        path: Location::new_local(path),
        original: Some(Location::new_local(item.original_path())),
    })
}

/// Find the trash item that one mark or undo path names (R-115, R-128).
fn trash_match<'a>(listed: &'a [trash::TrashItem], at: &Location) -> Result<&'a trash::TrashItem> {
    listed
        .iter()
        .find(|item| {
            trashed_path(Path::new(&item.id)).as_deref() == Some(at.path.as_path())
                || item.original_path() == at.path
        })
        .ok_or_else(|| {
            BowerError::at(
                ErrorKind::NotFound,
                "the mark names no trash item",
                at.clone(),
            )
        })
}

/// Collect the entries of one directory up to the cap.
fn read_entries(at: &Location, read: fs::ReadDir) -> (Vec<Entry>, bool) {
    let mut entries = Vec::new();
    let mut truncated = false;
    for row in read {
        let row = match row {
            Ok(row) => row,
            Err(_) => continue,
        };
        if entries.len() == READ_CAP {
            truncated = true;
            break;
        }
        if let Some(entry) = entry_of(at, &row) {
            entries.push(entry);
        }
    }
    (entries, truncated)
}

/// The target of one symlink entry, when the entry is a symlink.
fn link_of(meta: &fs::Metadata, path: &Path, base: &Path) -> Option<Location> {
    if !meta.file_type().is_symlink() {
        return None;
    }
    fs::read_link(path)
        .ok()
        .map(|target| Location::new_local(base.join(target)))
}

/// Build one local entry from its metadata and link target.
fn entry_of_meta(name: OsString, meta: &fs::Metadata, link_to: Option<Location>) -> Entry {
    Entry {
        hidden: name.as_encoded_bytes().first() == Some(&b'.'),
        name,
        kind: kind_of(meta),
        size: meta.len(),
        modified: meta.modified().ok(),
        atime: time_of(meta.atime()),
        ctime: time_of(meta.ctime()),
        perms: Some(Perms::new(meta.permissions().mode() & 0o7777)),
        uid: meta.uid(),
        gid: meta.gid(),
        link_to,
    }
}

/// The file times of one time change.
fn file_times(atime: Option<SystemTime>, mtime: Option<SystemTime>) -> fs::FileTimes {
    let mut times = fs::FileTimes::new();
    if let Some(atime) = atime {
        times = times.set_accessed(atime);
    }
    if let Some(mtime) = mtime {
        times = times.set_modified(mtime);
    }
    times
}

/// Change the owner of one entry, and of a symlink itself.
fn change_owner(meta: &fs::Metadata, path: &Path, uid: u32, gid: u32) -> std::io::Result<()> {
    if meta.file_type().is_symlink() {
        lchown(path, Some(uid), Some(gid))
    } else {
        chown(path, Some(uid), Some(gid))
    }
}

/// Open one entry for a time change.
///
/// A write handle fails on a directory, and a read handle fails on a file with
/// no read access. The second handle covers both cases.
fn open_for_times(path: &Path) -> std::io::Result<fs::File> {
    fs::File::open(path).or_else(|_| fs::File::options().write(true).open(path))
}

/// Build a time from one count of seconds since the Unix epoch (R-114).
fn time_of(seconds: i64) -> Option<SystemTime> {
    let seconds = u64::try_from(seconds).ok()?;
    Some(SystemTime::UNIX_EPOCH + Duration::from_secs(seconds))
}

fn kind_of(meta: &fs::Metadata) -> Kind {
    let file_type = meta.file_type();
    if file_type.is_symlink() {
        Kind::Symlink
    } else if file_type.is_dir() {
        Kind::Dir
    } else if file_type.is_file() {
        Kind::File
    } else if file_type.is_fifo() {
        Kind::Fifo
    } else if file_type.is_socket() {
        Kind::Socket
    } else if file_type.is_char_device() {
        Kind::Char
    } else if file_type.is_block_device() {
        Kind::Block
    } else {
        Kind::File
    }
}

fn entry_of(at: &Location, row: &fs::DirEntry) -> Option<Entry> {
    let meta = row.metadata().ok()?;
    let name = row.file_name();
    let link_to = link_of(&meta, &row.path(), &at.path);
    Some(entry_of_meta(name, &meta, link_to))
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::MetadataExt;
    use std::time::{Duration, SystemTime};

    use bower_shared::{CancelToken, ErrorKind, Location};

    use super::Local;
    use crate::storage::{Progress, ProgressMsg, Storage};

    /// A fixed time for the time tests (2001-09-09).
    fn when() -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000_000)
    }

    fn entry_in(dir: &tempfile::TempDir, local: &Local) -> Location {
        let at = Location::new_local(dir.path().join("entry.txt"));
        local.write(&at, b"data").expect("the write call succeeds");
        at
    }

    fn modified(at: &Location) -> SystemTime {
        fs::metadata(&at.path)
            .expect("the entry metadata")
            .modified()
            .expect("the modification time")
    }

    #[test]
    fn a_mode_change_writes_the_new_mode() {
        let dir = tempfile::tempdir().expect("the test directory");
        let local = Local::new();
        let at = entry_in(&dir, &local);
        local.set_perms(&at, 0o600).expect("the mode call succeeds");
        let mode = fs::metadata(&at.path).expect("the entry metadata").mode() & 0o7777;
        assert_eq!(mode, 0o600, "the entry holds the new mode");
    }

    #[test]
    fn a_time_change_writes_the_new_time() {
        let dir = tempfile::tempdir().expect("the test directory");
        let local = Local::new();
        let at = entry_in(&dir, &local);
        let when = when();
        local
            .set_times(&at, Some(when), Some(when))
            .expect("the time call succeeds");
        assert_eq!(modified(&at), when, "the entry holds the new time");
    }

    #[test]
    fn a_time_change_reaches_a_directory() {
        let dir = tempfile::tempdir().expect("the test directory");
        let local = Local::new();
        let at = Location::new_local(dir.path());
        let when = when();
        local
            .set_times(&at, Some(when), Some(when))
            .expect("the time call succeeds");
        assert_eq!(modified(&at), when, "the directory holds the new time");
    }

    #[test]
    fn a_local_entry_reports_the_access_and_change_time() {
        let dir = tempfile::tempdir().expect("the test directory");
        let local = Local::new();
        let at = entry_in(&dir, &local);
        let entry = local.stat(&at).expect("the stat call succeeds");
        let meta = fs::symlink_metadata(&at.path).expect("the entry metadata");
        let atime = SystemTime::UNIX_EPOCH
            + Duration::from_secs(u64::try_from(meta.atime()).expect("a positive time"));
        let ctime = SystemTime::UNIX_EPOCH
            + Duration::from_secs(u64::try_from(meta.ctime()).expect("a positive time"));
        assert_eq!(entry.atime, Some(atime), "the entry holds the access time");
        assert_eq!(entry.ctime, Some(ctime), "the entry holds the change time");
    }

    #[test]
    fn a_cancelled_storage_copy_stops_the_local_transfer() {
        let dir = tempfile::tempdir().expect("the test directory");
        let local = Local::new();
        let from = Location::new_local(dir.path().join("source.bin"));
        let to = Location::new_local(dir.path().join("target.bin"));
        local
            .write(&from, &vec![7u8; 3 * crate::CHUNK])
            .expect("the source write succeeds");
        let token = CancelToken::new();
        let trigger = token.clone();
        let watch = Progress::new(move |message| {
            if matches!(message, ProgressMsg::Bytes(_)) {
                trigger.cancel();
            }
        });

        let error = local
            .copy(&from, &to, watch, &token)
            .expect_err("the cancel stops the copy");

        assert_eq!(error.kind, ErrorKind::Cancelled);
        let copied = fs::metadata(&to.path).expect("the target metadata").len();
        assert_eq!(copied, crate::CHUNK as u64);
    }

    #[test]
    fn a_trashed_entry_returns_to_its_original_path() {
        let dir = tempfile::tempdir().expect("the test directory");
        let local = Local::new();
        let at = entry_in(&dir, &local);
        local.trash(&at).expect("the trash call succeeds");
        assert!(!at.path.exists(), "the entry leaves its path");
        let item = local
            .trash_items()
            .expect("the trash list succeeds")
            .into_iter()
            .find(|item| item.original.as_ref() == Some(&at))
            .expect("the trash holds the entry");
        let count = local
            .restore_trash(&[item.path])
            .expect("the restore call succeeds");
        assert_eq!(count, 1, "the restore call answers one item");
        assert_eq!(
            fs::read(&at.path).expect("the restored entry"),
            b"data",
            "the entry returns with its data"
        );
        // An undo record names the original path, and the restore finds it.
        local.trash(&at).expect("the second trash call succeeds");
        let count = local
            .restore_trash(std::slice::from_ref(&at))
            .expect("the restore by the original path succeeds");
        assert_eq!(count, 1, "the restore answers one item");
        assert_eq!(
            fs::read(&at.path).expect("the restored entry"),
            b"data",
            "the entry returns after an undo-style restore"
        );
    }
}
