//! The SSH file backend over system OpenSSH (design section 2, D-1).
//!
//! This module holds the SFTP v3 packet codec and extension table.
//! It holds the OpenSSH child process, the connection pool, and the backend.
//! It also holds the in-process fake server for tests.

pub mod backend;
pub mod client;
pub mod extensions;
pub mod pool;
pub mod protocol;

pub use backend::{REMOTE_TRASH, SshStorage};
pub use client::{SFTP_SUBSYSTEM, SSH_OPTIONS, SSH_PROGRAM, STDERR_TAIL_LIMIT, ssh_args};
pub use pool::{ConnectionState, Priority, SshPool};

pub use extensions::{
    DEFAULT_CHUNK, DEFAULT_HANDLES, DEFAULT_PACKET, Extension, Extensions, HomeProbe, Limits,
    probe_home,
};
pub use protocol::{
    ATTR_ACMODTIME, ATTR_EXTENDED, ATTR_PERMISSIONS, ATTR_SIZE, ATTR_UIDGID, Attrs, Decoder,
    Encoder, Handle, MAX_PACKET_LENGTH, NameEntry, Packet, PacketType, RequestIds, SFTP_VERSION,
    SSH_FXF_APPEND, SSH_FXF_CREAT, SSH_FXF_EXCL, SSH_FXF_READ, SSH_FXF_TRUNC, SSH_FXF_WRITE,
    Status, StatusCode, Version, decode_attrs, decode_data, decode_extended_reply,
    decode_extended_request, decode_handle, decode_init, decode_name, decode_realpath_request,
    decode_status, decode_version, encode_attrs, encode_data, encode_extended_reply,
    encode_extended_request, encode_handle, encode_init, encode_name, encode_realpath_request,
    encode_status, encode_version, read_packet, read_packet_limited, write_packet,
};

#[cfg(test)]
pub(crate) mod fake {
    use std::io::{self, PipeReader, PipeWriter};
    use std::thread::{self, JoinHandle};

    use bower_shared::{BowerError, Result};

    use super::protocol::{self, Packet};

    /// The client end of the in-process fake SFTP server.
    pub struct FakeClient {
        reader: PipeReader,
        writer: Option<PipeWriter>,
    }

    impl FakeClient {
        /// Send one framed packet to the server.
        pub fn send(&mut self, packet: &Packet) -> Result<()> {
            let Some(writer) = self.writer.as_mut() else {
                return Err(BowerError::io("the fake client is closed"));
            };
            protocol::write_packet(writer, packet)
        }

        /// Read one packet from the server. A closed server gives `None`.
        pub fn recv(&mut self) -> Result<Option<Packet>> {
            protocol::read_packet(&mut self.reader)
        }

        /// Send one packet and read one reply.
        pub fn call(&mut self, packet: &Packet) -> Result<Packet> {
            self.send(packet)?;
            self.recv()?
                .ok_or_else(|| BowerError::io("the fake server closed the connection"))
        }
    }

    /// One in-process SFTP server over two pipe pairs.
    pub struct FakeServer {
        client: Option<FakeClient>,
        thread: Option<JoinHandle<Result<()>>>,
    }

    impl FakeServer {
        /// Start the server thread with one request handler.
        pub fn start(handler: impl FnMut(Packet) -> Result<Packet> + Send + 'static) -> Self {
            let (client_reader, server_writer) = io::pipe().expect("the server pipe");
            let (server_reader, client_writer) = io::pipe().expect("the client pipe");
            let thread = thread::spawn(move || serve(server_reader, server_writer, handler));
            let client = FakeClient {
                reader: client_reader,
                writer: Some(client_writer),
            };
            Self {
                client: Some(client),
                thread: Some(thread),
            }
        }

        /// Give the client end of the connection.
        pub fn client(&mut self) -> &mut FakeClient {
            self.client.as_mut().expect("the fake client")
        }

        /// Take the client end of the connection.
        pub fn take_client(&mut self) -> FakeClient {
            self.client.take().expect("the fake client")
        }

        /// Close the client end and wait for the server thread.
        pub fn finish(mut self) -> Result<()> {
            self.client.take();
            self.join()
        }

        /// Join the server thread once.
        fn join(&mut self) -> Result<()> {
            let Some(thread) = self.thread.take() else {
                return Ok(());
            };
            thread
                .join()
                .map_err(|_| BowerError::io("the fake server thread panicked"))?
        }
    }

    impl Drop for FakeServer {
        fn drop(&mut self) {
            self.client.take();
            let _ = self.join();
        }
    }

    /// Read requests until the client closes, then answer each request.
    fn serve(
        mut input: PipeReader,
        mut output: PipeWriter,
        mut handler: impl FnMut(Packet) -> Result<Packet>,
    ) -> Result<()> {
        while let Some(packet) = protocol::read_packet(&mut input)? {
            let reply = handler(packet)?;
            protocol::write_packet(&mut output, &reply)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod ssh_protocol {
    use bower_shared::{BowerError, ErrorKind};

    use super::extensions::{Extension, Extensions};
    use super::fake::FakeServer;
    use super::protocol::{Attrs, NameEntry};
    use super::protocol::{
        PacketType, SFTP_VERSION, Status, StatusCode, Version, decode_init,
        decode_realpath_request, decode_status, decode_version, encode_init, encode_name,
        encode_realpath_request, encode_status, encode_version,
    };

    #[test]
    fn fake_server_covers_the_version_handshake_and_a_status_error() {
        let mut server = FakeServer::start(|packet| match packet.kind {
            PacketType::Init => {
                assert_eq!(decode_init(&packet)?, SFTP_VERSION);
                encode_version(&Version {
                    version: SFTP_VERSION,
                    extensions: vec![(b"limits@openssh.com".to_vec(), b"1".to_vec())],
                })
            }
            PacketType::Realpath => {
                let (id, path) = decode_realpath_request(&packet)?;
                if path == b"/missing" {
                    encode_status(
                        id,
                        &Status::new(StatusCode::NoSuchFile, b"missing".to_vec()),
                    )
                } else {
                    encode_name(
                        id,
                        &[NameEntry {
                            name: b"/home/ada".to_vec(),
                            long_name: Vec::new(),
                            attrs: Attrs::default(),
                        }],
                    )
                }
            }
            PacketType::Extended => Err(BowerError::parse("no extension is offered")),
            _ => Err(BowerError::parse("unexpected packet")),
        });

        server
            .client()
            .send(&encode_init(SFTP_VERSION))
            .expect("the init sends");
        let version = server
            .client()
            .recv()
            .expect("the version reads")
            .expect("a version packet");
        let version = decode_version(&version).expect("the version decodes");
        assert!(version.is_v3());
        let extensions = Extensions::from_version(&version);
        assert!(extensions.supports(Extension::Limits));

        let request = encode_realpath_request(4, b"/missing").expect("the request");
        let reply = server.client().call(&request).expect("the status reply");
        let (id, status) = decode_status(&reply).expect("the status decodes");
        assert_eq!(id, 4);
        assert_eq!(status.code, StatusCode::NoSuchFile);
        assert_eq!(
            status.to_error().expect("the status error").kind,
            ErrorKind::NotFound
        );

        let request = encode_realpath_request(5, b".").expect("the request");
        let reply = server.client().call(&request).expect("the name reply");
        let (id, entries) = super::protocol::decode_name(&reply).expect("the name decodes");
        assert_eq!(id, 5);
        assert_eq!(entries[0].name, b"/home/ada");

        server.finish().expect("the server stops");
    }
}
