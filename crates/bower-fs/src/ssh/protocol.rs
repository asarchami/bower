//! The SFTP v3 packet codec (design section 2, D-1, D-9).
//!
//! A packet holds a 32-bit big-endian length, one type byte, and a payload.
//! Paths and names stay as byte strings. The codec makes no UTF-8 conversion
//! for them. A malformed packet gives `ErrorKind::Parse`.

use std::io::{Read, Write};

use bower_shared::{BowerError, ErrorKind, Result};

/// The SFTP protocol version that this codec speaks.
pub const SFTP_VERSION: u32 = 3;

/// The largest packet body accepted when no negotiated limit applies.
///
/// This matches the OpenSSH default packet limit. The length field counts the
/// type byte and the payload.
pub const MAX_PACKET_LENGTH: usize = 256 * 1024;

/// Open flag `SSH_FXF_READ`.
pub const SSH_FXF_READ: u32 = 0x0000_0001;
/// Open flag `SSH_FXF_WRITE`.
pub const SSH_FXF_WRITE: u32 = 0x0000_0002;
/// Open flag `SSH_FXF_APPEND`.
pub const SSH_FXF_APPEND: u32 = 0x0000_0004;
/// Open flag `SSH_FXF_CREAT`.
pub const SSH_FXF_CREAT: u32 = 0x0000_0008;
/// Open flag `SSH_FXF_TRUNC`.
pub const SSH_FXF_TRUNC: u32 = 0x0000_0010;
/// Open flag `SSH_FXF_EXCL`.
pub const SSH_FXF_EXCL: u32 = 0x0000_0020;

/// Attribute flag `SSH_FILEXFER_ATTR_SIZE`.
pub const ATTR_SIZE: u32 = 0x0000_0001;
/// Attribute flag `SSH_FILEXFER_ATTR_UIDGID`.
pub const ATTR_UIDGID: u32 = 0x0000_0002;
/// Attribute flag `SSH_FILEXFER_ATTR_PERMISSIONS`.
pub const ATTR_PERMISSIONS: u32 = 0x0000_0004;
/// Attribute flag `SSH_FILEXFER_ATTR_ACMODTIME`.
pub const ATTR_ACMODTIME: u32 = 0x0000_0008;
/// Attribute flag `SSH_FILEXFER_ATTR_EXTENDED`.
pub const ATTR_EXTENDED: u32 = 0x8000_0000;

/// The type byte of one SFTP packet.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum PacketType {
    /// Session start from the client.
    Init = 1,
    /// Session start answer from the server.
    Version = 2,
    /// Open one file.
    Open = 3,
    /// Close one handle.
    Close = 4,
    /// Read one byte range.
    Read = 5,
    /// Write one byte range.
    Write = 6,
    /// Read one link itself.
    Lstat = 7,
    /// Read one open handle.
    Fstat = 8,
    /// Change one path.
    Setstat = 9,
    /// Change one open handle.
    Fsetstat = 10,
    /// Open one directory.
    Opendir = 11,
    /// Read the next directory rows.
    Readdir = 12,
    /// Remove one entry.
    Remove = 13,
    /// Create one directory.
    Mkdir = 14,
    /// Remove one directory.
    Rmdir = 15,
    /// Resolve one path.
    Realpath = 16,
    /// Read one entry.
    Stat = 17,
    /// Rename one entry.
    Rename = 18,
    /// Read one symlink target.
    Readlink = 19,
    /// Create one symbolic link.
    Symlink = 20,
    /// An operation result.
    Status = 101,
    /// One handle value.
    Handle = 102,
    /// One data block.
    Data = 103,
    /// One directory or path row set.
    Name = 104,
    /// One attribute set.
    Attrs = 105,
    /// One extension request.
    Extended = 200,
    /// One extension reply.
    ExtendedReply = 201,
}

impl TryFrom<u8> for PacketType {
    type Error = BowerError;

    fn try_from(value: u8) -> Result<Self> {
        let kind = match value {
            1 => Self::Init,
            2 => Self::Version,
            3 => Self::Open,
            4 => Self::Close,
            5 => Self::Read,
            6 => Self::Write,
            7 => Self::Lstat,
            8 => Self::Fstat,
            9 => Self::Setstat,
            10 => Self::Fsetstat,
            11 => Self::Opendir,
            12 => Self::Readdir,
            13 => Self::Remove,
            14 => Self::Mkdir,
            15 => Self::Rmdir,
            16 => Self::Realpath,
            17 => Self::Stat,
            18 => Self::Rename,
            19 => Self::Readlink,
            20 => Self::Symlink,
            101 => Self::Status,
            102 => Self::Handle,
            103 => Self::Data,
            104 => Self::Name,
            105 => Self::Attrs,
            200 => Self::Extended,
            201 => Self::ExtendedReply,
            other => {
                return Err(BowerError::parse(format!(
                    "unknown SFTP packet type {other}"
                )));
            }
        };
        Ok(kind)
    }
}

impl From<PacketType> for u8 {
    fn from(kind: PacketType) -> Self {
        kind as u8
    }
}

/// One SFTP packet with a type and a raw payload.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Packet {
    /// The packet type byte.
    pub kind: PacketType,
    /// The payload bytes after the type byte.
    pub payload: Vec<u8>,
}

impl Packet {
    /// Build one packet from a type and a payload.
    pub fn new(kind: PacketType, payload: Vec<u8>) -> Self {
        Self { kind, payload }
    }

    /// Encode the packet with its 32-bit big-endian length header.
    pub fn encode(&self) -> Result<Vec<u8>> {
        let body_len = self
            .payload
            .len()
            .checked_add(1)
            .ok_or_else(|| BowerError::parse("the SFTP packet is too large"))?;
        let length = u32::try_from(body_len)
            .map_err(|_| BowerError::parse("the SFTP packet is too large"))?;
        let mut bytes = Vec::with_capacity(4 + body_len);
        bytes.extend_from_slice(&length.to_be_bytes());
        bytes.push(self.kind.into());
        bytes.extend_from_slice(&self.payload);
        Ok(bytes)
    }

    /// Decode exactly one framed packet from `bytes`.
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        let mut cursor = std::io::Cursor::new(bytes);
        let Some(packet) = read_packet(&mut cursor)? else {
            return Err(BowerError::parse("the SFTP packet is empty"));
        };
        if cursor.position() != bytes.len() as u64 {
            return Err(BowerError::parse("the SFTP packet has trailing bytes"));
        }
        Ok(packet)
    }
}

/// Write one framed packet and flush the writer.
pub fn write_packet<W: Write>(writer: &mut W, packet: &Packet) -> Result<()> {
    let bytes = packet.encode()?;
    writer.write_all(&bytes)?;
    writer.flush()?;
    Ok(())
}

/// Read one framed packet with the default packet limit.
///
/// A clean end of input gives `None`. A short header, a short body, an empty
/// packet, or an oversized packet gives `ErrorKind::Parse`.
pub fn read_packet<R: Read>(reader: &mut R) -> Result<Option<Packet>> {
    read_packet_limited(reader, MAX_PACKET_LENGTH)
}

/// Read one framed packet with an explicit maximum body length.
///
/// The limit counts the type byte and the payload.
pub fn read_packet_limited<R: Read>(reader: &mut R, max_body: usize) -> Result<Option<Packet>> {
    let Some(header) = read_header(reader)? else {
        return Ok(None);
    };
    let length = u32::from_be_bytes(header) as usize;
    if length == 0 {
        return Err(BowerError::parse("the SFTP packet has no type byte"));
    }
    if length > max_body {
        return Err(BowerError::parse(format!(
            "the SFTP packet body is {length} bytes, above the limit {max_body}"
        )));
    }
    let mut body = vec![0u8; length];
    read_body(reader, &mut body)?;
    let kind = PacketType::try_from(body[0])?;
    let payload = body[1..].to_vec();
    Ok(Some(Packet::new(kind, payload)))
}

/// Read the four-byte header. A clean EOF before the first byte gives `None`.
fn read_header<R: Read>(reader: &mut R) -> Result<Option<[u8; 4]>> {
    let mut header = [0u8; 4];
    let mut filled = 0;
    while filled < header.len() {
        match reader.read(&mut header[filled..]) {
            Ok(0) if filled == 0 => return Ok(None),
            Ok(0) => {
                return Err(BowerError::parse("the SFTP packet header is incomplete"));
            }
            Ok(count) => filled += count,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(error) => return Err(BowerError::from(error)),
        }
    }
    Ok(Some(header))
}

/// Read the packet body or give a parse error on a short read.
fn read_body<R: Read>(reader: &mut R, body: &mut [u8]) -> Result<()> {
    let mut filled = 0;
    while filled < body.len() {
        match reader.read(&mut body[filled..]) {
            Ok(0) => return Err(BowerError::parse("the SFTP packet body is incomplete")),
            Ok(count) => filled += count,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(error) => return Err(BowerError::from(error)),
        }
    }
    Ok(())
}

/// Build one incremental SFTP payload encoder.
#[derive(Clone, Debug, Default)]
pub struct Encoder {
    bytes: Vec<u8>,
}

impl Encoder {
    /// Build one empty encoder.
    pub fn new() -> Self {
        Self::default()
    }

    /// Append one unsigned 32-bit big-endian value.
    pub fn u32(&mut self, value: u32) {
        self.bytes.extend_from_slice(&value.to_be_bytes());
    }

    /// Append one unsigned 64-bit big-endian value.
    pub fn u64(&mut self, value: u64) {
        self.bytes.extend_from_slice(&value.to_be_bytes());
    }

    /// Append one SFTP string: a 32-bit length and the raw bytes.
    pub fn string(&mut self, value: &[u8]) -> Result<()> {
        let length = u32::try_from(value.len())
            .map_err(|_| BowerError::parse("the SFTP string is too long"))?;
        self.u32(length);
        self.bytes.extend_from_slice(value);
        Ok(())
    }

    /// Append raw bytes with no length prefix.
    pub fn raw(&mut self, value: &[u8]) {
        self.bytes.extend_from_slice(value);
    }

    /// Append one SFTP attribute set.
    pub fn attrs(&mut self, attrs: &Attrs) -> Result<()> {
        let mut flags = 0u32;
        if attrs.size.is_some() {
            flags |= ATTR_SIZE;
        }
        if attrs.uid.is_some() || attrs.gid.is_some() {
            flags |= ATTR_UIDGID;
        }
        if attrs.perms.is_some() {
            flags |= ATTR_PERMISSIONS;
        }
        if attrs.atime.is_some() || attrs.mtime.is_some() {
            flags |= ATTR_ACMODTIME;
        }
        if !attrs.extended.is_empty() {
            flags |= ATTR_EXTENDED;
        }
        self.u32(flags);
        if let Some(size) = attrs.size {
            self.u64(size);
        }
        if flags & ATTR_UIDGID != 0 {
            self.u32(attrs.uid.unwrap_or(0));
            self.u32(attrs.gid.unwrap_or(0));
        }
        if let Some(perms) = attrs.perms {
            self.u32(perms);
        }
        if flags & ATTR_ACMODTIME != 0 {
            self.u32(attrs.atime.unwrap_or(0));
            self.u32(attrs.mtime.unwrap_or(0));
        }
        if flags & ATTR_EXTENDED != 0 {
            let count = u32::try_from(attrs.extended.len())
                .map_err(|_| BowerError::parse("the SFTP extended attribute list is too large"))?;
            self.u32(count);
            for (name, value) in &attrs.extended {
                self.string(name)?;
                self.string(value)?;
            }
        }
        Ok(())
    }

    /// Give the encoded bytes.
    pub fn into_bytes(self) -> Vec<u8> {
        self.bytes
    }
}

/// Decode SFTP fields from one payload slice.
pub struct Decoder<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Decoder<'a> {
    /// Wrap one payload slice.
    pub fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, at: 0 }
    }

    /// The number of bytes left.
    pub fn remaining(&self) -> usize {
        self.bytes.len() - self.at
    }

    /// True when no bytes are left.
    pub fn is_empty(&self) -> bool {
        self.remaining() == 0
    }

    /// Read one unsigned 32-bit big-endian value.
    pub fn u32(&mut self) -> Result<u32> {
        let bytes = self.take(4)?;
        Ok(u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    }

    /// Read one unsigned 64-bit big-endian value.
    pub fn u64(&mut self) -> Result<u64> {
        let bytes = self.take(8)?;
        Ok(u64::from_be_bytes([
            bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
        ]))
    }

    /// Read one SFTP string and give its bytes.
    pub fn string(&mut self) -> Result<&'a [u8]> {
        let length = usize::try_from(self.u32()?)
            .map_err(|_| BowerError::parse("the SFTP string is too long"))?;
        self.take(length)
    }

    /// Read one SFTP attribute set.
    pub fn attrs(&mut self) -> Result<Attrs> {
        let flags = self.u32()?;
        let known = ATTR_SIZE | ATTR_UIDGID | ATTR_PERMISSIONS | ATTR_ACMODTIME | ATTR_EXTENDED;
        if flags & !known != 0 {
            return Err(BowerError::parse(
                "the SFTP attributes hold an unknown flag",
            ));
        }
        let size = if flags & ATTR_SIZE != 0 {
            Some(self.u64()?)
        } else {
            None
        };
        let (uid, gid) = if flags & ATTR_UIDGID != 0 {
            (Some(self.u32()?), Some(self.u32()?))
        } else {
            (None, None)
        };
        let perms = if flags & ATTR_PERMISSIONS != 0 {
            Some(self.u32()?)
        } else {
            None
        };
        let (atime, mtime) = if flags & ATTR_ACMODTIME != 0 {
            (Some(self.u32()?), Some(self.u32()?))
        } else {
            (None, None)
        };
        let mut extended = Vec::new();
        if flags & ATTR_EXTENDED != 0 {
            let count = usize::try_from(self.u32()?)
                .map_err(|_| BowerError::parse("the SFTP extended attribute count is invalid"))?;
            let minimum = count
                .checked_mul(8)
                .ok_or_else(|| BowerError::parse("the SFTP extended attribute count is invalid"))?;
            if minimum > self.remaining() {
                return Err(BowerError::parse("the SFTP packet is incomplete"));
            }
            extended.reserve(count);
            for _ in 0..count {
                let name = self.string()?.to_vec();
                let value = self.string()?.to_vec();
                extended.push((name, value));
            }
        }
        Ok(Attrs {
            size,
            uid,
            gid,
            perms,
            atime,
            mtime,
            extended,
        })
    }

    /// Give every byte that remains and consume them.
    pub fn rest(&mut self) -> &'a [u8] {
        let rest = &self.bytes[self.at..];
        self.at = self.bytes.len();
        rest
    }

    /// Check that no bytes remain.
    pub fn finish(self) -> Result<()> {
        if self.is_empty() {
            Ok(())
        } else {
            Err(BowerError::parse("the SFTP packet has trailing bytes"))
        }
    }

    /// Take `length` bytes or give a parse error.
    fn take(&mut self, length: usize) -> Result<&'a [u8]> {
        let end = self
            .at
            .checked_add(length)
            .ok_or_else(|| BowerError::parse("the SFTP field length is out of range"))?;
        if end > self.bytes.len() {
            return Err(BowerError::parse("the SFTP packet is incomplete"));
        }
        let slice = &self.bytes[self.at..end];
        self.at = end;
        Ok(slice)
    }
}

/// One SFTP attribute set (design section 2).
///
/// The times and sizes use the wire values. Remote times use whole seconds.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Attrs {
    /// The file size in bytes.
    pub size: Option<u64>,
    /// The owner id.
    pub uid: Option<u32>,
    /// The group id.
    pub gid: Option<u32>,
    /// The permission bits.
    pub perms: Option<u32>,
    /// The access time in seconds.
    pub atime: Option<u32>,
    /// The modification time in seconds.
    pub mtime: Option<u32>,
    /// The extended attribute name and value pairs.
    pub extended: Vec<(Vec<u8>, Vec<u8>)>,
}

impl Attrs {
    /// Encode one attribute set with no packet wrapper.
    pub fn encode(&self) -> Result<Vec<u8>> {
        let mut encoder = Encoder::new();
        encoder.attrs(self)?;
        Ok(encoder.into_bytes())
    }

    /// Decode one attribute set with no packet wrapper.
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        let mut decoder = Decoder::new(bytes);
        let attrs = decoder.attrs()?;
        decoder.finish()?;
        Ok(attrs)
    }
}

/// One SFTP status code.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StatusCode {
    /// The call succeeded.
    Ok,
    /// The call reached the end of the data.
    Eof,
    /// The path does not exist.
    NoSuchFile,
    /// The caller lacks permission.
    PermissionDenied,
    /// The server failed the call.
    Failure,
    /// The packet is malformed.
    BadMessage,
    /// The server holds no connection for the call.
    NoConnection,
    /// The connection dropped.
    ConnectionLost,
    /// The server does not support the call.
    OpUnsupported,
    /// A status code outside SFTP v3.
    Unknown(u32),
}

impl StatusCode {
    /// Decode one status code value.
    pub fn from_u32(value: u32) -> Self {
        match value {
            0 => Self::Ok,
            1 => Self::Eof,
            2 => Self::NoSuchFile,
            3 => Self::PermissionDenied,
            4 => Self::Failure,
            5 => Self::BadMessage,
            6 => Self::NoConnection,
            7 => Self::ConnectionLost,
            8 => Self::OpUnsupported,
            other => Self::Unknown(other),
        }
    }

    /// Encode one status code value.
    pub fn as_u32(self) -> u32 {
        match self {
            Self::Ok => 0,
            Self::Eof => 1,
            Self::NoSuchFile => 2,
            Self::PermissionDenied => 3,
            Self::Failure => 4,
            Self::BadMessage => 5,
            Self::NoConnection => 6,
            Self::ConnectionLost => 7,
            Self::OpUnsupported => 8,
            Self::Unknown(value) => value,
        }
    }

    /// Map a failed status to a workspace error class.
    ///
    /// `Ok` and `Eof` are not errors.
    pub fn error_kind(self) -> Option<ErrorKind> {
        match self {
            Self::Ok | Self::Eof => None,
            Self::NoSuchFile => Some(ErrorKind::NotFound),
            Self::PermissionDenied => Some(ErrorKind::Denied),
            Self::OpUnsupported => Some(ErrorKind::NotSupported),
            Self::Failure
            | Self::BadMessage
            | Self::NoConnection
            | Self::ConnectionLost
            | Self::Unknown(_) => Some(ErrorKind::Io),
        }
    }

    /// The text that names one status code.
    pub fn label(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::Eof => "end of file",
            Self::NoSuchFile => "no such file",
            Self::PermissionDenied => "permission denied",
            Self::Failure => "the server failed the call",
            Self::BadMessage => "the server rejected the message",
            Self::NoConnection => "the server holds no connection",
            Self::ConnectionLost => "the connection dropped",
            Self::OpUnsupported => "the operation is not supported",
            Self::Unknown(_) => "the server failed the call",
        }
    }
}

/// One SFTP status reply.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Status {
    /// The status code.
    pub code: StatusCode,
    /// The status message bytes.
    pub message: Vec<u8>,
    /// The language tag bytes.
    pub language: Vec<u8>,
}

impl Status {
    /// Build one status with no language tag.
    pub fn new(code: StatusCode, message: impl Into<Vec<u8>>) -> Self {
        Self {
            code,
            message: message.into(),
            language: Vec::new(),
        }
    }

    /// Build one `Ok` status.
    pub fn ok() -> Self {
        Self::new(StatusCode::Ok, Vec::<u8>::new())
    }

    /// Build one `Eof` status.
    pub fn eof() -> Self {
        Self::new(StatusCode::Eof, Vec::<u8>::new())
    }

    /// Give one workspace error for a failed status.
    ///
    /// `Ok` and `Eof` give `None`.
    pub fn to_error(&self) -> Option<BowerError> {
        let kind = self.code.error_kind()?;
        let message = if self.message.is_empty() {
            self.code.label().to_string()
        } else {
            String::from_utf8_lossy(&self.message).into_owned()
        };
        Some(BowerError::new(kind, message))
    }
}

/// One SFTP version packet payload.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Version {
    /// The protocol version.
    pub version: u32,
    /// The extension name and version byte pairs.
    pub extensions: Vec<(Vec<u8>, Vec<u8>)>,
}

impl Version {
    /// Build one version 3 payload with no extensions.
    pub fn v3() -> Self {
        Self {
            version: SFTP_VERSION,
            extensions: Vec::new(),
        }
    }

    /// True when the version is SFTP v3.
    pub fn is_v3(&self) -> bool {
        self.version == SFTP_VERSION
    }
}

/// One SFTP handle value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Handle(pub Vec<u8>);

impl Handle {
    /// Wrap one handle byte string.
    pub fn new(bytes: impl Into<Vec<u8>>) -> Self {
        Self(bytes.into())
    }

    /// Give the handle bytes.
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }
}

/// One SFTP name row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NameEntry {
    /// The file name bytes.
    pub name: Vec<u8>,
    /// The display text bytes.
    pub long_name: Vec<u8>,
    /// The entry attributes.
    pub attrs: Attrs,
}

/// A source of request ids. The first id is 1 and zero is never assigned.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RequestIds {
    next: u32,
}

impl RequestIds {
    /// Start one request id source.
    pub fn new() -> Self {
        Self { next: 1 }
    }

    /// Give the next request id.
    pub fn next_id(&mut self) -> u32 {
        let id = self.next;
        self.next = self.next.wrapping_add(1);
        if self.next == 0 {
            self.next = 1;
        }
        id
    }
}

impl Default for RequestIds {
    fn default() -> Self {
        Self::new()
    }
}

/// Check one packet type.
fn expect_kind(packet: &Packet, expected: PacketType) -> Result<()> {
    if packet.kind == expected {
        Ok(())
    } else {
        Err(BowerError::parse(format!(
            "expected SFTP packet {expected:?}, got {:?}",
            packet.kind
        )))
    }
}

/// Build one `SSH_FXP_INIT` packet.
pub fn encode_init(version: u32) -> Packet {
    let mut encoder = Encoder::new();
    encoder.u32(version);
    Packet::new(PacketType::Init, encoder.into_bytes())
}

/// Decode one `SSH_FXP_INIT` packet and give its protocol version.
pub fn decode_init(packet: &Packet) -> Result<u32> {
    expect_kind(packet, PacketType::Init)?;
    let mut decoder = Decoder::new(&packet.payload);
    let version = decoder.u32()?;
    decoder.finish()?;
    Ok(version)
}

/// Build one `SSH_FXP_VERSION` packet.
pub fn encode_version(version: &Version) -> Result<Packet> {
    let mut encoder = Encoder::new();
    encoder.u32(version.version);
    for (name, value) in &version.extensions {
        encoder.string(name)?;
        encoder.string(value)?;
    }
    Ok(Packet::new(PacketType::Version, encoder.into_bytes()))
}

/// Decode one `SSH_FXP_VERSION` packet.
pub fn decode_version(packet: &Packet) -> Result<Version> {
    expect_kind(packet, PacketType::Version)?;
    let mut decoder = Decoder::new(&packet.payload);
    let version = decoder.u32()?;
    let mut extensions = Vec::new();
    while !decoder.is_empty() {
        let name = decoder.string()?.to_vec();
        let value = decoder.string()?.to_vec();
        extensions.push((name, value));
    }
    Ok(Version {
        version,
        extensions,
    })
}

/// Build one `SSH_FXP_EXTENDED` request packet.
///
/// The data bytes follow the extension name with no length prefix.
pub fn encode_extended_request(id: u32, name: &[u8], data: &[u8]) -> Result<Packet> {
    let mut encoder = Encoder::new();
    encoder.u32(id);
    encoder.string(name)?;
    encoder.raw(data);
    Ok(Packet::new(PacketType::Extended, encoder.into_bytes()))
}

/// Decode one `SSH_FXP_EXTENDED` request packet.
pub fn decode_extended_request(packet: &Packet) -> Result<(u32, Vec<u8>, Vec<u8>)> {
    expect_kind(packet, PacketType::Extended)?;
    let mut decoder = Decoder::new(&packet.payload);
    let id = decoder.u32()?;
    let name = decoder.string()?.to_vec();
    let data = decoder.rest().to_vec();
    Ok((id, name, data))
}

/// Build one `SSH_FXP_REALPATH` request packet.
pub fn encode_realpath_request(id: u32, path: &[u8]) -> Result<Packet> {
    let mut encoder = Encoder::new();
    encoder.u32(id);
    encoder.string(path)?;
    Ok(Packet::new(PacketType::Realpath, encoder.into_bytes()))
}

/// Decode one `SSH_FXP_REALPATH` request packet.
pub fn decode_realpath_request(packet: &Packet) -> Result<(u32, Vec<u8>)> {
    expect_kind(packet, PacketType::Realpath)?;
    let mut decoder = Decoder::new(&packet.payload);
    let id = decoder.u32()?;
    let path = decoder.string()?.to_vec();
    decoder.finish()?;
    Ok((id, path))
}

/// Build one `SSH_FXP_STATUS` reply packet.
pub fn encode_status(id: u32, status: &Status) -> Result<Packet> {
    let mut encoder = Encoder::new();
    encoder.u32(id);
    encoder.u32(status.code.as_u32());
    encoder.string(&status.message)?;
    encoder.string(&status.language)?;
    Ok(Packet::new(PacketType::Status, encoder.into_bytes()))
}

/// Decode one `SSH_FXP_STATUS` reply packet.
pub fn decode_status(packet: &Packet) -> Result<(u32, Status)> {
    expect_kind(packet, PacketType::Status)?;
    let mut decoder = Decoder::new(&packet.payload);
    let id = decoder.u32()?;
    let code = StatusCode::from_u32(decoder.u32()?);
    let message = decoder.string()?.to_vec();
    let language = decoder.string()?.to_vec();
    decoder.finish()?;
    Ok((
        id,
        Status {
            code,
            message,
            language,
        },
    ))
}

/// Build one `SSH_FXP_HANDLE` reply packet.
pub fn encode_handle(id: u32, handle: &Handle) -> Result<Packet> {
    let mut encoder = Encoder::new();
    encoder.u32(id);
    encoder.string(&handle.0)?;
    Ok(Packet::new(PacketType::Handle, encoder.into_bytes()))
}

/// Decode one `SSH_FXP_HANDLE` reply packet.
pub fn decode_handle(packet: &Packet) -> Result<(u32, Handle)> {
    expect_kind(packet, PacketType::Handle)?;
    let mut decoder = Decoder::new(&packet.payload);
    let id = decoder.u32()?;
    let handle = Handle(decoder.string()?.to_vec());
    decoder.finish()?;
    Ok((id, handle))
}

/// Build one `SSH_FXP_DATA` reply packet.
pub fn encode_data(id: u32, data: &[u8]) -> Result<Packet> {
    let mut encoder = Encoder::new();
    encoder.u32(id);
    encoder.string(data)?;
    Ok(Packet::new(PacketType::Data, encoder.into_bytes()))
}

/// Decode one `SSH_FXP_DATA` reply packet.
pub fn decode_data(packet: &Packet) -> Result<(u32, Vec<u8>)> {
    expect_kind(packet, PacketType::Data)?;
    let mut decoder = Decoder::new(&packet.payload);
    let id = decoder.u32()?;
    let data = decoder.string()?.to_vec();
    decoder.finish()?;
    Ok((id, data))
}

/// Build one `SSH_FXP_NAME` reply packet.
pub fn encode_name(id: u32, entries: &[NameEntry]) -> Result<Packet> {
    let count = u32::try_from(entries.len())
        .map_err(|_| BowerError::parse("the SFTP name list is too large"))?;
    let mut encoder = Encoder::new();
    encoder.u32(id);
    encoder.u32(count);
    for entry in entries {
        encoder.string(&entry.name)?;
        encoder.string(&entry.long_name)?;
        encoder.attrs(&entry.attrs)?;
    }
    Ok(Packet::new(PacketType::Name, encoder.into_bytes()))
}

/// Decode one `SSH_FXP_NAME` reply packet.
pub fn decode_name(packet: &Packet) -> Result<(u32, Vec<NameEntry>)> {
    expect_kind(packet, PacketType::Name)?;
    let mut decoder = Decoder::new(&packet.payload);
    let id = decoder.u32()?;
    let count = usize::try_from(decoder.u32()?)
        .map_err(|_| BowerError::parse("the SFTP name count is invalid"))?;
    let minimum = count
        .checked_mul(12)
        .ok_or_else(|| BowerError::parse("the SFTP name count is invalid"))?;
    if minimum > decoder.remaining() {
        return Err(BowerError::parse("the SFTP packet is incomplete"));
    }
    let mut entries = Vec::with_capacity(count);
    for _ in 0..count {
        let name = decoder.string()?.to_vec();
        let long_name = decoder.string()?.to_vec();
        let attrs = decoder.attrs()?;
        entries.push(NameEntry {
            name,
            long_name,
            attrs,
        });
    }
    decoder.finish()?;
    Ok((id, entries))
}

/// Build one `SSH_FXP_ATTRS` reply packet.
pub fn encode_attrs(id: u32, attrs: &Attrs) -> Result<Packet> {
    let mut encoder = Encoder::new();
    encoder.u32(id);
    encoder.attrs(attrs)?;
    Ok(Packet::new(PacketType::Attrs, encoder.into_bytes()))
}

/// Decode one `SSH_FXP_ATTRS` reply packet.
pub fn decode_attrs(packet: &Packet) -> Result<(u32, Attrs)> {
    expect_kind(packet, PacketType::Attrs)?;
    let mut decoder = Decoder::new(&packet.payload);
    let id = decoder.u32()?;
    let attrs = decoder.attrs()?;
    decoder.finish()?;
    Ok((id, attrs))
}

/// Build one `SSH_FXP_EXTENDED_REPLY` reply packet.
///
/// The extension data follows the request id with no length prefix, as
/// OpenSSH sends it (for example, four `uint64` limits fields).
pub fn encode_extended_reply(id: u32, data: &[u8]) -> Result<Packet> {
    let mut encoder = Encoder::new();
    encoder.u32(id);
    encoder.raw(data);
    Ok(Packet::new(PacketType::ExtendedReply, encoder.into_bytes()))
}

/// Decode one `SSH_FXP_EXTENDED_REPLY` reply packet.
pub fn decode_extended_reply(packet: &Packet) -> Result<(u32, Vec<u8>)> {
    expect_kind(packet, PacketType::ExtendedReply)?;
    let mut decoder = Decoder::new(&packet.payload);
    let id = decoder.u32()?;
    let data = decoder.rest().to_vec();
    Ok((id, data))
}

#[cfg(test)]
mod ssh_protocol {
    use super::*;

    fn round_trip(packet: &Packet) -> Packet {
        let bytes = packet.encode().expect("the packet encodes");
        Packet::decode(&bytes).expect("the packet decodes")
    }

    #[test]
    fn a_packet_round_trips_through_its_frame() {
        let packet = Packet::new(PacketType::Data, vec![1, 2, 3, 4]);
        assert_eq!(round_trip(&packet), packet);
        let bytes = packet.encode().expect("the packet encodes");
        assert_eq!(&bytes[..4], &[0, 0, 0, 5]);
        assert_eq!(bytes[4], PacketType::Data as u8);
        assert_eq!(&bytes[5..], &[1, 2, 3, 4]);
    }

    #[test]
    fn an_init_packet_round_trips_with_version_three() {
        let packet = encode_init(SFTP_VERSION);
        let decoded = round_trip(&packet);
        assert_eq!(decode_init(&decoded).expect("the init packet"), 3);
        assert_eq!(
            PacketType::try_from(1).expect("the init type"),
            PacketType::Init
        );
        assert_eq!(u8::from(PacketType::ExtendedReply), 201);
    }

    #[test]
    fn a_version_packet_round_trips_its_extension_pairs() {
        let version = Version {
            version: SFTP_VERSION,
            extensions: vec![
                (b"limits@openssh.com".to_vec(), b"1".to_vec()),
                (b"home-directory".to_vec(), b"2".to_vec()),
            ],
        };
        let packet = encode_version(&version).expect("the version packet");
        let decoded = decode_version(&round_trip(&packet)).expect("the version decodes");
        assert_eq!(decoded, version);
        assert!(decoded.is_v3());
    }

    #[test]
    fn strings_and_attributes_round_trip_as_bytes() {
        let name = vec![b'a', 0xff, 0x00, b'b'];
        let attrs = Attrs {
            size: Some(42),
            uid: Some(1000),
            gid: Some(1001),
            perms: Some(0o100644),
            atime: Some(7),
            mtime: Some(9),
            extended: vec![(b"x".to_vec(), vec![0xfe])],
        };
        let mut encoder = Encoder::new();
        encoder.string(&name).expect("the name encodes");
        encoder.attrs(&attrs).expect("the attrs encode");
        let bytes = encoder.into_bytes();
        let mut decoder = Decoder::new(&bytes);
        assert_eq!(decoder.string().expect("the name decodes"), name.as_slice());
        assert_eq!(decoder.attrs().expect("the attrs decode"), attrs);
        decoder.finish().expect("the payload ends");
        assert_eq!(
            Attrs::decode(&attrs.encode().expect("the attrs encode")).expect("attrs"),
            attrs
        );
    }

    #[test]
    fn status_and_error_mapping_round_trip() {
        for code in [
            StatusCode::Ok,
            StatusCode::Eof,
            StatusCode::NoSuchFile,
            StatusCode::PermissionDenied,
            StatusCode::Failure,
            StatusCode::BadMessage,
            StatusCode::NoConnection,
            StatusCode::ConnectionLost,
            StatusCode::OpUnsupported,
            StatusCode::Unknown(99),
        ] {
            let status = Status::new(code, b"the reply".to_vec());
            let packet = encode_status(7, &status).expect("the status packet");
            let (id, decoded) = decode_status(&round_trip(&packet)).expect("the status decodes");
            assert_eq!(id, 7);
            assert_eq!(decoded, status);
        }
        assert_eq!(
            StatusCode::NoSuchFile.error_kind(),
            Some(ErrorKind::NotFound)
        );
        assert_eq!(
            StatusCode::PermissionDenied.error_kind(),
            Some(ErrorKind::Denied)
        );
        assert_eq!(
            StatusCode::OpUnsupported.error_kind(),
            Some(ErrorKind::NotSupported)
        );
        assert_eq!(StatusCode::ConnectionLost.error_kind(), Some(ErrorKind::Io));
        assert_eq!(StatusCode::Eof.error_kind(), None);
        let error = Status::new(StatusCode::NoSuchFile, b"gone".to_vec())
            .to_error()
            .expect("the error");
        assert_eq!(error.kind, ErrorKind::NotFound);
        assert_eq!(error.message, "gone");
    }

    #[test]
    fn handle_name_data_and_attrs_packets_round_trip() {
        let handle = Handle::new(vec![0, 1, 2]);
        let (id, decoded) = decode_handle(&round_trip(
            &encode_handle(1, &handle).expect("the handle packet"),
        ))
        .expect("the handle decodes");
        assert_eq!((id, decoded), (1, handle));

        let entries = vec![NameEntry {
            name: vec![b'n', 0xff],
            long_name: b"-rw-r--r-- 1 a b 3 Jan 1 00:00 n".to_vec(),
            attrs: Attrs {
                size: Some(3),
                uid: Some(1),
                gid: Some(2),
                perms: Some(0o100644),
                atime: Some(11),
                mtime: Some(12),
                extended: Vec::new(),
            },
        }];
        let (id, decoded) = decode_name(&round_trip(
            &encode_name(2, &entries).expect("the name packet"),
        ))
        .expect("the name decodes");
        assert_eq!(id, 2);
        assert_eq!(decoded, entries);

        let (id, data) = decode_data(&round_trip(
            &encode_data(3, &[b'a', 0xff]).expect("the data packet"),
        ))
        .expect("the data decodes");
        assert_eq!((id, data), (3, vec![b'a', 0xff]));

        let attrs = Attrs {
            size: Some(5),
            ..Attrs::default()
        };
        let (id, decoded) = decode_attrs(&round_trip(
            &encode_attrs(4, &attrs).expect("the attrs packet"),
        ))
        .expect("the attrs decode");
        assert_eq!((id, decoded), (4, attrs));
    }

    #[test]
    fn extended_and_realpath_requests_round_trip() {
        let packet = encode_extended_request(5, b"expand-path@openssh.com", b"\x00\x00\x00\x01~")
            .expect("the extended request");
        let (id, name, data) =
            decode_extended_request(&round_trip(&packet)).expect("the extended request decodes");
        assert_eq!(id, 5);
        assert_eq!(name, b"expand-path@openssh.com");
        let mut decoder = Decoder::new(&data);
        assert_eq!(decoder.string().expect("the path"), b"~");
        decoder.finish().expect("the extension data ends");

        let reply = encode_extended_reply(5, b"/home/ada").expect("the extended reply");
        assert_eq!(reply.payload[..4], 5u32.to_be_bytes());
        assert_eq!(&reply.payload[4..], b"/home/ada");
        assert_eq!(reply.payload.len(), 4 + b"/home/ada".len());
        let (id, data) =
            decode_extended_reply(&round_trip(&reply)).expect("the extended reply decodes");
        assert_eq!((id, data), (5, b"/home/ada".to_vec()));

        let packet = encode_realpath_request(6, b".").expect("the realpath request");
        let (id, path) = decode_realpath_request(&round_trip(&packet)).expect("the request");
        assert_eq!((id, path), (6, b".".to_vec()));
    }

    #[test]
    fn request_ids_start_at_one() {
        let mut ids = RequestIds::new();
        assert_eq!(ids.next_id(), 1);
        assert_eq!(ids.next_id(), 2);
        assert_eq!(RequestIds::default().next_id(), 1);
    }

    #[test]
    fn malformed_frames_give_a_parse_error() {
        let error = Packet::decode(&[]).expect_err("an empty frame fails");
        assert_eq!(error.kind, ErrorKind::Parse);
        let error = Packet::decode(&[0, 0, 0]).expect_err("a short header fails");
        assert_eq!(error.kind, ErrorKind::Parse);
        let error = Packet::decode(&[0, 0, 0, 0]).expect_err("an empty body fails");
        assert_eq!(error.kind, ErrorKind::Parse);
        let error = Packet::decode(&[0, 0, 0, 2, 101]).expect_err("a short body fails");
        assert_eq!(error.kind, ErrorKind::Parse);
        let error = Packet::decode(&[0, 0, 0, 1, 99]).expect_err("an unknown type fails");
        assert_eq!(error.kind, ErrorKind::Parse);
        let error = Packet::decode(&[0, 0, 0, 1, 101, 0]).expect_err("trailing bytes fail");
        assert_eq!(error.kind, ErrorKind::Parse);
        let mut reader = std::io::Cursor::new([0u8; 4]);
        let error = read_packet(&mut reader).expect_err("a zero-length packet fails");
        assert_eq!(error.kind, ErrorKind::Parse);
        let mut reader = std::io::Cursor::new([0xff, 0xff, 0xff, 0xff, 101]);
        let error = read_packet_limited(&mut reader, 1024).expect_err("a large packet fails");
        assert_eq!(error.kind, ErrorKind::Parse);
    }

    #[test]
    fn malformed_payloads_give_a_parse_error() {
        let error =
            decode_status(&Packet::new(PacketType::Status, vec![0])).expect_err("short status");
        assert_eq!(error.kind, ErrorKind::Parse);
        let mut payload = Encoder::new();
        payload.u32(1);
        payload.u32(0);
        payload.string(b"ok").expect("the message");
        let missing_language = payload.into_bytes();
        let error = decode_status(&Packet::new(PacketType::Status, missing_language.clone()))
            .expect_err("the language is missing");
        assert_eq!(error.kind, ErrorKind::Parse);
        let mut trailing = missing_language;
        trailing.push(0);
        let error = decode_status(&Packet::new(PacketType::Status, trailing))
            .expect_err("the trailing byte fails");
        assert_eq!(error.kind, ErrorKind::Parse);

        let mut string = Encoder::new();
        string.u32(5);
        string.raw(b"ab");
        let error = Decoder::new(&string.into_bytes())
            .string()
            .expect_err("a short string fails");
        assert_eq!(error.kind, ErrorKind::Parse);

        let mut attrs = Encoder::new();
        attrs.u32(ATTR_EXTENDED);
        attrs.u32(2);
        attrs.string(b"x").expect("the name");
        attrs.string(b"y").expect("the value");
        let error = Attrs::decode(&attrs.into_bytes()).expect_err("a short extended list fails");
        assert_eq!(error.kind, ErrorKind::Parse);

        let mut attrs = Encoder::new();
        attrs.u32(0x4000_0000);
        let error = Attrs::decode(&attrs.into_bytes()).expect_err("an unknown flag fails");
        assert_eq!(error.kind, ErrorKind::Parse);

        let mut names = Encoder::new();
        names.u32(1);
        names.u32(2);
        let error = decode_name(&Packet::new(PacketType::Name, names.into_bytes()))
            .expect_err("a short name list fails");
        assert_eq!(error.kind, ErrorKind::Parse);

        let error = decode_init(&Packet::new(PacketType::Version, Vec::new()))
            .expect_err("a wrong packet kind fails");
        assert_eq!(error.kind, ErrorKind::Parse);
    }
}
