//! The storage seam that every backend implements (design section 3.2).

use std::io::Read;
use std::ops::Range;
use std::sync::Arc;
use std::time::SystemTime;

use bower_shared::{
    BowerError, CancelToken, Entry, ErrorKind, Listing, Location, OwnerNames, Result, SshSession,
};

/// A reader for a byte range of one file.
pub type BoxReader = Box<dyn std::io::Read + Send>;

/// One step of a long operation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProgressMsg {
    /// The number of bytes done.
    Bytes(u64),
    /// The operation finished.
    Done,
    /// The operation failed with a message.
    Failed(String),
}

/// The callback that a copy or a move reports to (design section 3.2).
#[derive(Clone)]
pub struct Progress(Arc<dyn Fn(ProgressMsg) + Send + Sync>);

impl Progress {
    /// Wrap one progress sink.
    pub fn new(sink: impl Fn(ProgressMsg) + Send + Sync + 'static) -> Self {
        Self(Arc::new(sink))
    }

    /// A sink that drops every message.
    pub fn none() -> Self {
        Self(Arc::new(|_| {}))
    }

    /// Send one progress message.
    pub fn send(&self, message: ProgressMsg) {
        (self.0)(message);
    }
}

/// One change that a watcher reports.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WatchEvent {
    /// The path changed.
    Changed(Location),
    /// The watch lost its position and the caller reads again.
    Rescan,
    /// The watch stopped.
    Lost,
}

/// The callback that a watcher reports to.
#[derive(Clone)]
pub struct WatchSink(Arc<dyn Fn(WatchEvent) + Send + Sync>);

impl WatchSink {
    /// Wrap one watch sink.
    pub fn new(sink: impl Fn(WatchEvent) + Send + Sync + 'static) -> Self {
        Self(Arc::new(sink))
    }

    /// Send one watch event.
    pub fn send(&self, event: WatchEvent) {
        (self.0)(event);
    }
}

/// Keep a watch alive. A drop stops the watch.
pub struct WatcherHandle(
    /// Held for its drop only. The watch backend of W2-T8 reads it.
    #[allow(dead_code)]
    Box<dyn Send + Sync>,
);

impl WatcherHandle {
    /// Hold one backend watch object.
    pub fn new(inner: impl Send + Sync + 'static) -> Self {
        Self(Box::new(inner))
    }
}

/// The free and total bytes of one file system.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DiskSpace {
    /// The bytes available to the caller.
    pub free: u64,
    /// The total bytes of the file system.
    pub total: u64,
}

/// One mount point.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mount {
    /// The mount point location.
    pub at: Location,
    /// The display name of the mount.
    pub name: String,
    /// The free bytes when the backend reports them.
    pub free: Option<u64>,
}

/// One operation of a batch storage call (N-15).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BatchOp {
    /// Copy each item.
    Copy,
    /// Move each item.
    Move,
    /// Move each item to the trash.
    Trash,
}

/// One item of a batch storage call (N-15).
///
/// A copy or a move item holds a target. A trash item holds no target.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BatchItem {
    /// The source location.
    pub from: Location,
    /// The target location of a copy or a move.
    pub to: Option<Location>,
}

/// One item of the freedesktop trash (R-115).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrashItem {
    /// The path of the item inside its trash folder.
    pub path: Location,
    /// The path of the item before the trash call.
    pub original: Option<Location>,
    /// The deletion time that the trash record holds.
    pub deleted_at: Option<SystemTime>,
}

/// The failure of an optional call that a backend does not hold.
fn not_supported(at: &Location, what: &str) -> BowerError {
    BowerError::at(ErrorKind::NotSupported, what, at.clone())
}

/// One backend behind the storage seam (design section 3.2).
pub trait Storage: Send + Sync {
    /// Read the entries of one directory.
    fn read_dir(&self, at: &Location) -> Result<Listing>;
    /// Read the metadata of one entry.
    fn stat(&self, at: &Location) -> Result<Entry>;
    /// Read up to `max` bytes from the start of one file.
    fn read_prefix(&self, at: &Location, max: u64) -> Result<Vec<u8>>;
    /// Read one byte range of one file.
    fn read(&self, at: &Location, range: Range<u64>) -> Result<BoxReader>;
    /// Write bytes into one file.
    fn write(&self, at: &Location, data: &[u8]) -> Result<()>;
    /// Create one directory.
    fn create_dir(&self, at: &Location) -> Result<()>;
    /// Create one empty file.
    fn create_file(&self, at: &Location) -> Result<()>;
    /// Remove one file or one empty directory.
    fn remove(&self, at: &Location) -> Result<()>;
    /// Move one item to the trash.
    fn trash(&self, at: &Location) -> Result<()>;
    /// Rename or move one item to `to`.
    fn rename(&self, from: &Location, to: &Location) -> Result<()>;
    /// Copy one item to `to`, report progress to `watch`, and stop on `cancel`.
    fn copy(
        &self,
        from: &Location,
        to: &Location,
        watch: Progress,
        cancel: &CancelToken,
    ) -> Result<()>;
    /// Write a byte stream into one file, report progress to `watch`, and stop
    /// on `cancel`.
    ///
    /// `len` is an optional hint of the byte count. The default reads the
    /// input in chunks, checks `cancel` before each chunk, and calls [`Storage::write`]
    /// one time.
    fn write_stream(
        &self,
        at: &Location,
        reader: &mut dyn Read,
        _len: Option<u64>,
        watch: Progress,
        cancel: &CancelToken,
    ) -> Result<()> {
        let mut buffer = vec![0u8; crate::copy_stream::CHUNK];
        let mut bytes = Vec::new();
        let mut done = 0u64;
        loop {
            if cancel.is_cancelled() {
                return Err(BowerError::new(
                    ErrorKind::Cancelled,
                    "the transfer stopped",
                ));
            }
            let read = reader
                .read(&mut buffer)
                .map_err(|error| BowerError::at(ErrorKind::Io, error.to_string(), at.clone()))?;
            if read == 0 {
                break;
            }
            bytes.extend_from_slice(&buffer[..read]);
            done += read as u64;
            watch.send(ProgressMsg::Bytes(done));
        }
        self.write(at, &bytes)?;
        watch.send(ProgressMsg::Done);
        Ok(())
    }
    /// Resolve the user and group names of the ids at one location (R-12).
    ///
    /// The default answers empty maps, so the caller shows numeric ids.
    fn lookup_ids(&self, _at: &Location, _uids: &[u32], _gids: &[u32]) -> Result<OwnerNames> {
        Ok(OwnerNames::default())
    }
    /// Close the SSH connection of one tab session.
    fn close_ssh(&self, _session: SshSession) {}
    /// Replace the SSH connection of one tab session.
    fn reconnect_ssh(&self, _session: SshSession) {}
    /// Run one batch operation and answer the item count (N-15).
    ///
    /// A backend with no batch call answers `NotSupported`.
    fn run_batch(&self, _op: BatchOp, _items: &[BatchItem], _watch: Progress) -> Result<u64> {
        Err(BowerError::new(
            ErrorKind::NotSupported,
            "the backend holds no batch call",
        ))
    }
    /// Create a symbolic link at `at` that points to `target`.
    fn symlink(&self, target: &Location, at: &Location) -> Result<()>;
    /// Create a hard link at `to` from `from`.
    fn hard_link(&self, from: &Location, to: &Location) -> Result<()>;
    /// Write one mode on the entry (R-113).
    ///
    /// A backend with no mode call answers `NotSupported`.
    fn set_perms(&self, at: &Location, _mode: u32) -> Result<()> {
        Err(not_supported(at, "the backend holds no mode call"))
    }
    /// Write the owner and the group on the entry (R-113).
    fn set_owner(&self, at: &Location, _uid: u32, _gid: u32) -> Result<()> {
        Err(not_supported(at, "the backend holds no owner call"))
    }
    /// Write the access and modification times on the entry (R-113).
    ///
    /// A `None` time keeps the time that the entry holds.
    fn set_times(
        &self,
        at: &Location,
        _atime: Option<SystemTime>,
        _mtime: Option<SystemTime>,
    ) -> Result<()> {
        Err(not_supported(at, "the backend holds no time call"))
    }
    /// List every item of the trash (R-115).
    fn trash_items(&self) -> Result<Vec<TrashItem>> {
        Err(BowerError::new(
            ErrorKind::NotSupported,
            "the backend holds no trash list call",
        ))
    }
    /// Restore the trash items at `items` and answer the count (R-115).
    ///
    /// One location that names no trash item fails the call.
    fn restore_trash(&self, _items: &[Location]) -> Result<usize> {
        Err(BowerError::new(
            ErrorKind::NotSupported,
            "the backend holds no trash restore call",
        ))
    }
    /// Remove every item of the trash and answer the count (R-115).
    fn empty_trash(&self) -> Result<usize> {
        Err(BowerError::new(
            ErrorKind::NotSupported,
            "the backend holds no trash empty call",
        ))
    }
    /// The free and total bytes at one location when the backend knows them.
    fn disk_space(&self, _at: &Location) -> Result<Option<DiskSpace>> {
        Ok(None)
    }
    /// The free bytes at one location when the backend knows them.
    fn free_space(&self, at: &Location) -> Result<Option<u64>>;
    /// The mount points that the backend knows.
    fn mounts(&self) -> Result<Vec<Mount>>;
    /// Watch one location for changes.
    fn watch(&self, at: &Location, sink: WatchSink) -> Result<WatcherHandle>;
}
