//! The local file system backend (design section 3.2).

use std::collections::HashSet;
use std::ffi::OsString;
use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::ops::Range;
use std::os::unix::fs::{FileTypeExt, MetadataExt, PermissionsExt, chown, lchown};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use bower_shared::{
    BowerError, CancelToken, Entry, ErrorKind, Kind, Listing, Location, OwnerNames, Perms, Result,
};
use notify::Watcher;

use crate::storage::{
    BoxReader, DiskSpace, Mount, Progress, ProgressMsg, Storage, TrashItem, WatchEvent, WatchSink,
    WatcherHandle,
};

/// The entry cap of one directory read.
pub const READ_CAP: usize = 100_000;

/// The optional system time of one call.
type TimeValue = Option<SystemTime>;

/// The local user and group names for the entries of one listing (R-3).
///
/// The lookup reads the system account tables for the unique ids. A missing
/// account id keeps the numeric id in the Details view.
pub fn owner_names_for(entries: &[Entry]) -> OwnerNames {
    let mut names = OwnerNames::default();
    let mut users = HashSet::new();
    let mut groups = HashSet::new();
    for entry in entries {
        users.insert(entry.uid);
        groups.insert(entry.gid);
    }
    for uid in users {
        if let Ok(Some(user)) = nix::unistd::User::from_uid(nix::unistd::Uid::from_raw(uid)) {
            names.users.insert(uid, user.name);
        }
    }
    for gid in groups {
        if let Ok(Some(group)) = nix::unistd::Group::from_gid(nix::unistd::Gid::from_raw(gid)) {
            names.groups.insert(gid, group.name);
        }
    }
    names
}

/// The local file system.
#[derive(Clone, Debug, Default)]
pub struct Local;

impl Local {
    /// Build the local backend.
    pub fn new() -> Self {
        Self
    }
}

/// True when one path is writable (R-10, A-9).
///
/// A path that does not exist yet gives the write permission of its nearest
/// existing ancestor directory. A path with no existing ancestor gives
/// `false`.
pub fn is_writable(path: &Path) -> bool {
    let target = if path.symlink_metadata().is_ok() {
        path
    } else {
        match nearest_existing_ancestor(path) {
            Some(ancestor) => ancestor,
            None => return false,
        }
    };
    nix::unistd::access(target, nix::unistd::AccessFlags::W_OK).is_ok()
}

/// The nearest existing directory above one path.
fn nearest_existing_ancestor(path: &Path) -> Option<&Path> {
    for ancestor in path.ancestors().skip(1) {
        let candidate = if ancestor.as_os_str().is_empty() {
            Path::new(".")
        } else {
            ancestor
        };
        if candidate.exists() {
            return candidate.is_dir().then_some(candidate);
        }
    }
    None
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
        let link_to = link_of(&meta, &at.path, parent_base(&at.path));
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
        let listed = trash::os_limited::list().map_err(trash_fail)?;
        let mut items: Vec<TrashItem> = listed.iter().filter_map(visible_trash_item).collect();
        let uid = nix::unistd::Uid::current().as_raw();
        let mounts = self.mounts().unwrap_or_default();
        let xdg_trash = xdg_trash_dir().unwrap_or_default();
        for root in crate::trash::trash_roots(&mounts, &xdg_trash, uid) {
            for item in crate::trash::list_at(&root).unwrap_or_default() {
                if !items.iter().any(|known| known.path == item.path) {
                    items.push(item);
                }
            }
        }
        Ok(items)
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
        let meta = validate_copy(from, to)?;
        check_cancel(cancel)?;
        let files_watch = without_done(&watch);
        let copier = Copier {
            watch: &files_watch,
            cancel,
        };
        let outcome = copier.entry(&from.path, &to.path, &meta);
        outcome.inspect(|_| watch.send(ProgressMsg::Done))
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

    fn disk_space(&self, at: &Location) -> Result<Option<DiskSpace>> {
        statvfs_space(&at.path).map(Some)
    }

    fn free_space(&self, at: &Location) -> Result<Option<u64>> {
        self.disk_space(at)
            .map(|space| space.map(|space| space.free))
    }

    fn mounts(&self) -> Result<Vec<Mount>> {
        let path = Path::new(MOUNTS_PATH);
        let text = fs::read_to_string(path).map_err(|error| fail_path(path, error))?;
        Ok(parse_mounts(&text))
    }

    fn watch(&self, at: &Location, sink: WatchSink) -> Result<WatcherHandle> {
        let changed = at.clone();
        let mut watcher = notify::recommended_watcher(
            move |result: notify::Result<notify::Event>| match result {
                Ok(event) if event.need_rescan() => sink.send(WatchEvent::Rescan),
                Ok(event)
                    if matches!(
                        event.kind,
                        notify::EventKind::Create(_)
                            | notify::EventKind::Modify(_)
                            | notify::EventKind::Remove(_)
                    ) =>
                {
                    sink.send(WatchEvent::Changed(changed.clone()));
                }
                Ok(_) => {}
                Err(_) => sink.send(WatchEvent::Lost),
            },
        )
        .map_err(|error| watch_fail(at, &error))?;
        watcher
            .watch(&at.path, notify::RecursiveMode::NonRecursive)
            .map_err(|error| watch_fail(at, &error))?;
        Ok(WatcherHandle::new(watcher))
    }
}

/// The mount table of the current process.
const MOUNTS_PATH: &str = "/proc/self/mounts";

/// The file system types that hold no real mount point.
const PSEUDO_FILESYSTEMS: &[&str] = &[
    "proc",
    "sysfs",
    "tmpfs",
    "devtmpfs",
    "cgroup",
    "cgroup2",
    "overlay",
    "squashfs",
    "devpts",
    "mqueue",
    "hugetlbfs",
    "fuse.portal",
    "autofs",
    "tracefs",
    "securityfs",
    "pstore",
    "efivarfs",
    "bpf",
    "debugfs",
    "ramfs",
    "rpc_pipefs",
    "fusectl",
    "configfs",
    "binfmt_misc",
    "nsfs",
];

/// Read the free and total bytes of one file system.
fn statvfs_space(path: &Path) -> Result<DiskSpace> {
    let stat = nix::sys::statvfs::statvfs(path)
        .map_err(|error| fail_path(path, std::io::Error::from(error)))?;
    let fragment = stat.fragment_size() as u64;
    let free = (stat.blocks_available() as u64).saturating_mul(fragment);
    let total = (stat.blocks() as u64).saturating_mul(fragment);
    Ok(DiskSpace { free, total })
}

/// Parse the lines of a mount table into the real mount points.
fn parse_mounts(text: &str) -> Vec<Mount> {
    let mut mounts = Vec::new();
    let mut seen = HashSet::new();
    for line in text.lines() {
        let mut fields = line.split_whitespace();
        if fields.next().is_none() {
            continue;
        }
        let point = match fields.next() {
            Some(point) => point,
            None => continue,
        };
        let fstype = match fields.next() {
            Some(fstype) => fstype,
            None => continue,
        };
        if PSEUDO_FILESYSTEMS.contains(&fstype) {
            continue;
        }
        let path = unescape_mount(point);
        if !seen.insert(path.clone()) {
            continue;
        }
        let at = Location::new_local(&path);
        let name = at
            .path
            .file_name()
            .and_then(|name| name.to_str())
            .filter(|name| !name.is_empty())
            .map_or_else(|| "/".to_string(), ToOwned::to_owned);
        let free = statvfs_space(&at.path).ok().map(|space| space.free);
        mounts.push(Mount { at, name, free });
    }
    mounts
}

/// Decode the octal escapes of one mount path.
fn unescape_mount(field: &str) -> String {
    let bytes = field.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'\\' && index + 3 < bytes.len() {
            let decoded = match &bytes[index + 1..index + 4] {
                b"040" => Some(b' '),
                b"011" => Some(b'\t'),
                b"012" => Some(b'\n'),
                b"134" => Some(b'\\'),
                _ => None,
            };
            if let Some(byte) = decoded {
                out.push(byte);
                index += 4;
                continue;
            }
        }
        out.push(bytes[index]);
        index += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| field.to_string())
}

/// Build one error from a notify failure.
fn watch_fail(at: &Location, error: &notify::Error) -> BowerError {
    let kind = match &error.kind {
        notify::ErrorKind::PathNotFound => ErrorKind::NotFound,
        notify::ErrorKind::Io(io) if io.kind() == std::io::ErrorKind::PermissionDenied => {
            ErrorKind::Denied
        }
        _ => ErrorKind::Io,
    };
    BowerError::at(kind, error.to_string(), at.clone())
}

fn fail(at: &Location, error: std::io::Error) -> BowerError {
    // EXDEV is 18 on Linux and has no stable `ErrorKind` name on every toolchain.
    const EXDEV: i32 = 18;
    let kind = match error.kind() {
        std::io::ErrorKind::NotFound => ErrorKind::NotFound,
        std::io::ErrorKind::PermissionDenied => ErrorKind::Denied,
        std::io::ErrorKind::CrossesDevices => ErrorKind::CrossDevice,
        _ if error.raw_os_error() == Some(EXDEV) => ErrorKind::CrossDevice,
        _ => ErrorKind::Io,
    };
    BowerError::at(kind, error.to_string(), at.clone())
}

fn fail_path(path: &Path, error: std::io::Error) -> BowerError {
    fail(&Location::new_local(path), error)
}

/// The folder that resolves one relative symbolic link target.
fn parent_base(path: &Path) -> &Path {
    path.parent().unwrap_or(Path::new("/"))
}

/// Stop one copy when its token reads cancelled.
fn check_cancel(cancel: &CancelToken) -> Result<()> {
    if cancel.is_cancelled() {
        return Err(BowerError::new(
            ErrorKind::Cancelled,
            "the transfer stopped",
        ));
    }
    Ok(())
}

/// The canonical path of one copy end.
///
/// The parent folder resolves the dot segments and symbolic links. The file
/// name stays as it is, so a source symbolic link keeps its own path.
fn canonical_end(at: &Location) -> std::io::Result<PathBuf> {
    let parent = at.path.parent().unwrap_or(Path::new("/"));
    let parent = fs::canonicalize(parent)?;
    Ok(match at.path.file_name() {
        Some(name) => parent.join(name),
        None => parent,
    })
}

/// A watcher that drops the per-file `Done` message of one copy.
///
/// A `Done` message closes one whole copy. Each file stream sends its own
/// `Done`, so this watcher drops it.
fn without_done(watch: &Progress) -> Progress {
    let watch = watch.clone();
    Progress::new(move |message| {
        if !matches!(message, ProgressMsg::Done) {
            watch.send(message);
        }
    })
}

/// Reject a self copy or a copy into the source folder (R-2, AG-1).
fn validate_copy(from: &Location, to: &Location) -> Result<fs::Metadata> {
    let from_canonical = canonical_end(from).map_err(|error| fail(from, error))?;
    let to_canonical = canonical_end(to).map_err(|error| fail(to, error))?;
    if from_canonical == to_canonical {
        return Err(BowerError::at(
            ErrorKind::Conflict,
            "the copy target names the source",
            to.clone(),
        ));
    }
    let meta = fs::symlink_metadata(&from.path).map_err(|error| fail(from, error))?;
    if meta.is_dir() && to_canonical.starts_with(&from_canonical) {
        return Err(BowerError::at(
            ErrorKind::Conflict,
            "the copy target is inside the source folder",
            to.clone(),
        ));
    }
    Ok(meta)
}

/// The progress sink and cancel token of one local copy (R-1).
struct Copier<'a> {
    watch: &'a Progress,
    cancel: &'a CancelToken,
}

impl Copier<'_> {
    /// Copy one source entry into one target path.
    fn entry(&self, from: &Path, to: &Path, meta: &fs::Metadata) -> Result<()> {
        let file_type = meta.file_type();
        if file_type.is_symlink() {
            let target = fs::read_link(from).map_err(|error| fail_path(from, error))?;
            return std::os::unix::fs::symlink(&target, to).map_err(|error| fail_path(to, error));
        }
        if file_type.is_dir() {
            return self.dir(from, to, meta);
        }
        if file_type.is_file() {
            return self.file(from, to, meta);
        }
        Err(BowerError::at(
            ErrorKind::NotSupported,
            "the copy cannot copy this entry type",
            Location::new_local(from),
        ))
    }

    /// Copy one regular file and its mode and times, and remove a partial file.
    fn file(&self, from: &Path, to: &Path, meta: &fs::Metadata) -> Result<()> {
        let mut source = fs::File::open(from).map_err(|error| fail_path(from, error))?;
        let mut target = fs::File::create(to).map_err(|error| fail_path(to, error))?;
        let copied =
            crate::copy_stream::copy_chunked(&mut source, &mut target, self.cancel, self.watch);
        drop(target);
        let outcome = copied.and_then(|_| apply_metadata(to, meta));
        if outcome.is_err() {
            let _ = fs::remove_file(to);
        }
        outcome
    }

    /// Copy one directory, its children, and its mode and times on unwind.
    fn dir(&self, from: &Path, to: &Path, meta: &fs::Metadata) -> Result<()> {
        fs::create_dir(to).map_err(|error| fail_path(to, error))?;
        let read = fs::read_dir(from).map_err(|error| fail_path(from, error))?;
        let outcome = (|| -> Result<()> {
            for row in read {
                check_cancel(self.cancel)?;
                let row = row.map_err(|error| fail_path(from, error))?;
                let name = row.file_name();
                let child_from = from.join(&name);
                let child_to = to.join(&name);
                let child_meta = fs::symlink_metadata(&child_from)
                    .map_err(|error| fail_path(&child_from, error))?;
                self.entry(&child_from, &child_to, &child_meta)?;
            }
            apply_metadata(to, meta)
        })();
        if outcome.is_err() {
            remove_created(to);
        }
        outcome
    }
}

/// Write the mode and times of one copied entry.
fn apply_metadata(path: &Path, meta: &fs::Metadata) -> Result<()> {
    let times = file_times(meta.accessed().ok(), meta.modified().ok());
    open_for_times(path)
        .map_err(|error| fail_path(path, error))?
        .set_times(times)
        .map_err(|error| fail_path(path, error))?;
    fs::set_permissions(
        path,
        fs::Permissions::from_mode(meta.permissions().mode() & 0o7777),
    )
    .map_err(|error| fail_path(path, error))
}

/// Remove a target subtree that one failed copy created.
fn remove_created(path: &Path) {
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(_) => return,
    };
    if meta.is_dir() {
        make_dirs_writable(path);
        let _ = fs::remove_dir_all(path);
    } else {
        let _ = fs::remove_file(path);
    }
}

/// Add owner access to every copied directory, so a removal can empty it.
fn make_dirs_writable(path: &Path) {
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(_) => return,
    };
    if !meta.is_dir() {
        return;
    }
    let mode = meta.permissions().mode() | 0o700;
    let _ = fs::set_permissions(path, fs::Permissions::from_mode(mode));
    if let Ok(read) = fs::read_dir(path) {
        for row in read.flatten() {
            make_dirs_writable(&row.path());
        }
    }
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

/// The freedesktop home trash folder of the current user (R-9).
fn xdg_trash_dir() -> Option<PathBuf> {
    if let Some(base) = std::env::var_os("XDG_DATA_HOME").filter(|value| !value.is_empty()) {
        return Some(PathBuf::from(base).join("Trash"));
    }
    let home = std::env::var_os("HOME").filter(|value| !value.is_empty())?;
    Some(
        PathBuf::from(home)
            .join(".local")
            .join("share")
            .join("Trash"),
    )
}

/// One visible trash item from the trash crate item.
fn visible_trash_item(item: &trash::TrashItem) -> Option<TrashItem> {
    let path = trashed_path(Path::new(&item.id))?;
    Some(TrashItem {
        path: Location::new_local(path),
        original: Some(Location::new_local(item.original_path())),
        deleted_at: deleted_at_of(item.time_deleted),
    })
}

/// The deletion time of one crate item, when the crate reports one.
fn deleted_at_of(seconds: i64) -> Option<SystemTime> {
    (seconds >= 0).then(|| SystemTime::UNIX_EPOCH + Duration::from_secs(seconds as u64))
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
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    use std::time::{Duration, SystemTime};

    use bower_shared::{CancelToken, ErrorKind, Kind, Location};

    use super::{Local, is_writable};
    use crate::storage::{Progress, ProgressMsg, Storage, WatchEvent, WatchSink};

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
    fn an_exdev_error_maps_to_cross_device() {
        let at = Location::new_local("/a");
        let raw = std::io::Error::from_raw_os_error(18);
        assert_eq!(super::fail(&at, raw).kind, ErrorKind::CrossDevice);
        let kind = std::io::Error::from(std::io::ErrorKind::CrossesDevices);
        assert_eq!(super::fail(&at, kind).kind, ErrorKind::CrossDevice);
    }

    #[test]
    fn a_relative_link_target_resolves_against_the_parent_folder() {
        let dir = tempfile::tempdir().expect("the test directory");
        let local = Local::new();
        fs::create_dir(dir.path().join("sub")).expect("the sub folder");
        let file = Location::new_local(dir.path().join("a.txt"));
        local.write(&file, b"data").expect("the target file");
        let link = Location::new_local(dir.path().join("sub/link"));
        std::os::unix::fs::symlink("../a.txt", &link.path).expect("the relative link");

        let entry = local.stat(&link).expect("the stat call succeeds");

        assert_eq!(entry.kind, Kind::Symlink, "the entry is a symbolic link");
        assert_eq!(
            entry.link_to,
            Some(Location::new_local(dir.path().join("a.txt"))),
            "the link target resolves below the parent folder"
        );
    }

    /// Check the mode and modification time of one copied entry.
    fn assert_copy_metadata(path: &std::path::Path, when: SystemTime) {
        let meta = fs::metadata(path).expect("the copied entry metadata");
        assert_eq!(meta.mode() & 0o7777, 0o755, "the copy holds the mode");
        assert_eq!(
            meta.modified().expect("the copy modification time"),
            when,
            "the copy holds the time"
        );
    }

    /// One token and progress sink that cancels at the first byte message.
    fn cancel_on_bytes() -> (CancelToken, Progress) {
        let token = CancelToken::new();
        let trigger = token.clone();
        let watch = Progress::new(move |message| {
            if matches!(message, ProgressMsg::Bytes(_)) {
                trigger.cancel();
            }
        });
        (token, watch)
    }

    #[test]
    fn a_directory_copy_copies_nested_dirs_files_and_symlinks() {
        let dir = tempfile::tempdir().expect("the test directory");
        let local = Local::new();
        let from = Location::new_local(dir.path().join("tree"));
        let to = Location::new_local(dir.path().join("copy"));
        fs::create_dir_all(from.path.join("sub/deep")).expect("the source tree");
        fs::write(from.path.join("a.txt"), b"alpha").expect("the source file");
        fs::write(from.path.join("sub/deep/b.txt"), b"beta").expect("the deep file");
        std::os::unix::fs::symlink("a.txt", from.path.join("link")).expect("the source symlink");

        local
            .copy(&from, &to, Progress::none(), &CancelToken::new())
            .expect("the directory copy succeeds");

        assert_eq!(
            fs::read(to.path.join("a.txt")).expect("the copied file"),
            b"alpha"
        );
        assert_eq!(
            fs::read(to.path.join("sub/deep/b.txt")).expect("the copied deep file"),
            b"beta"
        );
        let copied_link = to.path.join("link");
        let link_meta = fs::symlink_metadata(&copied_link).expect("the copied link");
        assert!(
            link_meta.file_type().is_symlink(),
            "the copy holds a symbolic link"
        );
        assert_eq!(
            fs::read_link(&copied_link).expect("the copied link target"),
            std::path::PathBuf::from("a.txt")
        );
    }

    #[test]
    fn a_directory_copy_preserves_a_readonly_folder() {
        let dir = tempfile::tempdir().expect("the test directory");
        let local = Local::new();
        let from = Location::new_local(dir.path().join("tree"));
        let to = Location::new_local(dir.path().join("copy"));
        let readonly = from.path.join("sub/readonly");
        fs::create_dir_all(&readonly).expect("the source tree");
        fs::write(readonly.join("c.txt"), b"gamma").expect("the read-only child");
        fs::set_permissions(&readonly, fs::Permissions::from_mode(0o555))
            .expect("the read-only mode");

        local
            .copy(&from, &to, Progress::none(), &CancelToken::new())
            .expect("the directory copy succeeds");

        assert_eq!(
            fs::read(to.path.join("sub/readonly/c.txt")).expect("the copied read-only child"),
            b"gamma"
        );
        let mode = fs::metadata(to.path.join("sub/readonly"))
            .expect("the copied folder")
            .mode()
            & 0o7777;
        assert_eq!(mode, 0o555, "the copied folder holds its mode");
        // Restore the modes so the temporary directory cleans up.
        fs::set_permissions(&readonly, fs::Permissions::from_mode(0o755))
            .expect("the source mode restore");
        fs::set_permissions(
            to.path.join("sub/readonly"),
            fs::Permissions::from_mode(0o755),
        )
        .expect("the copy mode restore");
    }

    /// Stamp one source with a mode and time, copy it, and check the copy.
    fn copy_keeping_metadata(from: &Location, to: &Location, when: SystemTime, kind: &str) {
        let local = Local::new();
        local.set_perms(from, 0o755).expect("the source mode");
        local
            .set_times(from, Some(when), Some(when))
            .expect("the source time");
        local
            .copy(from, to, Progress::none(), &CancelToken::new())
            .expect(kind);
        assert_copy_metadata(&to.path, when);
    }

    #[test]
    fn a_directory_copy_keeps_the_mode_and_time() {
        let dir = tempfile::tempdir().expect("the test directory");
        let from = Location::new_local(dir.path().join("folder"));
        let to = Location::new_local(dir.path().join("copy"));
        fs::create_dir(&from.path).expect("the source folder");
        fs::write(from.path.join("child.txt"), b"data").expect("the source child");

        copy_keeping_metadata(&from, &to, when(), "the directory copy succeeds");
    }

    #[test]
    fn a_file_copy_keeps_the_mode_and_time() {
        let dir = tempfile::tempdir().expect("the test directory");
        let from = Location::new_local(dir.path().join("run.sh"));
        let to = Location::new_local(dir.path().join("run copy.sh"));
        fs::write(&from.path, b"#!/bin/sh\n").expect("the source write");

        copy_keeping_metadata(&from, &to, when(), "the file copy succeeds");
    }

    #[test]
    fn a_self_copy_is_rejected_and_keeps_the_source() {
        let dir = tempfile::tempdir().expect("the test directory");
        let local = Local::new();
        let at = entry_in(&dir, &local);

        let error = local
            .copy(&at, &at, Progress::none(), &CancelToken::new())
            .expect_err("the self copy fails");

        assert_eq!(
            error.kind,
            ErrorKind::Conflict,
            "the self copy is a conflict"
        );
        assert_eq!(
            fs::read(&at.path).expect("the source"),
            b"data",
            "the source keeps its bytes"
        );
    }

    #[test]
    fn a_copy_into_the_source_folder_is_rejected() {
        let dir = tempfile::tempdir().expect("the test directory");
        let local = Local::new();
        let from = Location::new_local(dir.path().join("tree"));
        fs::create_dir(&from.path).expect("the source folder");
        fs::write(from.path.join("a.txt"), b"alpha").expect("the source file");
        let to = Location::new_local(from.path.join("inner"));

        let error = local
            .copy(&from, &to, Progress::none(), &CancelToken::new())
            .expect_err("the nested copy fails");

        assert_eq!(
            error.kind,
            ErrorKind::Conflict,
            "the nested copy is a conflict"
        );
        assert!(!to.path.exists(), "the nested target does not exist");
        assert_eq!(
            fs::read(from.path.join("a.txt")).expect("the source file"),
            b"alpha",
            "the source stays intact"
        );
    }

    #[test]
    fn a_cancelled_storage_copy_removes_the_partial_target() {
        let dir = tempfile::tempdir().expect("the test directory");
        let local = Local::new();
        let from = Location::new_local(dir.path().join("source.bin"));
        let to = Location::new_local(dir.path().join("target.bin"));
        local
            .write(&from, &vec![7u8; 3 * crate::CHUNK])
            .expect("the source write succeeds");
        let (token, watch) = cancel_on_bytes();

        let error = local
            .copy(&from, &to, watch, &token)
            .expect_err("the cancel stops the copy");

        assert_eq!(error.kind, ErrorKind::Cancelled);
        assert!(!to.path.exists(), "the partial target is removed");
        assert_eq!(
            fs::metadata(&from.path).expect("the source metadata").len(),
            3 * crate::CHUNK as u64,
            "the source stays intact"
        );
    }

    #[test]
    fn a_cancelled_directory_copy_removes_the_partial_tree() {
        let dir = tempfile::tempdir().expect("the test directory");
        let local = Local::new();
        let from = Location::new_local(dir.path().join("tree"));
        let to = Location::new_local(dir.path().join("copy"));
        fs::create_dir(&from.path).expect("the source folder");
        local
            .write(
                &Location::new_local(from.path.join("big.bin")),
                &vec![7u8; 3 * crate::CHUNK],
            )
            .expect("the big source file");
        let (token, watch) = cancel_on_bytes();

        let error = local
            .copy(&from, &to, watch, &token)
            .expect_err("the cancel stops the directory copy");

        assert_eq!(error.kind, ErrorKind::Cancelled);
        assert!(!to.path.exists(), "the partial target tree is removed");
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

    fn is_root() -> bool {
        nix::unistd::Uid::effective().is_root()
    }

    #[test]
    fn is_writable_accepts_a_writable_file() {
        let dir = tempfile::tempdir().expect("the test directory");
        let path = dir.path().join("file.txt");
        fs::write(&path, b"data").expect("the test file");
        assert!(is_writable(&path));
    }

    #[test]
    fn is_writable_rejects_a_read_only_file() {
        let dir = tempfile::tempdir().expect("the test directory");
        let path = dir.path().join("readonly.txt");
        fs::write(&path, b"data").expect("the test file");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o444)).expect("the read-only mode");
        let writable = is_writable(&path);
        if !is_root() {
            assert!(!writable, "a read-only file gives no write permission");
        }
    }

    #[test]
    fn is_writable_accepts_a_writable_directory() {
        let dir = tempfile::tempdir().expect("the test directory");
        assert!(is_writable(dir.path()));
    }

    #[test]
    fn is_writable_rejects_a_read_only_directory() {
        let dir = tempfile::tempdir().expect("the test directory");
        let path = dir.path().join("readonly");
        fs::create_dir(&path).expect("the test directory");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o555)).expect("the read-only mode");
        let writable = is_writable(&path);
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).expect("the restore mode");
        if !is_root() {
            assert!(!writable, "a read-only directory gives no write permission");
        }
    }

    #[test]
    fn is_writable_accepts_a_new_file_in_a_writable_parent() {
        let dir = tempfile::tempdir().expect("the test directory");
        let path = dir.path().join("new.txt");
        assert!(is_writable(&path));
    }

    #[test]
    fn is_writable_rejects_a_new_file_in_a_read_only_parent() {
        let dir = tempfile::tempdir().expect("the test directory");
        let parent = dir.path().join("readonly");
        fs::create_dir(&parent).expect("the test parent");
        fs::set_permissions(&parent, fs::Permissions::from_mode(0o555))
            .expect("the read-only mode");
        let writable = is_writable(&parent.join("new.txt"));
        fs::set_permissions(&parent, fs::Permissions::from_mode(0o755)).expect("the restore mode");
        if !is_root() {
            assert!(!writable, "a read-only parent gives no write permission");
        }
    }
    #[test]
    fn is_writable_rejects_a_broken_symlink() {
        let dir = match tempfile::tempdir() {
            Ok(dir) => dir,
            Err(error) => {
                assert!(error.to_string().is_empty(), "the test directory");
                return;
            }
        };
        let link = dir.path().join("broken");
        if std::os::unix::fs::symlink(dir.path().join("missing"), &link).is_err() {
            return;
        }
        assert!(!is_writable(&link), "a broken symlink is not writable");
    }

    #[test]
    fn disk_space_and_free_space_report_a_local_directory() {
        let dir = tempfile::tempdir().expect("the test directory");
        let local = Local::new();
        let at = Location::new_local(dir.path());
        let space = local
            .disk_space(&at)
            .expect("the disk space call succeeds")
            .expect("the local disk space");
        assert!(space.total > 0, "the file system holds bytes");
        assert!(space.free <= space.total, "the free bytes fit in the total");
        let free = local
            .free_space(&at)
            .expect("the free space call succeeds")
            .expect("the local free space");
        assert!(
            free <= space.total,
            "free_space answers free bytes within the total"
        );
    }

    #[test]
    fn parse_mounts_skips_pseudo_file_systems_and_unescapes_paths() {
        let text = "\
proc /proc proc rw,nosuid 0 0
sysfs /sys sysfs rw 0 0
tmpfs /run tmpfs rw 0 0
/dev/sda1 / ext4 rw 0 0
/dev/sda2 /media/My\\040Drive ext4 rw 0 0
/dev/sda2 /media/My\\040Drive ext4 rw 0 0
/dev/sda3 /mnt/tab\\011new\\012line\\134slash xfs rw 0 0
";
        let mounts = super::parse_mounts(text);
        let points: Vec<&str> = mounts
            .iter()
            .map(|mount| mount.at.path.to_str().expect("a text path"))
            .collect();
        assert_eq!(
            points,
            vec!["/", "/media/My Drive", "/mnt/tab\tnew\nline\\slash"],
            "the parser keeps the real mount points once"
        );
        assert_eq!(mounts[0].name, "/", "the root mount name is a slash");
        assert_eq!(
            mounts[1].name, "My Drive",
            "the name is the mount folder name"
        );
    }

    #[test]
    fn watch_reports_a_created_file_in_a_watched_directory() {
        let dir = tempfile::tempdir().expect("the test directory");
        let local = Local::new();
        let at = Location::new_local(dir.path());
        let (sender, receiver) = std::sync::mpsc::channel();
        let sink = WatchSink::new(move |event| {
            let _ = sender.send(event);
        });
        let _handle = local.watch(&at, sink).expect("the watch starts");
        fs::write(dir.path().join("new.txt"), b"data").expect("the new file");
        let event = receiver
            .recv_timeout(Duration::from_secs(5))
            .expect("the watch reports an event");
        assert_eq!(
            event,
            WatchEvent::Changed(at),
            "the watch reports the changed directory"
        );
    }
}
