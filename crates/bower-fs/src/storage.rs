use std::ops::Range;
use std::sync::Arc;

use bower_shared::{Entry, Listing, Location, Result, Scheme};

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

/// One backend behind the storage seam (design section 3.2).
pub trait Storage: Send + Sync {
    fn scheme(&self) -> Scheme;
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
    fn symlink(&self, target: &Location, at: &Location) -> Result<()>;
    fn hard_link(&self, from: &Location, to: &Location) -> Result<()>;
    fn free_space(&self, at: &Location) -> Result<Option<u64>>;
    fn mounts(&self) -> Result<Vec<Mount>>;
    fn watch(&self, at: &Location, sink: WatchSink) -> Result<WatcherHandle>;
}
