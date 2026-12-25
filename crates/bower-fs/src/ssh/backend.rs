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

use super::extensions::{Extension, Limits};
use super::pool::{Priority, SshPool};
use super::protocol::{
    Attrs, Decoder, Encoder, Handle, Packet, PacketType, SSH_FXF_READ, Status, StatusCode,
    decode_attrs, decode_data, decode_handle, decode_name, decode_status, encode_extended_request,
};
use crate::storage::{BoxReader, Mount, Progress, Storage, WatchSink, WatcherHandle};

/// The refusal text of one remote trash call (R-10, D-5).
pub const REMOTE_TRASH: &str =
    "the trash refuses a remote entry; use the permanent Delete command file:delete";

/// The size of one statvfs reply payload in bytes.
const STATVFS_BYTES: usize = 88;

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
    fn session_of(at: &Location) -> Result<SshSession> {
        match &at.scheme {
            Scheme::Ssh { session, .. } => Ok(*session),
            Scheme::Local | Scheme::Archive { .. } => Err(BowerError::at(
                ErrorKind::NotSupported,
                "the SSH backend reads SSH locations only",
                at.clone(),
            )),
        }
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
        let session = Self::session_of(at)?;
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
        let session = Self::session_of(at)?;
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
        let session = Self::session_of(at)?;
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

    fn write(&self, at: &Location, _data: &[u8]) -> Result<()> {
        Err(not_supported(at, "the SSH backend holds no write call"))
    }

    fn create_dir(&self, at: &Location) -> Result<()> {
        Err(not_supported(at, "the SSH backend holds no folder call"))
    }

    fn create_file(&self, at: &Location) -> Result<()> {
        Err(not_supported(at, "the SSH backend holds no file call"))
    }

    fn remove(&self, at: &Location) -> Result<()> {
        Err(not_supported(at, "the SSH backend holds no remove call"))
    }

    fn trash(&self, at: &Location) -> Result<()> {
        Err(BowerError::at(
            ErrorKind::NotSupported,
            REMOTE_TRASH,
            at.clone(),
        ))
    }

    fn rename(&self, from: &Location, _to: &Location) -> Result<()> {
        Err(not_supported(from, "the SSH backend holds no rename call"))
    }

    fn copy(
        &self,
        from: &Location,
        _to: &Location,
        _watch: Progress,
        _cancel: &CancelToken,
    ) -> Result<()> {
        Err(not_supported(from, "the SSH backend holds no copy call"))
    }

    fn write_stream(
        &self,
        at: &Location,
        _reader: &mut dyn Read,
        _len: Option<u64>,
        _watch: Progress,
        _cancel: &CancelToken,
    ) -> Result<()> {
        Err(not_supported(at, "the SSH backend holds no write call"))
    }

    fn lookup_ids(&self, at: &Location, uids: &[u32], gids: &[u32]) -> Result<OwnerNames> {
        let session = Self::session_of(at)?;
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

    fn symlink(&self, _target: &Location, at: &Location) -> Result<()> {
        Err(not_supported(at, "the SSH backend holds no link call"))
    }

    fn hard_link(&self, from: &Location, _to: &Location) -> Result<()> {
        Err(not_supported(from, "the SSH backend holds no link call"))
    }

    fn free_space(&self, at: &Location) -> Result<Option<u64>> {
        let session = Self::session_of(at)?;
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
        BowerError, ErrorKind, Kind, Location, OwnerNames, Perms, Scheme, SshSession,
    };

    use super::{REMOTE_TRASH, SshStorage};
    use crate::ssh::client::ProcessControl;
    use crate::ssh::extensions::{Extension, Limits};
    use crate::ssh::fake::FakeServer;
    use crate::ssh::pool::SshPool;
    use crate::ssh::protocol::{
        Attrs, Decoder, Encoder, Handle, NameEntry, Packet, PacketType, SFTP_VERSION, Status,
        StatusCode, Version, decode_extended_request, decode_init, encode_attrs, encode_data,
        encode_extended_reply, encode_handle, encode_name, encode_status, encode_version,
    };
    use crate::storage::{Storage, WatchEvent, WatchSink};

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
        File(Vec<u8>),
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
        lookup_requests: Vec<(Vec<u32>, Vec<u32>)>,
        statvfs_paths: Vec<Vec<u8>>,
        statvfs: Option<[u64; 11]>,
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
                lookup_requests: Vec::new(),
                statvfs_paths: Vec::new(),
                statvfs: None,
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

        fn error_for(&self, kind: PacketType, path: &[u8]) -> Option<StatusCode> {
            self.errors.get(&(u8::from(kind), path.to_vec())).copied()
        }

        fn next_handle(&mut self) -> Vec<u8> {
            self.next_handle += 1;
            format!("h{}", self.next_handle).into_bytes()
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
                PacketType::Lstat => self.handle_lstat(&packet),
                PacketType::Opendir => self.handle_opendir(&packet),
                PacketType::Readdir => self.handle_readdir(&packet),
                PacketType::Readlink => self.handle_readlink(&packet),
                other => Err(BowerError::parse(format!(
                    "unexpected request packet {other:?}"
                ))),
            }
        }

        fn handle_extended(&mut self, packet: &Packet) -> bower_shared::Result<Packet> {
            let (id, name, data) = decode_extended_request(packet)?;
            if name.as_slice() == Extension::Limits.name().as_bytes() {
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
            } else {
                encode_status(id, &Status::new(StatusCode::OpUnsupported, Vec::new()))
            }
        }

        fn handle_open(&mut self, packet: &Packet) -> bower_shared::Result<Packet> {
            let mut decoder = Decoder::new(&packet.payload);
            let id = decoder.u32()?;
            let path = decoder.string()?.to_vec();
            let _pflags = decoder.u32()?;
            let _attrs = decoder.attrs()?;
            decoder.finish()?;
            if let Some(code) = self.error_for(PacketType::Open, &path) {
                return encode_status(id, &Status::new(code, Vec::new()));
            }
            let data = match self.nodes.get(&path) {
                Some(FakeNode::File { data, .. }) => data.clone(),
                _ => {
                    return encode_status(
                        id,
                        &Status::new(StatusCode::NoSuchFile, b"missing".to_vec()),
                    );
                }
            };
            let handle = self.next_handle();
            self.handles.insert(handle.clone(), FakeHandle::File(data));
            encode_handle(id, &Handle::new(handle))
        }

        fn handle_close(&mut self, packet: &Packet) -> bower_shared::Result<Packet> {
            let (id, handle) = id_string(&packet.payload)?;
            self.handles.remove(&handle);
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
            let Some(entry) = self.handles.get(&handle) else {
                return encode_status(id, &Status::new(StatusCode::NoSuchFile, b"handle".to_vec()));
            };
            let FakeHandle::File(data) = entry else {
                return encode_status(id, &Status::new(StatusCode::Failure, b"handle".to_vec()));
            };
            if offset >= data.len() as u64 {
                return encode_status(id, &Status::eof());
            }
            let end = offset.saturating_add(u64::from(len)).min(data.len() as u64);
            encode_data(id, &data[offset as usize..end as usize])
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
}
