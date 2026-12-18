//! The storage router (R-122, A-25, D-134).
//!
//! One `Storage` serves the app. A call goes to the backend that holds the
//! scheme of its `Location`, and the router holds no scheme of its own
//! (D-134).

use std::io::Read;
use std::ops::Range;
use std::sync::Arc;
use std::time::SystemTime;

use bower_shared::{
    BowerError, CancelToken, Entry, ErrorKind, Kind, Listing, Location, Result, Scheme,
};

use crate::archive::ArchiveStorage;
use crate::local::Local;
use crate::storage::{
    BoxReader, Mount, Progress, ProgressMsg, Storage, TrashItem, WatchSink, WatcherHandle,
};

/// The optional system time of one call.
type TimeValue = Option<SystemTime>;

/// The router over the backends (D-134, A-25).
pub struct Router {
    local: Local,
    archive: ArchiveStorage,
    /// The root-mode backend (R-103, R-104).
    elevated: Option<Box<dyn Storage>>,
    /// True when `read_dir` and `stat` use the elevated backend (D-88).
    use_elevated: bool,
}

impl Router {
    /// Build a router with the local and archive backends.
    pub fn new() -> Self {
        Self {
            local: Local::new(),
            archive: ArchiveStorage,
            elevated: None,
            use_elevated: false,
        }
    }

    /// Build a router that holds the elevated backend for root mode (R-104).
    ///
    /// The flag starts false, so normal browsing stays local.
    pub fn with_elevated(elevated: Option<Box<dyn Storage>>) -> Self {
        Self {
            local: Local::new(),
            archive: ArchiveStorage,
            elevated,
            use_elevated: false,
        }
    }

    /// Send `read_dir` and `stat` to the elevated backend after this call.
    pub fn set_use_elevated(&mut self, on: bool) {
        self.use_elevated = on;
    }

    /// True when `read_dir` and `stat` use the elevated backend.
    pub fn use_elevated(&self) -> bool {
        self.use_elevated
    }

    /// The backend that holds one scheme.
    fn backend(&self, scheme: &Scheme) -> Result<&dyn Storage> {
        match scheme {
            Scheme::Local => Ok(&self.local),
            Scheme::Archive { .. } => Ok(&self.archive),
            Scheme::Ssh { .. } => Err(BowerError::new(
                ErrorKind::NotSupported,
                "the ssh backend lands in W7",
            )),
        }
    }

    /// The backend for a browse read (D-88).
    fn read_backend(&self, at: &Location) -> Result<&dyn Storage> {
        if !self.use_elevated {
            return self.backend(&at.scheme);
        }
        require_local_for_elevated(at)?;
        self.elevated.as_deref().ok_or_else(|| {
            BowerError::at(
                ErrorKind::NotSupported,
                "the elevated backend is absent",
                at.clone(),
            )
        })
    }
}

/// Refuse a location of another scheme when root mode reads it.
fn require_local_for_elevated(at: &Location) -> Result<()> {
    if matches!(at.scheme, Scheme::Local) {
        return Ok(());
    }
    Err(BowerError::at(
        ErrorKind::NotSupported,
        "root mode is local only",
        at.clone(),
    ))
}

/// The storage wrapper of a root-mode pane (R-104, D-88).
///
/// The wrapper sends `read_dir` and `stat` to the elevated backend. Every
/// other call goes to the base router.
pub struct ElevatedRouter {
    base: Arc<dyn Storage>,
    elevated: Arc<dyn Storage>,
}

impl ElevatedRouter {
    /// Build the wrapper over one base router and one elevated backend.
    pub fn new(base: Arc<dyn Storage>, elevated: Arc<dyn Storage>) -> Self {
        Self { base, elevated }
    }

    /// The elevated backend for one local location.
    fn read_backend(&self, at: &Location) -> Result<&dyn Storage> {
        require_local_for_elevated(at)?;
        Ok(self.elevated.as_ref())
    }
}

impl Storage for ElevatedRouter {
    fn read_dir(&self, at: &Location) -> Result<Listing> {
        self.read_backend(at)?.read_dir(at)
    }

    fn stat(&self, at: &Location) -> Result<Entry> {
        self.read_backend(at)?.stat(at)
    }

    fn read_prefix(&self, at: &Location, max: u64) -> Result<Vec<u8>> {
        self.base.read_prefix(at, max)
    }

    fn read(&self, at: &Location, range: Range<u64>) -> Result<BoxReader> {
        self.base.read(at, range)
    }

    fn write(&self, at: &Location, data: &[u8]) -> Result<()> {
        self.base.write(at, data)
    }

    fn create_dir(&self, at: &Location) -> Result<()> {
        self.base.create_dir(at)
    }

    fn create_file(&self, at: &Location) -> Result<()> {
        self.base.create_file(at)
    }

    fn remove(&self, at: &Location) -> Result<()> {
        self.base.remove(at)
    }

    fn trash(&self, at: &Location) -> Result<()> {
        self.base.trash(at)
    }

    fn trash_items(&self) -> Result<Vec<TrashItem>> {
        self.base.trash_items()
    }

    fn restore_trash(&self, items: &[Location]) -> Result<usize> {
        self.base.restore_trash(items)
    }

    fn empty_trash(&self) -> Result<usize> {
        self.base.empty_trash()
    }

    fn rename(&self, from: &Location, to: &Location) -> Result<()> {
        self.base.rename(from, to)
    }

    fn copy(
        &self,
        from: &Location,
        to: &Location,
        watch: Progress,
        cancel: &CancelToken,
    ) -> Result<()> {
        self.base.copy(from, to, watch, cancel)
    }

    fn write_stream(
        &self,
        at: &Location,
        reader: &mut dyn Read,
        len: Option<u64>,
        watch: Progress,
        cancel: &CancelToken,
    ) -> Result<()> {
        self.base.write_stream(at, reader, len, watch, cancel)
    }

    fn symlink(&self, target: &Location, at: &Location) -> Result<()> {
        self.base.symlink(target, at)
    }

    fn hard_link(&self, from: &Location, to: &Location) -> Result<()> {
        self.base.hard_link(from, to)
    }

    fn set_perms(&self, at: &Location, mode: u32) -> Result<()> {
        self.base.set_perms(at, mode)
    }

    fn set_owner(&self, at: &Location, uid: u32, gid: u32) -> Result<()> {
        self.base.set_owner(at, uid, gid)
    }

    fn set_times(&self, at: &Location, atime: TimeValue, mtime: TimeValue) -> Result<()> {
        self.base.set_times(at, atime, mtime)
    }

    fn free_space(&self, at: &Location) -> Result<Option<u64>> {
        self.base.free_space(at)
    }

    fn mounts(&self) -> Result<Vec<Mount>> {
        self.base.mounts()
    }

    fn watch(&self, at: &Location, sink: WatchSink) -> Result<WatcherHandle> {
        self.base.watch(at, sink)
    }
}

impl Storage for Router {
    fn read_dir(&self, at: &Location) -> Result<Listing> {
        self.read_backend(at)?.read_dir(at)
    }

    fn stat(&self, at: &Location) -> Result<Entry> {
        self.read_backend(at)?.stat(at)
    }

    fn read_prefix(&self, at: &Location, max: u64) -> Result<Vec<u8>> {
        self.backend(&at.scheme)?.read_prefix(at, max)
    }

    fn read(&self, at: &Location, range: Range<u64>) -> Result<BoxReader> {
        self.backend(&at.scheme)?.read(at, range)
    }

    fn write(&self, at: &Location, data: &[u8]) -> Result<()> {
        self.backend(&at.scheme)?.write(at, data)
    }

    fn create_dir(&self, at: &Location) -> Result<()> {
        self.backend(&at.scheme)?.create_dir(at)
    }

    fn create_file(&self, at: &Location) -> Result<()> {
        self.backend(&at.scheme)?.create_file(at)
    }

    fn remove(&self, at: &Location) -> Result<()> {
        self.backend(&at.scheme)?.remove(at)
    }

    fn trash(&self, at: &Location) -> Result<()> {
        self.backend(&at.scheme)?.trash(at)
    }

    fn trash_items(&self) -> Result<Vec<TrashItem>> {
        self.local.trash_items()
    }

    fn restore_trash(&self, items: &[Location]) -> Result<usize> {
        self.local.restore_trash(items)
    }

    fn empty_trash(&self) -> Result<usize> {
        self.local.empty_trash()
    }

    fn rename(&self, from: &Location, to: &Location) -> Result<()> {
        if from.scheme == to.scheme {
            return self.backend(&from.scheme)?.rename(from, to);
        }
        self.copy(from, to, Progress::none(), &CancelToken::new())?;
        self.backend(&from.scheme)?.remove(from)
    }

    fn copy(
        &self,
        from: &Location,
        to: &Location,
        watch: Progress,
        cancel: &CancelToken,
    ) -> Result<()> {
        if from.scheme == to.scheme {
            return self.backend(&from.scheme)?.copy(from, to, watch, cancel);
        }
        stream_copy(self, from, to, &watch, cancel)
    }

    fn write_stream(
        &self,
        at: &Location,
        reader: &mut dyn Read,
        len: Option<u64>,
        watch: Progress,
        cancel: &CancelToken,
    ) -> Result<()> {
        self.backend(&at.scheme)?
            .write_stream(at, reader, len, watch, cancel)
    }

    fn symlink(&self, target: &Location, at: &Location) -> Result<()> {
        self.backend(&at.scheme)?.symlink(target, at)
    }

    fn hard_link(&self, from: &Location, to: &Location) -> Result<()> {
        self.backend(&to.scheme)?.hard_link(from, to)
    }

    fn set_perms(&self, at: &Location, mode: u32) -> Result<()> {
        self.backend(&at.scheme)?.set_perms(at, mode)
    }

    fn set_owner(&self, at: &Location, uid: u32, gid: u32) -> Result<()> {
        self.backend(&at.scheme)?.set_owner(at, uid, gid)
    }

    fn set_times(&self, at: &Location, atime: TimeValue, mtime: TimeValue) -> Result<()> {
        self.backend(&at.scheme)?.set_times(at, atime, mtime)
    }

    fn free_space(&self, at: &Location) -> Result<Option<u64>> {
        self.backend(&at.scheme)?.free_space(at)
    }

    fn mounts(&self) -> Result<Vec<Mount>> {
        self.local.mounts()
    }

    fn watch(&self, at: &Location, sink: WatchSink) -> Result<WatcherHandle> {
        self.backend(&at.scheme)?.watch(at, sink)
    }
}

impl Default for Router {
    fn default() -> Self {
        Self::new()
    }
}

/// One copy route between a source and a target location.
struct CopyRoute<'a> {
    source: &'a Location,
    target: &'a Location,
    watch: &'a Progress,
    cancel: &'a CancelToken,
}

/// The two backends of one cross-scheme copy and its route.
struct CopyEnds<'a> {
    source: &'a dyn Storage,
    target: &'a dyn Storage,
    route: CopyRoute<'a>,
}

/// Copy one entry across two schemes (A-25).
///
/// A file goes through one `read` call and one `write` call. A folder walks
/// its children through `read_dir` and makes each folder with `create_dir`.
/// The copy does not follow a symlink and answers one message.
fn stream_copy(
    router: &Router,
    from: &Location,
    to: &Location,
    watch: &Progress,
    cancel: &CancelToken,
) -> Result<()> {
    check_cancel(cancel)?;
    let source = router.backend(&from.scheme)?;
    let entry = source.stat(from)?;
    if entry.kind == Kind::Symlink {
        return Err(symlink_error(from));
    }
    let target = router.backend(&to.scheme)?;
    let ends = CopyEnds {
        source,
        target,
        route: CopyRoute {
            source: from,
            target: to,
            watch,
            cancel,
        },
    };
    if entry.kind == Kind::Dir {
        copy_dir(&ends)?;
    } else {
        stream_file(&ends, entry.size)?;
    }
    watch.send(ProgressMsg::Done);
    Ok(())
}

/// Copy one folder and its children across two schemes (R-122, A-25).
fn copy_dir(ends: &CopyEnds) -> Result<()> {
    let listing = ends.source.read_dir(ends.route.source)?;
    if !listing.readable {
        return Err(BowerError::at(
            ErrorKind::Denied,
            "the source folder is not readable",
            ends.route.source.clone(),
        ));
    }
    ends.target.create_dir(ends.route.target)?;
    for entry in listing.entries.iter() {
        check_cancel(ends.route.cancel)?;
        let child_from = ends.route.source.join(&entry.name);
        let child_to = ends.route.target.join(&entry.name);
        if entry.kind == Kind::Symlink {
            return Err(symlink_error(&child_from));
        }
        let child = CopyEnds {
            source: ends.source,
            target: ends.target,
            route: CopyRoute {
                source: &child_from,
                target: &child_to,
                watch: ends.route.watch,
                cancel: ends.route.cancel,
            },
        };
        if entry.kind == Kind::Dir {
            copy_dir(&child)?;
        } else {
            stream_file(&child, entry.size)?;
        }
    }
    Ok(())
}

/// Copy one file across two schemes through `read` and `write` (A-25).
fn stream_file(ends: &CopyEnds, size: u64) -> Result<()> {
    check_cancel(ends.route.cancel)?;
    let mut reader = ends.source.read(ends.route.source, 0..size)?;
    let mut bytes = Vec::new();
    reader.read_to_end(&mut bytes).map_err(|error| {
        BowerError::at(ErrorKind::Io, error.to_string(), ends.route.source.clone())
    })?;
    check_cancel(ends.route.cancel)?;
    ends.target.write(ends.route.target, &bytes)?;
    ends.route
        .watch
        .send(ProgressMsg::Bytes(bytes.len() as u64));
    Ok(())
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

/// The error of one cross-scheme copy of a symlink (A-25).
fn symlink_error(at: &Location) -> BowerError {
    BowerError::at(
        ErrorKind::NotSupported,
        "the router does not follow a symlink",
        at.clone(),
    )
}

#[cfg(test)]
mod tests {
    use std::io::Write;
    use std::path::{Path, PathBuf};

    use tempfile::tempdir;
    use zip::write::SimpleFileOptions;

    use super::*;

    const FIRST: &[u8] = b"the first file";
    const SECOND: &[u8] = b"the second file";

    /// Write one zip with two files and answer its path.
    fn zip_at(dir: &Path) -> PathBuf {
        let path = dir.join("sample.zip");
        let file = std::fs::File::create(&path).unwrap();
        let mut zip = zip::ZipWriter::new(file);
        for (name, bytes) in [("one.txt", FIRST), ("two.txt", SECOND)] {
            zip.start_file(name, SimpleFileOptions::default()).unwrap();
            zip.write_all(bytes).unwrap();
        }
        zip.finish().unwrap();
        path
    }

    /// One location inside the archive at `container`.
    fn archive_at(container: &Path, inner: &str) -> Location {
        Location::from_parts(
            Scheme::Archive {
                container: container.to_path_buf(),
            },
            PathBuf::from(inner),
        )
    }

    #[test]
    fn a_local_location_reaches_the_local_backend() {
        let dir = tempdir().unwrap();
        std::fs::write(dir.path().join("a.txt"), FIRST).unwrap();
        let router = Router::new();
        let at = Location::new_local(dir.path());
        let listing = router.read_dir(&at).unwrap();
        assert_eq!(listing.entries.len(), 1);
        assert_eq!(listing.entries[0].name_lossy(), "a.txt");
        assert_eq!(router.read_prefix(&at.join("a.txt"), 4).unwrap(), b"the ");
    }

    #[test]
    fn a_copy_out_streams_the_entry_to_a_local_folder() {
        let dir = tempdir().unwrap();
        let container = zip_at(dir.path());
        let before = std::fs::read(&container).unwrap();
        let from = archive_at(&container, "/two.txt");
        let to = Location::new_local(dir.path().join("copy.txt"));
        let router = Router::new();
        router
            .copy(&from, &to, Progress::none(), &CancelToken::new())
            .unwrap();
        assert_eq!(std::fs::read(&to.path).unwrap(), SECOND);
        assert_eq!(std::fs::read(&container).unwrap(), before);
    }

    #[test]
    fn a_copy_out_walks_a_nested_archive_directory() {
        let dir = tempdir().unwrap();
        let container = dir.path().join("nested.zip");
        let file = std::fs::File::create(&container).unwrap();
        let mut zip = zip::ZipWriter::new(file);
        zip.add_directory("box/", SimpleFileOptions::default())
            .unwrap();
        for (name, bytes) in [("box/one.txt", FIRST), ("box/inner/two.txt", SECOND)] {
            zip.start_file(name, SimpleFileOptions::default()).unwrap();
            zip.write_all(bytes).unwrap();
        }
        zip.finish().unwrap();
        let before = std::fs::read(&container).unwrap();
        let from = archive_at(&container, "/box");
        let to = Location::new_local(dir.path().join("copy"));
        let router = Router::new();
        router
            .copy(&from, &to, Progress::none(), &CancelToken::new())
            .unwrap();
        assert!(to.path.is_dir(), "the folder arrives");
        assert_eq!(std::fs::read(to.path.join("one.txt")).unwrap(), FIRST);
        assert!(to.path.join("inner").is_dir(), "the nested folder arrives");
        assert_eq!(
            std::fs::read(to.path.join("inner/two.txt")).unwrap(),
            SECOND
        );
        let error = router
            .write(&archive_at(&container, "/box/new.txt"), b"no")
            .unwrap_err();
        assert_eq!(error.kind, ErrorKind::NotSupported);
        assert_eq!(std::fs::read(&container).unwrap(), before);
    }

    #[test]
    fn a_write_inside_an_archive_changes_no_file() {
        let dir = tempdir().unwrap();
        let container = zip_at(dir.path());
        let before = std::fs::read(&container).unwrap();
        let at = archive_at(&container, "/one.txt");
        let router = Router::new();
        let error = router.write(&at, b"no").unwrap_err();
        assert_eq!(error.kind, ErrorKind::NotSupported);
        let error = router.remove(&at).unwrap_err();
        assert_eq!(error.kind, ErrorKind::NotSupported);
        let error = router
            .create_dir(&archive_at(&container, "/new"))
            .unwrap_err();
        assert_eq!(error.kind, ErrorKind::NotSupported);
        assert_eq!(std::fs::read(&container).unwrap(), before);
    }

    #[test]
    fn a_copy_across_two_schemes_reports_the_bytes() {
        let dir = tempdir().unwrap();
        let container = zip_at(dir.path());
        let from = archive_at(&container, "/one.txt");
        let to = Location::new_local(dir.path().join("copy.txt"));
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let log = std::sync::Arc::clone(&seen);
        let watch = Progress::new(move |message| log.lock().unwrap().push(message));
        Router::new()
            .copy(&from, &to, watch, &CancelToken::new())
            .unwrap();
        let seen = seen.lock().unwrap().clone();
        assert!(matches!(seen.last(), Some(ProgressMsg::Done)));
        assert!(seen.contains(&ProgressMsg::Bytes(FIRST.len() as u64)));
    }

    #[test]
    fn a_storage_write_stream_through_router_reports_each_chunk() {
        let dir = tempdir().unwrap();
        let to = Location::new_local(dir.path().join("stream.bin"));
        let bytes = vec![5u8; 3 * crate::CHUNK + 1];
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let log = Arc::clone(&seen);
        let watch = Progress::new(move |message| log.lock().unwrap().push(message));
        let mut reader = std::io::Cursor::new(bytes.clone());

        Router::new()
            .write_stream(
                &to,
                &mut reader,
                Some(bytes.len() as u64),
                watch,
                &CancelToken::new(),
            )
            .unwrap();

        let seen = seen.lock().unwrap().clone();
        let chunks: Vec<u64> = seen
            .iter()
            .filter_map(|message| match message {
                ProgressMsg::Bytes(done) => Some(*done),
                _ => None,
            })
            .collect();
        assert_eq!(chunks.len(), 4, "three full chunks and the tail");
        assert_eq!(chunks.last(), Some(&(bytes.len() as u64)));
        assert!(matches!(seen.last(), Some(ProgressMsg::Done)));
        assert_eq!(std::fs::read(&to.path).unwrap(), bytes);
    }

    #[test]
    fn a_scheme_with_no_backend_answers_an_error() {
        let router = Router::new();
        let at = Location::from_parts(
            Scheme::Ssh {
                destination: "box".into(),
                session: bower_shared::UNBOUND,
            },
            PathBuf::from("/x"),
        );
        let error = router.read_dir(&at).unwrap_err();
        assert_eq!(error.kind, ErrorKind::NotSupported);
    }

    /// One backend that answers a fixed listing and entry for browse reads.
    struct Marker;

    impl Storage for Marker {
        fn read_dir(&self, at: &Location) -> Result<Listing> {
            Ok(Listing {
                at: at.clone(),
                entries: Arc::from(vec![Entry::file("root-only.txt")]),
                generation: 0,
                readable: true,
                truncated: false,
            })
        }

        fn stat(&self, _at: &Location) -> Result<Entry> {
            Ok(Entry::file("root-only.txt"))
        }

        fn read_prefix(&self, _at: &Location, _max: u64) -> Result<Vec<u8>> {
            Err(BowerError::new(ErrorKind::NotSupported, "test"))
        }

        fn read(&self, _at: &Location, _range: Range<u64>) -> Result<BoxReader> {
            Err(BowerError::new(ErrorKind::NotSupported, "test"))
        }

        fn write(&self, _at: &Location, _data: &[u8]) -> Result<()> {
            Err(BowerError::new(ErrorKind::NotSupported, "test"))
        }

        fn create_dir(&self, _at: &Location) -> Result<()> {
            Err(BowerError::new(ErrorKind::NotSupported, "test"))
        }

        fn create_file(&self, _at: &Location) -> Result<()> {
            Err(BowerError::new(ErrorKind::NotSupported, "test"))
        }

        fn remove(&self, _at: &Location) -> Result<()> {
            Err(BowerError::new(ErrorKind::NotSupported, "test"))
        }

        fn trash(&self, _at: &Location) -> Result<()> {
            Err(BowerError::new(ErrorKind::NotSupported, "test"))
        }

        fn rename(&self, _from: &Location, _to: &Location) -> Result<()> {
            Err(BowerError::new(ErrorKind::NotSupported, "test"))
        }

        fn copy(
            &self,
            _from: &Location,
            _to: &Location,
            _watch: Progress,
            _cancel: &CancelToken,
        ) -> Result<()> {
            Err(BowerError::new(ErrorKind::NotSupported, "test"))
        }

        fn symlink(&self, _target: &Location, _at: &Location) -> Result<()> {
            Err(BowerError::new(ErrorKind::NotSupported, "test"))
        }

        fn hard_link(&self, _from: &Location, _to: &Location) -> Result<()> {
            Err(BowerError::new(ErrorKind::NotSupported, "test"))
        }

        fn free_space(&self, _at: &Location) -> Result<Option<u64>> {
            Err(BowerError::new(ErrorKind::NotSupported, "test"))
        }

        fn mounts(&self) -> Result<Vec<Mount>> {
            Err(BowerError::new(ErrorKind::NotSupported, "test"))
        }

        fn watch(&self, _at: &Location, _sink: WatchSink) -> Result<WatcherHandle> {
            Err(BowerError::new(ErrorKind::NotSupported, "test"))
        }
    }

    #[test]
    fn a_root_mode_router_sends_read_dir_and_stat_to_the_elevated_backend() {
        let dir = tempdir().unwrap();
        std::fs::write(dir.path().join("local.txt"), FIRST).unwrap();
        let mut router = Router::with_elevated(Some(Box::new(Marker)));
        let at = Location::new_local(dir.path());
        let plain = router.read_dir(&at).unwrap();
        assert_eq!(plain.entries[0].name_lossy(), "local.txt");
        router.set_use_elevated(true);
        let listing = router.read_dir(&at).unwrap();
        assert_eq!(listing.entries.len(), 1);
        assert_eq!(listing.entries[0].name_lossy(), "root-only.txt");
        let entry = router.stat(&at).unwrap();
        assert_eq!(entry.name_lossy(), "root-only.txt");
    }

    #[test]
    fn an_elevated_router_rejects_an_archive_read() {
        let dir = tempdir().unwrap();
        let container = zip_at(dir.path());
        let mut router = Router::with_elevated(Some(Box::new(Marker)));
        router.set_use_elevated(true);
        let error = router
            .read_dir(&archive_at(&container, "/one.txt"))
            .unwrap_err();
        assert_eq!(error.kind, ErrorKind::NotSupported);
    }

    #[test]
    fn an_elevated_router_wrapper_sends_reads_to_elevated_and_writes_to_base() {
        let dir = tempdir().unwrap();
        let base: Arc<dyn Storage> = Arc::new(Local::new());
        let wrapper = ElevatedRouter::new(Arc::clone(&base), Arc::new(Marker));
        let at = Location::new_local(dir.path());
        let listing = wrapper.read_dir(&at).unwrap();
        assert_eq!(listing.entries[0].name_lossy(), "root-only.txt");
        let written = Location::new_local(dir.path().join("base.txt"));
        wrapper.write(&written, FIRST).unwrap();
        assert_eq!(std::fs::read(&written.path).unwrap(), FIRST);
        let error = wrapper
            .read_dir(&Location::from_parts(
                Scheme::Archive {
                    container: dir.path().join("a.zip"),
                },
                PathBuf::from("/x"),
            ))
            .unwrap_err();
        assert_eq!(error.kind, ErrorKind::NotSupported);
    }
}
