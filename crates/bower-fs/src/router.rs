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
    BowerError, CancelToken, Entry, ErrorKind, Kind, Listing, Location, Result, Scheme, SshSession,
};

use crate::archive::ArchiveStorage;
use crate::local::Local;
use crate::ssh::{SshPool, SshStorage};
use crate::storage::{
    BoxReader, DiskSpace, Mount, Progress, ProgressMsg, Storage, TrashItem, WatchSink,
    WatcherHandle,
};

/// The optional system time of one call.
type TimeValue = Option<SystemTime>;

/// The router over the backends (D-134, A-25).
pub struct Router {
    local: Local,
    archive: ArchiveStorage,
    /// The SSH backend over the tab session pool (D-7, D-13).
    ssh: SshStorage,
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
            ssh: SshStorage::new(SshPool::new()),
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
            ssh: SshStorage::new(SshPool::new()),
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
    fn backend(&self, scheme: &Scheme) -> &dyn Storage {
        match scheme {
            Scheme::Local => &self.local,
            Scheme::Archive { .. } => &self.archive,
            Scheme::Ssh { .. } => &self.ssh,
        }
    }

    /// The backend for a browse read (D-88).
    fn read_backend(&self, at: &Location) -> Result<&dyn Storage> {
        if !self.use_elevated {
            return Ok(self.backend(&at.scheme));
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

    fn close_ssh(&self, session: SshSession) {
        self.base.close_ssh(session);
    }

    fn reconnect_ssh(&self, session: SshSession) {
        self.base.reconnect_ssh(session);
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

    fn disk_space(&self, at: &Location) -> Result<Option<DiskSpace>> {
        self.base.disk_space(at)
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
        self.backend(&at.scheme).read_prefix(at, max)
    }

    fn read(&self, at: &Location, range: Range<u64>) -> Result<BoxReader> {
        self.backend(&at.scheme).read(at, range)
    }

    fn write(&self, at: &Location, data: &[u8]) -> Result<()> {
        self.backend(&at.scheme).write(at, data)
    }

    fn create_dir(&self, at: &Location) -> Result<()> {
        self.backend(&at.scheme).create_dir(at)
    }

    fn create_file(&self, at: &Location) -> Result<()> {
        self.backend(&at.scheme).create_file(at)
    }

    fn remove(&self, at: &Location) -> Result<()> {
        self.backend(&at.scheme).remove(at)
    }

    fn trash(&self, at: &Location) -> Result<()> {
        self.backend(&at.scheme).trash(at)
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
            return self.backend(&from.scheme).rename(from, to);
        }
        self.copy(from, to, Progress::none(), &CancelToken::new())?;
        self.backend(&from.scheme).remove(from)
    }

    fn copy(
        &self,
        from: &Location,
        to: &Location,
        watch: Progress,
        cancel: &CancelToken,
    ) -> Result<()> {
        if from.scheme == to.scheme {
            return self.backend(&from.scheme).copy(from, to, watch, cancel);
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
        self.backend(&at.scheme)
            .write_stream(at, reader, len, watch, cancel)
    }

    fn close_ssh(&self, session: SshSession) {
        self.ssh.close_ssh(session);
    }

    fn reconnect_ssh(&self, session: SshSession) {
        self.ssh.reconnect_ssh(session);
    }

    fn symlink(&self, target: &Location, at: &Location) -> Result<()> {
        self.backend(&at.scheme).symlink(target, at)
    }

    fn hard_link(&self, from: &Location, to: &Location) -> Result<()> {
        self.backend(&to.scheme).hard_link(from, to)
    }

    fn set_perms(&self, at: &Location, mode: u32) -> Result<()> {
        self.backend(&at.scheme).set_perms(at, mode)
    }

    fn set_owner(&self, at: &Location, uid: u32, gid: u32) -> Result<()> {
        self.backend(&at.scheme).set_owner(at, uid, gid)
    }

    fn set_times(&self, at: &Location, atime: TimeValue, mtime: TimeValue) -> Result<()> {
        self.backend(&at.scheme).set_times(at, atime, mtime)
    }

    fn disk_space(&self, at: &Location) -> Result<Option<DiskSpace>> {
        self.backend(&at.scheme).disk_space(at)
    }

    fn free_space(&self, at: &Location) -> Result<Option<u64>> {
        self.backend(&at.scheme).free_space(at)
    }

    fn mounts(&self) -> Result<Vec<Mount>> {
        self.local.mounts()
    }

    fn watch(&self, at: &Location, sink: WatchSink) -> Result<WatcherHandle> {
        self.backend(&at.scheme).watch(at, sink)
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

/// Copy one entry across two schemes (A-25, D-4).
///
/// A file streams through `read` and `write_stream` in bounded chunks. A
/// folder walks its children through `read_dir` and makes each folder with
/// `create_dir`. The copy does not follow a symlink, removes a partial target
/// on failure, and answers one message.
fn stream_copy(
    router: &Router,
    from: &Location,
    to: &Location,
    watch: &Progress,
    cancel: &CancelToken,
) -> Result<()> {
    check_cancel(cancel)?;
    let source = router.backend(&from.scheme);
    let entry = source.stat(from)?;
    if entry.kind == Kind::Symlink {
        return Err(symlink_error(from));
    }
    let target = router.backend(&to.scheme);
    let files_watch = Progress::new({
        let watch = watch.clone();
        move |message| {
            if !matches!(message, ProgressMsg::Done) {
                watch.send(message);
            }
        }
    });
    let ends = CopyEnds {
        source,
        target,
        route: CopyRoute {
            source: from,
            target: to,
            watch: &files_watch,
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
    let result = (|| -> Result<()> {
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
    })();
    if result.is_err() {
        let _ = ends.target.remove(ends.route.target);
    }
    result
}

/// Copy one file across two schemes through `read` and `write_stream` (D-4).
fn stream_file(ends: &CopyEnds, size: u64) -> Result<()> {
    check_cancel(ends.route.cancel)?;
    let mut reader = ends.source.read(ends.route.source, 0..size)?;
    let result = ends.target.write_stream(
        ends.route.target,
        &mut reader,
        Some(size),
        ends.route.watch.clone(),
        ends.route.cancel,
    );
    if result.is_err() {
        let _ = ends.target.remove(ends.route.target);
    }
    result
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
    use std::collections::HashMap;
    use std::ffi::OsString;
    use std::io::Write;
    use std::os::unix::ffi::OsStringExt;
    use std::path::{Path, PathBuf};
    use std::sync::Mutex;

    use tempfile::tempdir;
    use zip::write::SimpleFileOptions;

    use crate::ssh::client::ProcessControl;
    use crate::ssh::extensions::{Extension, Limits};
    use crate::ssh::fake::FakeServer;
    use crate::ssh::protocol::{
        Attrs, Decoder, Handle, NameEntry, Packet, PacketType, SFTP_VERSION, SSH_FXF_APPEND,
        SSH_FXF_CREAT, SSH_FXF_EXCL, SSH_FXF_TRUNC, SSH_FXF_WRITE, Status, StatusCode, Version,
        decode_extended_request, decode_init, encode_attrs, encode_data, encode_extended_reply,
        encode_handle, encode_name, encode_status, encode_version,
    };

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
    fn an_unbound_ssh_session_answers_a_parse_error() {
        let router = Router::new();
        let at = Location::from_parts(
            Scheme::Ssh {
                destination: "box".into(),
                session: bower_shared::UNBOUND,
            },
            PathBuf::from("/x"),
        );
        let error = router.read_dir(&at).unwrap_err();
        assert_eq!(error.kind, ErrorKind::Parse);
    }

    /// One backend that answers fixed browse reads and records forwarding.
    struct Marker {
        closed: Mutex<Vec<SshSession>>,
        reconnects: Mutex<Vec<SshSession>>,
        copies: Mutex<Vec<bool>>,
        streams: Mutex<Vec<bool>>,
    }

    impl Marker {
        fn new() -> Self {
            Self {
                closed: Mutex::new(Vec::new()),
                reconnects: Mutex::new(Vec::new()),
                copies: Mutex::new(Vec::new()),
                streams: Mutex::new(Vec::new()),
            }
        }

        fn closed(&self) -> Vec<SshSession> {
            self.closed
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .clone()
        }

        fn reconnects(&self) -> Vec<SshSession> {
            self.reconnects
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .clone()
        }

        fn copies(&self) -> Vec<bool> {
            self.copies
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .clone()
        }

        fn streams(&self) -> Vec<bool> {
            self.streams
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .clone()
        }
    }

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
            cancel: &CancelToken,
        ) -> Result<()> {
            self.copies
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .push(cancel.is_cancelled());
            Ok(())
        }

        fn write_stream(
            &self,
            _at: &Location,
            _reader: &mut dyn std::io::Read,
            _len: Option<u64>,
            _watch: Progress,
            cancel: &CancelToken,
        ) -> Result<()> {
            self.streams
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .push(cancel.is_cancelled());
            Ok(())
        }

        fn close_ssh(&self, session: SshSession) {
            self.closed
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .push(session);
        }

        fn reconnect_ssh(&self, session: SshSession) {
            self.reconnects
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .push(session);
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
        let mut router = Router::with_elevated(Some(Box::new(Marker::new())));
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
        let mut router = Router::with_elevated(Some(Box::new(Marker::new())));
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
        let wrapper = ElevatedRouter::new(Arc::clone(&base), Arc::new(Marker::new()));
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

    #[test]
    fn a_router_delegates_disk_space_to_the_local_backend() {
        let dir = tempdir().unwrap();
        let at = Location::new_local(dir.path());
        let space = Router::new()
            .disk_space(&at)
            .unwrap()
            .expect("the local disk space");
        assert!(space.total > 0, "the file system holds bytes");
        assert!(space.free <= space.total, "the free bytes fit in the total");
    }

    #[test]
    fn an_elevated_router_delegates_disk_space_to_the_base_router() {
        let dir = tempdir().unwrap();
        let base: Arc<dyn Storage> = Arc::new(Local::new());
        let wrapper = ElevatedRouter::new(base, Arc::new(Marker::new()));
        let at = Location::new_local(dir.path());
        let space = wrapper
            .disk_space(&at)
            .unwrap()
            .expect("the base disk space");
        assert!(space.total > 0, "the base file system holds bytes");
        assert!(space.free <= space.total, "the free bytes fit in the total");
    }
    const DEST: &str = "user@board.test";
    const SESSION: SshSession = SshSession(1);
    const SESSION_TWO: SshSession = SshSession(2);

    /// The process control of one attached fake SSH session.
    struct TestControl;

    impl ProcessControl for TestControl {
        fn poll_exit(&self) -> bool {
            false
        }

        fn kill(&self) {}

        fn stop(&self) {}

        fn stderr_tail(&self) -> String {
            String::new()
        }
    }

    /// One remote node in the transfer server.
    #[derive(Clone)]
    enum FakeNode {
        File(Vec<u8>),
        Dir,
        Symlink(Vec<u8>),
    }

    /// One open handle in the transfer server.
    enum FakeHandle {
        File(Vec<u8>),
        Write(Vec<u8>),
        Dir { path: Vec<u8>, sent: bool },
    }

    /// One small SFTP server for the router transfer tests.
    struct FakeSftp {
        nodes: HashMap<Vec<u8>, FakeNode>,
        handles: HashMap<Vec<u8>, FakeHandle>,
        next_handle: u64,
        extensions: Vec<(Vec<u8>, Vec<u8>)>,
        limits: Option<Limits>,
        read_lengths: Vec<u32>,
        write_lengths: Vec<u32>,
        copy_data_lengths: Vec<u64>,
        copy_data_calls: usize,
        events: Vec<String>,
    }

    impl FakeSftp {
        fn new() -> Self {
            Self {
                nodes: HashMap::new(),
                handles: HashMap::new(),
                next_handle: 0,
                extensions: Vec::new(),
                limits: None,
                read_lengths: Vec::new(),
                write_lengths: Vec::new(),
                copy_data_lengths: Vec::new(),
                copy_data_calls: 0,
                events: Vec::new(),
            }
        }

        fn advertise(&mut self, ext: Extension) {
            self.extensions.push((
                ext.name().as_bytes().to_vec(),
                ext.version().as_bytes().to_vec(),
            ));
        }

        fn with_small_limits(&mut self) {
            self.advertise(Extension::Limits);
            self.limits = Some(Limits {
                max_packet_length: 1024,
                max_read_length: 4,
                max_write_length: 4,
                max_open_handles: 2,
            });
        }

        fn file(&mut self, path: &[u8], data: &[u8]) {
            self.ensure_parent_dirs(path);
            self.nodes
                .insert(path.to_vec(), FakeNode::File(data.to_vec()));
        }

        fn dir(&mut self, path: &[u8]) {
            self.ensure_parent_dirs(path);
            self.nodes.insert(path.to_vec(), FakeNode::Dir);
        }

        fn symlink(&mut self, path: &[u8], target: &[u8]) {
            self.ensure_parent_dirs(path);
            self.nodes
                .insert(path.to_vec(), FakeNode::Symlink(target.to_vec()));
        }

        fn ensure_parent_dirs(&mut self, path: &[u8]) {
            let mut start = 1;
            while start < path.len() {
                let Some(offset) = path[start..].iter().position(|byte| *byte == b'/') else {
                    break;
                };
                let end = start + offset;
                if end > 1 {
                    self.nodes
                        .entry(path[..end].to_vec())
                        .or_insert(FakeNode::Dir);
                }
                start = end + 1;
            }
        }

        fn next_handle(&mut self) -> Vec<u8> {
            self.next_handle += 1;
            format!("h{}", self.next_handle).into_bytes()
        }

        fn children(&self, dir: &[u8]) -> Vec<Vec<u8>> {
            let prefix = join_child(dir, b"");
            let mut names: Vec<Vec<u8>> = self
                .nodes
                .keys()
                .filter_map(|key| {
                    let rest = key.strip_prefix(prefix.as_slice())?;
                    if rest.is_empty() || rest.contains(&b'/') {
                        return None;
                    }
                    Some(rest.to_vec())
                })
                .collect();
            names.sort();
            names
        }

        fn rename_nodes(&mut self, old: &[u8], new: &[u8]) -> bool {
            if !self.nodes.contains_key(old) {
                return false;
            }
            if self.nodes.contains_key(new) {
                let prefix = child_prefix(new);
                let removed: Vec<Vec<u8>> = self
                    .nodes
                    .keys()
                    .filter(|key| *key == new || key.starts_with(&prefix))
                    .cloned()
                    .collect();
                for key in removed {
                    self.nodes.remove(&key);
                }
            }
            let prefix = child_prefix(old);
            let moved: Vec<Vec<u8>> = self
                .nodes
                .keys()
                .filter(|key| *key == old || key.starts_with(&prefix))
                .cloned()
                .collect();
            for key in moved {
                let Some(node) = self.nodes.remove(&key) else {
                    continue;
                };
                let mut target = new.to_vec();
                target.extend_from_slice(&key[old.len()..]);
                self.nodes.insert(target, node);
            }
            true
        }

        fn handle(&mut self, packet: Packet) -> Result<Packet> {
            match packet.kind {
                PacketType::Init => {
                    let version = decode_init(&packet)?;
                    if version != SFTP_VERSION {
                        return Err(BowerError::parse("the client version is wrong"));
                    }
                    encode_version(&Version {
                        version: SFTP_VERSION,
                        extensions: self.extensions.clone(),
                    })
                }
                PacketType::Extended => self.handle_extended(&packet),
                PacketType::Open => self.handle_open(&packet),
                PacketType::Close => self.handle_close(&packet),
                PacketType::Read => self.handle_read(&packet),
                PacketType::Write => self.handle_write(&packet),
                PacketType::Lstat => self.handle_lstat(&packet),
                PacketType::Fstat => self.handle_fstat(&packet),
                PacketType::Opendir => self.handle_opendir(&packet),
                PacketType::Readdir => self.handle_readdir(&packet),
                PacketType::Remove => self.handle_remove(&packet),
                PacketType::Rmdir => self.handle_rmdir(&packet),
                PacketType::Mkdir => self.handle_mkdir(&packet),
                PacketType::Rename => self.handle_rename(&packet),
                PacketType::Readlink => self.handle_readlink(&packet),
                other => Err(BowerError::parse(format!(
                    "unexpected request packet {other:?}"
                ))),
            }
        }

        fn handle_extended(&mut self, packet: &Packet) -> Result<Packet> {
            let (id, name, data) = decode_extended_request(packet)?;
            if name.as_slice() == Extension::Limits.name().as_bytes() {
                let limits = self
                    .limits
                    .ok_or_else(|| BowerError::parse("the limits value is absent"))?;
                return encode_extended_reply(id, &limits.encode());
            }
            if name.as_slice() == Extension::CopyData.name().as_bytes() {
                let mut decoder = Decoder::new(&data);
                let source = decoder.string()?.to_vec();
                let offset = decoder.u64()?;
                let len = decoder.u64()?;
                let target = decoder.string()?.to_vec();
                let target_offset = decoder.u64()?;
                decoder.finish()?;
                self.copy_data_calls += 1;
                self.copy_data_lengths.push(len);
                self.events.push(format!("copy-data:{len}"));
                let source_path = match self.handles.get(&source) {
                    Some(FakeHandle::File(path) | FakeHandle::Write(path)) => path.clone(),
                    _ => {
                        return encode_status(
                            id,
                            &Status::new(StatusCode::Failure, b"handle".to_vec()),
                        );
                    }
                };
                let target_path = match self.handles.get(&target) {
                    Some(FakeHandle::Write(path)) => path.clone(),
                    _ => {
                        return encode_status(
                            id,
                            &Status::new(StatusCode::Failure, b"handle".to_vec()),
                        );
                    }
                };
                let chunk = match self.nodes.get(&source_path) {
                    Some(FakeNode::File(data)) => {
                        let start = usize::try_from(offset)
                            .unwrap_or(usize::MAX)
                            .min(data.len());
                        let count = usize::try_from(len).unwrap_or(usize::MAX);
                        let end = start.saturating_add(count).min(data.len());
                        data[start..end].to_vec()
                    }
                    _ => {
                        return encode_status(
                            id,
                            &Status::new(StatusCode::NoSuchFile, b"missing".to_vec()),
                        );
                    }
                };
                match self.nodes.get_mut(&target_path) {
                    Some(FakeNode::File(data)) => {
                        let start = usize::try_from(target_offset).unwrap_or(usize::MAX);
                        let end = start.saturating_add(chunk.len());
                        if data.len() < end {
                            data.resize(end, 0);
                        }
                        data[start..end].copy_from_slice(&chunk);
                    }
                    _ => {
                        return encode_status(
                            id,
                            &Status::new(StatusCode::NoSuchFile, b"missing".to_vec()),
                        );
                    }
                }
                return encode_status(id, &Status::ok());
            }
            if name.as_slice() == Extension::PosixRename.name().as_bytes() {
                let mut decoder = Decoder::new(&data);
                let old = decoder.string()?.to_vec();
                let new = decoder.string()?.to_vec();
                decoder.finish()?;
                self.events
                    .push(format!("posix-rename:{}->{}", lossy(&old), lossy(&new)));
                if self.rename_nodes(&old, &new) {
                    return encode_status(id, &Status::ok());
                }
                return encode_status(
                    id,
                    &Status::new(StatusCode::NoSuchFile, b"missing".to_vec()),
                );
            }
            encode_status(id, &Status::new(StatusCode::OpUnsupported, Vec::new()))
        }

        fn handle_open(&mut self, packet: &Packet) -> Result<Packet> {
            let mut decoder = Decoder::new(&packet.payload);
            let id = decoder.u32()?;
            let path = decoder.string()?.to_vec();
            let pflags = decoder.u32()?;
            let _attrs = decoder.attrs()?;
            decoder.finish()?;
            let writing =
                pflags & (SSH_FXF_WRITE | SSH_FXF_CREAT | SSH_FXF_TRUNC | SSH_FXF_APPEND) != 0;
            if !writing {
                if !matches!(self.nodes.get(&path), Some(FakeNode::File(_))) {
                    return encode_status(
                        id,
                        &Status::new(StatusCode::NoSuchFile, b"missing".to_vec()),
                    );
                }
                let handle = self.next_handle();
                self.handles.insert(handle.clone(), FakeHandle::File(path));
                self.events.push("open-read".to_string());
                return encode_handle(id, &Handle::new(handle));
            }
            if let Some(node) = self.nodes.get_mut(&path) {
                match node {
                    FakeNode::File(data) => {
                        if pflags & SSH_FXF_EXCL != 0 {
                            return encode_status(
                                id,
                                &Status::new(StatusCode::Failure, b"exists".to_vec()),
                            );
                        }
                        if pflags & SSH_FXF_TRUNC != 0 {
                            data.clear();
                        }
                    }
                    _ => {
                        return encode_status(
                            id,
                            &Status::new(StatusCode::Failure, b"not a file".to_vec()),
                        );
                    }
                }
            } else {
                if pflags & SSH_FXF_CREAT == 0 {
                    return encode_status(
                        id,
                        &Status::new(StatusCode::NoSuchFile, b"missing".to_vec()),
                    );
                }
                self.ensure_parent_dirs(&path);
                self.nodes.insert(path.clone(), FakeNode::File(Vec::new()));
            }
            let handle = self.next_handle();
            self.handles.insert(handle.clone(), FakeHandle::Write(path));
            self.events.push("open-write".to_string());
            encode_handle(id, &Handle::new(handle))
        }

        fn handle_close(&mut self, packet: &Packet) -> Result<Packet> {
            let (id, handle) = id_string(&packet.payload)?;
            self.handles.remove(&handle);
            self.events.push("close".to_string());
            encode_status(id, &Status::ok())
        }

        fn handle_read(&mut self, packet: &Packet) -> Result<Packet> {
            let mut decoder = Decoder::new(&packet.payload);
            let id = decoder.u32()?;
            let handle = decoder.string()?.to_vec();
            let offset = decoder.u64()?;
            let len = decoder.u32()?;
            decoder.finish()?;
            self.read_lengths.push(len);
            let path = match self.handles.get(&handle) {
                Some(FakeHandle::File(path) | FakeHandle::Write(path)) => path.clone(),
                _ => {
                    return encode_status(
                        id,
                        &Status::new(StatusCode::Failure, b"handle".to_vec()),
                    );
                }
            };
            let chunk = match self.nodes.get(&path) {
                Some(FakeNode::File(data)) => {
                    if offset >= data.len() as u64 {
                        return encode_status(id, &Status::eof());
                    }
                    let start = usize::try_from(offset).unwrap_or(usize::MAX);
                    let end = start
                        .saturating_add(usize::try_from(len).unwrap_or(usize::MAX))
                        .min(data.len());
                    data[start..end].to_vec()
                }
                _ => {
                    return encode_status(
                        id,
                        &Status::new(StatusCode::NoSuchFile, b"missing".to_vec()),
                    );
                }
            };
            self.events.push(format!("read:{}", chunk.len()));
            encode_data(id, &chunk)
        }

        fn handle_write(&mut self, packet: &Packet) -> Result<Packet> {
            let mut decoder = Decoder::new(&packet.payload);
            let id = decoder.u32()?;
            let handle = decoder.string()?.to_vec();
            let offset = decoder.u64()?;
            let chunk = decoder.string()?.to_vec();
            decoder.finish()?;
            self.write_lengths.push(chunk.len() as u32);
            let path = match self.handles.get(&handle) {
                Some(FakeHandle::Write(path) | FakeHandle::File(path)) => path.clone(),
                _ => {
                    return encode_status(
                        id,
                        &Status::new(StatusCode::Failure, b"handle".to_vec()),
                    );
                }
            };
            match self.nodes.get_mut(&path) {
                Some(FakeNode::File(data)) => {
                    let start = usize::try_from(offset).unwrap_or(usize::MAX);
                    let end = start.saturating_add(chunk.len());
                    if data.len() < end {
                        data.resize(end, 0);
                    }
                    data[start..end].copy_from_slice(&chunk);
                }
                _ => {
                    return encode_status(
                        id,
                        &Status::new(StatusCode::NoSuchFile, b"missing".to_vec()),
                    );
                }
            }
            self.events.push(format!("write:{}", chunk.len()));
            encode_status(id, &Status::ok())
        }

        fn handle_lstat(&mut self, packet: &Packet) -> Result<Packet> {
            let (id, path) = id_string(&packet.payload)?;
            match self.nodes.get(&path) {
                Some(node) => encode_attrs(id, &attrs_of(node)),
                None => encode_status(
                    id,
                    &Status::new(StatusCode::NoSuchFile, b"missing".to_vec()),
                ),
            }
        }

        fn handle_fstat(&mut self, packet: &Packet) -> Result<Packet> {
            let (id, handle) = id_string(&packet.payload)?;
            let path = match self.handles.get(&handle) {
                Some(FakeHandle::File(path) | FakeHandle::Write(path)) => path.clone(),
                Some(FakeHandle::Dir { path, .. }) => path.clone(),
                None => {
                    return encode_status(
                        id,
                        &Status::new(StatusCode::NoSuchFile, b"handle".to_vec()),
                    );
                }
            };
            match self.nodes.get(&path) {
                Some(node) => encode_attrs(id, &attrs_of(node)),
                None => encode_status(
                    id,
                    &Status::new(StatusCode::NoSuchFile, b"missing".to_vec()),
                ),
            }
        }

        fn handle_opendir(&mut self, packet: &Packet) -> Result<Packet> {
            let (id, path) = id_string(&packet.payload)?;
            if !matches!(self.nodes.get(&path), Some(FakeNode::Dir)) {
                return encode_status(
                    id,
                    &Status::new(StatusCode::NoSuchFile, b"missing".to_vec()),
                );
            }
            let handle = self.next_handle();
            self.handles
                .insert(handle.clone(), FakeHandle::Dir { path, sent: false });
            encode_handle(id, &Handle::new(handle))
        }

        fn handle_readdir(&mut self, packet: &Packet) -> Result<Packet> {
            let (id, handle) = id_string(&packet.payload)?;
            let path = match self.handles.get_mut(&handle) {
                Some(FakeHandle::Dir { path, sent }) => {
                    if *sent {
                        return encode_status(id, &Status::eof());
                    }
                    *sent = true;
                    path.clone()
                }
                _ => {
                    return encode_status(
                        id,
                        &Status::new(StatusCode::Failure, b"handle".to_vec()),
                    );
                }
            };
            let names = self.children(&path);
            let mut entries = Vec::with_capacity(names.len());
            for name in names {
                let child = join_child(&path, &name);
                let attrs = self.nodes.get(&child).map(attrs_of).unwrap_or_default();
                entries.push(NameEntry {
                    name,
                    long_name: Vec::new(),
                    attrs,
                });
            }
            encode_name(id, &entries)
        }

        fn handle_remove(&mut self, packet: &Packet) -> Result<Packet> {
            let (id, path) = id_string(&packet.payload)?;
            if !self.nodes.contains_key(&path) {
                return encode_status(
                    id,
                    &Status::new(StatusCode::NoSuchFile, b"missing".to_vec()),
                );
            }
            if matches!(self.nodes.get(&path), Some(FakeNode::Dir)) {
                return encode_status(
                    id,
                    &Status::new(StatusCode::Failure, b"not a file".to_vec()),
                );
            }
            self.nodes.remove(&path);
            self.events.push(format!("remove:{}", lossy(&path)));
            encode_status(id, &Status::ok())
        }

        fn handle_rmdir(&mut self, packet: &Packet) -> Result<Packet> {
            let (id, path) = id_string(&packet.payload)?;
            if !self.nodes.contains_key(&path) {
                return encode_status(
                    id,
                    &Status::new(StatusCode::NoSuchFile, b"missing".to_vec()),
                );
            }
            if !matches!(self.nodes.get(&path), Some(FakeNode::Dir)) {
                return encode_status(
                    id,
                    &Status::new(StatusCode::Failure, b"not a folder".to_vec()),
                );
            }
            self.nodes.remove(&path);
            self.events.push(format!("rmdir:{}", lossy(&path)));
            encode_status(id, &Status::ok())
        }

        fn handle_mkdir(&mut self, packet: &Packet) -> Result<Packet> {
            let mut decoder = Decoder::new(&packet.payload);
            let id = decoder.u32()?;
            let path = decoder.string()?.to_vec();
            let _attrs = decoder.attrs()?;
            decoder.finish()?;
            if self.nodes.contains_key(&path) {
                return encode_status(id, &Status::new(StatusCode::Failure, b"exists".to_vec()));
            }
            self.ensure_parent_dirs(&path);
            self.nodes.insert(path.clone(), FakeNode::Dir);
            self.events.push(format!("mkdir:{}", lossy(&path)));
            encode_status(id, &Status::ok())
        }

        fn handle_rename(&mut self, packet: &Packet) -> Result<Packet> {
            let mut decoder = Decoder::new(&packet.payload);
            let id = decoder.u32()?;
            let old = decoder.string()?.to_vec();
            let new = decoder.string()?.to_vec();
            decoder.finish()?;
            self.events
                .push(format!("rename:{}->{}", lossy(&old), lossy(&new)));
            if self.rename_nodes(&old, &new) {
                return encode_status(id, &Status::ok());
            }
            encode_status(
                id,
                &Status::new(StatusCode::NoSuchFile, b"missing".to_vec()),
            )
        }

        fn handle_readlink(&mut self, packet: &Packet) -> Result<Packet> {
            let (id, path) = id_string(&packet.payload)?;
            let target = match self.nodes.get(&path) {
                Some(FakeNode::Symlink(target)) => target.clone(),
                Some(_) => {
                    return encode_status(
                        id,
                        &Status::new(StatusCode::Failure, b"not a link".to_vec()),
                    );
                }
                None => {
                    return encode_status(
                        id,
                        &Status::new(StatusCode::NoSuchFile, b"missing".to_vec()),
                    );
                }
            };
            let attrs = self.nodes.get(&path).map(attrs_of).unwrap_or_default();
            encode_name(
                id,
                &[NameEntry {
                    name: target,
                    long_name: Vec::new(),
                    attrs,
                }],
            )
        }
    }

    /// One attached fake SSH session and its server.
    struct FakeSession {
        pool: Arc<SshPool>,
        session: SshSession,
        server: Option<FakeServer>,
    }

    impl FakeSession {
        fn attach(
            pool: Arc<SshPool>,
            session: SshSession,
            destination: &str,
            state: Arc<Mutex<FakeSftp>>,
        ) -> Self {
            let mut server = FakeServer::start(move |packet| {
                state
                    .lock()
                    .unwrap_or_else(|error| error.into_inner())
                    .handle(packet)
            });
            let client = server.take_client();
            pool.attach_io(
                session,
                destination,
                Box::new(client),
                Arc::new(TestControl),
            )
            .expect("the fake session attaches");
            Self {
                pool,
                session,
                server: Some(server),
            }
        }

        fn close(&mut self) {
            self.pool.close(self.session);
            if let Some(server) = self.server.take() {
                let _ = server.finish();
            }
        }
    }

    impl Drop for FakeSession {
        fn drop(&mut self) {
            self.close();
        }
    }

    fn id_string(payload: &[u8]) -> Result<(u32, Vec<u8>)> {
        let mut decoder = Decoder::new(payload);
        let id = decoder.u32()?;
        let value = decoder.string()?.to_vec();
        decoder.finish()?;
        Ok((id, value))
    }

    fn join_child(parent: &[u8], name: &[u8]) -> Vec<u8> {
        let mut path = parent.to_vec();
        if path != b"/" {
            path.push(b'/');
        }
        path.extend_from_slice(name);
        path
    }

    fn child_prefix(path: &[u8]) -> Vec<u8> {
        let mut prefix = path.to_vec();
        prefix.push(b'/');
        prefix
    }

    fn attrs_of(node: &FakeNode) -> Attrs {
        let (size, perms) = match node {
            FakeNode::File(data) => (data.len() as u64, 0o100644),
            FakeNode::Dir => (0, 0o040755),
            FakeNode::Symlink(target) => (target.len() as u64, 0o120777),
        };
        Attrs {
            size: Some(size),
            uid: Some(1000),
            gid: Some(1001),
            perms: Some(perms),
            atime: Some(0),
            mtime: Some(0),
            extended: Vec::new(),
        }
    }

    fn lossy(bytes: &[u8]) -> String {
        String::from_utf8_lossy(bytes).into_owned()
    }

    fn ssh_at(session: SshSession, path: &[u8]) -> Location {
        Location::from_parts(
            Scheme::Ssh {
                destination: DEST.to_string(),
                session,
            },
            PathBuf::from(OsString::from_vec(path.to_vec())),
        )
    }

    fn router_with_pool(pool: Arc<SshPool>) -> Router {
        Router {
            local: Local::new(),
            archive: ArchiveStorage,
            ssh: SshStorage::new(pool),
            elevated: None,
            use_elevated: false,
        }
    }

    fn test_pool() -> (Arc<SshPool>, Router) {
        let pool = Arc::new(SshPool::with_program("ssh"));
        let router = router_with_pool(Arc::clone(&pool));
        (pool, router)
    }

    fn progress_log() -> (Progress, Arc<Mutex<Vec<ProgressMsg>>>) {
        let log = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&log);
        let watch = Progress::new(move |message| {
            sink.lock()
                .unwrap_or_else(|error| error.into_inner())
                .push(message);
        });
        (watch, log)
    }

    fn logged(log: &Arc<Mutex<Vec<ProgressMsg>>>) -> Vec<ProgressMsg> {
        log.lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone()
    }

    fn fake_data(state: &Arc<Mutex<FakeSftp>>, path: &[u8]) -> Vec<u8> {
        let guard = state.lock().unwrap_or_else(|error| error.into_inner());
        match guard.nodes.get(path) {
            Some(FakeNode::File(data)) => data.clone(),
            _ => panic!("the fake file {} is missing", lossy(path)),
        }
    }

    fn fake_has(state: &Arc<Mutex<FakeSftp>>, path: &[u8]) -> bool {
        state
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .nodes
            .contains_key(path)
    }

    fn fake_reads(state: &Arc<Mutex<FakeSftp>>) -> Vec<u32> {
        state
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .read_lengths
            .clone()
    }

    fn fake_writes(state: &Arc<Mutex<FakeSftp>>) -> Vec<u32> {
        state
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .write_lengths
            .clone()
    }

    fn fake_copy_data(state: &Arc<Mutex<FakeSftp>>) -> (usize, Vec<u64>) {
        let guard = state.lock().unwrap_or_else(|error| error.into_inner());
        (guard.copy_data_calls, guard.copy_data_lengths.clone())
    }

    fn fake_events(state: &Arc<Mutex<FakeSftp>>) -> Vec<String> {
        state
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .events
            .clone()
    }

    #[test]
    fn transfer_local_to_ssh_streams_bounded_chunks_and_reports_progress() {
        let dir = tempdir().unwrap();
        let source = Location::new_local(dir.path().join("source.bin"));
        let data = b"0123456789";
        std::fs::write(&source.path, data).unwrap();
        let state = Arc::new(Mutex::new(FakeSftp::new()));
        {
            let mut fake = state.lock().unwrap_or_else(|error| error.into_inner());
            fake.with_small_limits();
            fake.dir(b"/srv");
        }
        let (pool, router) = test_pool();
        let _session = FakeSession::attach(Arc::clone(&pool), SESSION, DEST, Arc::clone(&state));
        let target = ssh_at(SESSION, b"/srv/copy.bin");
        let (watch, log) = progress_log();

        router
            .copy(&source, &target, watch, &CancelToken::new())
            .expect("the local to ssh copy runs");

        assert_eq!(fake_data(&state, b"/srv/copy.bin").as_slice(), data);
        assert_eq!(fake_writes(&state), vec![4, 4, 2]);
        assert_eq!(
            logged(&log),
            vec![
                ProgressMsg::Bytes(4),
                ProgressMsg::Bytes(8),
                ProgressMsg::Bytes(10),
                ProgressMsg::Done,
            ]
        );
    }

    #[test]
    fn transfer_ssh_to_local_streams_chunks_and_reports_progress() {
        let dir = tempdir().unwrap();
        let state = Arc::new(Mutex::new(FakeSftp::new()));
        {
            let mut fake = state.lock().unwrap_or_else(|error| error.into_inner());
            fake.with_small_limits();
            fake.file(b"/srv/source.bin", b"0123456789");
        }
        let (pool, router) = test_pool();
        let _session = FakeSession::attach(Arc::clone(&pool), SESSION, DEST, Arc::clone(&state));
        let source = ssh_at(SESSION, b"/srv/source.bin");
        let target = Location::new_local(dir.path().join("copy.bin"));
        let (watch, log) = progress_log();

        router
            .copy(&source, &target, watch, &CancelToken::new())
            .expect("the ssh to local copy runs");

        assert_eq!(std::fs::read(&target.path).unwrap(), b"0123456789");
        assert_eq!(fake_reads(&state), vec![4, 4, 2]);
        assert!(fake_writes(&state).is_empty());
        assert_eq!(
            logged(&log),
            vec![
                ProgressMsg::Bytes(4),
                ProgressMsg::Bytes(8),
                ProgressMsg::Bytes(10),
                ProgressMsg::Done,
            ]
        );
    }

    #[test]
    fn transfer_ssh_to_ssh_in_one_session_uses_copy_data() {
        let state = Arc::new(Mutex::new(FakeSftp::new()));
        {
            let mut fake = state.lock().unwrap_or_else(|error| error.into_inner());
            fake.with_small_limits();
            fake.advertise(Extension::CopyData);
            fake.file(b"/srv/source.bin", b"0123456789");
        }
        let (pool, router) = test_pool();
        let _session = FakeSession::attach(Arc::clone(&pool), SESSION, DEST, Arc::clone(&state));
        let from = ssh_at(SESSION, b"/srv/source.bin");
        let to = ssh_at(SESSION, b"/srv/target.bin");
        let (watch, log) = progress_log();

        router
            .copy(&from, &to, watch, &CancelToken::new())
            .expect("the same-session copy runs");

        assert_eq!(
            fake_data(&state, b"/srv/target.bin").as_slice(),
            b"0123456789"
        );
        assert_eq!(
            fake_data(&state, b"/srv/source.bin").as_slice(),
            b"0123456789"
        );
        let (calls, lengths) = fake_copy_data(&state);
        assert_eq!(calls, 3);
        assert_eq!(lengths, vec![4, 4, 2]);
        assert!(fake_reads(&state).is_empty());
        assert!(fake_writes(&state).is_empty());
        assert_eq!(
            logged(&log),
            vec![
                ProgressMsg::Bytes(4),
                ProgressMsg::Bytes(8),
                ProgressMsg::Bytes(10),
                ProgressMsg::Done,
            ]
        );
    }

    #[test]
    fn transfer_two_tabs_on_one_host_stream_between_sessions() {
        let state_one = Arc::new(Mutex::new(FakeSftp::new()));
        let state_two = Arc::new(Mutex::new(FakeSftp::new()));
        for state in [&state_one, &state_two] {
            let mut fake = state.lock().unwrap_or_else(|error| error.into_inner());
            fake.with_small_limits();
            fake.advertise(Extension::CopyData);
        }
        {
            let mut fake = state_one.lock().unwrap_or_else(|error| error.into_inner());
            fake.file(b"/srv/source.bin", b"0123456789");
        }
        {
            let mut fake = state_two.lock().unwrap_or_else(|error| error.into_inner());
            fake.dir(b"/srv");
        }
        let (pool, router) = test_pool();
        let _one = FakeSession::attach(Arc::clone(&pool), SESSION, DEST, Arc::clone(&state_one));
        let _two =
            FakeSession::attach(Arc::clone(&pool), SESSION_TWO, DEST, Arc::clone(&state_two));
        let from = ssh_at(SESSION, b"/srv/source.bin");
        let to = ssh_at(SESSION_TWO, b"/srv/target.bin");
        let (watch, log) = progress_log();

        router
            .copy(&from, &to, watch, &CancelToken::new())
            .expect("the cross-session copy runs");

        assert_eq!(
            fake_data(&state_two, b"/srv/target.bin").as_slice(),
            b"0123456789"
        );
        assert_eq!(
            fake_data(&state_one, b"/srv/source.bin").as_slice(),
            b"0123456789"
        );
        let (one_calls, one_lengths) = fake_copy_data(&state_one);
        let (two_calls, two_lengths) = fake_copy_data(&state_two);
        assert_eq!(one_calls, 0, "the source session uses no copy-data");
        assert_eq!(two_calls, 0, "the target session uses no copy-data");
        assert!(one_lengths.is_empty());
        assert!(two_lengths.is_empty());
        assert_eq!(fake_reads(&state_one), vec![4, 4, 2]);
        assert_eq!(fake_writes(&state_two), vec![4, 4, 2]);
        assert!(
            fake_writes(&state_one).is_empty(),
            "the source session gets no write"
        );
        assert!(
            fake_reads(&state_two).is_empty(),
            "the target session gets no read"
        );
        assert_eq!(
            logged(&log),
            vec![
                ProgressMsg::Bytes(4),
                ProgressMsg::Bytes(8),
                ProgressMsg::Bytes(10),
                ProgressMsg::Done,
            ]
        );
    }

    #[test]
    fn transfer_two_tabs_rename_streams_without_posix_rename() {
        let state_one = Arc::new(Mutex::new(FakeSftp::new()));
        let state_two = Arc::new(Mutex::new(FakeSftp::new()));
        for state in [&state_one, &state_two] {
            let mut fake = state.lock().unwrap_or_else(|error| error.into_inner());
            fake.with_small_limits();
            fake.advertise(Extension::CopyData);
            fake.advertise(Extension::PosixRename);
        }
        {
            let mut fake = state_one.lock().unwrap_or_else(|error| error.into_inner());
            fake.file(b"/srv/source.bin", b"0123456789");
        }
        {
            let mut fake = state_two.lock().unwrap_or_else(|error| error.into_inner());
            fake.dir(b"/srv");
        }
        let (pool, router) = test_pool();
        let _one = FakeSession::attach(Arc::clone(&pool), SESSION, DEST, Arc::clone(&state_one));
        let _two =
            FakeSession::attach(Arc::clone(&pool), SESSION_TWO, DEST, Arc::clone(&state_two));
        let from = ssh_at(SESSION, b"/srv/source.bin");
        let to = ssh_at(SESSION_TWO, b"/srv/moved.bin");

        router
            .rename(&from, &to)
            .expect("the cross-session rename runs");

        assert_eq!(
            fake_data(&state_two, b"/srv/moved.bin").as_slice(),
            b"0123456789"
        );
        assert!(
            !fake_has(&state_one, b"/srv/source.bin"),
            "the source removes after the stream"
        );
        let (one_calls, _) = fake_copy_data(&state_one);
        let (two_calls, _) = fake_copy_data(&state_two);
        assert_eq!(one_calls, 0);
        assert_eq!(two_calls, 0);
        assert!(
            !fake_events(&state_one)
                .iter()
                .any(|event| event.starts_with("posix-rename")),
            "the source session runs no posix rename"
        );
        assert!(
            !fake_events(&state_two)
                .iter()
                .any(|event| event.starts_with("posix-rename")),
            "the target session runs no posix rename"
        );
        assert_eq!(fake_reads(&state_one), vec![4, 4, 2]);
        assert_eq!(fake_writes(&state_two), vec![4, 4, 2]);
    }

    #[test]
    fn transfer_one_session_rename_uses_posix_rename() {
        let state = Arc::new(Mutex::new(FakeSftp::new()));
        {
            let mut fake = state.lock().unwrap_or_else(|error| error.into_inner());
            fake.advertise(Extension::PosixRename);
            fake.file(b"/srv/source.bin", b"payload");
        }
        let (pool, router) = test_pool();
        let _session = FakeSession::attach(Arc::clone(&pool), SESSION, DEST, Arc::clone(&state));
        let from = ssh_at(SESSION, b"/srv/source.bin");
        let to = ssh_at(SESSION, b"/srv/target.bin");

        router
            .rename(&from, &to)
            .expect("the same-session rename runs");

        assert_eq!(fake_data(&state, b"/srv/target.bin").as_slice(), b"payload");
        assert!(!fake_has(&state, b"/srv/source.bin"));
        assert!(
            fake_events(&state)
                .iter()
                .any(|event| event == "posix-rename:/srv/source.bin->/srv/target.bin")
        );
    }

    #[test]
    fn transfer_ssh_copy_without_copy_data_falls_back_to_chunks() {
        let state = Arc::new(Mutex::new(FakeSftp::new()));
        {
            let mut fake = state.lock().unwrap_or_else(|error| error.into_inner());
            fake.with_small_limits();
            fake.file(b"/srv/source.bin", b"0123456789");
        }
        let (pool, router) = test_pool();
        let _session = FakeSession::attach(Arc::clone(&pool), SESSION, DEST, Arc::clone(&state));
        let from = ssh_at(SESSION, b"/srv/source.bin");
        let to = ssh_at(SESSION, b"/srv/target.bin");
        let (watch, log) = progress_log();

        router
            .copy(&from, &to, watch, &CancelToken::new())
            .expect("the fallback copy runs");

        assert_eq!(
            fake_data(&state, b"/srv/target.bin").as_slice(),
            b"0123456789"
        );
        assert_eq!(fake_reads(&state), vec![4, 4, 2]);
        assert_eq!(fake_writes(&state), vec![4, 4, 2]);
        let (calls, lengths) = fake_copy_data(&state);
        assert_eq!(calls, 0);
        assert!(lengths.is_empty());
        assert!(
            !fake_events(&state)
                .iter()
                .any(|event| event.starts_with("copy-data"))
        );
        assert_eq!(
            logged(&log),
            vec![
                ProgressMsg::Bytes(4),
                ProgressMsg::Bytes(8),
                ProgressMsg::Bytes(10),
                ProgressMsg::Done,
            ]
        );
    }

    #[test]
    fn transfer_local_directory_to_ssh_copies_nested_children() {
        let dir = tempdir().unwrap();
        let root = dir.path().join("tree");
        std::fs::create_dir_all(root.join("inner")).unwrap();
        std::fs::write(root.join("a.txt"), b"hello").unwrap();
        std::fs::write(root.join("inner/b.txt"), b"world!").unwrap();
        let source = Location::new_local(&root);
        let state = Arc::new(Mutex::new(FakeSftp::new()));
        {
            let mut fake = state.lock().unwrap_or_else(|error| error.into_inner());
            fake.with_small_limits();
            fake.dir(b"/srv");
        }
        let (pool, router) = test_pool();
        let _session = FakeSession::attach(Arc::clone(&pool), SESSION, DEST, Arc::clone(&state));
        let target = ssh_at(SESSION, b"/srv/copy");
        let (watch, log) = progress_log();

        router
            .copy(&source, &target, watch, &CancelToken::new())
            .expect("the directory copy runs");

        assert!(fake_has(&state, b"/srv/copy"));
        assert_eq!(fake_data(&state, b"/srv/copy/a.txt").as_slice(), b"hello");
        assert_eq!(
            fake_data(&state, b"/srv/copy/inner/b.txt").as_slice(),
            b"world!"
        );
        let seen = logged(&log);
        assert_eq!(seen.last(), Some(&ProgressMsg::Done));
        assert_eq!(
            seen.iter()
                .filter(|message| **message == ProgressMsg::Done)
                .count(),
            1,
            "one done closes the copy"
        );
        assert!(seen.contains(&ProgressMsg::Bytes(5)));
        assert!(seen.contains(&ProgressMsg::Bytes(6)));
        assert!(
            !fake_events(&state)
                .iter()
                .any(|event| event.starts_with("remove:"))
        );
    }

    #[test]
    fn transfer_refuses_a_remote_symlink_without_a_target() {
        let dir = tempdir().unwrap();
        let state = Arc::new(Mutex::new(FakeSftp::new()));
        {
            let mut fake = state.lock().unwrap_or_else(|error| error.into_inner());
            fake.file(b"/srv/file", b"data");
            fake.symlink(b"/srv/link", b"/srv/file");
        }
        let (pool, router) = test_pool();
        let _session = FakeSession::attach(Arc::clone(&pool), SESSION, DEST, Arc::clone(&state));
        let source = ssh_at(SESSION, b"/srv/link");
        let target = Location::new_local(dir.path().join("link"));

        let error = router
            .copy(&source, &target, Progress::none(), &CancelToken::new())
            .expect_err("the symlink refuses");

        assert_eq!(error.kind, ErrorKind::NotSupported);
        assert!(error.message.contains("symlink"));
        assert!(!target.path.exists());
    }

    #[test]
    fn transfer_refuses_a_local_symlink_child_and_removes_the_partial_target() {
        let dir = tempdir().unwrap();
        let root = dir.path().join("tree");
        std::fs::create_dir(&root).unwrap();
        std::fs::write(root.join("a.txt"), b"hello").unwrap();
        std::os::unix::fs::symlink(root.join("a.txt"), root.join("link")).unwrap();
        let source = Location::new_local(&root);
        let state = Arc::new(Mutex::new(FakeSftp::new()));
        {
            let mut fake = state.lock().unwrap_or_else(|error| error.into_inner());
            fake.with_small_limits();
            fake.dir(b"/srv");
        }
        let (pool, router) = test_pool();
        let _session = FakeSession::attach(Arc::clone(&pool), SESSION, DEST, Arc::clone(&state));
        let target = ssh_at(SESSION, b"/srv/copy");

        let error = router
            .copy(&source, &target, Progress::none(), &CancelToken::new())
            .expect_err("the symlink child refuses");

        assert_eq!(error.kind, ErrorKind::NotSupported);
        assert!(
            !fake_has(&state, b"/srv/copy"),
            "the partial target folder removes"
        );
        assert!(!fake_has(&state, b"/srv/copy/a.txt"));
    }

    #[test]
    fn transfer_cancel_stops_local_to_ssh_and_removes_the_partial_target() {
        let dir = tempdir().unwrap();
        let source = Location::new_local(dir.path().join("source.bin"));
        std::fs::write(&source.path, b"0123456789").unwrap();
        let state = Arc::new(Mutex::new(FakeSftp::new()));
        {
            let mut fake = state.lock().unwrap_or_else(|error| error.into_inner());
            fake.with_small_limits();
            fake.dir(b"/srv");
        }
        let (pool, router) = test_pool();
        let _session = FakeSession::attach(Arc::clone(&pool), SESSION, DEST, Arc::clone(&state));
        let target = ssh_at(SESSION, b"/srv/copy.bin");
        let token = CancelToken::new();
        let trigger = token.clone();
        let log = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&log);
        let watch = Progress::new(move |message| {
            sink.lock()
                .unwrap_or_else(|error| error.into_inner())
                .push(message.clone());
            if matches!(message, ProgressMsg::Bytes(_)) {
                trigger.cancel();
            }
        });

        let error = router
            .copy(&source, &target, watch, &token)
            .expect_err("the cancel stops the copy");

        assert_eq!(error.kind, ErrorKind::Cancelled);
        assert!(
            !fake_has(&state, b"/srv/copy.bin"),
            "the partial target removes"
        );
        assert_eq!(fake_writes(&state), vec![4]);
        assert_eq!(logged(&log), vec![ProgressMsg::Bytes(4)]);
    }

    #[test]
    fn transfer_cancel_stops_ssh_to_local_and_removes_the_partial_target() {
        let dir = tempdir().unwrap();
        let state = Arc::new(Mutex::new(FakeSftp::new()));
        {
            let mut fake = state.lock().unwrap_or_else(|error| error.into_inner());
            fake.with_small_limits();
            fake.file(b"/srv/source.bin", b"0123456789");
        }
        let (pool, router) = test_pool();
        let _session = FakeSession::attach(Arc::clone(&pool), SESSION, DEST, Arc::clone(&state));
        let source = ssh_at(SESSION, b"/srv/source.bin");
        let target = Location::new_local(dir.path().join("copy.bin"));
        let token = CancelToken::new();
        let trigger = token.clone();
        let log = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&log);
        let watch = Progress::new(move |message| {
            sink.lock()
                .unwrap_or_else(|error| error.into_inner())
                .push(message.clone());
            if matches!(message, ProgressMsg::Bytes(_)) {
                trigger.cancel();
            }
        });

        let error = router
            .copy(&source, &target, watch, &token)
            .expect_err("the cancel stops the copy");

        assert_eq!(error.kind, ErrorKind::Cancelled);
        assert!(!target.path.exists(), "the partial local target removes");
        assert_eq!(fake_reads(&state), vec![4]);
        assert_eq!(logged(&log), vec![ProgressMsg::Bytes(4)]);
        assert_eq!(
            fake_data(&state, b"/srv/source.bin").as_slice(),
            b"0123456789"
        );
    }

    #[test]
    fn transfer_router_write_stream_forwards_cancel_to_ssh() {
        let state = Arc::new(Mutex::new(FakeSftp::new()));
        {
            let mut fake = state.lock().unwrap_or_else(|error| error.into_inner());
            fake.with_small_limits();
            fake.dir(b"/srv");
        }
        let (pool, router) = test_pool();
        let _session = FakeSession::attach(Arc::clone(&pool), SESSION, DEST, Arc::clone(&state));
        let at = ssh_at(SESSION, b"/srv/out.bin");
        let token = CancelToken::new();
        token.cancel();
        let mut reader = std::io::Cursor::new(b"payload".as_slice());

        let error = router
            .write_stream(&at, &mut reader, Some(7), Progress::none(), &token)
            .expect_err("the cancelled stream stops");

        assert_eq!(error.kind, ErrorKind::Cancelled);
        assert!(!fake_has(&state, b"/srv/out.bin"));
        assert!(fake_writes(&state).is_empty());
    }

    #[test]
    fn transfer_router_closes_and_reconnects_ssh_sessions() {
        let pool = Arc::new(SshPool::with_program("/nonexistent/bower-ssh"));
        let router = router_with_pool(Arc::clone(&pool));
        let state = Arc::new(Mutex::new(FakeSftp::new()));
        let closed =
            FakeSession::attach(Arc::clone(&pool), SshSession(7), DEST, Arc::clone(&state));
        assert!(pool.state(SshSession(7)).is_some());
        router.close_ssh(SshSession(7));
        assert!(
            pool.state(SshSession(7)).is_none(),
            "close reaches the session pool"
        );
        drop(closed);

        let reconnected =
            FakeSession::attach(Arc::clone(&pool), SshSession(8), DEST, Arc::clone(&state));
        assert!(pool.state(SshSession(8)).is_some());
        router.reconnect_ssh(SshSession(8));
        assert!(
            pool.state(SshSession(8)).is_none(),
            "reconnect reaches the session pool"
        );
        drop(reconnected);
    }

    #[test]
    fn transfer_elevated_router_forwards_cancel_and_session_calls() {
        let dir = tempdir().unwrap();
        let base = Arc::new(Marker::new());
        let base_storage: Arc<dyn Storage> = base.clone();
        let wrapper = ElevatedRouter::new(base_storage, Arc::new(Marker::new()));
        let from = Location::new_local(dir.path().join("from"));
        let to = Location::new_local(dir.path().join("to"));
        let token = CancelToken::new();
        token.cancel();
        wrapper
            .copy(&from, &to, Progress::none(), &token)
            .expect("the fake copy runs");
        let mut reader = std::io::Cursor::new(b"payload".as_slice());
        wrapper
            .write_stream(&to, &mut reader, Some(7), Progress::none(), &token)
            .expect("the fake stream runs");
        assert_eq!(base.copies(), vec![true], "copy gets the cancel token");
        assert_eq!(
            base.streams(),
            vec![true],
            "write_stream gets the cancel token"
        );
        wrapper.close_ssh(SshSession(21));
        wrapper.reconnect_ssh(SshSession(22));
        assert_eq!(base.closed(), vec![SshSession(21)]);
        assert_eq!(base.reconnects(), vec![SshSession(22)]);
    }
}
