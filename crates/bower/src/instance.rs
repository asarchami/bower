//! The single instance socket (R-52, design section 12).
//!
//! The first process binds the abstract Unix socket `bower-<uid>`. A second
//! process sends the path over that socket and exits. A failed bind starts a
//! second window and says so. The socket lives in the abstract name space, so
//! it leaves no file in the file system.

use std::ffi::OsString;
use std::io::{self, BufRead, BufReader, Write};
use std::os::linux::net::SocketAddrExt;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::MetadataExt;
use std::os::unix::net::{SocketAddr, UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// The time that `accept_one` waits for one connection.
pub const ACCEPT_TIMEOUT: Duration = Duration::from_millis(200);

/// The socket name of the current user: `bower-<uid>` (design section 12).
///
/// The uid comes from the owner of `/proc/self`. A read failure gives 0.
pub fn socket_name() -> String {
    let uid = std::fs::metadata("/proc/self")
        .map(|meta| meta.uid())
        .unwrap_or(0);
    format!("bower-{uid}")
}

/// The listening end of the single instance socket.
///
/// The listener accepts without a block, so the window loop can poll it from
/// the frame loop.
#[derive(Debug)]
pub struct Instance {
    listener: UnixListener,
    path: String,
}

impl Instance {
    /// Bind the socket of the current user (design section 12).
    ///
    /// A bind failure gives the error, so the caller starts a second window.
    pub fn bind() -> io::Result<Self> {
        Self::bind_name(&socket_name())
    }

    /// Bind one abstract socket name.
    fn bind_name(name: &str) -> io::Result<Self> {
        let address = SocketAddr::from_abstract_name(name)?;
        let listener = UnixListener::bind_addr(&address)?;
        listener.set_nonblocking(true)?;
        Ok(Self {
            listener,
            path: name.to_string(),
        })
    }

    /// Send one path to the running window (R-52, design section 12).
    ///
    /// The call connects to the socket and writes the path and a newline. A
    /// socket with no listener gives the error of the connect.
    pub fn send(name: &str, path: &str) -> io::Result<()> {
        let address = SocketAddr::from_abstract_name(name)?;
        let mut stream = UnixStream::connect_addr(&address)?;
        stream.write_all(path.as_bytes())?;
        stream.write_all(b"\n")?;
        stream.flush()
    }

    /// Send several paths to the running window (R-2, R-4).
    ///
    /// The call writes each path on its own line and flushes. A socket with
    /// no listener gives the error of the connect.
    pub fn send_paths(name: &str, paths: &[PathBuf]) -> io::Result<()> {
        let address = SocketAddr::from_abstract_name(name)?;
        let mut stream = UnixStream::connect_addr(&address)?;
        for path in paths {
            stream.write_all(path.as_os_str().as_bytes())?;
            stream.write_all(b"\n")?;
        }
        stream.flush()
    }

    /// Accept one connection and answer the path line (design section 12).
    ///
    /// The call waits `ACCEPT_TIMEOUT` for a connection. No connection gives
    /// `Ok(None)`. The window loop calls this function in W9, so a quiet poll
    /// does not stop the frame.
    pub fn accept_one(&self) -> io::Result<Option<String>> {
        let deadline = Instant::now() + ACCEPT_TIMEOUT;
        loop {
            match self.listener.accept() {
                Ok((stream, _address)) => return read_path(stream).map(Some),
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                    if Instant::now() >= deadline {
                        return Ok(None);
                    }
                    std::thread::sleep(Duration::from_millis(5));
                }
                Err(error) => return Err(error),
            }
        }
    }

    /// The abstract socket name of this instance.
    pub fn path(&self) -> &str {
        &self.path
    }

    /// Accept connections on a background thread (R-2, N-2, D-3).
    ///
    /// The call sets the listener to blocking mode and starts one thread.
    /// Each connection gives its non-empty path lines to `tx`.
    pub fn spawn_acceptor(
        self,
        tx: mpsc::Sender<Vec<PathBuf>>,
    ) -> io::Result<std::thread::JoinHandle<()>> {
        let Self { listener, .. } = self;
        listener.set_nonblocking(false)?;
        Ok(std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(stream) = stream else {
                    continue;
                };
                let Ok(paths) = read_paths(stream) else {
                    continue;
                };
                if paths.is_empty() {
                    continue;
                }
                if tx.send(paths).is_err() {
                    break;
                }
            }
        }))
    }
}

/// Read one path line from a connection.
fn read_path(stream: UnixStream) -> io::Result<String> {
    stream.set_read_timeout(Some(ACCEPT_TIMEOUT))?;
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader.read_line(&mut line)?;
    Ok(line.trim_end_matches(['\n', '\r']).to_string())
}

/// Read all non-empty path lines from a connection.
fn read_paths(stream: UnixStream) -> io::Result<Vec<PathBuf>> {
    stream.set_read_timeout(Some(ACCEPT_TIMEOUT))?;
    let mut reader = BufReader::new(stream);
    let mut paths = Vec::new();
    loop {
        let mut line = Vec::new();
        let read = reader.read_until(b'\n', &mut line)?;
        if read == 0 {
            return Ok(paths);
        }
        while line
            .last()
            .is_some_and(|byte| matches!(*byte, b'\n' | b'\r'))
        {
            line.pop();
        }
        if line.is_empty() {
            continue;
        }
        paths.push(PathBuf::from(OsString::from_vec(line)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A socket name that no other test uses.
    fn test_name(tag: &str) -> String {
        format!("bower-test-{}-{tag}", std::process::id())
    }

    #[test]
    fn the_socket_name_holds_the_uid() {
        let name = socket_name();
        assert!(name.starts_with("bower-"));
        assert!(name.trim_start_matches("bower-").parse::<u32>().is_ok());
    }

    #[test]
    fn a_second_bind_on_one_name_gives_an_error() {
        let name = test_name("second-bind");
        let first = Instance::bind_name(&name).expect("the first bind");
        let error = Instance::bind_name(&name).expect_err("the second bind");
        assert_eq!(error.kind(), io::ErrorKind::AddrInUse);
        assert_eq!(first.path(), name);
    }

    #[test]
    fn a_sent_path_comes_back_through_accept_one() {
        let name = test_name("send");
        let instance = Instance::bind_name(&name).expect("the bind");
        Instance::send(&name, "/home/user/notes.txt").expect("the send");
        let path = instance.accept_one().expect("the accept");
        assert_eq!(path.as_deref(), Some("/home/user/notes.txt"));
    }

    #[test]
    fn accept_one_without_a_connection_gives_none() {
        let name = test_name("quiet");
        let instance = Instance::bind_name(&name).expect("the bind");
        let start = Instant::now();
        let path = instance.accept_one().expect("the accept");
        assert!(path.is_none());
        assert!(start.elapsed() >= ACCEPT_TIMEOUT);
    }

    #[test]
    fn a_send_without_a_listener_gives_the_connect_error() {
        let name = test_name("missing");
        let error = Instance::send(&name, "/tmp").expect_err("the connect");
        assert_eq!(error.kind(), io::ErrorKind::ConnectionRefused);
    }

    #[test]
    fn send_paths_delivers_every_path_to_the_acceptor() -> Result<(), Box<dyn std::error::Error>> {
        let name = test_name("send-paths");
        let instance = Instance::bind_name(&name)?;
        let (tx, rx) = mpsc::channel();
        let handle = instance.spawn_acceptor(tx)?;
        let paths = vec![
            PathBuf::from("/home/user/notes.txt"),
            PathBuf::from("/home/user/a b/c.txt"),
        ];
        Instance::send_paths(&name, &paths)?;
        let received = rx.recv_timeout(Duration::from_secs(5))?;
        assert_eq!(received, paths);
        assert!(!handle.is_finished());
        Ok(())
    }
}
