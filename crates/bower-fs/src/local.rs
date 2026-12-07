use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::ops::Range;
use std::os::unix::fs::{FileTypeExt, MetadataExt, PermissionsExt};
use std::sync::Arc;

use bower_shared::{BowerError, Entry, ErrorKind, Kind, Listing, Location, Perms, Result, Scheme};

use crate::storage::{BoxReader, Mount, Progress, Storage, WatchSink, WatcherHandle};

/// The entry cap of one directory read.
pub const READ_CAP: usize = 100_000;

/// The local file system.
#[derive(Clone, Debug, Default)]
pub struct Local;

impl Local {
    pub fn new() -> Self {
        Self
    }
}

impl Storage for Local {
    fn scheme(&self) -> Scheme {
        Scheme::Local
    }

    fn read_dir(&self, at: &Location) -> Result<Listing> {
        let read = match fs::read_dir(&at.path) {
            Ok(read) => read,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Err(fail(at, error));
            }
            Err(_) => return Ok(Listing::unreadable(at.clone(), 0)),
        };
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
        let link_to = if meta.file_type().is_symlink() {
            fs::read_link(&at.path)
                .ok()
                .map(|target| Location::new_local(at.path.join(target)))
        } else {
            None
        };
        Ok(Entry {
            hidden: name.as_encoded_bytes().first() == Some(&b'.'),
            name,
            kind: kind_of(&meta),
            size: meta.len(),
            modified: meta.modified().ok(),
            perms: Some(Perms::new(meta.permissions().mode() & 0o7777)),
            link_to,
        })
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
        Err(later(at, "the trash call lands in W4-T3"))
    }

    fn rename(&self, from: &Location, to: &Location) -> Result<()> {
        fs::rename(&from.path, &to.path).map_err(|error| fail(from, error))
    }

    fn copy(&self, from: &Location, to: &Location, watch: Progress) -> Result<()> {
        let mut source = fs::File::open(&from.path).map_err(|error| fail(from, error))?;
        let mut target = fs::File::create(&to.path).map_err(|error| fail(to, error))?;
        let mut chunk = vec![0u8; 1024 * 1024];
        let mut done = 0u64;
        loop {
            let read = source.read(&mut chunk).map_err(|error| fail(from, error))?;
            if read == 0 {
                break;
            }
            std::io::Write::write_all(&mut target, &chunk[..read])
                .map_err(|error| fail(to, error))?;
            done += read as u64;
            watch.send(crate::storage::ProgressMsg::Bytes(done));
        }
        watch.send(crate::storage::ProgressMsg::Done);
        Ok(())
    }

    fn symlink(&self, target: &Location, at: &Location) -> Result<()> {
        std::os::unix::fs::symlink(&target.path, &at.path).map_err(|error| fail(at, error))
    }

    fn hard_link(&self, from: &Location, to: &Location) -> Result<()> {
        fs::hard_link(&from.path, &to.path).map_err(|error| fail(from, error))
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
    let link_to = if meta.file_type().is_symlink() {
        fs::read_link(row.path())
            .ok()
            .map(|target| Location::new_local(at.path.join(target)))
    } else {
        None
    };
    Some(Entry {
        hidden: name.as_encoded_bytes().first() == Some(&b'.'),
        name,
        kind: kind_of(&meta),
        size: meta.len(),
        modified: meta.modified().ok(),
        perms: Some(Perms::new(meta.mode() & 0o7777)),
        link_to,
    })
}
