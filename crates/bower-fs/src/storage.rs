use std::ops::Range;
use std::sync::Arc;
use std::time::SystemTime;

use bower_shared::{BowerError, Entry, ErrorKind, Listing, Location, Result};

/// A reader for a byte range of one file.
pub type BoxReader = Box<dyn std::io::Read + Send>;

/// One step of a long operation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProgressMsg {
    Bytes(u64),
    Done,
    Failed(String),
}

/// The callback that a copy or a move reports to (design section 3.2).
#[derive(Clone)]
pub struct Progress(Arc<dyn Fn(ProgressMsg) + Send + Sync>);

impl Progress {
    pub fn new(sink: impl Fn(ProgressMsg) + Send + Sync + 'static) -> Self {
        Self(Arc::new(sink))
    }

    /// A sink that drops every message.
    pub fn none() -> Self {
        Self(Arc::new(|_| {}))
    }

    pub fn send(&self, message: ProgressMsg) {
        (self.0)(message);
    }
}

/// One change that a watcher reports.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WatchEvent {
    Changed(Location),
    Rescan,
    Lost,
}

/// The callback that a watcher reports to.
#[derive(Clone)]
pub struct WatchSink(Arc<dyn Fn(WatchEvent) + Send + Sync>);

impl WatchSink {
    pub fn new(sink: impl Fn(WatchEvent) + Send + Sync + 'static) -> Self {
        Self(Arc::new(sink))
    }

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
    pub fn new(inner: impl Send + Sync + 'static) -> Self {
        Self(Box::new(inner))
    }
}

/// One mount point.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mount {
    pub at: Location,
    pub name: String,
    pub free: Option<u64>,
}

/// One operation of a batch storage call (N-15).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BatchOp {
    Copy,
    Move,
    Trash,
}

/// One item of a batch storage call (N-15).
///
/// A copy or a move item holds a target. A trash item holds no target.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BatchItem {
    pub from: Location,
    pub to: Option<Location>,
}

/// One item of the freedesktop trash (R-115).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrashItem {
    /// The path of the item inside its trash folder.
    pub path: Location,
    /// The path of the item before the trash call.
    pub original: Option<Location>,
}

/// The failure of an optional call that a backend does not hold.
fn not_supported(at: &Location, what: &str) -> BowerError {
    BowerError::at(ErrorKind::NotSupported, what, at.clone())
}

/// One backend behind the storage seam (design section 3.2).
pub trait Storage: Send + Sync {
    fn read_dir(&self, at: &Location) -> Result<Listing>;
    fn stat(&self, at: &Location) -> Result<Entry>;
    fn read_prefix(&self, at: &Location, max: u64) -> Result<Vec<u8>>;
    fn read(&self, at: &Location, range: Range<u64>) -> Result<BoxReader>;
    fn write(&self, at: &Location, data: &[u8]) -> Result<()>;
    fn create_dir(&self, at: &Location) -> Result<()>;
    fn create_file(&self, at: &Location) -> Result<()>;
    fn remove(&self, at: &Location) -> Result<()>;
    fn trash(&self, at: &Location) -> Result<()>;
    fn rename(&self, from: &Location, to: &Location) -> Result<()>;
    fn copy(&self, from: &Location, to: &Location, watch: Progress) -> Result<()>;
    /// Run one batch operation and answer the item count (N-15).
    ///
    /// A backend with no batch call answers `NotSupported`.
    fn run_batch(&self, _op: BatchOp, _items: &[BatchItem], _watch: Progress) -> Result<u64> {
        Err(BowerError::new(
            ErrorKind::NotSupported,
            "the backend holds no batch call",
        ))
    }
    fn symlink(&self, target: &Location, at: &Location) -> Result<()>;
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
    fn free_space(&self, at: &Location) -> Result<Option<u64>>;
    fn mounts(&self) -> Result<Vec<Mount>>;
    fn watch(&self, at: &Location, sink: WatchSink) -> Result<WatcherHandle>;
}
