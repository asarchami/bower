//! SFTP extension probes, limits, and the remote home lookup (D-9, A-9).
//!
//! The server sends extension name and version pairs in its version packet.
//! The code uses an extension only when the name and the expected version
//! match. A missing extension falls back to a bounded default or a clear
//! error at the call site.

use std::collections::BTreeMap;

use bower_shared::Result;

use super::protocol::{Decoder, Encoder, Version};

/// The fallback chunk size in bytes: 32 KiB.
pub const DEFAULT_CHUNK: u64 = 32 * 1024;

/// The packet space above one fallback chunk for request headers.
pub const DEFAULT_PACKET_MARGIN: u64 = 1024;

/// The fallback packet limit in bytes.
pub const DEFAULT_PACKET: u64 = DEFAULT_CHUNK + DEFAULT_PACKET_MARGIN;

/// The fallback active handle count.
pub const DEFAULT_HANDLES: u64 = 1;

/// One optional server extension and its expected version (D-9).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Extension {
    /// `limits@openssh.com` version 1.
    Limits,
    /// `home-directory` version 1.
    HomeDirectory,
    /// `expand-path@openssh.com` version 1.
    ExpandPath,
    /// `copy-data` version 1.
    CopyData,
    /// `fsync@openssh.com` version 1.
    Fsync,
    /// `lsetstat@openssh.com` version 1.
    Lsetstat,
    /// `users-groups-by-id@openssh.com` version 1.
    UsersGroupsById,
    /// `posix-rename@openssh.com` version 1.
    PosixRename,
    /// `hardlink@openssh.com` version 1.
    Hardlink,
    /// `statvfs@openssh.com` version 2.
    Statvfs,
    /// `fstatvfs@openssh.com` version 2.
    Fstatvfs,
}

impl Extension {
    /// Every extension in the design table.
    pub const ALL: [Extension; 11] = [
        Self::Limits,
        Self::HomeDirectory,
        Self::ExpandPath,
        Self::CopyData,
        Self::Fsync,
        Self::Lsetstat,
        Self::UsersGroupsById,
        Self::PosixRename,
        Self::Hardlink,
        Self::Statvfs,
        Self::Fstatvfs,
    ];

    /// The wire name of the extension.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Limits => "limits@openssh.com",
            Self::HomeDirectory => "home-directory",
            Self::ExpandPath => "expand-path@openssh.com",
            Self::CopyData => "copy-data",
            Self::Fsync => "fsync@openssh.com",
            Self::Lsetstat => "lsetstat@openssh.com",
            Self::UsersGroupsById => "users-groups-by-id@openssh.com",
            Self::PosixRename => "posix-rename@openssh.com",
            Self::Hardlink => "hardlink@openssh.com",
            Self::Statvfs => "statvfs@openssh.com",
            Self::Fstatvfs => "fstatvfs@openssh.com",
        }
    }

    /// The version string that the code accepts.
    pub const fn version(self) -> &'static str {
        match self {
            Self::Limits
            | Self::HomeDirectory
            | Self::ExpandPath
            | Self::CopyData
            | Self::Fsync
            | Self::Lsetstat
            | Self::UsersGroupsById
            | Self::PosixRename
            | Self::Hardlink => "1",
            Self::Statvfs | Self::Fstatvfs => "2",
        }
    }
}

/// The extension table from one version packet.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Extensions {
    entries: BTreeMap<Vec<u8>, Vec<u8>>,
}

impl Extensions {
    /// Build the table from raw name and version pairs.
    ///
    /// A later pair with the same name replaces an earlier pair.
    pub fn from_pairs(pairs: &[(Vec<u8>, Vec<u8>)]) -> Self {
        let mut entries = BTreeMap::new();
        for (name, version) in pairs {
            entries.insert(name.clone(), version.clone());
        }
        Self { entries }
    }

    /// Build the table from a decoded version packet.
    pub fn from_version(version: &Version) -> Self {
        Self::from_pairs(&version.extensions)
    }

    /// Give the advertised version bytes for one extension.
    pub fn version(&self, ext: Extension) -> Option<&[u8]> {
        self.entries.get(ext.name().as_bytes()).map(Vec::as_slice)
    }

    /// True when the server offers this extension at the expected version.
    pub fn supports(&self, ext: Extension) -> bool {
        self.version(ext)
            .is_some_and(|value| value == ext.version().as_bytes())
    }
}

/// The negotiated server limits (N-2, D-9).
///
/// A zero field in a server reply uses the bounded default.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// The maximum packet body length in bytes.
    pub max_packet_length: u64,
    /// The maximum read chunk in bytes.
    pub max_read_length: u64,
    /// The maximum write chunk in bytes.
    pub max_write_length: u64,
    /// The maximum active handle count.
    pub max_open_handles: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_packet_length: DEFAULT_PACKET,
            max_read_length: DEFAULT_CHUNK,
            max_write_length: DEFAULT_CHUNK,
            max_open_handles: DEFAULT_HANDLES,
        }
    }
}

impl Limits {
    /// Decode the four `uint64` fields of a limits reply.
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        let mut decoder = Decoder::new(bytes);
        let packet = decoder.u64()?;
        let read = decoder.u64()?;
        let write = decoder.u64()?;
        let handles = decoder.u64()?;
        decoder.finish()?;
        let defaults = Self::default();
        Ok(Self {
            max_packet_length: non_zero(packet, defaults.max_packet_length),
            max_read_length: non_zero(read, defaults.max_read_length),
            max_write_length: non_zero(write, defaults.max_write_length),
            max_open_handles: non_zero(handles, defaults.max_open_handles),
        })
    }

    /// Encode the four reply fields.
    pub fn encode(&self) -> Vec<u8> {
        let mut encoder = Encoder::new();
        encoder.u64(self.max_packet_length);
        encoder.u64(self.max_read_length);
        encoder.u64(self.max_write_length);
        encoder.u64(self.max_open_handles);
        encoder.into_bytes()
    }

    /// Build the limits from the version table and a reply payload.
    ///
    /// A missing extension, a wrong version, or no reply gives the defaults.
    pub fn from_advertised(extensions: &Extensions, reply: Option<&[u8]>) -> Result<Self> {
        if !extensions.supports(Extension::Limits) {
            return Ok(Self::default());
        }
        match reply {
            Some(bytes) => Self::decode(bytes),
            None => Ok(Self::default()),
        }
    }

    /// Cap one read chunk.
    pub fn cap_read(&self, wanted: usize) -> usize {
        cap(wanted, self.max_read_length.min(self.max_packet_length))
    }

    /// Cap one write chunk and leave `overhead` bytes for the request packet.
    pub fn cap_write(&self, wanted: usize, overhead: usize) -> usize {
        let overhead = u64::try_from(overhead).unwrap_or(u64::MAX);
        let packet = self.max_packet_length.saturating_sub(overhead);
        cap(wanted, self.max_write_length.min(packet))
    }

    /// True when one packet body fits the packet limit.
    pub fn fits_packet(&self, body_len: usize) -> bool {
        u64::try_from(body_len).is_ok_and(|len| len <= self.max_packet_length)
    }

    /// Cap the active handle count.
    pub fn cap_handles(&self, wanted: usize) -> usize {
        cap(wanted, self.max_open_handles)
    }
}

/// Use a bounded default for a zero wire field.
fn non_zero(value: u64, default: u64) -> u64 {
    if value == 0 { default } else { value }
}

/// Cap one byte count at a `u64` limit.
fn cap(wanted: usize, limit: u64) -> usize {
    let limit = usize::try_from(limit).unwrap_or(usize::MAX);
    wanted.min(limit)
}

/// One step of the remote home lookup.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HomeProbe {
    /// Ask the `home-directory` extension.
    HomeDirectory,
    /// Ask `expand-path@openssh.com` for `~`.
    ExpandPath,
    /// Ask `SSH_FXP_REALPATH` for `.`.
    Realpath,
}

/// Find the remote home path as raw bytes (design section 2).
///
/// The call tries `home-directory`, then `expand-path@openssh.com` for `~`,
/// then `realpath(".")`, and finally `/`. The closure sends one request and
/// gives the path bytes. A failed or empty answer moves to the next step.
pub fn probe_home(
    extensions: &Extensions,
    mut exchange: impl FnMut(HomeProbe) -> Result<Vec<u8>>,
) -> Vec<u8> {
    let steps = [
        (
            extensions.supports(Extension::HomeDirectory),
            HomeProbe::HomeDirectory,
        ),
        (
            extensions.supports(Extension::ExpandPath),
            HomeProbe::ExpandPath,
        ),
        (true, HomeProbe::Realpath),
    ];
    for (offered, step) in steps {
        if !offered {
            continue;
        }
        if let Ok(path) = exchange(step)
            && !path.is_empty()
        {
            return path;
        }
    }
    b"/".to_vec()
}

#[cfg(test)]
mod ssh_protocol {
    use std::sync::{Arc, Mutex};

    use bower_shared::{BowerError, ErrorKind};

    use super::*;
    use crate::ssh::fake::FakeServer;
    use crate::ssh::protocol::{
        Attrs, NameEntry, PacketType, RequestIds, SFTP_VERSION, Status, StatusCode,
        decode_extended_reply, decode_extended_request, decode_name, decode_realpath_request,
        decode_status, encode_extended_reply, encode_extended_request, encode_name,
        encode_realpath_request, encode_status,
    };

    fn all_pairs() -> Vec<(Vec<u8>, Vec<u8>)> {
        Extension::ALL
            .iter()
            .map(|ext| {
                (
                    ext.name().as_bytes().to_vec(),
                    ext.version().as_bytes().to_vec(),
                )
            })
            .collect()
    }

    #[test]
    fn extension_versions_are_checked() {
        let version = Version {
            version: SFTP_VERSION,
            extensions: all_pairs(),
        };
        let extensions = Extensions::from_version(&version);
        for ext in Extension::ALL {
            assert!(extensions.supports(ext), "{}", ext.name());
        }
        assert_eq!(extensions.version(Extension::Limits), Some(b"1".as_slice()));
        assert_eq!(
            extensions.version(Extension::Statvfs),
            Some(b"2".as_slice())
        );

        let wrong =
            Extensions::from_pairs(&[(b"posix-rename@openssh.com".to_vec(), b"2".to_vec())]);
        assert!(!wrong.supports(Extension::PosixRename));
        assert_eq!(wrong.version(Extension::PosixRename), Some(b"2".as_slice()));

        let unknown = Extensions::from_pairs(&[(vec![0xff, 0x00], b"1".to_vec())]);
        assert!(!unknown.supports(Extension::Limits));
        assert!(!Extensions::from_pairs(&[]).supports(Extension::Hardlink));
    }

    #[test]
    fn limits_decode_and_cap_each_count() {
        let server = Limits {
            max_packet_length: 8192,
            max_read_length: 4096,
            max_write_length: 2048,
            max_open_handles: 3,
        };
        let decoded = Limits::decode(&server.encode()).expect("the limits decode");
        assert_eq!(decoded, server);
        assert_eq!(decoded.cap_read(1 << 20), 4096);
        assert_eq!(decoded.cap_write(1 << 20, 64), 2048);
        assert_eq!(decoded.cap_write(1 << 20, 7000), 1192);
        assert_eq!(decoded.cap_handles(10), 3);
        assert!(decoded.fits_packet(8192));
        assert!(!decoded.fits_packet(8193));
    }

    #[test]
    fn absent_limits_use_bounded_defaults() {
        let limits = Limits::default();
        assert_eq!(limits.cap_read(1 << 20), 32 * 1024);
        assert_eq!(limits.cap_write(1 << 20, 32), 32 * 1024);
        assert_eq!(limits.cap_handles(10), 1);
        assert!(limits.fits_packet(DEFAULT_PACKET as usize));
        assert!(!limits.fits_packet(DEFAULT_PACKET as usize + 1));

        let zero = Limits {
            max_packet_length: 0,
            max_read_length: 0,
            max_write_length: 0,
            max_open_handles: 0,
        };
        assert_eq!(
            Limits::decode(&zero.encode()).expect("the zero limits"),
            Limits::default()
        );
    }

    #[test]
    fn limits_follow_the_advertised_version() {
        let server = Limits {
            max_packet_length: 4096,
            max_read_length: 1024,
            max_write_length: 1024,
            max_open_handles: 2,
        };
        let payload = server.encode();
        let offered = Extensions::from_pairs(&[(b"limits@openssh.com".to_vec(), b"1".to_vec())]);
        assert_eq!(
            Limits::from_advertised(&offered, Some(&payload)).expect("the limits"),
            server
        );
        assert_eq!(
            Limits::from_advertised(&offered, None).expect("the fallback"),
            Limits::default()
        );
        let wrong = Extensions::from_pairs(&[(b"limits@openssh.com".to_vec(), b"2".to_vec())]);
        assert_eq!(
            Limits::from_advertised(&wrong, Some(&payload)).expect("the version fallback"),
            Limits::default()
        );
        let error =
            Limits::from_advertised(&offered, Some(&[0u8; 8])).expect_err("a short reply fails");
        assert_eq!(error.kind, ErrorKind::Parse);
        let mut trailing = payload;
        trailing.push(0);
        let error = Limits::decode(&trailing).expect_err("a trailing byte fails");
        assert_eq!(error.kind, ErrorKind::Parse);
    }

    /// Run `probe_home` through a fake server and collect request names.
    fn probe_with_server(
        offered: &[Extension],
        home_reply: Option<&'static [u8]>,
        expand_reply: Option<&'static [u8]>,
        realpath_reply: Option<&'static [u8]>,
    ) -> (Vec<u8>, Vec<Vec<u8>>) {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let log = Arc::clone(&calls);
        let mut server = FakeServer::start(move |packet| match packet.kind {
            PacketType::Extended => {
                let (id, name, data) = decode_extended_request(&packet)?;
                log.lock().expect("the call log").push(name.clone());
                if name == b"home-directory" {
                    let mut decoder = Decoder::new(&data);
                    assert_eq!(decoder.string()?, b"", "home-directory takes an empty user");
                    decoder.finish()?;
                    match home_reply {
                        Some(path) => encode_extended_reply(id, path),
                        None => encode_status(
                            id,
                            &Status::new(StatusCode::Failure, b"no home".to_vec()),
                        ),
                    }
                } else if name == b"expand-path@openssh.com" {
                    let mut decoder = Decoder::new(&data);
                    assert_eq!(decoder.string()?, b"~");
                    decoder.finish()?;
                    match expand_reply {
                        Some(path) => encode_extended_reply(id, path),
                        None => encode_status(
                            id,
                            &Status::new(StatusCode::Failure, b"no expand".to_vec()),
                        ),
                    }
                } else {
                    encode_status(
                        id,
                        &Status::new(StatusCode::OpUnsupported, b"unsupported".to_vec()),
                    )
                }
            }
            PacketType::Realpath => {
                let (id, path) = decode_realpath_request(&packet)?;
                assert_eq!(path, b".");
                log.lock().expect("the call log").push(b"realpath".to_vec());
                match realpath_reply {
                    Some(path) => encode_name(
                        id,
                        &[NameEntry {
                            name: path.to_vec(),
                            long_name: Vec::new(),
                            attrs: Attrs::default(),
                        }],
                    ),
                    None => encode_status(
                        id,
                        &Status::new(StatusCode::NoSuchFile, b"no path".to_vec()),
                    ),
                }
            }
            _ => Err(BowerError::parse("unexpected packet")),
        });
        let pairs: Vec<(Vec<u8>, Vec<u8>)> = offered
            .iter()
            .map(|ext| {
                (
                    ext.name().as_bytes().to_vec(),
                    ext.version().as_bytes().to_vec(),
                )
            })
            .collect();
        let extensions = Extensions::from_pairs(&pairs);
        let mut ids = RequestIds::new();
        let home = {
            let client = server.client();
            probe_home(&extensions, |probe| {
                let id = ids.next_id();
                let packet = match probe {
                    HomeProbe::HomeDirectory => {
                        let mut encoder = Encoder::new();
                        encoder.string(b"")?;
                        encode_extended_request(id, b"home-directory", &encoder.into_bytes())?
                    }
                    HomeProbe::ExpandPath => {
                        let mut encoder = Encoder::new();
                        encoder.string(b"~")?;
                        encode_extended_request(
                            id,
                            b"expand-path@openssh.com",
                            &encoder.into_bytes(),
                        )?
                    }
                    HomeProbe::Realpath => encode_realpath_request(id, b".")?,
                };
                let reply = client.call(&packet)?;
                let (reply_id, path) = match reply.kind {
                    PacketType::ExtendedReply => decode_extended_reply(&reply)?,
                    PacketType::Name => {
                        let (reply_id, entries) = decode_name(&reply)?;
                        let path = entries
                            .into_iter()
                            .next()
                            .map(|entry| entry.name)
                            .unwrap_or_default();
                        (reply_id, path)
                    }
                    PacketType::Status => {
                        let (_, status) = decode_status(&reply)?;
                        return match status.to_error() {
                            Some(error) => Err(error),
                            None => Ok(Vec::new()),
                        };
                    }
                    other => {
                        return Err(BowerError::parse(format!("unexpected reply {other:?}")));
                    }
                };
                if reply_id != id {
                    return Err(BowerError::parse("the reply id is wrong"));
                }
                Ok(path)
            })
        };
        server.finish().expect("the fake server stops");
        let calls = calls.lock().expect("the call log").clone();
        (home, calls)
    }

    #[test]
    fn home_probe_prefers_the_home_extension() {
        let (home, calls) = probe_with_server(
            &[Extension::HomeDirectory, Extension::ExpandPath],
            Some(b"/home/ada"),
            Some(b"/srv/ada"),
            Some(b"/remote"),
        );
        assert_eq!(home, b"/home/ada");
        assert_eq!(calls, vec![b"home-directory".to_vec()]);
    }

    #[test]
    fn home_probe_falls_back_through_expand_realpath_and_root() {
        let (home, calls) = probe_with_server(
            &[Extension::HomeDirectory, Extension::ExpandPath],
            None,
            Some(b"/srv/ada"),
            Some(b"/remote"),
        );
        assert_eq!(home, b"/srv/ada");
        assert_eq!(
            calls,
            vec![
                b"home-directory".to_vec(),
                b"expand-path@openssh.com".to_vec()
            ]
        );

        let (home, calls) = probe_with_server(
            &[Extension::HomeDirectory, Extension::ExpandPath],
            None,
            None,
            Some(b"/remote"),
        );
        assert_eq!(home, b"/remote");
        assert_eq!(
            calls,
            vec![
                b"home-directory".to_vec(),
                b"expand-path@openssh.com".to_vec(),
                b"realpath".to_vec()
            ]
        );

        let (home, calls) = probe_with_server(&[], None, None, None);
        assert_eq!(home, b"/");
        assert_eq!(calls, vec![b"realpath".to_vec()]);

        let (home, calls) = probe_with_server(&[], None, None, Some(b""));
        assert_eq!(home, b"/");
        assert_eq!(calls, vec![b"realpath".to_vec()]);
    }

    #[test]
    fn home_probe_skips_an_unsupported_extension_version() {
        let extensions = Extensions::from_pairs(&[(b"home-directory".to_vec(), b"2".to_vec())]);
        let mut probes = Vec::new();
        let home = probe_home(&extensions, |probe| {
            probes.push(probe);
            Err(BowerError::parse("no reply"))
        });
        assert_eq!(home, b"/");
        assert_eq!(probes, vec![HomeProbe::Realpath]);
    }
}
