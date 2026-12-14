//! The storage router (R-122, A-25, D-134).
//!
//! One `Storage` serves the app. A call goes to the backend that holds the
//! scheme of its `Location`, and the router holds no scheme of its own
//! (D-134).

use std::io::Read;
use std::ops::Range;
use std::time::SystemTime;

use bower_shared::{BowerError, Entry, ErrorKind, Kind, Listing, Location, Result, Scheme};

use crate::archive::ArchiveStorage;
use crate::local::Local;
use crate::storage::{
    BoxReader, Mount, Progress, ProgressMsg, Storage, TrashItem, WatchSink, WatcherHandle,
};

/// The router over the backends (D-134, A-25).
pub struct Router {
    local: Local,
    archive: ArchiveStorage,
    /// The root-mode backend (R-103, R-104).
    ///
    /// W7 fills this slot with the elevated backend, so the router type
    /// changes no more (D-134).
    #[allow(dead_code)]
    elevated: Option<Box<dyn Storage>>,
}

impl Router {
    pub fn new() -> Self {
        Self {
            local: Local::new(),
            archive: ArchiveStorage,
            elevated: None,
        }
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
}

impl Default for Router {
    fn default() -> Self {
        Self::new()
    }
}

impl Storage for Router {
    fn read_dir(&self, at: &Location) -> Result<Listing> {
        self.backend(&at.scheme)?.read_dir(at)
    }

    fn stat(&self, at: &Location) -> Result<Entry> {
        self.backend(&at.scheme)?.stat(at)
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
        self.copy(from, to, Progress::none())?;
        self.backend(&from.scheme)?.remove(from)
    }

    fn copy(&self, from: &Location, to: &Location, watch: Progress) -> Result<()> {
        if from.scheme == to.scheme {
            return self.backend(&from.scheme)?.copy(from, to, watch);
        }
        stream_copy(self, from, to, &watch)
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

    fn set_times(
        &self,
        at: &Location,
        atime: Option<SystemTime>,
        mtime: Option<SystemTime>,
    ) -> Result<()> {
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

/// Copy one entry across two schemes (A-25).
///
/// The storage trait writes one buffer, so the copy holds the whole entry.
/// The plan builder copies files, so a folder answers an error.
fn stream_copy(router: &Router, from: &Location, to: &Location, watch: &Progress) -> Result<()> {
    let source = router.backend(&from.scheme)?;
    let entry = source.stat(from)?;
    if entry.kind == Kind::Dir {
        return Err(BowerError::at(
            ErrorKind::NotSupported,
            "the router copies files only",
            from.clone(),
        ));
    }
    let mut reader = source.read(from, 0..entry.size)?;
    let mut bytes = Vec::new();
    reader
        .read_to_end(&mut bytes)
        .map_err(|error| BowerError::at(ErrorKind::Io, error.to_string(), from.clone()))?;
    router.backend(&to.scheme)?.write(to, &bytes)?;
    watch.send(ProgressMsg::Bytes(bytes.len() as u64));
    watch.send(ProgressMsg::Done);
    Ok(())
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
        router.copy(&from, &to, Progress::none()).unwrap();
        assert_eq!(std::fs::read(&to.path).unwrap(), SECOND);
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
        Router::new().copy(&from, &to, watch).unwrap();
        let seen = seen.lock().unwrap().clone();
        assert!(matches!(seen.last(), Some(ProgressMsg::Done)));
        assert!(seen.contains(&ProgressMsg::Bytes(FIRST.len() as u64)));
    }

    #[test]
    fn a_scheme_with_no_backend_answers_an_error() {
        let router = Router::new();
        let at = Location::from_parts(
            Scheme::Ssh {
                alias: "box".into(),
            },
            PathBuf::from("/x"),
        );
        let error = router.read_dir(&at).unwrap_err();
        assert_eq!(error.kind, ErrorKind::NotSupported);
    }
}
