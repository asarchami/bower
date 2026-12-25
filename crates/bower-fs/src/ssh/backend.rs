//! The SSH storage backend over the session pool (design section 3, D-9).
//!
//! Names and paths stay as raw bytes. A symlink target resolves against the
//! remote parent. Reads use the negotiated packet and read limits.

use std::collections::HashMap;
use std::ffi::OsString;
use std::io::{self, Read};
use std::ops::Range;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use bower_shared::{
    BowerError, CancelToken, Entry, ErrorKind, Kind, Listing, Location, OwnerNames, Perms, Result,
    Scheme, SshSession,
};

use super::extensions::{Extension, Extensions, HomeProbe, Limits, probe_home};
use super::pool::{Priority, SshPool};
use super::protocol::{
    Attrs, Decoder, Encoder, Handle, Packet, PacketType, SSH_FXF_CREAT, SSH_FXF_EXCL, SSH_FXF_READ,
    SSH_FXF_TRUNC, SSH_FXF_WRITE, Status, StatusCode, decode_attrs, decode_data,
    decode_extended_reply, decode_handle, decode_name, decode_status, encode_extended_request,
    encode_realpath_request,
};
use crate::storage::{BoxReader, Mount, Progress, ProgressMsg, Storage, WatchSink, WatcherHandle};

/// The refusal text of one remote trash call (R-10, D-5).
pub const REMOTE_TRASH: &str =
    "the trash refuses a remote entry; use the permanent Delete command file:delete";

/// The size of one statvfs reply payload in bytes.
const STATVFS_BYTES: usize = 88;

/// The write packet overhead in bytes: type, id, handle length, offset, and
/// data length.
const WRITE_REQUEST_OVERHEAD: usize = 21;

/// The refusal of a hard link without the hardlink extension (A-9).
const HARDLINK_UNSUPPORTED: &str =
    "the server does not offer hardlink@openssh.com, so the hard link is refused";

/// The refusal of a symlink metadata change without lsetstat (A-9).
const LSETSTAT_UNSUPPORTED: &str =
    "the server does not offer lsetstat@openssh.com, so the symlink metadata change is refused";

/// The SSH file backend over one connection pool (design section 3).
#[derive(Clone)]
pub struct SshStorage {
    pool: Arc<SshPool>,
}

impl SshStorage {
    /// Build one backend over a pool.
    pub fn new(pool: impl Into<Arc<SshPool>>) -> Self {
        Self { pool: pool.into() }
    }

    /// Give the pool that holds the sessions.
    pub fn pool(&self) -> &Arc<SshPool> {
        &self.pool
    }

    /// Give the session id from one location.
    fn session_id_of(at: &Location) -> Result<SshSession> {
        match &at.scheme {
            Scheme::Ssh { session, .. } => Ok(*session),
            Scheme::Local | Scheme::Archive { .. } => Err(BowerError::at(
                ErrorKind::NotSupported,
                "the SSH backend reads SSH locations only",
                at.clone(),
            )),
        }
    }

    /// Give the session of one location, connecting it when it has no child
    /// yet (R-3, D-7).
    fn session_of(&self, at: &Location) -> Result<SshSession> {
        let session = Self::session_id_of(at)?;
        if self.pool.state(session).is_none()
            && let Scheme::Ssh { destination, .. } = &at.scheme
        {
            self.pool
                .connect(session, destination)
                .map_err(|error| with_at(error, at))?;
        }
        Ok(session)
    }

    /// Find the remote home folder of one connected session (R-3).
    fn home_at(&self, session: SshSession, at: &Location) -> Result<Vec<u8>> {
        let extensions = self.extensions_of(session, at)?;
        let home = probe_home(&extensions, |probe| {
            let packet = self
                .pool
                .request(session, Priority::Navigation, |id| match probe {
                    HomeProbe::HomeDirectory => {
                        let mut encoder = Encoder::new();
                        encoder.string(b"")?;
                        encode_extended_request(id, b"home-directory", &encoder.into_bytes())
                    }
                    HomeProbe::ExpandPath => {
                        let mut encoder = Encoder::new();
                        encoder.string(b"~")?;
                        encode_extended_request(
                            id,
                            b"expand-path@openssh.com",
                            &encoder.into_bytes(),
                        )
                    }
                    HomeProbe::Realpath => encode_realpath_request(id, b"."),
                })
                .map_err(|error| with_at(error, at))?;
            match packet.kind {
                PacketType::ExtendedReply => decode_extended_reply(&packet)
                    .map(|(_, bytes)| bytes)
                    .map_err(|error| with_at(error, at)),
                PacketType::Name => {
                    let (_, entries) = decode_name(&packet).map_err(|error| with_at(error, at))?;
                    Ok(entries
                        .into_iter()
                        .next()
                        .map(|entry| entry.name)
                        .unwrap_or_default())
                }
                PacketType::Status => {
                    let (_, status) = decode_status(&packet).map_err(|error| with_at(error, at))?;
                    match status.to_error() {
                        Some(error) => Err(error),
                        None => Ok(Vec::new()),
                    }
                }
                other => Err(unexpected_packet(other, at)),
            }
        });
        if home.is_empty() {
            return Err(BowerError::at(
                ErrorKind::Parse,
                "the remote home path is empty",
                at.clone(),
            ));
        }
        Ok(home)
    }

    /// Give the verified extension table of one session.
    fn extensions_of(&self, session: SshSession, at: &Location) -> Result<Extensions> {
        self.pool
            .extensions(session)
            .ok_or_else(|| missing_session(at, session))
    }

    /// True when one session offers one extension at its expected version.
    fn supports(&self, session: SshSession, at: &Location, ext: Extension) -> Result<bool> {
        Ok(self.extensions_of(session, at)?.supports(ext))
    }

    /// Open one file with explicit flags.
    fn open_write(&self, session: SshSession, at: &Location, pflags: u32) -> Result<Handle> {
        let path = path_bytes(at);
        let packet = request_session(&self.pool, session, at, Priority::Normal, |id| {
            encode_open_request(id, &path, pflags)
        })?;
        expect_handle(&packet, at)
    }

    /// Remove one path without walking it.
    fn remove_path(&self, session: SshSession, at: &Location) -> Result<()> {
        let path = path_bytes(at);
        let packet = request_session(&self.pool, session, at, Priority::Normal, |id| {
            encode_path_request(id, PacketType::Remove, &path)
        })?;
        expect_status_ok(&packet, at)
    }

    /// Remove one file, symlink, or directory tree.
    ///
    /// A directory drops its children first and does not follow a symlink.
    fn remove_tree(&self, session: SshSession, at: &Location) -> Result<()> {
        let current = self.attrs_of(session, at)?;
        if kind_of_mode(current.perms) != Kind::Dir {
            return self.remove_path(session, at);
        }
        let names = self.list_dir_names(session, at)?;
        for name in names {
            let child = at.join(Path::new(&name));
            self.remove_tree(session, &child)?;
        }
        let path = path_bytes(at);
        let packet = request_session(&self.pool, session, at, Priority::Normal, |id| {
            encode_path_request(id, PacketType::Rmdir, &path)
        })?;
        expect_status_ok(&packet, at)
    }

    /// Read the raw entry names of one directory.
    fn list_dir_names(&self, session: SshSession, at: &Location) -> Result<Vec<OsString>> {
        let path = path_bytes(at);
        let packet = request_session(&self.pool, session, at, Priority::Navigation, |id| {
            encode_path_request(id, PacketType::Opendir, &path)
        })?;
        let handle = expect_handle(&packet, at)?;
        let result = self.read_dir_names(session, at, &handle);
        close_handle(&self.pool, session, at, &handle);
        result
    }

    /// Read the raw entry names from one open directory handle.
    fn read_dir_names(
        &self,
        session: SshSession,
        dir: &Location,
        handle: &Handle,
    ) -> Result<Vec<OsString>> {
        let mut names = Vec::new();
        loop {
            let packet = request_session(&self.pool, session, dir, Priority::Navigation, |id| {
                encode_handle_request(id, PacketType::Readdir, handle)
            })?;
            match packet.kind {
                PacketType::Name => {
                    let (_, rows) = decode_name(&packet).map_err(|error| with_at(error, dir))?;
                    if rows.is_empty() {
                        break;
                    }
                    for row in rows {
                        if row.name.is_empty() || row.name == b"." || row.name == b".." {
                            continue;
                        }
                        names.push(OsString::from_vec(row.name));
                    }
                }
                PacketType::Status => {
                    let (_, status) =
                        decode_status(&packet).map_err(|error| with_at(error, dir))?;
                    if status.code == StatusCode::Eof {
                        break;
                    }
                    return Err(status_error(status, dir));
                }
                other => return Err(unexpected_packet(other, dir)),
            }
        }
        Ok(names)
    }

    /// Read one file attribute set from an open handle.
    fn fstat_attrs(&self, session: SshSession, at: &Location, handle: &Handle) -> Result<Attrs> {
        let packet = request_session(&self.pool, session, at, Priority::Normal, |id| {
            encode_handle_request(id, PacketType::Fstat, handle)
        })?;
        expect_attrs(&packet, at)
    }

    /// Read the lstat attributes of one location.
    fn attrs_of(&self, session: SshSession, at: &Location) -> Result<Attrs> {
        let path = path_bytes(at);
        let packet = request_session(&self.pool, session, at, Priority::Navigation, |id| {
            encode_path_request(id, PacketType::Lstat, &path)
        })?;
        expect_attrs(&packet, at)
    }

    /// Send one attribute change, through lsetstat for a symlink.
    fn send_attrs(
        &self,
        session: SshSession,
        at: &Location,
        attrs: &Attrs,
        current: &Attrs,
    ) -> Result<()> {
        let path = path_bytes(at);
        if kind_of_mode(current.perms) == Kind::Symlink {
            if !self.supports(session, at, Extension::Lsetstat)? {
                return Err(not_supported(at, LSETSTAT_UNSUPPORTED));
            }
            let mut encoder = Encoder::new();
            encoder.string(&path).map_err(|error| with_at(error, at))?;
            encoder.attrs(attrs).map_err(|error| with_at(error, at))?;
            let data = encoder.into_bytes();
            let packet = request_session(&self.pool, session, at, Priority::Normal, |id| {
                encode_extended_request(id, Extension::Lsetstat.name().as_bytes(), &data)
            })?;
            return expect_status_ok(&packet, at);
        }
        let packet = request_session(&self.pool, session, at, Priority::Normal, |id| {
            encode_setstat_request(id, &path, attrs)
        })?;
        expect_status_ok(&packet, at)
    }

    /// Flush one written file when the server offers fsync (N-3).
    fn fsync_handle(
        &self,
        session: SshSession,
        at: &Location,
        handle: &Handle,
        extensions: &Extensions,
    ) -> Result<()> {
        if !extensions.supports(Extension::Fsync) {
            return Ok(());
        }
        let mut encoder = Encoder::new();
        encoder
            .string(handle.as_bytes())
            .map_err(|error| with_at(error, at))?;
        let data = encoder.into_bytes();
        let packet = request_session(&self.pool, session, at, Priority::Normal, |id| {
            encode_extended_request(id, Extension::Fsync.name().as_bytes(), &data)
        })?;
        expect_status_ok(&packet, at)
    }

    /// Open one file for reading.
    fn open_read(&self, session: SshSession, at: &Location) -> Result<Handle> {
        let path = path_bytes(at);
        let packet = request_session(&self.pool, session, at, Priority::Normal, |id| {
            encode_open_request(id, &path, SSH_FXF_READ)
        })?;
        expect_handle(&packet, at)
    }

    /// Read one symlink target and resolve it against the remote parent.
    fn read_link(&self, session: SshSession, at: &Location) -> Result<Location> {
        let path = path_bytes(at);
        let packet = request_session(&self.pool, session, at, Priority::Navigation, |id| {
            encode_path_request(id, PacketType::Readlink, &path)
        })?;
        let target = expect_link_target(&packet, at)?;
        let parent = at.parent().unwrap_or_else(|| at.clone());
        let target = PathBuf::from(OsString::from_vec(target));
        Ok(parent.join(target))
    }

    /// Build one entry from its attributes.
    fn entry_of_attrs(
        &self,
        session: SshSession,
        at: &Location,
        name: OsString,
        attrs: Attrs,
    ) -> Result<Entry> {
        let kind = kind_of_mode(attrs.perms);
        let link_to = if kind == Kind::Symlink {
            Some(self.read_link(session, at)?)
        } else {
            None
        };
        Ok(entry_from_attrs(name, attrs, kind, link_to))
    }

    /// Read the rows of one open directory.
    fn read_entries(
        &self,
        session: SshSession,
        dir: &Location,
        handle: &Handle,
    ) -> Result<(Vec<Entry>, bool)> {
        let mut entries = Vec::new();
        let mut truncated = false;
        loop {
            let packet = request_session(&self.pool, session, dir, Priority::Navigation, |id| {
                encode_handle_request(id, PacketType::Readdir, handle)
            })?;
            match packet.kind {
                PacketType::Name => {
                    let (_, rows) = decode_name(&packet).map_err(|error| with_at(error, dir))?;
                    if rows.is_empty() {
                        break;
                    }
                    let mut stop = false;
                    for row in rows {
                        if row.name.is_empty() || row.name == b"." || row.name == b".." {
                            continue;
                        }
                        if entries.len() >= crate::local::READ_CAP {
                            truncated = true;
                            stop = true;
                            break;
                        }
                        let name = OsString::from_vec(row.name);
                        let child = dir.join(Path::new(&name));
                        let path = path_bytes(&child);
                        let packet = request_session(
                            &self.pool,
                            session,
                            &child,
                            Priority::Navigation,
                            |id| encode_path_request(id, PacketType::Lstat, &path),
                        )?;
                        let attrs = expect_attrs(&packet, &child)?;
                        let entry = self.entry_of_attrs(session, &child, name, attrs)?;
                        entries.push(entry);
                    }
                    if stop {
                        break;
                    }
                }
                PacketType::Status => {
                    let (_, status) =
                        decode_status(&packet).map_err(|error| with_at(error, dir))?;
                    if status.code == StatusCode::Eof {
                        break;
                    }
                    return Err(status_error(status, dir));
                }
                other => return Err(unexpected_packet(other, dir)),
            }
        }
        Ok((entries, truncated))
    }
}

impl Storage for SshStorage {
    fn read_dir(&self, at: &Location) -> Result<Listing> {
        let fresh = Self::session_id_of(at)
            .ok()
            .is_some_and(|session| self.pool.state(session).is_none());
        let session = self.session_of(at)?;
        let home;
        let at = if fresh && at.path == Path::new("/") {
            home = Location::from_parts(
                at.scheme.clone(),
                PathBuf::from(OsString::from_vec(self.home_at(session, at)?)),
            );
            &home
        } else {
            at
        };
        let path = path_bytes(at);
        let packet = request_session(&self.pool, session, at, Priority::Navigation, |id| {
            encode_path_request(id, PacketType::Opendir, &path)
        })?;
        let handle = expect_handle(&packet, at)?;
        let result = self.read_entries(session, at, &handle);
        close_handle(&self.pool, session, at, &handle);
        let (entries, truncated) = result?;
        Ok(Listing {
            at: at.clone(),
            entries: Arc::from(entries),
            generation: 0,
            readable: true,
            truncated,
        })
    }

    fn stat(&self, at: &Location) -> Result<Entry> {
        let session = self.session_of(at)?;
        let path = path_bytes(at);
        let packet = request_session(&self.pool, session, at, Priority::Navigation, |id| {
            encode_path_request(id, PacketType::Lstat, &path)
        })?;
        let attrs = expect_attrs(&packet, at)?;
        let name = at
            .file_name()
            .map(|name| name.to_os_string())
            .unwrap_or_default();
        self.entry_of_attrs(session, at, name, attrs)
    }

    fn read_prefix(&self, at: &Location, max: u64) -> Result<Vec<u8>> {
        let mut reader = self.read(at, 0..max)?;
        let mut bytes = Vec::new();
        reader
            .read_to_end(&mut bytes)
            .map_err(|error| io_to_bower(&error, at))?;
        Ok(bytes)
    }

    fn read(&self, at: &Location, range: Range<u64>) -> Result<BoxReader> {
        let session = self.session_of(at)?;
        let handle = self.open_read(session, at)?;
        let limits = self.pool.limits(session).unwrap_or_default();
        let chunk = read_chunk(&limits);
        let remaining = range.end.saturating_sub(range.start);
        Ok(Box::new(SshFileReader {
            pool: Arc::clone(&self.pool),
            session,
            at: at.clone(),
            handle: Some(handle),
            offset: range.start,
            remaining,
            chunk,
            buffer: Vec::new(),
            pos: 0,
            eof: false,
        }))
    }

    fn write(&self, at: &Location, data: &[u8]) -> Result<()> {
        let mut reader = std::io::Cursor::new(data);
        self.write_stream(
            at,
            &mut reader,
            Some(data.len() as u64),
            Progress::none(),
            &CancelToken::new(),
        )
    }

    fn create_dir(&self, at: &Location) -> Result<()> {
        let session = self.session_of(at)?;
        let path = path_bytes(at);
        let packet = request_session(&self.pool, session, at, Priority::Normal, |id| {
            encode_mkdir_request(id, &path, &Attrs::default())
        })?;
        expect_status_ok(&packet, at)
    }

    fn create_file(&self, at: &Location) -> Result<()> {
        let session = self.session_of(at)?;
        let handle = self.open_write(session, at, SSH_FXF_WRITE | SSH_FXF_CREAT | SSH_FXF_EXCL)?;
        close_handle(&self.pool, session, at, &handle);
        Ok(())
    }

    fn remove(&self, at: &Location) -> Result<()> {
        let session = self.session_of(at)?;
        self.remove_tree(session, at)
    }

    fn trash(&self, at: &Location) -> Result<()> {
        Err(BowerError::at(
            ErrorKind::NotSupported,
            REMOTE_TRASH,
            at.clone(),
        ))
    }

    fn rename(&self, from: &Location, to: &Location) -> Result<()> {
        let session = self.session_of(from)?;
        if from.scheme != to.scheme {
            return Err(not_supported(
                to,
                "the SSH rename needs two paths in one session",
            ));
        }
        let from_path = path_bytes(from);
        let to_path = path_bytes(to);
        if self.supports(session, from, Extension::PosixRename)? {
            let mut encoder = Encoder::new();
            encoder
                .string(&from_path)
                .map_err(|error| with_at(error, from))?;
            encoder
                .string(&to_path)
                .map_err(|error| with_at(error, to))?;
            let data = encoder.into_bytes();
            let packet = request_session(&self.pool, session, from, Priority::Normal, |id| {
                encode_extended_request(id, Extension::PosixRename.name().as_bytes(), &data)
            })?;
            return expect_status_ok(&packet, from);
        }
        let check = request_session(&self.pool, session, to, Priority::Navigation, |id| {
            encode_path_request(id, PacketType::Lstat, &to_path)
        })?;
        match check.kind {
            PacketType::Attrs => {
                return Err(BowerError::at(
                    ErrorKind::Conflict,
                    "the server does not offer posix-rename@openssh.com, so the rename refuses an existing target",
                    to.clone(),
                ));
            }
            PacketType::Status => {
                let (_, status) = decode_status(&check).map_err(|error| with_at(error, to))?;
                if status.code != StatusCode::NoSuchFile {
                    return Err(status_error(status, to));
                }
            }
            other => return Err(unexpected_packet(other, to)),
        }
        let packet = request_session(&self.pool, session, from, Priority::Normal, |id| {
            encode_two_path_request(id, PacketType::Rename, &from_path, &to_path)
        })?;
        expect_status_ok(&packet, from)
    }

    fn copy(
        &self,
        from: &Location,
        to: &Location,
        watch: Progress,
        cancel: &CancelToken,
    ) -> Result<()> {
        let session = self.session_of(from)?;
        if from.scheme != to.scheme {
            return Err(not_supported(
                to,
                "the SSH copy needs two paths in one session",
            ));
        }
        check_cancel(cancel)?;
        let extensions = self.extensions_of(session, from)?;
        let limits = self.pool.limits(session).unwrap_or_default();
        let source_path = path_bytes(from);
        let packet = request_session(&self.pool, session, from, Priority::Normal, |id| {
            encode_open_request(id, &source_path, SSH_FXF_READ)
        })?;
        let source = expect_handle(&packet, from)?;
        let mut target: Option<Handle> = None;
        let result = (|| -> Result<()> {
            check_cancel(cancel)?;
            let attrs = self.fstat_attrs(session, from, &source)?;
            let size = attrs.size;
            let target_path = path_bytes(to);
            let packet = request_session(&self.pool, session, to, Priority::Normal, |id| {
                encode_open_request(
                    id,
                    &target_path,
                    SSH_FXF_WRITE | SSH_FXF_CREAT | SSH_FXF_TRUNC,
                )
            })?;
            let handle = expect_handle(&packet, to)?;
            target = Some(handle);
            let target_handle = target.as_ref().ok_or_else(|| {
                BowerError::at(ErrorKind::Io, "the copy lost its target handle", to.clone())
            })?;
            if extensions.supports(Extension::CopyData) {
                let size = size.ok_or_else(|| {
                    BowerError::at(
                        ErrorKind::Parse,
                        "the SFTP fstat reply holds no size",
                        from.clone(),
                    )
                })?;
                let chunk = copy_chunk(&limits);
                let mut offset = 0u64;
                let mut done = 0u64;
                while offset < size {
                    check_cancel(cancel)?;
                    let remaining = size - offset;
                    let len = u64::try_from(chunk).unwrap_or(u64::MAX).min(remaining);
                    let data = encode_copy_data(&source, offset, len, target_handle)?;
                    let packet =
                        request_session(&self.pool, session, to, Priority::Transfer, |id| {
                            encode_extended_request(
                                id,
                                Extension::CopyData.name().as_bytes(),
                                &data,
                            )
                        })?;
                    expect_status_ok(&packet, to)?;
                    offset += len;
                    done += len;
                    watch.send(ProgressMsg::Bytes(done));
                }
            } else {
                let chunk = read_write_chunk(&limits, target_handle.as_bytes().len());
                let mut offset = 0u64;
                let mut done = 0u64;
                loop {
                    check_cancel(cancel)?;
                    let wanted = match size {
                        Some(size) if offset >= size => break,
                        Some(size) => {
                            chunk.min(usize::try_from(size - offset).unwrap_or(usize::MAX))
                        }
                        None => chunk,
                    };
                    if wanted == 0 {
                        break;
                    }
                    let len = u32::try_from(wanted.min(u32::MAX as usize)).unwrap_or(u32::MAX);
                    let source_bytes = source.as_bytes().to_vec();
                    let packet =
                        request_session(&self.pool, session, from, Priority::Transfer, |id| {
                            encode_read_request(id, &source_bytes, offset, len)
                        })?;
                    let data = match packet.kind {
                        PacketType::Data => {
                            decode_data(&packet)
                                .map_err(|error| with_at(error, from))?
                                .1
                        }
                        PacketType::Status => {
                            let (_, status) =
                                decode_status(&packet).map_err(|error| with_at(error, from))?;
                            if status.code == StatusCode::Eof {
                                break;
                            }
                            return Err(status_error(status, from));
                        }
                        other => return Err(unexpected_packet(other, from)),
                    };
                    if data.is_empty() {
                        break;
                    }
                    let target_bytes = target_handle.as_bytes().to_vec();
                    let reply =
                        request_session(&self.pool, session, to, Priority::Transfer, |id| {
                            encode_write_request(id, &target_bytes, offset, &data)
                        })?;
                    expect_status_ok(&reply, to)?;
                    let count = data.len() as u64;
                    offset += count;
                    done += count;
                    watch.send(ProgressMsg::Bytes(done));
                }
            }
            self.fsync_handle(session, to, target_handle, &extensions)?;
            Ok(())
        })();
        if let Some(handle) = target.as_ref() {
            close_handle(&self.pool, session, to, handle);
        }
        close_handle(&self.pool, session, from, &source);
        if target.is_some() && result.is_err() {
            let _ = self.remove_path(session, to);
        }
        match result {
            Ok(()) => {
                watch.send(ProgressMsg::Done);
                Ok(())
            }
            Err(error) => Err(error),
        }
    }

    fn write_stream(
        &self,
        at: &Location,
        reader: &mut dyn Read,
        _len: Option<u64>,
        watch: Progress,
        cancel: &CancelToken,
    ) -> Result<()> {
        let session = self.session_of(at)?;
        check_cancel(cancel)?;
        let extensions = self.extensions_of(session, at)?;
        let limits = self.pool.limits(session).unwrap_or_default();
        let handle = self.open_write(session, at, SSH_FXF_WRITE | SSH_FXF_CREAT | SSH_FXF_TRUNC)?;
        let overhead = WRITE_REQUEST_OVERHEAD + handle.as_bytes().len();
        let chunk = write_chunk(&limits, overhead);
        let mut buffer = vec![0u8; chunk];
        let mut offset = 0u64;
        let mut done = 0u64;
        let result = (|| -> Result<()> {
            loop {
                check_cancel(cancel)?;
                let read = reader.read(&mut buffer).map_err(|error| {
                    BowerError::at(ErrorKind::Io, error.to_string(), at.clone())
                })?;
                if read == 0 {
                    break;
                }
                let reply = request_session(&self.pool, session, at, Priority::Transfer, |id| {
                    encode_write_request(id, handle.as_bytes(), offset, &buffer[..read])
                })?;
                expect_status_ok(&reply, at)?;
                offset += read as u64;
                done += read as u64;
                watch.send(ProgressMsg::Bytes(done));
            }
            self.fsync_handle(session, at, &handle, &extensions)?;
            Ok(())
        })();
        close_handle(&self.pool, session, at, &handle);
        match result {
            Ok(()) => {
                watch.send(ProgressMsg::Done);
                Ok(())
            }
            Err(error) => {
                let _ = self.remove_path(session, at);
                Err(error)
            }
        }
    }

    fn lookup_ids(&self, at: &Location, uids: &[u32], gids: &[u32]) -> Result<OwnerNames> {
        let session = self.session_of(at)?;
        let cached = self.pool.owner_names(session).unwrap_or_default();
        let mut names = OwnerNames::default();
        let mut missing_uids = Vec::new();
        for &uid in uids {
            if let Some(name) = cached.users.get(&uid) {
                names.users.insert(uid, name.clone());
            } else if !missing_uids.contains(&uid) {
                missing_uids.push(uid);
            }
        }
        let mut missing_gids = Vec::new();
        for &gid in gids {
            if let Some(name) = cached.groups.get(&gid) {
                names.groups.insert(gid, name.clone());
            } else if !missing_gids.contains(&gid) {
                missing_gids.push(gid);
            }
        }
        if missing_uids.is_empty() && missing_gids.is_empty() {
            return Ok(names);
        }
        let Some(extensions) = self.pool.extensions(session) else {
            return Err(missing_session(at, session));
        };
        if !extensions.supports(Extension::UsersGroupsById) {
            return Ok(names);
        }
        let data = encode_id_lists(&missing_uids, &missing_gids)?;
        let packet = request_session(&self.pool, session, at, Priority::Navigation, |id| {
            encode_extended_request(id, Extension::UsersGroupsById.name().as_bytes(), &data)
        })?;
        match packet.kind {
            PacketType::ExtendedReply => {
                let found = decode_id_names(&packet, &missing_uids, &missing_gids, at)?;
                self.pool
                    .store_owner_names(session, &found)
                    .map_err(|error| with_at(error, at))?;
                names.users.extend(found.users);
                names.groups.extend(found.groups);
                Ok(names)
            }
            PacketType::Status => {
                let (_, status) = decode_status(&packet).map_err(|error| with_at(error, at))?;
                if status.code == StatusCode::OpUnsupported {
                    Ok(names)
                } else {
                    Err(status_error(status, at))
                }
            }
            other => Err(unexpected_packet(other, at)),
        }
    }

    fn close_ssh(&self, session: SshSession) {
        self.pool.close(session);
    }

    fn reconnect_ssh(&self, session: SshSession) {
        let _ = self.pool.reconnect(session);
    }

    fn symlink(&self, target: &Location, at: &Location) -> Result<()> {
        let session = self.session_of(at)?;
        if target.scheme != at.scheme {
            return Err(not_supported(
                at,
                "the SSH backend makes no cross-scheme symlink",
            ));
        }
        let target_path = path_bytes(target);
        let link_path = path_bytes(at);
        let packet = request_session(&self.pool, session, at, Priority::Normal, |id| {
            encode_two_path_request(id, PacketType::Symlink, &target_path, &link_path)
        })?;
        expect_status_ok(&packet, at)
    }

    fn hard_link(&self, from: &Location, to: &Location) -> Result<()> {
        let session = self.session_of(to)?;
        if from.scheme != to.scheme {
            return Err(not_supported(
                to,
                "the SSH hard link needs two paths in one session",
            ));
        }
        if !self.supports(session, to, Extension::Hardlink)? {
            return Err(not_supported(to, HARDLINK_UNSUPPORTED));
        }
        let from_path = path_bytes(from);
        let to_path = path_bytes(to);
        let mut encoder = Encoder::new();
        encoder
            .string(&from_path)
            .map_err(|error| with_at(error, from))?;
        encoder
            .string(&to_path)
            .map_err(|error| with_at(error, to))?;
        let data = encoder.into_bytes();
        let packet = request_session(&self.pool, session, to, Priority::Normal, |id| {
            encode_extended_request(id, Extension::Hardlink.name().as_bytes(), &data)
        })?;
        expect_status_ok(&packet, to)
    }

    fn set_perms(&self, at: &Location, mode: u32) -> Result<()> {
        let session = self.session_of(at)?;
        let current = self.attrs_of(session, at)?;
        let attrs = Attrs {
            perms: Some(mode & 0o7777),
            ..Attrs::default()
        };
        self.send_attrs(session, at, &attrs, &current)
    }

    fn set_owner(&self, at: &Location, uid: u32, gid: u32) -> Result<()> {
        let session = self.session_of(at)?;
        let current = self.attrs_of(session, at)?;
        let attrs = Attrs {
            uid: Some(uid),
            gid: Some(gid),
            ..Attrs::default()
        };
        self.send_attrs(session, at, &attrs, &current)
    }

    fn set_times(
        &self,
        at: &Location,
        atime: Option<SystemTime>,
        mtime: Option<SystemTime>,
    ) -> Result<()> {
        let session = self.session_of(at)?;
        let current = self.attrs_of(session, at)?;
        let atime = seconds_of(atime, at)?.or(current.atime).unwrap_or(0);
        let mtime = seconds_of(mtime, at)?.or(current.mtime).unwrap_or(0);
        let attrs = Attrs {
            atime: Some(atime),
            mtime: Some(mtime),
            ..Attrs::default()
        };
        self.send_attrs(session, at, &attrs, &current)
    }

    fn free_space(&self, at: &Location) -> Result<Option<u64>> {
        let session = self.session_of(at)?;
        let Some(extensions) = self.pool.extensions(session) else {
            return Err(missing_session(at, session));
        };
        if !extensions.supports(Extension::Statvfs) {
            return Ok(None);
        }
        let path = path_bytes(at);
        let mut encoder = Encoder::new();
        encoder.string(&path).map_err(|error| with_at(error, at))?;
        let data = encoder.into_bytes();
        let packet = request_session(&self.pool, session, at, Priority::Navigation, |id| {
            encode_extended_request(id, Extension::Statvfs.name().as_bytes(), &data)
        })?;
        match packet.kind {
            PacketType::ExtendedReply => Ok(Some(decode_statvfs_free(&packet, at)?)),
            PacketType::Status => {
                let (_, status) = decode_status(&packet).map_err(|error| with_at(error, at))?;
                if status.code == StatusCode::OpUnsupported {
                    Ok(None)
                } else {
                    Err(status_error(status, at))
                }
            }
            other => Err(unexpected_packet(other, at)),
        }
    }

    fn mounts(&self) -> Result<Vec<Mount>> {
        Ok(Vec::new())
    }

    fn watch(&self, _at: &Location, _sink: WatchSink) -> Result<WatcherHandle> {
        Ok(WatcherHandle::new(()))
    }
}

/// One bounded reader over one open remote file.
struct SshFileReader {
    pool: Arc<SshPool>,
    session: SshSession,
    at: Location,
    handle: Option<Handle>,
    offset: u64,
    remaining: u64,
    chunk: usize,
    buffer: Vec<u8>,
    pos: usize,
    eof: bool,
}

impl Read for SshFileReader {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if out.is_empty() {
            return Ok(0);
        }
        if self.pos < self.buffer.len() {
            let count = (self.buffer.len() - self.pos).min(out.len());
            out[..count].copy_from_slice(&self.buffer[self.pos..self.pos + count]);
            self.pos += count;
            if self.pos == self.buffer.len() {
                self.buffer.clear();
                self.pos = 0;
            }
            return Ok(count);
        }
        if self.remaining == 0 || self.eof {
            return Ok(0);
        }
        let Some(handle) = self.handle.as_ref() else {
            return Ok(0);
        };
        let wanted = self
            .chunk
            .min(usize::try_from(self.remaining).unwrap_or(usize::MAX))
            .min(u32::MAX as usize);
        let length = u32::try_from(wanted).unwrap_or(u32::MAX);
        let handle_bytes = handle.as_bytes().to_vec();
        let offset = self.offset;
        let packet = request_session(&self.pool, self.session, &self.at, Priority::Normal, |id| {
            encode_read_request(id, &handle_bytes, offset, length)
        })
        .map_err(bower_to_io)?;
        match packet.kind {
            PacketType::Data => {
                let (_, mut data) =
                    decode_data(&packet).map_err(|error| bower_to_io(with_at(error, &self.at)))?;
                let cap = usize::try_from(self.remaining).unwrap_or(usize::MAX);
                if data.len() > cap {
                    data.truncate(cap);
                }
                if data.is_empty() {
                    self.eof = true;
                    return Ok(0);
                }
                let take = data.len();
                self.offset = self.offset.saturating_add(take as u64);
                self.remaining = self.remaining.saturating_sub(take as u64);
                let count = take.min(out.len());
                out[..count].copy_from_slice(&data[..count]);
                if count < take {
                    self.buffer = data;
                    self.pos = count;
                }
                Ok(count)
            }
            PacketType::Status => {
                let (_, status) = decode_status(&packet)
                    .map_err(|error| bower_to_io(with_at(error, &self.at)))?;
                if status.code == StatusCode::Eof {
                    self.eof = true;
                    Ok(0)
                } else {
                    Err(bower_to_io(status_error(status, &self.at)))
                }
            }
            other => Err(bower_to_io(unexpected_packet(other, &self.at))),
        }
    }
}

impl Drop for SshFileReader {
    fn drop(&mut self) {
        if let Some(handle) = self.handle.take() {
            close_handle(&self.pool, self.session, &self.at, &handle);
        }
    }
}

/// Send one request on one explicit session.
fn request_session<F>(
    pool: &SshPool,
    session: SshSession,
    at: &Location,
    priority: Priority,
    build: F,
) -> Result<Packet>
where
    F: FnOnce(u32) -> Result<Packet>,
{
    pool.request(session, priority, build)
        .map_err(|error| with_at(error, at))
}

/// Close one open handle and ignore the close result.
fn close_handle(pool: &SshPool, session: SshSession, at: &Location, handle: &Handle) {
    let _ = request_session(pool, session, at, Priority::Normal, |id| {
        encode_handle_request(id, PacketType::Close, handle)
    });
}

/// Build one open request for reading.
fn encode_open_request(id: u32, path: &[u8], pflags: u32) -> Result<Packet> {
    let mut encoder = Encoder::new();
    encoder.u32(id);
    encoder.string(path)?;
    encoder.u32(pflags);
    encoder.attrs(&Attrs::default())?;
    Ok(Packet::new(PacketType::Open, encoder.into_bytes()))
}

/// Build one request with a path field.
fn encode_path_request(id: u32, kind: PacketType, path: &[u8]) -> Result<Packet> {
    let mut encoder = Encoder::new();
    encoder.u32(id);
    encoder.string(path)?;
    Ok(Packet::new(kind, encoder.into_bytes()))
}

/// Build one request with a handle field.
fn encode_handle_request(id: u32, kind: PacketType, handle: &Handle) -> Result<Packet> {
    let mut encoder = Encoder::new();
    encoder.u32(id);
    encoder.string(handle.as_bytes())?;
    Ok(Packet::new(kind, encoder.into_bytes()))
}

/// Build one read request.
fn encode_read_request(id: u32, handle: &[u8], offset: u64, len: u32) -> Result<Packet> {
    let mut encoder = Encoder::new();
    encoder.u32(id);
    encoder.string(handle)?;
    encoder.u64(offset);
    encoder.u32(len);
    Ok(Packet::new(PacketType::Read, encoder.into_bytes()))
}

/// Build one write request.
fn encode_write_request(id: u32, handle: &[u8], offset: u64, data: &[u8]) -> Result<Packet> {
    let mut encoder = Encoder::new();
    encoder.u32(id);
    encoder.string(handle)?;
    encoder.u64(offset);
    encoder.string(data)?;
    Ok(Packet::new(PacketType::Write, encoder.into_bytes()))
}

/// Build one mkdir request with attributes.
fn encode_mkdir_request(id: u32, path: &[u8], attrs: &Attrs) -> Result<Packet> {
    let mut encoder = Encoder::new();
    encoder.u32(id);
    encoder.string(path)?;
    encoder.attrs(attrs)?;
    Ok(Packet::new(PacketType::Mkdir, encoder.into_bytes()))
}

/// Build one setstat request with attributes.
fn encode_setstat_request(id: u32, path: &[u8], attrs: &Attrs) -> Result<Packet> {
    let mut encoder = Encoder::new();
    encoder.u32(id);
    encoder.string(path)?;
    encoder.attrs(attrs)?;
    Ok(Packet::new(PacketType::Setstat, encoder.into_bytes()))
}

/// Build one request with two path fields.
fn encode_two_path_request(
    id: u32,
    kind: PacketType,
    first: &[u8],
    second: &[u8],
) -> Result<Packet> {
    let mut encoder = Encoder::new();
    encoder.u32(id);
    encoder.string(first)?;
    encoder.string(second)?;
    Ok(Packet::new(kind, encoder.into_bytes()))
}

/// Encode the data of one copy-data extension request.
fn encode_copy_data(source: &Handle, offset: u64, len: u64, target: &Handle) -> Result<Vec<u8>> {
    let mut encoder = Encoder::new();
    encoder.string(source.as_bytes())?;
    encoder.u64(offset);
    encoder.u64(len);
    encoder.string(target.as_bytes())?;
    encoder.u64(offset);
    Ok(encoder.into_bytes())
}

/// Read one successful status or give its error.
fn expect_status_ok(packet: &Packet, at: &Location) -> Result<()> {
    match packet.kind {
        PacketType::Status => {
            let (_, status) = decode_status(packet).map_err(|error| with_at(error, at))?;
            if status.code == StatusCode::Ok {
                Ok(())
            } else {
                Err(status_error(status, at))
            }
        }
        other => Err(unexpected_packet(other, at)),
    }
}

/// Refuse a transfer after a cancel token triggers.
fn check_cancel(cancel: &CancelToken) -> Result<()> {
    if cancel.is_cancelled() {
        return Err(BowerError::new(
            ErrorKind::Cancelled,
            "the transfer stopped",
        ));
    }
    Ok(())
}

/// Give the bounded write chunk from negotiated limits.
fn write_chunk(limits: &Limits, overhead: usize) -> usize {
    limits
        .cap_write(usize::MAX, overhead)
        .clamp(1, crate::copy_stream::CHUNK)
}

/// Give the bounded copy-data chunk from negotiated limits.
fn copy_chunk(limits: &Limits) -> usize {
    let limit = limits
        .max_read_length
        .min(limits.max_write_length)
        .min(limits.max_packet_length);
    usize::try_from(limit)
        .unwrap_or(usize::MAX)
        .clamp(1, crate::copy_stream::CHUNK)
}

/// Give the bounded read and write chunk of a streamed copy fallback.
fn read_write_chunk(limits: &Limits, write_overhead: usize) -> usize {
    let read = limits.cap_read(usize::MAX).max(1);
    let write = limits.cap_write(usize::MAX, write_overhead).max(1);
    read.min(write).clamp(1, crate::copy_stream::CHUNK)
}

/// Convert one time to whole remote seconds.
fn seconds_of(time: Option<SystemTime>, at: &Location) -> Result<Option<u32>> {
    let Some(time) = time else {
        return Ok(None);
    };
    let seconds = time
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|duration| u32::try_from(duration.as_secs()).ok())
        .ok_or_else(|| {
            BowerError::at(
                ErrorKind::Parse,
                "the time is outside the remote seconds range",
                at.clone(),
            )
        })?;
    Ok(Some(seconds))
}

/// Read one attribute set from a reply.
fn expect_attrs(packet: &Packet, at: &Location) -> Result<Attrs> {
    match packet.kind {
        PacketType::Attrs => decode_attrs(packet)
            .map(|(_, attrs)| attrs)
            .map_err(|error| with_at(error, at)),
        PacketType::Status => {
            let (_, status) = decode_status(packet).map_err(|error| with_at(error, at))?;
            Err(status_error(status, at))
        }
        other => Err(unexpected_packet(other, at)),
    }
}

/// Read one handle from a reply.
fn expect_handle(packet: &Packet, at: &Location) -> Result<Handle> {
    match packet.kind {
        PacketType::Handle => decode_handle(packet)
            .map(|(_, handle)| handle)
            .map_err(|error| with_at(error, at)),
        PacketType::Status => {
            let (_, status) = decode_status(packet).map_err(|error| with_at(error, at))?;
            Err(status_error(status, at))
        }
        other => Err(unexpected_packet(other, at)),
    }
}

/// Read one symlink target from a name reply.
fn expect_link_target(packet: &Packet, at: &Location) -> Result<Vec<u8>> {
    match packet.kind {
        PacketType::Name => {
            let (_, rows) = decode_name(packet).map_err(|error| with_at(error, at))?;
            rows.into_iter().next().map(|row| row.name).ok_or_else(|| {
                BowerError::at(
                    ErrorKind::Parse,
                    "the SFTP link reply holds no target",
                    at.clone(),
                )
            })
        }
        PacketType::Status => {
            let (_, status) = decode_status(packet).map_err(|error| with_at(error, at))?;
            Err(status_error(status, at))
        }
        other => Err(unexpected_packet(other, at)),
    }
}

/// Map one failed status to an error at the location.
fn status_error(status: Status, at: &Location) -> BowerError {
    match status.to_error() {
        Some(error) => with_at(error, at),
        None => BowerError::at(
            ErrorKind::Io,
            format!("the SFTP server answered {}", status.code.label()),
            at.clone(),
        ),
    }
}

/// Attach a location to an error that holds none.
fn with_at(error: BowerError, at: &Location) -> BowerError {
    if error.at.is_some() {
        error
    } else {
        BowerError::at(error.kind, error.message, at.clone())
    }
}

/// Build a parse error for an unexpected reply packet.
fn unexpected_packet(kind: PacketType, at: &Location) -> BowerError {
    BowerError::at(
        ErrorKind::Parse,
        format!("unexpected SFTP reply packet {kind:?}"),
        at.clone(),
    )
}

/// Build the error of a missing session.
fn missing_session(at: &Location, session: SshSession) -> BowerError {
    BowerError::at(
        ErrorKind::NotFound,
        format!("the SSH session {} does not exist", session.0),
        at.clone(),
    )
}

/// Build a not supported error at one location.
fn not_supported(at: &Location, what: &str) -> BowerError {
    BowerError::at(ErrorKind::NotSupported, what, at.clone())
}

/// Give the remote path as raw bytes.
fn path_bytes(at: &Location) -> Vec<u8> {
    at.path.as_os_str().as_bytes().to_vec()
}

/// Give the read chunk size from the negotiated limits.
fn read_chunk(limits: &Limits) -> usize {
    limits.cap_read(usize::MAX).max(1)
}

/// Give the file kind from the mode bits.
fn kind_of_mode(perms: Option<u32>) -> Kind {
    let Some(mode) = perms else {
        return Kind::File;
    };
    match mode & 0o170000 {
        0o120000 => Kind::Symlink,
        0o040000 => Kind::Dir,
        0o010000 => Kind::Fifo,
        0o140000 => Kind::Socket,
        0o020000 => Kind::Char,
        0o060000 => Kind::Block,
        _ => Kind::File,
    }
}

/// Build one entry from its raw name and attributes.
fn entry_from_attrs(name: OsString, attrs: Attrs, kind: Kind, link_to: Option<Location>) -> Entry {
    let hidden = name.as_encoded_bytes().first() == Some(&b'.');
    Entry {
        name,
        kind,
        size: attrs.size.unwrap_or(0),
        modified: time_of(attrs.mtime),
        atime: time_of(attrs.atime),
        ctime: None,
        perms: attrs.perms.map(|mode| Perms::new(mode & 0o7777)),
        uid: attrs.uid.unwrap_or(0),
        gid: attrs.gid.unwrap_or(0),
        link_to,
        hidden,
    }
}

/// Build one remote time from whole seconds.
fn time_of(seconds: Option<u32>) -> Option<SystemTime> {
    seconds.map(|seconds| UNIX_EPOCH + Duration::from_secs(u64::from(seconds)))
}

/// Encode the two ID lists of the name lookup extension.
fn encode_id_lists(uids: &[u32], gids: &[u32]) -> Result<Vec<u8>> {
    let mut uid_bytes = Vec::with_capacity(uids.len() * 4);
    for &uid in uids {
        uid_bytes.extend_from_slice(&uid.to_be_bytes());
    }
    let mut gid_bytes = Vec::with_capacity(gids.len() * 4);
    for &gid in gids {
        gid_bytes.extend_from_slice(&gid.to_be_bytes());
    }
    let mut encoder = Encoder::new();
    encoder.string(&uid_bytes)?;
    encoder.string(&gid_bytes)?;
    Ok(encoder.into_bytes())
}

/// Decode the name lookup reply and keep non-empty names.
fn decode_id_names(
    packet: &Packet,
    uids: &[u32],
    gids: &[u32],
    at: &Location,
) -> Result<OwnerNames> {
    let mut decoder = Decoder::new(&packet.payload);
    let _id = decoder.u32().map_err(|error| with_at(error, at))?;
    let first = decoder.string().map_err(|error| with_at(error, at))?;
    let rest = decoder.rest();
    let (user_blob, group_blob) = if rest.is_empty() {
        let mut inner = Decoder::new(first);
        let users = inner.string().map_err(|error| with_at(error, at))?;
        let groups = inner.string().map_err(|error| with_at(error, at))?;
        inner.finish().map_err(|error| with_at(error, at))?;
        (users, groups)
    } else {
        let mut second = Decoder::new(rest);
        let groups = second.string().map_err(|error| with_at(error, at))?;
        second.finish().map_err(|error| with_at(error, at))?;
        (first, groups)
    };
    let mut names = OwnerNames::default();
    fill_names(&mut names.users, uids, user_blob, at)?;
    fill_names(&mut names.groups, gids, group_blob, at)?;
    Ok(names)
}

/// Decode one name blob into a map.
fn fill_names(
    map: &mut HashMap<u32, String>,
    ids: &[u32],
    blob: &[u8],
    at: &Location,
) -> Result<()> {
    let mut decoder = Decoder::new(blob);
    for &id in ids {
        let bytes = decoder.string().map_err(|error| with_at(error, at))?;
        if !bytes.is_empty() {
            map.insert(id, String::from_utf8_lossy(bytes).into_owned());
        }
    }
    decoder.finish().map_err(|error| with_at(error, at))?;
    Ok(())
}

/// Decode the free bytes from one statvfs reply.
fn decode_statvfs_free(packet: &Packet, at: &Location) -> Result<u64> {
    let mut decoder = Decoder::new(&packet.payload);
    let _id = decoder.u32().map_err(|error| with_at(error, at))?;
    let rest = decoder.rest();
    let data = if rest.len() == STATVFS_BYTES {
        rest.to_vec()
    } else {
        let mut wrapped = Decoder::new(rest);
        let inner = wrapped
            .string()
            .map_err(|error| with_at(error, at))?
            .to_vec();
        wrapped.finish().map_err(|error| with_at(error, at))?;
        inner
    };
    let mut fields = Decoder::new(&data);
    let bsize = fields.u64().map_err(|error| with_at(error, at))?;
    let frsize = fields.u64().map_err(|error| with_at(error, at))?;
    let _blocks = fields.u64().map_err(|error| with_at(error, at))?;
    let _bfree = fields.u64().map_err(|error| with_at(error, at))?;
    let bavail = fields.u64().map_err(|error| with_at(error, at))?;
    let _files = fields.u64().map_err(|error| with_at(error, at))?;
    let _ffree = fields.u64().map_err(|error| with_at(error, at))?;
    let _favail = fields.u64().map_err(|error| with_at(error, at))?;
    let _fsid = fields.u64().map_err(|error| with_at(error, at))?;
    let _flag = fields.u64().map_err(|error| with_at(error, at))?;
    let _namemax = fields.u64().map_err(|error| with_at(error, at))?;
    fields.finish().map_err(|error| with_at(error, at))?;
    let block = if frsize == 0 { bsize } else { frsize };
    Ok(block.saturating_mul(bavail))
}

/// Map one error to a standard I/O error.
fn bower_to_io(error: BowerError) -> io::Error {
    let kind = match error.kind {
        ErrorKind::NotFound => io::ErrorKind::NotFound,
        ErrorKind::Denied => io::ErrorKind::PermissionDenied,
        ErrorKind::NotSupported => io::ErrorKind::Unsupported,
        ErrorKind::Parse => io::ErrorKind::InvalidData,
        ErrorKind::Cancelled => io::ErrorKind::Interrupted,
        ErrorKind::CrossDevice => io::ErrorKind::CrossesDevices,
        ErrorKind::Io | ErrorKind::Conflict => io::ErrorKind::Other,
    };
    io::Error::new(kind, error.message)
}

/// Map one standard I/O error to a workspace error.
fn io_to_bower(error: &io::Error, at: &Location) -> BowerError {
    let kind = match error.kind() {
        io::ErrorKind::NotFound => ErrorKind::NotFound,
        io::ErrorKind::PermissionDenied => ErrorKind::Denied,
        io::ErrorKind::Unsupported => ErrorKind::NotSupported,
        io::ErrorKind::InvalidData => ErrorKind::Parse,
        io::ErrorKind::CrossesDevices => ErrorKind::CrossDevice,
        _ => ErrorKind::Io,
    };
    BowerError::at(kind, error.to_string(), at.clone())
}

#[cfg(test)]
mod ssh_read {
    use std::collections::HashMap;
    use std::ffi::OsString;
    use std::ops::Range;
    use std::os::unix::ffi::{OsStrExt, OsStringExt};
    use std::path::PathBuf;
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, UNIX_EPOCH};

    use bower_shared::{
        BowerError, CancelToken, ErrorKind, Kind, Location, OwnerNames, Perms, Scheme, SshSession,
    };

    use super::{
        HARDLINK_UNSUPPORTED, LSETSTAT_UNSUPPORTED, REMOTE_TRASH, SshStorage, bower_to_io,
        io_to_bower,
    };
    use crate::ssh::client::ProcessControl;
    use crate::ssh::extensions::{Extension, Limits};
    use crate::ssh::fake::FakeServer;
    use crate::ssh::pool::SshPool;
    use crate::ssh::protocol::{
        Attrs, Decoder, Encoder, Handle, NameEntry, Packet, PacketType, SFTP_VERSION,
        SSH_FXF_APPEND, SSH_FXF_CREAT, SSH_FXF_EXCL, SSH_FXF_TRUNC, SSH_FXF_WRITE, Status,
        StatusCode, Version, decode_extended_request, decode_init, encode_attrs, encode_data,
        encode_extended_reply, encode_handle, encode_name, encode_status, encode_version,
    };
    use crate::storage::{Progress, ProgressMsg, Storage, WatchEvent, WatchSink};

    const DEST: &str = "user@board.test";
    const SESSION: SshSession = SshSession(11);
    const MODIFIED: u32 = 1_000_000_000;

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

    #[derive(Clone)]
    enum FakeNode {
        File {
            data: Vec<u8>,
            attrs: Attrs,
        },
        Dir {
            attrs: Attrs,
            children: Vec<Vec<u8>>,
        },
        Symlink {
            target: Vec<u8>,
            attrs: Attrs,
        },
    }

    impl FakeNode {
        fn attrs(&self) -> Attrs {
            match self {
                Self::File { attrs, .. }
                | Self::Dir { attrs, .. }
                | Self::Symlink { attrs, .. } => attrs.clone(),
            }
        }
    }

    enum FakeHandle {
        File {
            path: Vec<u8>,
        },
        Write {
            path: Vec<u8>,
        },
        Dir {
            path: Vec<u8>,
            names: Vec<Vec<u8>>,
            sent: bool,
        },
    }

    struct FakeSftp {
        extensions: Vec<(Vec<u8>, Vec<u8>)>,
        limits: Option<Limits>,
        nodes: HashMap<Vec<u8>, FakeNode>,
        handles: HashMap<Vec<u8>, FakeHandle>,
        next_handle: u64,
        read_lengths: Vec<u32>,
        write_lengths: Vec<u32>,
        copy_data_lengths: Vec<u64>,
        copy_data_calls: usize,
        fail_copy_after: Option<usize>,
        fail_extensions: HashMap<Vec<u8>, StatusCode>,
        events: Vec<String>,
        lookup_requests: Vec<(Vec<u32>, Vec<u32>)>,
        statvfs_paths: Vec<Vec<u8>>,
        statvfs: Option<[u64; 11]>,
        home: Option<Vec<u8>>,
        names: OwnerNames,
        errors: HashMap<(u8, Vec<u8>), StatusCode>,
        closed_handles: Vec<Vec<u8>>,
    }

    impl FakeSftp {
        fn new() -> Self {
            Self {
                extensions: Vec::new(),
                limits: None,
                nodes: HashMap::new(),
                handles: HashMap::new(),
                next_handle: 0,
                read_lengths: Vec::new(),
                write_lengths: Vec::new(),
                copy_data_lengths: Vec::new(),
                copy_data_calls: 0,
                fail_copy_after: None,
                fail_extensions: HashMap::new(),
                events: Vec::new(),
                lookup_requests: Vec::new(),
                statvfs_paths: Vec::new(),
                statvfs: None,
                home: None,
                names: OwnerNames::default(),
                errors: HashMap::new(),
                closed_handles: Vec::new(),
            }
        }

        fn advertise(&mut self, ext: Extension) {
            self.extensions.push((
                ext.name().as_bytes().to_vec(),
                ext.version().as_bytes().to_vec(),
            ));
        }

        fn advertise_version(&mut self, ext: Extension, version: &str) {
            self.extensions
                .push((ext.name().as_bytes().to_vec(), version.as_bytes().to_vec()));
        }

        fn file(&mut self, path: &[u8], data: &[u8]) {
            self.nodes.insert(
                path.to_vec(),
                FakeNode::File {
                    data: data.to_vec(),
                    attrs: attrs(0o100644, data.len() as u64, 1000, 1001),
                },
            );
        }

        fn dir(&mut self, path: &[u8], children: Vec<Vec<u8>>) {
            self.nodes.insert(
                path.to_vec(),
                FakeNode::Dir {
                    attrs: attrs(0o040755, 0, 0, 0),
                    children,
                },
            );
        }

        fn symlink(&mut self, path: &[u8], target: &[u8]) {
            self.nodes.insert(
                path.to_vec(),
                FakeNode::Symlink {
                    target: target.to_vec(),
                    attrs: attrs(0o120777, target.len() as u64, 1000, 1001),
                },
            );
        }

        fn fail(&mut self, kind: PacketType, path: &[u8], code: StatusCode) {
            self.errors.insert((u8::from(kind), path.to_vec()), code);
        }

        fn fail_extension(&mut self, ext: Extension, code: StatusCode) {
            self.fail_extensions
                .insert(ext.name().as_bytes().to_vec(), code);
        }

        fn error_for(&self, kind: PacketType, path: &[u8]) -> Option<StatusCode> {
            self.errors.get(&(u8::from(kind), path.to_vec())).copied()
        }

        fn next_handle(&mut self) -> Vec<u8> {
            self.next_handle += 1;
            format!("h{}", self.next_handle).into_bytes()
        }

        fn add_child(&mut self, path: &[u8]) {
            let Some((parent, name)) = split_parent(path) else {
                return;
            };
            if let Some(FakeNode::Dir { children, .. }) = self.nodes.get_mut(&parent)
                && !children.iter().any(|child| child == &name)
            {
                children.push(name);
            }
        }

        fn remove_child(&mut self, path: &[u8]) {
            let Some((parent, name)) = split_parent(path) else {
                return;
            };
            if let Some(FakeNode::Dir { children, .. }) = self.nodes.get_mut(&parent) {
                children.retain(|child| child != &name);
            }
        }

        fn rename_paths(
            &mut self,
            old: &[u8],
            new: &[u8],
            overwrite: bool,
        ) -> std::result::Result<(), StatusCode> {
            if !self.nodes.contains_key(old) {
                return Err(StatusCode::NoSuchFile);
            }
            if self.nodes.contains_key(new) {
                if !overwrite {
                    return Err(StatusCode::Failure);
                }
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
                self.remove_child(new);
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
            self.remove_child(old);
            self.add_child(new);
            Ok(())
        }

        fn handle(&mut self, packet: Packet) -> bower_shared::Result<Packet> {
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
                PacketType::Setstat => self.handle_setstat(&packet),
                PacketType::Opendir => self.handle_opendir(&packet),
                PacketType::Readdir => self.handle_readdir(&packet),
                PacketType::Remove => self.handle_remove(&packet),
                PacketType::Mkdir => self.handle_mkdir(&packet),
                PacketType::Rmdir => self.handle_rmdir(&packet),
                PacketType::Rename => self.handle_rename(&packet),
                PacketType::Readlink => self.handle_readlink(&packet),
                PacketType::Symlink => self.handle_symlink(&packet),
                other => Err(BowerError::parse(format!(
                    "unexpected request packet {other:?}"
                ))),
            }
        }

        fn handle_extended(&mut self, packet: &Packet) -> bower_shared::Result<Packet> {
            let (id, name, data) = decode_extended_request(packet)?;
            if name.as_slice() == b"home-directory" {
                let home = self
                    .home
                    .clone()
                    .ok_or_else(|| BowerError::parse("the home value is absent"))?;
                encode_extended_reply(id, &home)
            } else if name.as_slice() == Extension::Limits.name().as_bytes() {
                let limits = self
                    .limits
                    .ok_or_else(|| BowerError::parse("the limits value is absent"))?;
                encode_extended_reply(id, &limits.encode())
            } else if name.as_slice() == Extension::UsersGroupsById.name().as_bytes() {
                let mut decoder = Decoder::new(&data);
                let uid_blob = decoder.string()?.to_vec();
                let gid_blob = decoder.string()?.to_vec();
                decoder.finish()?;
                let uids = decode_id_list(&uid_blob)?;
                let gids = decode_id_list(&gid_blob)?;
                self.lookup_requests.push((uids.clone(), gids.clone()));
                let users = name_blob(&uids, &self.names.users)?;
                let groups = name_blob(&gids, &self.names.groups)?;
                let mut payload = Encoder::new();
                payload.u32(id);
                payload.string(&users)?;
                payload.string(&groups)?;
                Ok(Packet::new(PacketType::ExtendedReply, payload.into_bytes()))
            } else if name.as_slice() == Extension::Statvfs.name().as_bytes() {
                let mut decoder = Decoder::new(&data);
                let path = decoder.string()?.to_vec();
                decoder.finish()?;
                self.statvfs_paths.push(path);
                let fields = self
                    .statvfs
                    .ok_or_else(|| BowerError::parse("the statvfs value is absent"))?;
                let mut payload = Encoder::new();
                payload.u32(id);
                for value in fields {
                    payload.u64(value);
                }
                Ok(Packet::new(PacketType::ExtendedReply, payload.into_bytes()))
            } else if name.as_slice() == Extension::Fsync.name().as_bytes() {
                let mut decoder = Decoder::new(&data);
                let handle = decoder.string()?.to_vec();
                decoder.finish()?;
                self.events.push("fsync".to_string());
                if !matches!(self.handles.get(&handle), Some(FakeHandle::Write { .. })) {
                    return encode_status(
                        id,
                        &Status::new(StatusCode::NoSuchFile, b"handle".to_vec()),
                    );
                }
                if let Some(code) = self.fail_extensions.get(name.as_slice()).copied() {
                    return encode_status(id, &Status::new(code, Vec::new()));
                }
                encode_status(id, &Status::ok())
            } else if name.as_slice() == Extension::CopyData.name().as_bytes() {
                let mut decoder = Decoder::new(&data);
                let read_handle = decoder.string()?.to_vec();
                let read_offset = decoder.u64()?;
                let read_len = decoder.u64()?;
                let write_handle = decoder.string()?.to_vec();
                let write_offset = decoder.u64()?;
                decoder.finish()?;
                self.copy_data_lengths.push(read_len);
                self.events.push(format!("copy-data:{read_len}"));
                if let Some(limit) = self.fail_copy_after
                    && self.copy_data_calls >= limit
                {
                    self.copy_data_calls += 1;
                    return encode_status(
                        id,
                        &Status::new(StatusCode::Failure, b"copy failed".to_vec()),
                    );
                }
                self.copy_data_calls += 1;
                let read_path = match self.handles.get(&read_handle) {
                    Some(FakeHandle::File { path }) | Some(FakeHandle::Write { path }) => {
                        path.clone()
                    }
                    Some(FakeHandle::Dir { .. }) => {
                        return encode_status(
                            id,
                            &Status::new(StatusCode::Failure, b"handle".to_vec()),
                        );
                    }
                    None => {
                        return encode_status(
                            id,
                            &Status::new(StatusCode::NoSuchFile, b"handle".to_vec()),
                        );
                    }
                };
                let write_path = match self.handles.get(&write_handle) {
                    Some(FakeHandle::Write { path }) => path.clone(),
                    Some(FakeHandle::File { .. } | FakeHandle::Dir { .. }) => {
                        return encode_status(
                            id,
                            &Status::new(StatusCode::Failure, b"handle".to_vec()),
                        );
                    }
                    None => {
                        return encode_status(
                            id,
                            &Status::new(StatusCode::NoSuchFile, b"handle".to_vec()),
                        );
                    }
                };
                let chunk = {
                    let Some(FakeNode::File { data, .. }) = self.nodes.get(&read_path) else {
                        return encode_status(
                            id,
                            &Status::new(StatusCode::NoSuchFile, b"missing".to_vec()),
                        );
                    };
                    let start = usize::try_from(read_offset).unwrap_or(usize::MAX);
                    let count = usize::try_from(read_len).unwrap_or(usize::MAX);
                    let Some(end) = start.checked_add(count) else {
                        return encode_status(
                            id,
                            &Status::new(StatusCode::Failure, b"range".to_vec()),
                        );
                    };
                    if end > data.len() {
                        return encode_status(
                            id,
                            &Status::new(StatusCode::Failure, b"range".to_vec()),
                        );
                    }
                    data[start..end].to_vec()
                };
                let Some(FakeNode::File { data, attrs }) = self.nodes.get_mut(&write_path) else {
                    return encode_status(
                        id,
                        &Status::new(StatusCode::NoSuchFile, b"missing".to_vec()),
                    );
                };
                let start = usize::try_from(write_offset).unwrap_or(usize::MAX);
                let Some(end) = start.checked_add(chunk.len()) else {
                    return encode_status(id, &Status::new(StatusCode::Failure, b"range".to_vec()));
                };
                if end > data.len() {
                    data.resize(end, 0);
                }
                data[start..end].copy_from_slice(&chunk);
                attrs.size = Some(data.len() as u64);
                encode_status(id, &Status::ok())
            } else if name.as_slice() == Extension::PosixRename.name().as_bytes() {
                let mut decoder = Decoder::new(&data);
                let old = decoder.string()?.to_vec();
                let new = decoder.string()?.to_vec();
                decoder.finish()?;
                self.events
                    .push(format!("posix-rename:{}->{}", lossy(&old), lossy(&new)));
                if let Some(code) = self.fail_extensions.get(name.as_slice()).copied() {
                    return encode_status(id, &Status::new(code, Vec::new()));
                }
                match self.rename_paths(&old, &new, true) {
                    Ok(()) => encode_status(id, &Status::ok()),
                    Err(code) => encode_status(id, &Status::new(code, Vec::new())),
                }
            } else if name.as_slice() == Extension::Hardlink.name().as_bytes() {
                let mut decoder = Decoder::new(&data);
                let old = decoder.string()?.to_vec();
                let new = decoder.string()?.to_vec();
                decoder.finish()?;
                self.events
                    .push(format!("hardlink:{}->{}", lossy(&old), lossy(&new)));
                if self.nodes.contains_key(&new) {
                    return encode_status(
                        id,
                        &Status::new(StatusCode::Failure, b"exists".to_vec()),
                    );
                }
                let Some(node) = self.nodes.get(&old).cloned() else {
                    return encode_status(
                        id,
                        &Status::new(StatusCode::NoSuchFile, b"missing".to_vec()),
                    );
                };
                self.nodes.insert(new.clone(), node);
                self.add_child(&new);
                encode_status(id, &Status::ok())
            } else if name.as_slice() == Extension::Lsetstat.name().as_bytes() {
                let mut decoder = Decoder::new(&data);
                let path = decoder.string()?.to_vec();
                let changes = decoder.attrs()?;
                decoder.finish()?;
                self.events.push(format!("lsetstat:{}", lossy(&path)));
                let Some(node) = self.nodes.get_mut(&path) else {
                    return encode_status(
                        id,
                        &Status::new(StatusCode::NoSuchFile, b"missing".to_vec()),
                    );
                };
                apply_attrs(node, &changes);
                encode_status(id, &Status::ok())
            } else {
                encode_status(id, &Status::new(StatusCode::OpUnsupported, Vec::new()))
            }
        }

        fn handle_open(&mut self, packet: &Packet) -> bower_shared::Result<Packet> {
            let mut decoder = Decoder::new(&packet.payload);
            let id = decoder.u32()?;
            let path = decoder.string()?.to_vec();
            let pflags = decoder.u32()?;
            let changes = decoder.attrs()?;
            decoder.finish()?;
            if let Some(code) = self.error_for(PacketType::Open, &path) {
                return encode_status(id, &Status::new(code, Vec::new()));
            }
            let writing =
                pflags & (SSH_FXF_WRITE | SSH_FXF_CREAT | SSH_FXF_TRUNC | SSH_FXF_APPEND) != 0;
            if !writing {
                if !matches!(self.nodes.get(&path), Some(FakeNode::File { .. })) {
                    return encode_status(
                        id,
                        &Status::new(StatusCode::NoSuchFile, b"missing".to_vec()),
                    );
                }
                let handle = self.next_handle();
                self.handles
                    .insert(handle.clone(), FakeHandle::File { path });
                return encode_handle(id, &Handle::new(handle));
            }
            match self.nodes.get_mut(&path) {
                Some(FakeNode::File { data, attrs }) => {
                    if pflags & SSH_FXF_EXCL != 0 {
                        return encode_status(
                            id,
                            &Status::new(StatusCode::Failure, b"exists".to_vec()),
                        );
                    }
                    if pflags & SSH_FXF_TRUNC != 0 {
                        data.clear();
                        attrs.size = Some(0);
                    }
                }
                Some(_) => {
                    return encode_status(
                        id,
                        &Status::new(StatusCode::Failure, b"not a file".to_vec()),
                    );
                }
                None => {
                    if pflags & SSH_FXF_CREAT == 0 {
                        return encode_status(
                            id,
                            &Status::new(StatusCode::NoSuchFile, b"missing".to_vec()),
                        );
                    }
                    let mode = 0o100000 | (changes.perms.unwrap_or(0o644) & 0o7777);
                    let mut created = attrs(
                        mode,
                        0,
                        changes.uid.unwrap_or(1000),
                        changes.gid.unwrap_or(1001),
                    );
                    if let Some(atime) = changes.atime {
                        created.atime = Some(atime);
                    }
                    if let Some(mtime) = changes.mtime {
                        created.mtime = Some(mtime);
                    }
                    self.nodes.insert(
                        path.clone(),
                        FakeNode::File {
                            data: Vec::new(),
                            attrs: created,
                        },
                    );
                    self.add_child(&path);
                }
            }
            let handle = self.next_handle();
            self.handles
                .insert(handle.clone(), FakeHandle::Write { path });
            encode_handle(id, &Handle::new(handle))
        }

        fn handle_close(&mut self, packet: &Packet) -> bower_shared::Result<Packet> {
            let (id, handle) = id_string(&packet.payload)?;
            let label = match self.handles.remove(&handle) {
                Some(FakeHandle::File { path } | FakeHandle::Write { path }) => {
                    format!("close:{}", lossy(&path))
                }
                Some(FakeHandle::Dir { path, .. }) => format!("close:{}", lossy(&path)),
                None => "close:?".to_string(),
            };
            self.events.push(label);
            self.closed_handles.push(handle);
            encode_status(id, &Status::ok())
        }

        fn handle_read(&mut self, packet: &Packet) -> bower_shared::Result<Packet> {
            let mut decoder = Decoder::new(&packet.payload);
            let id = decoder.u32()?;
            let handle = decoder.string()?.to_vec();
            let offset = decoder.u64()?;
            let len = decoder.u32()?;
            decoder.finish()?;
            self.read_lengths.push(len);
            let path = match self.handles.get(&handle) {
                Some(FakeHandle::File { path }) => path.clone(),
                _ => {
                    return encode_status(
                        id,
                        &Status::new(StatusCode::Failure, b"handle".to_vec()),
                    );
                }
            };
            let Some(FakeNode::File { data, .. }) = self.nodes.get(&path) else {
                return encode_status(
                    id,
                    &Status::new(StatusCode::NoSuchFile, b"missing".to_vec()),
                );
            };
            if offset >= data.len() as u64 {
                return encode_status(id, &Status::eof());
            }
            let end = offset.saturating_add(u64::from(len)).min(data.len() as u64);
            encode_data(id, &data[offset as usize..end as usize])
        }

        fn handle_write(&mut self, packet: &Packet) -> bower_shared::Result<Packet> {
            let mut decoder = Decoder::new(&packet.payload);
            let id = decoder.u32()?;
            let handle = decoder.string()?.to_vec();
            let offset = decoder.u64()?;
            let chunk = decoder.string()?.to_vec();
            decoder.finish()?;
            self.write_lengths.push(chunk.len() as u32);
            let path = match self.handles.get(&handle) {
                Some(FakeHandle::Write { path }) => path.clone(),
                _ => {
                    return encode_status(
                        id,
                        &Status::new(StatusCode::Failure, b"handle".to_vec()),
                    );
                }
            };
            if let Some(code) = self.error_for(PacketType::Write, &path) {
                return encode_status(id, &Status::new(code, Vec::new()));
            }
            let Some(FakeNode::File { data, attrs }) = self.nodes.get_mut(&path) else {
                return encode_status(
                    id,
                    &Status::new(StatusCode::NoSuchFile, b"missing".to_vec()),
                );
            };
            let start = usize::try_from(offset).unwrap_or(usize::MAX);
            let Some(end) = start.checked_add(chunk.len()) else {
                return encode_status(id, &Status::new(StatusCode::Failure, b"range".to_vec()));
            };
            if end > data.len() {
                data.resize(end, 0);
            }
            data[start..end].copy_from_slice(&chunk);
            attrs.size = Some(data.len() as u64);
            self.events.push(format!("write:{}", lossy(&path)));
            encode_status(id, &Status::ok())
        }

        fn handle_lstat(&mut self, packet: &Packet) -> bower_shared::Result<Packet> {
            let (id, path) = id_string(&packet.payload)?;
            if let Some(code) = self.error_for(PacketType::Lstat, &path) {
                return encode_status(id, &Status::new(code, Vec::new()));
            }
            let Some(node) = self.nodes.get(&path) else {
                return encode_status(
                    id,
                    &Status::new(StatusCode::NoSuchFile, b"missing".to_vec()),
                );
            };
            encode_attrs(id, &node.attrs())
        }

        fn handle_fstat(&mut self, packet: &Packet) -> bower_shared::Result<Packet> {
            let (id, handle) = id_string(&packet.payload)?;
            let path = match self.handles.get(&handle) {
                Some(FakeHandle::File { path } | FakeHandle::Write { path }) => path.clone(),
                _ => {
                    return encode_status(
                        id,
                        &Status::new(StatusCode::Failure, b"handle".to_vec()),
                    );
                }
            };
            let Some(node) = self.nodes.get(&path) else {
                return encode_status(
                    id,
                    &Status::new(StatusCode::NoSuchFile, b"missing".to_vec()),
                );
            };
            let mut current = node.attrs();
            if let FakeNode::File { data, .. } = node {
                current.size = Some(data.len() as u64);
            }
            encode_attrs(id, &current)
        }

        fn handle_setstat(&mut self, packet: &Packet) -> bower_shared::Result<Packet> {
            let mut decoder = Decoder::new(&packet.payload);
            let id = decoder.u32()?;
            let path = decoder.string()?.to_vec();
            let changes = decoder.attrs()?;
            decoder.finish()?;
            self.events.push(format!("setstat:{}", lossy(&path)));
            if let Some(code) = self.error_for(PacketType::Setstat, &path) {
                return encode_status(id, &Status::new(code, Vec::new()));
            }
            let Some(node) = self.nodes.get_mut(&path) else {
                return encode_status(
                    id,
                    &Status::new(StatusCode::NoSuchFile, b"missing".to_vec()),
                );
            };
            apply_attrs(node, &changes);
            encode_status(id, &Status::ok())
        }

        fn handle_opendir(&mut self, packet: &Packet) -> bower_shared::Result<Packet> {
            let (id, path) = id_string(&packet.payload)?;
            if let Some(code) = self.error_for(PacketType::Opendir, &path) {
                return encode_status(id, &Status::new(code, Vec::new()));
            }
            let Some(FakeNode::Dir { children, .. }) = self.nodes.get(&path) else {
                return encode_status(
                    id,
                    &Status::new(StatusCode::NoSuchFile, b"missing".to_vec()),
                );
            };
            let mut names = vec![b".".to_vec(), b"..".to_vec()];
            names.extend(children.iter().cloned());
            let handle = self.next_handle();
            self.handles.insert(
                handle.clone(),
                FakeHandle::Dir {
                    path,
                    names,
                    sent: false,
                },
            );
            encode_handle(id, &Handle::new(handle))
        }

        fn handle_readdir(&mut self, packet: &Packet) -> bower_shared::Result<Packet> {
            let (id, handle) = id_string(&packet.payload)?;
            let rows = match self.handles.get_mut(&handle) {
                Some(FakeHandle::Dir { path, names, sent }) => {
                    if *sent {
                        None
                    } else {
                        *sent = true;
                        Some((path.clone(), names.clone()))
                    }
                }
                _ => {
                    return encode_status(
                        id,
                        &Status::new(StatusCode::NoSuchFile, b"handle".to_vec()),
                    );
                }
            };
            let Some((path, names)) = rows else {
                return encode_status(id, &Status::eof());
            };
            let mut entries = Vec::with_capacity(names.len());
            for name in names {
                let attrs = if name == b"." || name == b".." {
                    Attrs::default()
                } else {
                    let child = join_child(&path, &name);
                    self.nodes
                        .get(&child)
                        .map(FakeNode::attrs)
                        .unwrap_or_default()
                };
                entries.push(NameEntry {
                    name,
                    long_name: Vec::new(),
                    attrs,
                });
            }
            encode_name(id, &entries)
        }

        fn handle_remove(&mut self, packet: &Packet) -> bower_shared::Result<Packet> {
            let (id, path) = id_string(&packet.payload)?;
            if let Some(code) = self.error_for(PacketType::Remove, &path) {
                return encode_status(id, &Status::new(code, Vec::new()));
            }
            match self.nodes.get(&path) {
                None => {
                    return encode_status(
                        id,
                        &Status::new(StatusCode::NoSuchFile, b"missing".to_vec()),
                    );
                }
                Some(FakeNode::Dir { .. }) => {
                    return encode_status(
                        id,
                        &Status::new(StatusCode::Failure, b"not a file".to_vec()),
                    );
                }
                Some(_) => {
                    self.nodes.remove(&path);
                    self.remove_child(&path);
                    self.events.push(format!("remove:{}", lossy(&path)));
                }
            }
            encode_status(id, &Status::ok())
        }

        fn handle_mkdir(&mut self, packet: &Packet) -> bower_shared::Result<Packet> {
            let mut decoder = Decoder::new(&packet.payload);
            let id = decoder.u32()?;
            let path = decoder.string()?.to_vec();
            let changes = decoder.attrs()?;
            decoder.finish()?;
            self.events.push(format!("mkdir:{}", lossy(&path)));
            if let Some(code) = self.error_for(PacketType::Mkdir, &path) {
                return encode_status(id, &Status::new(code, Vec::new()));
            }
            if self.nodes.contains_key(&path) {
                return encode_status(id, &Status::new(StatusCode::Failure, b"exists".to_vec()));
            }
            let mode = 0o040000 | (changes.perms.unwrap_or(0o755) & 0o7777);
            let mut created = attrs(
                mode,
                0,
                changes.uid.unwrap_or(1000),
                changes.gid.unwrap_or(1001),
            );
            if let Some(atime) = changes.atime {
                created.atime = Some(atime);
            }
            if let Some(mtime) = changes.mtime {
                created.mtime = Some(mtime);
            }
            self.nodes.insert(
                path.clone(),
                FakeNode::Dir {
                    attrs: created,
                    children: Vec::new(),
                },
            );
            self.add_child(&path);
            encode_status(id, &Status::ok())
        }

        fn handle_rmdir(&mut self, packet: &Packet) -> bower_shared::Result<Packet> {
            let (id, path) = id_string(&packet.payload)?;
            if let Some(code) = self.error_for(PacketType::Rmdir, &path) {
                return encode_status(id, &Status::new(code, Vec::new()));
            }
            match self.nodes.get(&path) {
                None => {
                    return encode_status(
                        id,
                        &Status::new(StatusCode::NoSuchFile, b"missing".to_vec()),
                    );
                }
                Some(FakeNode::Dir { .. }) => {
                    let prefix = child_prefix(&path);
                    if self.nodes.keys().any(|key| key.starts_with(&prefix)) {
                        return encode_status(
                            id,
                            &Status::new(StatusCode::Failure, b"not empty".to_vec()),
                        );
                    }
                    self.nodes.remove(&path);
                    self.remove_child(&path);
                    self.events.push(format!("rmdir:{}", lossy(&path)));
                }
                Some(_) => {
                    return encode_status(
                        id,
                        &Status::new(StatusCode::Failure, b"not a folder".to_vec()),
                    );
                }
            }
            encode_status(id, &Status::ok())
        }

        fn handle_rename(&mut self, packet: &Packet) -> bower_shared::Result<Packet> {
            let mut decoder = Decoder::new(&packet.payload);
            let id = decoder.u32()?;
            let old = decoder.string()?.to_vec();
            let new = decoder.string()?.to_vec();
            decoder.finish()?;
            self.events
                .push(format!("rename:{}->{}", lossy(&old), lossy(&new)));
            if let Some(code) = self.error_for(PacketType::Rename, &old) {
                return encode_status(id, &Status::new(code, Vec::new()));
            }
            match self.rename_paths(&old, &new, false) {
                Ok(()) => encode_status(id, &Status::ok()),
                Err(code) => encode_status(id, &Status::new(code, Vec::new())),
            }
        }

        fn handle_readlink(&mut self, packet: &Packet) -> bower_shared::Result<Packet> {
            let (id, path) = id_string(&packet.payload)?;
            if let Some(code) = self.error_for(PacketType::Readlink, &path) {
                return encode_status(id, &Status::new(code, Vec::new()));
            }
            let Some(FakeNode::Symlink { target, .. }) = self.nodes.get(&path) else {
                return encode_status(
                    id,
                    &Status::new(StatusCode::NoSuchFile, b"missing".to_vec()),
                );
            };
            encode_name(
                id,
                &[NameEntry {
                    name: target.clone(),
                    long_name: Vec::new(),
                    attrs: Attrs::default(),
                }],
            )
        }

        fn handle_symlink(&mut self, packet: &Packet) -> bower_shared::Result<Packet> {
            let mut decoder = Decoder::new(&packet.payload);
            let id = decoder.u32()?;
            let target = decoder.string()?.to_vec();
            let link = decoder.string()?.to_vec();
            decoder.finish()?;
            self.events
                .push(format!("symlink:{}->{}", lossy(&target), lossy(&link)));
            if self.nodes.contains_key(&link) {
                return encode_status(id, &Status::new(StatusCode::Failure, b"exists".to_vec()));
            }
            let created = attrs(0o120777, target.len() as u64, 1000, 1001);
            self.nodes.insert(
                link.clone(),
                FakeNode::Symlink {
                    target,
                    attrs: created,
                },
            );
            self.add_child(&link);
            encode_status(id, &Status::ok())
        }
    }

    fn attrs(mode: u32, size: u64, uid: u32, gid: u32) -> Attrs {
        Attrs {
            size: Some(size),
            uid: Some(uid),
            gid: Some(gid),
            perms: Some(mode),
            atime: Some(MODIFIED),
            mtime: Some(MODIFIED),
            extended: Vec::new(),
        }
    }

    fn id_string(payload: &[u8]) -> bower_shared::Result<(u32, Vec<u8>)> {
        let mut decoder = Decoder::new(payload);
        let id = decoder.u32()?;
        let value = decoder.string()?.to_vec();
        decoder.finish()?;
        Ok((id, value))
    }

    fn decode_id_list(blob: &[u8]) -> bower_shared::Result<Vec<u32>> {
        if blob.len() % 4 != 0 {
            return Err(BowerError::parse("the ID list has a bad length"));
        }
        let mut ids = Vec::with_capacity(blob.len() / 4);
        for index in (0..blob.len()).step_by(4) {
            ids.push(u32::from_be_bytes([
                blob[index],
                blob[index + 1],
                blob[index + 2],
                blob[index + 3],
            ]));
        }
        Ok(ids)
    }

    fn name_blob(ids: &[u32], names: &HashMap<u32, String>) -> bower_shared::Result<Vec<u8>> {
        let mut encoder = Encoder::new();
        for &id in ids {
            let name = names.get(&id).map(String::as_str).unwrap_or("");
            encoder.string(name.as_bytes())?;
        }
        Ok(encoder.into_bytes())
    }

    fn join_child(dir: &[u8], name: &[u8]) -> Vec<u8> {
        if dir == b"/" {
            let mut path = b"/".to_vec();
            path.extend_from_slice(name);
            path
        } else {
            let mut path = dir.to_vec();
            path.push(b'/');
            path.extend_from_slice(name);
            path
        }
    }

    fn split_parent(path: &[u8]) -> Option<(Vec<u8>, Vec<u8>)> {
        let index = path.iter().rposition(|&byte| byte == b'/')?;
        let parent = if index == 0 {
            b"/".to_vec()
        } else {
            path[..index].to_vec()
        };
        let name = path[index + 1..].to_vec();
        (!name.is_empty()).then_some((parent, name))
    }

    fn child_prefix(path: &[u8]) -> Vec<u8> {
        let mut prefix = path.to_vec();
        prefix.push(b'/');
        prefix
    }

    fn lossy(path: &[u8]) -> String {
        String::from_utf8_lossy(path).into_owned()
    }

    fn apply_attrs(node: &mut FakeNode, change: &Attrs) {
        match node {
            FakeNode::File { data, attrs } => {
                if let Some(size) = change.size {
                    data.resize(usize::try_from(size).unwrap_or(usize::MAX), 0);
                }
                merge_attrs(attrs, change);
            }
            FakeNode::Dir { attrs, .. } | FakeNode::Symlink { attrs, .. } => {
                merge_attrs(attrs, change);
            }
        }
    }

    fn merge_attrs(current: &mut Attrs, change: &Attrs) {
        if let Some(size) = change.size {
            current.size = Some(size);
        }
        if let Some(uid) = change.uid {
            current.uid = Some(uid);
        }
        if let Some(gid) = change.gid {
            current.gid = Some(gid);
        }
        if let Some(mode) = change.perms {
            let kind = current.perms.unwrap_or(0) & 0o170000;
            current.perms = Some(kind | (mode & 0o7777));
        }
        if let Some(atime) = change.atime {
            current.atime = Some(atime);
        }
        if let Some(mtime) = change.mtime {
            current.mtime = Some(mtime);
        }
    }

    struct TestBackend {
        server: Option<FakeServer>,
        pool: Arc<SshPool>,
        storage: SshStorage,
        session: SshSession,
    }

    impl TestBackend {
        fn start(state: Arc<Mutex<FakeSftp>>) -> Self {
            let handler_state = Arc::clone(&state);
            let mut server = FakeServer::start(move |packet| {
                let mut guard = handler_state
                    .lock()
                    .unwrap_or_else(|error| error.into_inner());
                guard.handle(packet)
            });
            let client = server.take_client();
            let pool = Arc::new(SshPool::with_program("ssh"));
            pool.attach_io(SESSION, DEST, Box::new(client), Arc::new(TestControl))
                .expect("the fake session attaches");
            let storage = SshStorage::new(Arc::clone(&pool));
            Self {
                server: Some(server),
                pool,
                storage,
                session: SESSION,
            }
        }

        fn stop(mut self) {
            self.pool.close(self.session);
            if let Some(server) = self.server.take() {
                server.finish().expect("the fake server stops");
            }
        }
    }

    impl Drop for TestBackend {
        fn drop(&mut self) {
            self.pool.close(self.session);
            if let Some(server) = self.server.take() {
                let _ = server.finish();
            }
        }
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

    fn read_range(storage: &SshStorage, at: &Location, range: Range<u64>) -> Vec<u8> {
        let mut reader = storage.read(at, range).expect("the range opens");
        let mut bytes = Vec::new();
        std::io::Read::read_to_end(&mut reader, &mut bytes).expect("the range reads");
        bytes
    }

    #[test]
    fn ssh_read_connects_a_missing_session_before_the_first_read() {
        let pool = Arc::new(SshPool::with_program("/nonexistent/bower-ssh"));
        let storage = SshStorage::new(pool);
        let at = ssh_at(SshSession(42), b"/srv");
        let error = storage
            .read_dir(&at)
            .expect_err("the missing program fails");
        assert_eq!(error.kind, ErrorKind::NotFound);
        assert!(error.message.contains("bower-ssh"), "{}", error.message);
        assert!(
            !error.message.contains("does not exist"),
            "the backend tries to connect before it reports a missing session: {}",
            error.message
        );
    }

    #[test]
    fn ssh_read_probes_the_advertised_remote_home() {
        let state = Arc::new(Mutex::new(FakeSftp::new()));
        {
            let mut fake = state.lock().expect("the state lock");
            fake.advertise(Extension::HomeDirectory);
            fake.home = Some(b"/home/ada".to_vec());
        }
        let backend = TestBackend::start(Arc::clone(&state));
        let at = ssh_at(backend.session, b"/");
        let home = backend
            .storage
            .home_at(backend.session, &at)
            .expect("the home probe runs");
        assert_eq!(home, b"/home/ada");
        backend.stop();
    }

    #[test]
    fn ssh_read_lists_raw_names_dot_files_and_symlinks() {
        let state = Arc::new(Mutex::new(FakeSftp::new()));
        {
            let mut fake = state.lock().expect("the state lock");
            fake.dir(
                b"/srv",
                vec![
                    b"raw-\xff.bin".to_vec(),
                    b".dot".to_vec(),
                    b"sub".to_vec(),
                    b"abs".to_vec(),
                ],
            );
            fake.file(b"/srv/raw-\xff.bin", b"raw");
            fake.file(b"/srv/.dot", b"dot");
            fake.dir(b"/srv/sub", vec![b"link".to_vec()]);
            fake.symlink(b"/srv/sub/link", b"../raw-\xff.bin");
            fake.symlink(b"/srv/abs", b"/etc/hosts");
        }
        let backend = TestBackend::start(Arc::clone(&state));
        let at = ssh_at(backend.session, b"/srv");
        let listing = backend.storage.read_dir(&at).expect("the directory reads");
        assert!(listing.readable);
        assert!(!listing.truncated);
        assert_eq!(listing.len(), 4);
        assert!(!listing.entries.iter().any(|entry| entry.name == "."));
        assert!(!listing.entries.iter().any(|entry| entry.name == ".."));
        let raw = listing
            .entries
            .iter()
            .find(|entry| entry.name.as_bytes() == b"raw-\xff.bin")
            .expect("the raw name row");
        assert_eq!(raw.kind, Kind::File);
        assert_eq!(raw.size, 3);
        assert_eq!(raw.uid, 1000);
        assert_eq!(raw.gid, 1001);
        assert_eq!(raw.perms, Some(Perms::new(0o644)));
        assert_eq!(
            raw.modified,
            Some(UNIX_EPOCH + Duration::from_secs(u64::from(MODIFIED)))
        );
        let dot = listing
            .entries
            .iter()
            .find(|entry| entry.name.as_bytes() == b".dot")
            .expect("the dot row");
        assert!(dot.hidden);
        let absolute = listing
            .entries
            .iter()
            .find(|entry| entry.name.as_bytes() == b"abs")
            .expect("the absolute link");
        assert_eq!(absolute.kind, Kind::Symlink);
        let target = absolute.link_to.as_ref().expect("the link target");
        assert_eq!(target.path, PathBuf::from("/etc/hosts"));
        assert_eq!(target.scheme, at.scheme);

        let sub_at = ssh_at(backend.session, b"/srv/sub");
        let sub = backend.storage.read_dir(&sub_at).expect("the sub reads");
        let link = sub
            .entries
            .iter()
            .find(|entry| entry.name.as_bytes() == b"link")
            .expect("the relative link");
        assert_eq!(link.kind, Kind::Symlink);
        assert_eq!(
            link.link_to
                .as_ref()
                .expect("the target")
                .path
                .as_os_str()
                .as_bytes(),
            b"/srv/raw-\xff.bin"
        );

        let link_at = ssh_at(backend.session, b"/srv/sub/link");
        let entry = backend.storage.stat(&link_at).expect("the link stats");
        assert_eq!(entry.name.as_bytes(), b"link");
        assert_eq!(entry.kind, Kind::Symlink);
        assert_eq!(
            entry.link_to,
            Some(ssh_at(backend.session, b"/srv/raw-\xff.bin"))
        );
        backend.stop();
    }

    #[test]
    fn ssh_read_keeps_raw_paths_in_stat_and_read() {
        let state = Arc::new(Mutex::new(FakeSftp::new()));
        {
            let mut fake = state.lock().expect("the state lock");
            fake.dir(b"/srv", vec![b"raw-\xff.bin".to_vec()]);
            fake.file(b"/srv/raw-\xff.bin", b"raw bytes");
        }
        let backend = TestBackend::start(Arc::clone(&state));
        let at = ssh_at(backend.session, b"/srv/raw-\xff.bin");
        let entry = backend.storage.stat(&at).expect("the raw path stats");
        assert_eq!(entry.name.as_bytes(), b"raw-\xff.bin");
        assert_eq!(entry.size, 9);
        assert_eq!(
            backend
                .storage
                .read_prefix(&at, 4)
                .expect("the prefix reads"),
            b"raw "
        );
        backend.stop();
    }

    #[test]
    fn ssh_read_reads_ranges_and_prefixes() {
        let state = Arc::new(Mutex::new(FakeSftp::new()));
        {
            let mut fake = state.lock().expect("the state lock");
            fake.dir(b"/srv", vec![b"data.bin".to_vec()]);
            fake.file(b"/srv/data.bin", b"0123456789abcdef");
        }
        let backend = TestBackend::start(Arc::clone(&state));
        let at = ssh_at(backend.session, b"/srv/data.bin");
        assert_eq!(read_range(&backend.storage, &at, 4..10), b"456789");
        assert_eq!(read_range(&backend.storage, &at, 14..30), b"ef");
        assert_eq!(read_range(&backend.storage, &at, 30..40), b"");
        assert_eq!(
            backend.storage.read_prefix(&at, 5).expect("the prefix"),
            b"01234"
        );
        assert_eq!(
            backend
                .storage
                .read_prefix(&at, 100)
                .expect("the full prefix"),
            b"0123456789abcdef"
        );
        let closed = state.lock().expect("the state lock").closed_handles.clone();
        assert!(!closed.is_empty(), "each open handle closes");
        backend.stop();
    }

    #[test]
    fn ssh_read_caps_requests_to_the_negotiated_limits() {
        let state = Arc::new(Mutex::new(FakeSftp::new()));
        {
            let mut fake = state.lock().expect("the state lock");
            fake.limits = Some(Limits {
                max_packet_length: 1024,
                max_read_length: 5,
                max_write_length: 7,
                max_open_handles: 2,
            });
            fake.advertise(Extension::Limits);
            fake.dir(b"/srv", vec![b"big.bin".to_vec()]);
            fake.file(b"/srv/big.bin", b"abcdefghijklmnopq");
        }
        let backend = TestBackend::start(Arc::clone(&state));
        let at = ssh_at(backend.session, b"/srv/big.bin");
        let bytes = backend
            .storage
            .read_prefix(&at, 17)
            .expect("the file reads");
        assert_eq!(bytes, b"abcdefghijklmnopq");
        let lengths = state.lock().expect("the state lock").read_lengths.clone();
        assert_eq!(lengths, vec![5, 5, 5, 2]);
        backend.stop();
    }

    #[test]
    fn ssh_read_uses_the_name_cache_and_clears_it_on_restart() {
        let first = Arc::new(Mutex::new(FakeSftp::new()));
        {
            let mut fake = first.lock().expect("the state lock");
            fake.advertise(Extension::UsersGroupsById);
            fake.names.users.insert(1000, "ada".to_string());
            fake.names.groups.insert(1001, "staff".to_string());
        }
        let handler_state = Arc::clone(&first);
        let mut server = FakeServer::start(move |packet| {
            let mut guard = handler_state
                .lock()
                .unwrap_or_else(|error| error.into_inner());
            guard.handle(packet)
        });
        let client = server.take_client();
        let pool = Arc::new(SshPool::with_program("ssh"));
        pool.attach_io(SESSION, DEST, Box::new(client), Arc::new(TestControl))
            .expect("the first session attaches");
        let storage = SshStorage::new(Arc::clone(&pool));
        let at = ssh_at(SESSION, b"/srv");
        let names = storage
            .lookup_ids(&at, &[1000], &[1001])
            .expect("the lookup runs");
        assert_eq!(names.users.get(&1000).map(String::as_str), Some("ada"));
        assert_eq!(names.groups.get(&1001).map(String::as_str), Some("staff"));
        let again = storage
            .lookup_ids(&at, &[1000], &[1001])
            .expect("the cached lookup runs");
        assert_eq!(again, names);
        let requests = first
            .lock()
            .expect("the state lock")
            .lookup_requests
            .clone();
        assert_eq!(requests.len(), 1, "the second lookup uses the cache");
        let mixed = storage
            .lookup_ids(&at, &[1000, 0], &[])
            .expect("the mixed lookup runs");
        assert_eq!(mixed.users.get(&1000).map(String::as_str), Some("ada"));
        assert!(!mixed.users.contains_key(&0));
        let requests = first
            .lock()
            .expect("the state lock")
            .lookup_requests
            .clone();
        assert_eq!(requests.len(), 2);
        assert_eq!(requests[1].0, vec![0]);
        assert!(requests[1].1.is_empty());

        pool.close(SESSION);
        server.finish().expect("the first server stops");

        let second = Arc::new(Mutex::new(FakeSftp::new()));
        {
            let mut fake = second.lock().expect("the state lock");
            fake.advertise(Extension::UsersGroupsById);
            fake.names.users.insert(1000, "grace".to_string());
        }
        let handler_state = Arc::clone(&second);
        let mut server = FakeServer::start(move |packet| {
            let mut guard = handler_state
                .lock()
                .unwrap_or_else(|error| error.into_inner());
            guard.handle(packet)
        });
        let client = server.take_client();
        pool.attach_io(SESSION, DEST, Box::new(client), Arc::new(TestControl))
            .expect("the second session attaches");
        let fresh = storage
            .lookup_ids(&at, &[1000], &[])
            .expect("the fresh lookup runs");
        assert_eq!(fresh.users.get(&1000).map(String::as_str), Some("grace"));
        let requests = second
            .lock()
            .expect("the state lock")
            .lookup_requests
            .clone();
        assert_eq!(requests.len(), 1, "the new session requests the name again");
        pool.close(SESSION);
        drop(storage);
        server.finish().expect("the second server stops");
    }

    #[test]
    fn ssh_read_checksum_and_folder_size_use_the_backend() {
        let state = Arc::new(Mutex::new(FakeSftp::new()));
        {
            let mut fake = state.lock().expect("the state lock");
            fake.dir(
                b"/tree",
                vec![b"a.bin".to_vec(), b"sub".to_vec(), b"link".to_vec()],
            );
            fake.file(b"/tree/a.bin", b"abc");
            fake.dir(b"/tree/sub", vec![b"b.bin".to_vec()]);
            fake.file(b"/tree/sub/b.bin", b"1234567");
            fake.symlink(b"/tree/link", b"sub");
        }
        let backend = TestBackend::start(Arc::clone(&state));
        let abc = ssh_at(backend.session, b"/tree/a.bin");
        let digest = crate::checksum::sha256_stream(&backend.storage, &abc, |_| {})
            .expect("the checksum runs");
        assert_eq!(
            digest,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        let root = ssh_at(backend.session, b"/tree");
        let total = crate::size::folder_size(&backend.storage, &root).expect("the size runs");
        assert_eq!(total, 13);
        backend.stop();
    }

    #[test]
    fn ssh_read_extensions_fall_back_when_absent() {
        let state = Arc::new(Mutex::new(FakeSftp::new()));
        {
            let mut fake = state.lock().expect("the state lock");
            fake.dir(b"/srv", vec![]);
            fake.names.users.insert(1000, "ada".to_string());
        }
        let backend = TestBackend::start(Arc::clone(&state));
        let at = ssh_at(backend.session, b"/srv");
        assert_eq!(
            backend.storage.free_space(&at).expect("the free space"),
            None
        );
        let names = backend
            .storage
            .lookup_ids(&at, &[1000], &[1001])
            .expect("the lookup runs");
        assert!(names.users.is_empty());
        assert!(names.groups.is_empty());
        let fake = state.lock().expect("the state lock");
        assert!(fake.lookup_requests.is_empty());
        assert!(fake.statvfs_paths.is_empty());
        drop(fake);
        backend.stop();
    }

    #[test]
    fn ssh_read_extensions_supply_free_space_and_names() {
        let state = Arc::new(Mutex::new(FakeSftp::new()));
        {
            let mut fake = state.lock().expect("the state lock");
            fake.advertise(Extension::Statvfs);
            fake.advertise(Extension::UsersGroupsById);
            fake.dir(b"/srv", vec![b"a".to_vec()]);
            fake.statvfs = Some([4096, 4096, 100, 20, 10, 0, 0, 0, 0, 0, 255]);
            fake.names.users.insert(1000, "ada".to_string());
            fake.names.groups.insert(1001, "staff".to_string());
        }
        let backend = TestBackend::start(Arc::clone(&state));
        let at = ssh_at(backend.session, b"/srv");
        assert_eq!(
            backend.storage.free_space(&at).expect("the free space"),
            Some(40960)
        );
        let names = backend
            .storage
            .lookup_ids(&at, &[1000], &[1001])
            .expect("the lookup runs");
        assert_eq!(names.users.get(&1000).map(String::as_str), Some("ada"));
        assert_eq!(names.groups.get(&1001).map(String::as_str), Some("staff"));
        let fake = state.lock().expect("the state lock");
        assert_eq!(fake.statvfs_paths, vec![b"/srv".to_vec()]);
        assert_eq!(fake.lookup_requests.len(), 1);
        drop(fake);
        backend.stop();
    }

    #[test]
    fn ssh_read_rejects_a_wrong_extension_version() {
        let state = Arc::new(Mutex::new(FakeSftp::new()));
        {
            let mut fake = state.lock().expect("the state lock");
            fake.advertise_version(Extension::UsersGroupsById, "2");
            fake.advertise_version(Extension::Statvfs, "1");
            fake.dir(b"/srv", vec![]);
            fake.names.users.insert(1000, "ada".to_string());
            fake.statvfs = Some([1; 11]);
        }
        let backend = TestBackend::start(Arc::clone(&state));
        let at = ssh_at(backend.session, b"/srv");
        assert_eq!(
            backend.storage.free_space(&at).expect("the free space"),
            None
        );
        let names = backend
            .storage
            .lookup_ids(&at, &[1000], &[])
            .expect("the lookup runs");
        assert!(names.users.is_empty());
        let fake = state.lock().expect("the state lock");
        assert!(fake.statvfs_paths.is_empty());
        assert!(fake.lookup_requests.is_empty());
        drop(fake);
        backend.stop();
    }

    #[test]
    fn ssh_read_maps_status_codes_to_errors() {
        let state = Arc::new(Mutex::new(FakeSftp::new()));
        {
            let mut fake = state.lock().expect("the state lock");
            fake.dir(b"/srv", vec![b"denied".to_vec(), b"special".to_vec()]);
            fake.file(b"/srv/denied", b"secret");
            fake.file(b"/srv/special", b"data");
            fake.fail(
                PacketType::Lstat,
                b"/srv/denied",
                StatusCode::PermissionDenied,
            );
            fake.fail(
                PacketType::Open,
                b"/srv/denied",
                StatusCode::PermissionDenied,
            );
            fake.fail(PacketType::Open, b"/srv/special", StatusCode::OpUnsupported);
            fake.fail(
                PacketType::Opendir,
                b"/srv/denied",
                StatusCode::PermissionDenied,
            );
        }
        let backend = TestBackend::start(Arc::clone(&state));
        let missing = ssh_at(backend.session, b"/srv/missing");
        let error = backend
            .storage
            .stat(&missing)
            .expect_err("the entry is missing");
        assert_eq!(error.kind, ErrorKind::NotFound);
        assert_eq!(error.at, Some(missing.clone()));
        let denied = ssh_at(backend.session, b"/srv/denied");
        let error = backend
            .storage
            .stat(&denied)
            .expect_err("the entry is denied");
        assert_eq!(error.kind, ErrorKind::Denied);
        let error = backend
            .storage
            .read_prefix(&denied, 2)
            .expect_err("the read is denied");
        assert_eq!(error.kind, ErrorKind::Denied);
        let special = ssh_at(backend.session, b"/srv/special");
        let error = backend
            .storage
            .read(&special, 0..2)
            .err()
            .expect("the open fails");
        assert_eq!(error.kind, ErrorKind::NotSupported);
        let error = backend
            .storage
            .read_dir(&denied)
            .expect_err("the directory is denied");
        assert_eq!(error.kind, ErrorKind::Denied);
        backend.stop();
    }

    #[test]
    fn ssh_read_watch_mounts_and_trash_refusal() {
        let pool = Arc::new(SshPool::with_program("ssh"));
        let storage = SshStorage::new(pool);
        let at = ssh_at(SESSION, b"/srv");
        assert!(storage.mounts().expect("the mounts read").is_empty());
        let events = Arc::new(Mutex::new(Vec::<WatchEvent>::new()));
        let sink_events = Arc::clone(&events);
        let sink = WatchSink::new(move |event| {
            sink_events.lock().expect("the event lock").push(event);
        });
        let handle = storage.watch(&at, sink).expect("the watch starts");
        drop(handle);
        assert!(events.lock().expect("the event lock").is_empty());
        let error = storage.trash(&at).expect_err("the trash refuses");
        assert_eq!(error.kind, ErrorKind::NotSupported);
        assert_eq!(error.message, REMOTE_TRASH);
        assert!(error.message.contains("trash"));
        assert_eq!(error.at, Some(at));
    }

    fn node<'a>(fake: &'a FakeSftp, path: &[u8]) -> &'a FakeNode {
        fake.nodes
            .get(path)
            .unwrap_or_else(|| panic!("the node {} is missing", lossy(path)))
    }

    fn file_data(fake: &FakeSftp, path: &[u8]) -> Vec<u8> {
        match node(fake, path) {
            FakeNode::File { data, .. } => data.clone(),
            _ => panic!("the node {} is not a file", lossy(path)),
        }
    }

    fn node_attrs(fake: &FakeSftp, path: &[u8]) -> Attrs {
        node(fake, path).attrs()
    }

    fn progress_log() -> (Progress, Arc<Mutex<Vec<ProgressMsg>>>) {
        let log = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&log);
        let progress = Progress::new(move |message| {
            sink.lock().expect("the progress lock").push(message);
        });
        (progress, log)
    }

    fn event_at(events: &[String], needle: &str) -> usize {
        events
            .iter()
            .position(|event| event == needle)
            .unwrap_or_else(|| panic!("the event {needle} is missing in {events:?}"))
    }

    #[test]
    fn ssh_write_stream_chunks_and_fsyncs_before_close() {
        let state = Arc::new(Mutex::new(FakeSftp::new()));
        {
            let mut fake = state.lock().expect("the state lock");
            fake.advertise(Extension::Limits);
            fake.advertise(Extension::Fsync);
            fake.limits = Some(Limits {
                max_packet_length: 1024,
                max_read_length: 8,
                max_write_length: 5,
                max_open_handles: 1,
            });
            fake.dir(b"/srv", vec![]);
        }
        let backend = TestBackend::start(Arc::clone(&state));
        let at = ssh_at(backend.session, b"/srv/out.bin");
        let data = b"0123456789ab";
        let (watch, log) = progress_log();
        let mut reader = std::io::Cursor::new(data.as_slice());
        backend
            .storage
            .write_stream(
                &at,
                &mut reader,
                Some(data.len() as u64),
                watch,
                &CancelToken::new(),
            )
            .expect("the stream writes");
        let fake = state.lock().expect("the state lock");
        assert_eq!(file_data(&fake, b"/srv/out.bin"), data);
        assert_eq!(fake.write_lengths, vec![5, 5, 2]);
        let last_write = fake
            .events
            .iter()
            .rposition(|event| event.starts_with("write:"))
            .expect("a write event");
        let fsync = event_at(&fake.events, "fsync");
        let close = fake
            .events
            .iter()
            .position(|event| event.starts_with("close:"))
            .expect("a close event");
        assert!(
            last_write < fsync && fsync < close,
            "fsync runs after the writes and before close: {:?}",
            fake.events
        );
        assert!(!fake.events.iter().any(|event| event.starts_with("remove:")));
        drop(fake);
        assert_eq!(
            *log.lock().expect("the progress lock"),
            vec![
                ProgressMsg::Bytes(5),
                ProgressMsg::Bytes(10),
                ProgressMsg::Bytes(12),
                ProgressMsg::Done,
            ]
        );
        backend.stop();
    }

    #[test]
    fn ssh_write_stream_cancel_removes_the_partial_target() {
        let state = Arc::new(Mutex::new(FakeSftp::new()));
        {
            let mut fake = state.lock().expect("the state lock");
            fake.advertise(Extension::Limits);
            fake.limits = Some(Limits {
                max_packet_length: 1024,
                max_read_length: 8,
                max_write_length: 4,
                max_open_handles: 1,
            });
            fake.dir(b"/srv", vec![]);
        }
        let backend = TestBackend::start(Arc::clone(&state));
        let at = ssh_at(backend.session, b"/srv/out.bin");
        let token = CancelToken::new();
        let trigger = token.clone();
        let log = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&log);
        let watch = Progress::new(move |message| {
            sink.lock()
                .expect("the progress lock")
                .push(message.clone());
            if matches!(message, ProgressMsg::Bytes(_)) {
                trigger.cancel();
            }
        });
        let mut reader = std::io::Cursor::new(b"abcdefghij".as_slice());
        let error = backend
            .storage
            .write_stream(&at, &mut reader, None, watch, &token)
            .expect_err("the cancel stops the write");
        assert_eq!(error.kind, ErrorKind::Cancelled);
        let fake = state.lock().expect("the state lock");
        assert!(!fake.nodes.contains_key(&b"/srv/out.bin"[..]));
        assert_eq!(fake.write_lengths, vec![4]);
        assert!(fake.events.iter().any(|event| event.starts_with("remove:")));
        assert!(fake.events.iter().any(|event| event.starts_with("close:")));
        assert!(!fake.events.iter().any(|event| event == "fsync"));
        drop(fake);
        assert_eq!(
            *log.lock().expect("the progress lock"),
            vec![ProgressMsg::Bytes(4)]
        );
        backend.stop();
    }

    #[test]
    fn ssh_write_stream_failed_fsync_removes_the_partial_target() {
        let state = Arc::new(Mutex::new(FakeSftp::new()));
        {
            let mut fake = state.lock().expect("the state lock");
            fake.advertise(Extension::Fsync);
            fake.fail_extension(Extension::Fsync, StatusCode::Failure);
            fake.dir(b"/srv", vec![]);
        }
        let backend = TestBackend::start(Arc::clone(&state));
        let at = ssh_at(backend.session, b"/srv/out.bin");
        let (watch, _log) = progress_log();
        let mut reader = std::io::Cursor::new(b"payload".as_slice());
        let error = backend
            .storage
            .write_stream(&at, &mut reader, None, watch, &CancelToken::new())
            .expect_err("the fsync failure fails the write");
        assert_eq!(error.kind, ErrorKind::Io);
        let fake = state.lock().expect("the state lock");
        assert!(!fake.nodes.contains_key(&b"/srv/out.bin"[..]));
        let fsync = event_at(&fake.events, "fsync");
        let close = fake
            .events
            .iter()
            .position(|event| event.starts_with("close:"))
            .expect("a close event");
        let remove = fake
            .events
            .iter()
            .position(|event| event.starts_with("remove:"))
            .expect("a remove event");
        assert!(fsync < close && close < remove, "events {:?}", fake.events);
        drop(fake);
        backend.stop();
    }

    #[test]
    fn ssh_write_creates_a_folder_a_file_and_file_bytes() {
        let state = Arc::new(Mutex::new(FakeSftp::new()));
        {
            let mut fake = state.lock().expect("the state lock");
            fake.dir(b"/srv", vec![]);
        }
        let backend = TestBackend::start(Arc::clone(&state));
        let dir = ssh_at(backend.session, b"/srv/sub");
        backend.storage.create_dir(&dir).expect("the folder makes");
        let file = ssh_at(backend.session, b"/srv/sub/new.txt");
        backend.storage.create_file(&file).expect("the file makes");
        assert!(matches!(
            node(&state.lock().expect("the state lock"), b"/srv/sub"),
            FakeNode::Dir { .. }
        ));
        assert!(matches!(
            node(&state.lock().expect("the state lock"), b"/srv/sub/new.txt"),
            FakeNode::File { .. }
        ));
        assert!(file_data(&state.lock().expect("the state lock"), b"/srv/sub/new.txt").is_empty());
        let error = backend
            .storage
            .create_file(&file)
            .expect_err("the existing file rejects create");
        assert_eq!(error.kind, ErrorKind::Io);
        backend
            .storage
            .write(&file, b"hello")
            .expect("the bytes write");
        let fake = state.lock().expect("the state lock");
        assert_eq!(file_data(&fake, b"/srv/sub/new.txt"), b"hello");
        assert!(fake.events.iter().any(|event| event == "mkdir:/srv/sub"));
        assert!(!fake.events.iter().any(|event| event == "fsync"));
        drop(fake);
        backend.stop();
    }

    #[test]
    fn ssh_write_removes_a_tree_and_refuses_trash_beside_mounts() {
        let state = Arc::new(Mutex::new(FakeSftp::new()));
        {
            let mut fake = state.lock().expect("the state lock");
            fake.dir(
                b"/tree",
                vec![b"file.txt".to_vec(), b"sub".to_vec(), b"link".to_vec()],
            );
            fake.file(b"/tree/file.txt", b"data");
            fake.dir(b"/tree/sub", vec![b"inner".to_vec()]);
            fake.file(b"/tree/sub/inner", b"x");
            fake.dir(b"/outside", vec![b"keep".to_vec()]);
            fake.file(b"/outside/keep", b"keep");
            fake.symlink(b"/tree/link", b"/outside");
        }
        let backend = TestBackend::start(Arc::clone(&state));
        let root = ssh_at(backend.session, b"/tree");
        backend.storage.remove(&root).expect("the tree removes");
        let fake = state.lock().expect("the state lock");
        assert!(
            !fake
                .nodes
                .keys()
                .any(|key| key == b"/tree" || key.starts_with(b"/tree/")),
            "no tree node remains"
        );
        assert_eq!(file_data(&fake, b"/outside/keep"), b"keep");
        let tree_rmdir = event_at(&fake.events, "rmdir:/tree");
        let sub_rmdir = event_at(&fake.events, "rmdir:/tree/sub");
        assert!(sub_rmdir < tree_rmdir, "children remove before the parent");
        drop(fake);
        assert!(backend.storage.mounts().expect("the mounts").is_empty());
        let error = backend
            .storage
            .trash(&root)
            .expect_err("the trash refuses a remote entry");
        assert_eq!(error.kind, ErrorKind::NotSupported);
        assert_eq!(error.message, REMOTE_TRASH);
        assert_eq!(error.at, Some(root));
        backend.stop();
    }

    #[test]
    fn ssh_write_rename_uses_posix_rename_to_overwrite() {
        let state = Arc::new(Mutex::new(FakeSftp::new()));
        {
            let mut fake = state.lock().expect("the state lock");
            fake.advertise(Extension::PosixRename);
            fake.dir(b"/srv", vec![b"a".to_vec(), b"b".to_vec()]);
            fake.file(b"/srv/a", b"fresh");
            fake.file(b"/srv/b", b"old");
        }
        let backend = TestBackend::start(Arc::clone(&state));
        let from = ssh_at(backend.session, b"/srv/a");
        let to = ssh_at(backend.session, b"/srv/b");
        backend.storage.rename(&from, &to).expect("the rename runs");
        let fake = state.lock().expect("the state lock");
        assert!(!fake.nodes.contains_key(&b"/srv/a"[..]));
        assert_eq!(file_data(&fake, b"/srv/b"), b"fresh");
        assert!(
            fake.events
                .iter()
                .any(|event| event == "posix-rename:/srv/a->/srv/b")
        );
        assert!(!fake.events.iter().any(|event| event.starts_with("rename:")));
        drop(fake);
        backend.stop();
    }

    #[test]
    fn ssh_write_rename_without_posix_refuses_overwrite() {
        let state = Arc::new(Mutex::new(FakeSftp::new()));
        {
            let mut fake = state.lock().expect("the state lock");
            fake.dir(b"/srv", vec![b"a".to_vec(), b"b".to_vec()]);
            fake.file(b"/srv/a", b"fresh");
            fake.file(b"/srv/b", b"old");
        }
        let backend = TestBackend::start(Arc::clone(&state));
        let from = ssh_at(backend.session, b"/srv/a");
        let free = ssh_at(backend.session, b"/srv/c");
        backend
            .storage
            .rename(&from, &free)
            .expect("a free target renames");
        let target = ssh_at(backend.session, b"/srv/b");
        let error = backend
            .storage
            .rename(&free, &target)
            .expect_err("the overwrite refuses");
        assert_eq!(error.kind, ErrorKind::Conflict);
        assert!(error.message.contains("posix-rename@openssh.com"));
        assert!(error.message.contains("existing target"));
        assert_eq!(error.at, Some(target));
        let fake = state.lock().expect("the state lock");
        assert_eq!(file_data(&fake, b"/srv/c"), b"fresh");
        assert_eq!(file_data(&fake, b"/srv/b"), b"old");
        let renames = fake
            .events
            .iter()
            .filter(|event| event.starts_with("rename:"))
            .count();
        assert_eq!(renames, 1, "only the free target sends standard rename");
        assert!(
            fake.events
                .iter()
                .any(|event| event == "rename:/srv/a->/srv/c")
        );
        drop(fake);
        backend.stop();
    }

    #[test]
    fn ssh_write_copy_uses_chunked_copy_data() {
        let state = Arc::new(Mutex::new(FakeSftp::new()));
        {
            let mut fake = state.lock().expect("the state lock");
            fake.advertise(Extension::CopyData);
            fake.advertise(Extension::Limits);
            fake.limits = Some(Limits {
                max_packet_length: 1024,
                max_read_length: 4,
                max_write_length: 4,
                max_open_handles: 2,
            });
            fake.dir(b"/srv", vec![b"source".to_vec()]);
            fake.file(b"/srv/source", b"0123456789");
        }
        let backend = TestBackend::start(Arc::clone(&state));
        let from = ssh_at(backend.session, b"/srv/source");
        let to = ssh_at(backend.session, b"/srv/target");
        let (watch, log) = progress_log();
        backend
            .storage
            .copy(&from, &to, watch, &CancelToken::new())
            .expect("the copy runs");
        let fake = state.lock().expect("the state lock");
        assert_eq!(file_data(&fake, b"/srv/source"), b"0123456789");
        assert_eq!(file_data(&fake, b"/srv/target"), b"0123456789");
        assert_eq!(fake.copy_data_lengths, vec![4, 4, 2]);
        assert!(fake.events.iter().any(|event| event == "copy-data:4"));
        assert!(fake.events.iter().any(|event| event == "copy-data:2"));
        assert!(!fake.events.iter().any(|event| event.starts_with("write:")));
        assert!(fake.read_lengths.is_empty());
        assert!(!fake.events.iter().any(|event| event.starts_with("remove:")));
        drop(fake);
        assert_eq!(
            *log.lock().expect("the progress lock"),
            vec![
                ProgressMsg::Bytes(4),
                ProgressMsg::Bytes(8),
                ProgressMsg::Bytes(10),
                ProgressMsg::Done,
            ]
        );
        backend.stop();
    }

    #[test]
    fn ssh_write_copy_without_copy_data_streams_chunks() {
        let state = Arc::new(Mutex::new(FakeSftp::new()));
        {
            let mut fake = state.lock().expect("the state lock");
            fake.advertise(Extension::Limits);
            fake.limits = Some(Limits {
                max_packet_length: 1024,
                max_read_length: 4,
                max_write_length: 4,
                max_open_handles: 2,
            });
            fake.dir(b"/srv", vec![b"source".to_vec()]);
            fake.file(b"/srv/source", b"0123456789");
        }
        let backend = TestBackend::start(Arc::clone(&state));
        let from = ssh_at(backend.session, b"/srv/source");
        let to = ssh_at(backend.session, b"/srv/target");
        let (watch, log) = progress_log();
        backend
            .storage
            .copy(&from, &to, watch, &CancelToken::new())
            .expect("the fallback copy runs");
        let fake = state.lock().expect("the state lock");
        assert_eq!(file_data(&fake, b"/srv/target"), b"0123456789");
        assert_eq!(fake.read_lengths, vec![4, 4, 2]);
        assert_eq!(fake.write_lengths, vec![4, 4, 2]);
        assert!(
            !fake
                .events
                .iter()
                .any(|event| event.starts_with("copy-data"))
        );
        assert!(fake.copy_data_lengths.is_empty());
        drop(fake);
        assert_eq!(
            *log.lock().expect("the progress lock"),
            vec![
                ProgressMsg::Bytes(4),
                ProgressMsg::Bytes(8),
                ProgressMsg::Bytes(10),
                ProgressMsg::Done,
            ]
        );
        backend.stop();
    }

    #[test]
    fn ssh_write_copy_failure_removes_the_partial_target() {
        let state = Arc::new(Mutex::new(FakeSftp::new()));
        {
            let mut fake = state.lock().expect("the state lock");
            fake.advertise(Extension::CopyData);
            fake.advertise(Extension::Limits);
            fake.limits = Some(Limits {
                max_packet_length: 1024,
                max_read_length: 4,
                max_write_length: 4,
                max_open_handles: 2,
            });
            fake.fail_copy_after = Some(1);
            fake.dir(b"/srv", vec![b"source".to_vec()]);
            fake.file(b"/srv/source", b"0123456789");
        }
        let backend = TestBackend::start(Arc::clone(&state));
        let from = ssh_at(backend.session, b"/srv/source");
        let to = ssh_at(backend.session, b"/srv/target");
        let (watch, log) = progress_log();
        let error = backend
            .storage
            .copy(&from, &to, watch, &CancelToken::new())
            .expect_err("the copy failure returns");
        assert_eq!(error.kind, ErrorKind::Io);
        let fake = state.lock().expect("the state lock");
        assert!(!fake.nodes.contains_key(&b"/srv/target"[..]));
        assert_eq!(file_data(&fake, b"/srv/source"), b"0123456789");
        assert_eq!(fake.copy_data_lengths, vec![4, 4]);
        assert!(
            fake.events
                .iter()
                .any(|event| event == "remove:/srv/target")
        );
        assert!(fake.events.iter().any(|event| event.starts_with("close:")));
        drop(fake);
        assert_eq!(
            *log.lock().expect("the progress lock"),
            vec![ProgressMsg::Bytes(4)]
        );
        backend.stop();
    }

    #[test]
    fn ssh_write_symlink_and_hard_link_use_the_remote_calls() {
        let state = Arc::new(Mutex::new(FakeSftp::new()));
        {
            let mut fake = state.lock().expect("the state lock");
            fake.advertise(Extension::Hardlink);
            fake.dir(b"/srv", vec![b"from".to_vec()]);
            fake.file(b"/srv/from", b"payload");
        }
        let backend = TestBackend::start(Arc::clone(&state));
        let target = ssh_at(backend.session, b"/srv/from");
        let link = ssh_at(backend.session, b"/srv/link");
        backend
            .storage
            .symlink(&target, &link)
            .expect("the symlink makes");
        let entry = backend.storage.stat(&link).expect("the link stats");
        assert_eq!(entry.kind, Kind::Symlink);
        assert_eq!(entry.link_to, Some(target.clone()));
        let local = Location::new_local("/tmp/elsewhere");
        let error = backend
            .storage
            .symlink(&local, &ssh_at(backend.session, b"/srv/cross"))
            .expect_err("the cross-scheme link refuses");
        assert_eq!(error.kind, ErrorKind::NotSupported);
        assert!(error.message.contains("cross-scheme"));
        let hard = ssh_at(backend.session, b"/srv/hard");
        backend
            .storage
            .hard_link(&target, &hard)
            .expect("the hard link makes");
        let fake = state.lock().expect("the state lock");
        assert_eq!(file_data(&fake, b"/srv/hard"), b"payload");
        assert!(
            fake.events
                .iter()
                .any(|event| event == "symlink:/srv/from->/srv/link")
        );
        assert!(
            fake.events
                .iter()
                .any(|event| event == "hardlink:/srv/from->/srv/hard")
        );
        drop(fake);
        backend.stop();
    }

    #[test]
    fn ssh_write_metadata_sets_mode_owner_and_whole_seconds() {
        let state = Arc::new(Mutex::new(FakeSftp::new()));
        {
            let mut fake = state.lock().expect("the state lock");
            fake.advertise(Extension::Lsetstat);
            fake.dir(b"/srv", vec![b"file".to_vec(), b"link".to_vec()]);
            fake.file(b"/srv/file", b"data");
            fake.symlink(b"/srv/link", b"/srv/file");
        }
        let backend = TestBackend::start(Arc::clone(&state));
        let file = ssh_at(backend.session, b"/srv/file");
        backend
            .storage
            .set_perms(&file, 0o640)
            .expect("the mode sets");
        backend
            .storage
            .set_owner(&file, 1234, 5678)
            .expect("the owner sets");
        let atime = UNIX_EPOCH + Duration::new(1_700_000_123, 987_654_321);
        backend
            .storage
            .set_times(&file, Some(atime), None)
            .expect("the access time sets");
        let mtime = UNIX_EPOCH + Duration::new(1_700_000_200, 500_000_000);
        backend
            .storage
            .set_times(&file, None, Some(mtime))
            .expect("the modification time sets");
        {
            let fake = state.lock().expect("the state lock");
            let attrs = node_attrs(&fake, b"/srv/file");
            assert_eq!(attrs.perms, Some(0o100640));
            assert_eq!(attrs.uid, Some(1234));
            assert_eq!(attrs.gid, Some(5678));
            assert_eq!(attrs.atime, Some(1_700_000_123));
            assert_eq!(attrs.mtime, Some(1_700_000_200));
            assert!(
                !fake
                    .events
                    .iter()
                    .any(|event| event.starts_with("lsetstat:"))
            );
        }
        let link = ssh_at(backend.session, b"/srv/link");
        backend
            .storage
            .set_perms(&link, 0o700)
            .expect("the link mode sets");
        backend
            .storage
            .set_owner(&link, 42, 43)
            .expect("the link owner sets");
        let link_time = UNIX_EPOCH + Duration::new(1_600_000_000, 900_000_000);
        backend
            .storage
            .set_times(&link, None, Some(link_time))
            .expect("the link time sets");
        let fake = state.lock().expect("the state lock");
        let link_attrs = node_attrs(&fake, b"/srv/link");
        assert_eq!(link_attrs.perms, Some(0o120700));
        assert_eq!(link_attrs.uid, Some(42));
        assert_eq!(link_attrs.gid, Some(43));
        assert_eq!(link_attrs.atime, Some(MODIFIED));
        assert_eq!(link_attrs.mtime, Some(1_600_000_000));
        assert_eq!(
            fake.events
                .iter()
                .filter(|event| event.as_str() == "lsetstat:/srv/link")
                .count(),
            3,
            "every metadata change on the link uses lsetstat"
        );
        assert!(!fake.events.iter().any(|event| event == "setstat:/srv/link"));
        drop(fake);
        backend.stop();
    }

    #[test]
    fn ssh_write_missing_extensions_refuse_hardlink_and_lsetstat() {
        let state = Arc::new(Mutex::new(FakeSftp::new()));
        {
            let mut fake = state.lock().expect("the state lock");
            fake.dir(b"/srv", vec![b"file".to_vec(), b"link".to_vec()]);
            fake.file(b"/srv/file", b"data");
            fake.symlink(b"/srv/link", b"/srv/file");
        }
        let backend = TestBackend::start(Arc::clone(&state));
        let from = ssh_at(backend.session, b"/srv/file");
        let hard = ssh_at(backend.session, b"/srv/hard");
        let error = backend
            .storage
            .hard_link(&from, &hard)
            .expect_err("the hard link refuses");
        assert_eq!(error.kind, ErrorKind::NotSupported);
        assert_eq!(error.message, HARDLINK_UNSUPPORTED);
        let link = ssh_at(backend.session, b"/srv/link");
        for error in [
            backend
                .storage
                .set_perms(&link, 0o700)
                .expect_err("the mode refuses"),
            backend
                .storage
                .set_owner(&link, 42, 43)
                .expect_err("the owner refuses"),
            backend
                .storage
                .set_times(&link, None, None)
                .expect_err("the time refuses"),
        ] {
            assert_eq!(error.kind, ErrorKind::NotSupported);
            assert_eq!(error.message, LSETSTAT_UNSUPPORTED);
        }
        let fake = state.lock().expect("the state lock");
        assert!(fake.events.is_empty());
        let attrs = node_attrs(&fake, b"/srv/link");
        assert_eq!(attrs.perms, Some(0o120777));
        assert_eq!(attrs.uid, Some(1000));
        assert!(!fake.nodes.contains_key(&b"/srv/hard"[..]));
        drop(fake);
        backend.stop();
    }

    #[test]
    fn a_cross_device_error_maps_both_ways() {
        let io_error = bower_to_io(BowerError::new(ErrorKind::CrossDevice, "crosses a mount"));
        assert_eq!(io_error.kind(), std::io::ErrorKind::CrossesDevices);
        let at = Location::new_local("/srv");
        let back = io_to_bower(
            &std::io::Error::from(std::io::ErrorKind::CrossesDevices),
            &at,
        );
        assert_eq!(back.kind, ErrorKind::CrossDevice);
    }
}
