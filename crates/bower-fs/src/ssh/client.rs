//! The OpenSSH child process and SFTP handshake (design section 2, D-7, D-8, D-9).
//!
//! The client passes the destination as one argv item. It starts no shell.
//! The child stderr stream feeds a bounded tail for connection errors.

use std::ffi::OsString;
use std::io::{BufReader, Read};
use std::path::Path;
use std::process::{Child, ChildStderr, ChildStdin, ChildStdout, Command, ExitStatus, Stdio};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};

use bower_shared::{BowerError, ErrorKind, Result};

use super::extensions::{Extension, Extensions, Limits};
use super::protocol::{
    self, Decoder, Packet, PacketType, RequestIds, SFTP_VERSION, decode_extended_reply,
    decode_status, decode_version, encode_extended_request, encode_init,
};

/// The default OpenSSH program name.
pub const SSH_PROGRAM: &str = "ssh";

/// The fixed safety options from design section 2.
pub const SSH_OPTIONS: &[&str] = &[
    "-T",
    "-x",
    "-a",
    "-o",
    "BatchMode=yes",
    "-o",
    "StrictHostKeyChecking=yes",
    "-o",
    "ConnectTimeout=10",
    "-o",
    "ClearAllForwardings=yes",
    "-o",
    "PermitLocalCommand=no",
    "-o",
    "ControlMaster=no",
    "-o",
    "ControlPath=none",
    "-o",
    "ServerAliveInterval=15",
    "-o",
    "ServerAliveCountMax=3",
];

/// The subsystem name after the destination.
pub const SFTP_SUBSYSTEM: &str = "sftp";

/// The maximum stderr bytes that a session keeps for an error.
pub const STDERR_TAIL_LIMIT: usize = 4096;

/// Build the exact OpenSSH argv without the program name.
///
/// The destination is one argv item between `-s` and `sftp`.
pub fn ssh_args(destination: &str) -> Vec<OsString> {
    let mut args: Vec<OsString> = Vec::with_capacity(SSH_OPTIONS.len() + 3);
    for option in SSH_OPTIONS {
        args.push(OsString::from(option));
    }
    args.push(OsString::from("-s"));
    args.push(OsString::from(destination));
    args.push(OsString::from(SFTP_SUBSYSTEM));
    args
}

/// One packet stream to the SFTP server.
pub(crate) trait PacketIo: Send {
    /// Write one framed packet.
    fn send(&mut self, packet: &Packet) -> Result<()>;
    /// Read one framed packet. A closed stream gives `None`.
    fn recv(&mut self) -> Result<Option<Packet>>;
}

/// The control path of one session child process.
pub(crate) trait ProcessControl: Send + Sync {
    /// True when the child process ended.
    fn poll_exit(&self) -> bool;
    /// Kill the child process and wait for it.
    fn kill(&self);
    /// Kill the child process and join its helper threads.
    fn stop(&self);
    /// The last stderr bytes as text.
    fn stderr_tail(&self) -> String;
}

/// The client stream over the child pipes.
struct PipeIo {
    reader: BufReader<ChildStdout>,
    writer: ChildStdin,
}

impl PacketIo for PipeIo {
    fn send(&mut self, packet: &Packet) -> Result<()> {
        protocol::write_packet(&mut self.writer, packet)
    }

    fn recv(&mut self) -> Result<Option<Packet>> {
        protocol::read_packet(&mut self.reader)
    }
}

struct ChildSlot {
    child: Child,
    status: Option<ExitStatus>,
}

/// One started OpenSSH child process.
pub(crate) struct OpenSshProcess {
    child: Mutex<ChildSlot>,
    tail: Arc<Mutex<Vec<u8>>>,
    stderr_thread: Mutex<Option<JoinHandle<()>>>,
    stdin: Option<ChildStdin>,
    stdout: Option<ChildStdout>,
}

impl OpenSshProcess {
    /// Start one child with the fixed argv and piped streams.
    pub(crate) fn spawn(program: &Path, destination: &str) -> Result<Self> {
        let mut command = Command::new(program);
        command
            .args(ssh_args(destination))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = command.spawn().map_err(|error| {
            let kind = match error.kind() {
                std::io::ErrorKind::NotFound => ErrorKind::NotFound,
                std::io::ErrorKind::PermissionDenied => ErrorKind::Denied,
                _ => ErrorKind::Io,
            };
            BowerError::new(
                kind,
                format!(
                    "cannot start OpenSSH program {} for {destination}: {error}",
                    program.display()
                ),
            )
        })?;
        let Some(stdin) = child.stdin.take() else {
            return Err(process_pipe_error(child, destination));
        };
        let Some(stdout) = child.stdout.take() else {
            return Err(process_pipe_error(child, destination));
        };
        let Some(stderr) = child.stderr.take() else {
            return Err(process_pipe_error(child, destination));
        };
        let tail = Arc::new(Mutex::new(Vec::new()));
        let thread_tail = Arc::clone(&tail);
        let stderr_thread = thread::spawn(move || read_stderr(stderr, &thread_tail));
        Ok(Self {
            child: Mutex::new(ChildSlot {
                child,
                status: None,
            }),
            tail,
            stderr_thread: Mutex::new(Some(stderr_thread)),
            stdin: Some(stdin),
            stdout: Some(stdout),
        })
    }

    /// Take the child pipes as one packet stream.
    pub(crate) fn take_io(&mut self) -> Option<Box<dyn PacketIo>> {
        let writer = self.stdin.take()?;
        let stdout = self.stdout.take()?;
        Some(Box::new(PipeIo {
            reader: BufReader::new(stdout),
            writer,
        }))
    }

    /// Kill the child and join the stderr reader.
    pub(crate) fn shutdown(&self) {
        self.kill();
        let handle = {
            let mut guard = lock(&self.stderr_thread);
            guard.take()
        };
        if let Some(handle) = handle {
            let _ = handle.join();
        }
    }

    /// Give the last stderr bytes as trimmed text.
    pub(crate) fn tail_text(&self) -> String {
        let guard = lock(&self.tail);
        String::from_utf8_lossy(&guard).trim().to_string()
    }
}

impl ProcessControl for OpenSshProcess {
    fn poll_exit(&self) -> bool {
        let mut slot = lock(&self.child);
        if slot.status.is_none() {
            match slot.child.try_wait() {
                Ok(Some(status)) => slot.status = Some(status),
                Ok(None) => {}
                Err(_) => return true,
            }
        }
        slot.status.is_some()
    }

    fn kill(&self) {
        let mut slot = lock(&self.child);
        if slot.status.is_none() {
            let _ = slot.child.kill();
            if let Ok(status) = slot.child.wait() {
                slot.status = Some(status);
            }
        }
    }

    fn stop(&self) {
        self.shutdown();
    }

    fn stderr_tail(&self) -> String {
        self.tail_text()
    }
}

impl Drop for OpenSshProcess {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Finish one spawn failure when a pipe is absent.
fn process_pipe_error(mut child: Child, destination: &str) -> BowerError {
    let _ = child.kill();
    let _ = child.wait();
    BowerError::new(
        ErrorKind::Io,
        format!("the OpenSSH child for {destination} holds no stream pipes"),
    )
}

/// Read the child stderr into a bounded tail.
fn read_stderr(mut stderr: ChildStderr, tail: &Mutex<Vec<u8>>) {
    let mut chunk = [0u8; 1024];
    loop {
        match stderr.read(&mut chunk) {
            Ok(0) => return,
            Ok(count) => {
                let mut guard = lock(tail);
                append_tail(&mut guard, &chunk[..count]);
            }
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => return,
        }
    }
}

/// Append stderr bytes and keep only the last [`STDERR_TAIL_LIMIT`] bytes.
fn append_tail(tail: &mut Vec<u8>, bytes: &[u8]) {
    if bytes.len() >= STDERR_TAIL_LIMIT {
        tail.clear();
        tail.extend_from_slice(&bytes[bytes.len() - STDERR_TAIL_LIMIT..]);
        return;
    }
    tail.extend_from_slice(bytes);
    let overflow = tail.len().saturating_sub(STDERR_TAIL_LIMIT);
    if overflow > 0 {
        tail.drain(..overflow);
    }
}

/// One lock that survives a poison flag.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The negotiated values of one SFTP session.
pub(crate) struct Handshake {
    pub extensions: Extensions,
    pub limits: Limits,
    pub ids: RequestIds,
}

/// Send `SSH_FXP_INIT`, read `SSH_FXP_VERSION`, and probe the limits extension.
pub(crate) fn handshake(io: &mut dyn PacketIo) -> Result<Handshake> {
    io.send(&encode_init(SFTP_VERSION))?;
    let packet = io
        .recv()?
        .ok_or_else(|| BowerError::new(ErrorKind::Io, "the SFTP server closed before version"))?;
    let version = decode_version(&packet)?;
    if !version.is_v3() {
        return Err(BowerError::parse(format!(
            "the server offers SFTP version {}, not version {SFTP_VERSION}",
            version.version
        )));
    }
    let extensions = Extensions::from_version(&version);
    let mut ids = RequestIds::new();
    let limits = probe_limits(io, &extensions, &mut ids)?;
    Ok(Handshake {
        extensions,
        limits,
        ids,
    })
}

/// Probe `limits@openssh.com` when the server advertises the expected version.
fn probe_limits(
    io: &mut dyn PacketIo,
    extensions: &Extensions,
    ids: &mut RequestIds,
) -> Result<Limits> {
    if !extensions.supports(Extension::Limits) {
        return Ok(Limits::default());
    }
    let id = ids.next_id();
    let request = encode_extended_request(id, Extension::Limits.name().as_bytes(), &[])?;
    io.send(&request)?;
    let packet = io
        .recv()?
        .ok_or_else(|| BowerError::new(ErrorKind::Io, "the SFTP server closed during limits"))?;
    let reply_id = packet_request_id(&packet)?;
    if reply_id != id {
        return Err(BowerError::parse(format!(
            "the limits reply id {reply_id} does not match {id}"
        )));
    }
    match packet.kind {
        PacketType::ExtendedReply => {
            let (_, data) = decode_extended_reply(&packet)?;
            Limits::from_advertised(extensions, Some(&data))
        }
        PacketType::Status => {
            let _ = decode_status(&packet)?;
            Ok(Limits::default())
        }
        other => Err(BowerError::parse(format!(
            "unexpected limits reply packet {other:?}"
        ))),
    }
}

/// Read the request id at the start of a request or reply payload.
pub(crate) fn packet_request_id(packet: &Packet) -> Result<u32> {
    let mut decoder = Decoder::new(&packet.payload);
    decoder.u32()
}

/// Build the connection error from the destination, cause, and stderr tail.
pub(crate) fn connection_failure(destination: &str, error: &BowerError, tail: &str) -> BowerError {
    let detail = if tail.is_empty() {
        error.message.as_str()
    } else {
        tail
    };
    let mut message = format!("ssh connection to {destination} failed: {detail}");
    let host_key = tail.contains("Host key verification failed")
        || tail.contains("REMOTE HOST IDENTIFICATION HAS CHANGED")
        || tail.contains("No matching host key");
    if host_key {
        message.push_str(" Verify the host key with OpenSSH once.");
    }
    let kind = if host_key
        || tail.contains("Permission denied")
        || tail.contains("authentication")
        || error.kind == ErrorKind::Denied
    {
        ErrorKind::Denied
    } else {
        ErrorKind::Io
    };
    BowerError::new(kind, message)
}

#[cfg(test)]
mod ssh_pool {
    use std::ffi::OsString;

    use super::*;

    #[test]
    fn ssh_pool_argv_has_the_exact_order_and_safety_flags() {
        let args = ssh_args("user@host");
        let expected: Vec<OsString> = [
            "-T",
            "-x",
            "-a",
            "-o",
            "BatchMode=yes",
            "-o",
            "StrictHostKeyChecking=yes",
            "-o",
            "ConnectTimeout=10",
            "-o",
            "ClearAllForwardings=yes",
            "-o",
            "PermitLocalCommand=no",
            "-o",
            "ControlMaster=no",
            "-o",
            "ControlPath=none",
            "-o",
            "ServerAliveInterval=15",
            "-o",
            "ServerAliveCountMax=3",
            "-s",
            "user@host",
            "sftp",
        ]
        .into_iter()
        .map(OsString::from)
        .collect();
        assert_eq!(args, expected);
        assert_eq!(args.iter().filter(|arg| *arg == "user@host").count(), 1);
        assert_eq!(args[args.len() - 3], OsString::from("-s"));
        assert_eq!(args[args.len() - 2], OsString::from("user@host"));
        assert_eq!(args[args.len() - 1], OsString::from("sftp"));
        assert!(!args.iter().any(|arg| arg == "-c"));
    }

    #[test]
    fn ssh_pool_argv_keeps_one_destination_item() {
        let destination = "user@host;touch /tmp/bower-not-run";
        let args = ssh_args(destination);
        assert_eq!(args.iter().filter(|arg| *arg == destination).count(), 1);
        assert_eq!(args[args.len() - 1], OsString::from("sftp"));
        assert!(!args.iter().any(|arg| arg == "touch"));
    }

    #[test]
    fn ssh_pool_stderr_tail_keeps_only_the_last_bytes() {
        let mut tail = Vec::new();
        append_tail(&mut tail, &[b'a'; 100]);
        assert_eq!(tail.len(), 100);
        append_tail(&mut tail, &[b'b'; STDERR_TAIL_LIMIT]);
        assert_eq!(tail.len(), STDERR_TAIL_LIMIT);
        assert!(tail.iter().all(|byte| *byte == b'b'));
        append_tail(&mut tail, b"end");
        assert_eq!(tail.len(), STDERR_TAIL_LIMIT);
        assert_eq!(&tail[STDERR_TAIL_LIMIT - 3..], b"end");
    }

    #[test]
    fn ssh_pool_connection_failure_names_the_destination_and_host_key_step() {
        let error = BowerError::new(ErrorKind::Io, "the server closed");
        let reported = connection_failure("user@host", &error, "Host key verification failed.");
        assert_eq!(reported.kind, ErrorKind::Denied);
        assert!(reported.message.contains("user@host"));
        assert!(reported.message.contains("Host key verification failed."));
        assert!(
            reported
                .message
                .contains("Verify the host key with OpenSSH once.")
        );
    }
}
