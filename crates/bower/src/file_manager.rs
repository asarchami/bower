//! The file manager service (R-55, design section 12).
//!
//! The desktop calls `org.freedesktop.FileManager1` when a user asks to show a
//! file. The service turns each call into a `FileManagerRequest` and sends it
//! over a channel. The window loop reads the channel.

use std::ffi::OsString;
use std::os::unix::ffi::OsStringExt;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::mpsc::Sender;

/// The well-known bus name of the file manager interface (design section 12).
pub const BUS_NAME: &str = "org.freedesktop.FileManager1";

/// The object path of the file manager interface.
pub const OBJECT_PATH: &str = "/org/freedesktop/FileManager1";

/// One request from the desktop (R-55).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileManagerRequest {
    /// The local paths that the request names.
    pub paths: Vec<PathBuf>,
    /// True for `ShowItemProperties`. False for `ShowItems`.
    pub properties: bool,
}

/// Turn a list of URIs into local paths (R-55).
///
/// The function keeps a `file:` URI and drops every other scheme. The path
/// part loses its percent escapes: `%XX` becomes one byte. An escape that is
/// not two hexadecimal digits stays as written. A `file://host/path` URI names
/// a remote host, so the function drops it.
pub fn paths_from_uris(uris: &[String]) -> Vec<PathBuf> {
    uris.iter().filter_map(|uri| local_path(uri)).collect()
}

/// Serve the interface on the session bus (R-55).
///
/// The call takes the well-known name `org.freedesktop.FileManager1` and adds
/// the interface at `/org/freedesktop/FileManager1`. The returned connection
/// keeps the service alive. A failure gives the error, and the app keeps
/// running.
pub fn serve(sender: Sender<FileManagerRequest>) -> zbus::Result<zbus::blocking::Connection> {
    serve_on(zbus::blocking::Connection::session()?, sender)
}

/// Serve the interface on one open connection.
///
/// The test calls this function with a connection to a private bus.
pub fn serve_on(
    connection: zbus::blocking::Connection,
    sender: Sender<FileManagerRequest>,
) -> zbus::Result<zbus::blocking::Connection> {
    let handler = FileManager {
        sender: Mutex::new(sender),
    };
    connection.object_server().at(OBJECT_PATH, handler)?;
    connection.request_name(BUS_NAME)?;
    Ok(connection)
}

/// Turn one URI into a local path.
///
/// A local file URI holds `file://` and then an absolute path, which starts
/// with a slash.
fn local_path(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file://")?.as_bytes();
    if !rest.starts_with(b"/") {
        return None;
    }
    Some(PathBuf::from(OsString::from_vec(percent_decode(rest))))
}

/// Decode the `%XX` escapes of one URI part by hand.
fn percent_decode(input: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(input.len());
    let mut index = 0;
    while index < input.len() {
        if let Some((byte, width)) = escape_at(input, index) {
            out.push(byte);
            index += width;
        } else {
            out.push(input[index]);
            index += 1;
        }
    }
    out
}

/// Read one `%XX` escape at an index.
///
/// A good escape gives its byte and a width of three. A `%` that starts no
/// escape gives `None`, so the byte stays as written.
fn escape_at(input: &[u8], index: usize) -> Option<(u8, usize)> {
    if input.get(index) != Some(&b'%') {
        return None;
    }
    let high = hex_digit(*input.get(index + 1)?)?;
    let low = hex_digit(*input.get(index + 2)?)?;
    Some((high * 16 + low, 3))
}

/// Read one hexadecimal digit.
fn hex_digit(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

/// The `org.freedesktop.FileManager1` interface (R-55).
///
/// The sender sits behind a mutex, because the object server needs a `Sync`
/// interface.
#[derive(Debug)]
struct FileManager {
    sender: Mutex<Sender<FileManagerRequest>>,
}

#[zbus::interface(name = "org.freedesktop.FileManager1")]
impl FileManager {
    /// Select one or more files in the window.
    ///
    /// The window does not use the startup id.
    async fn show_items(&self, uris: Vec<String>, startup_id: String) {
        drop(startup_id);
        self.send(FileManagerRequest {
            paths: paths_from_uris(&uris),
            properties: false,
        });
    }

    /// Show the properties of one or more files in the window.
    ///
    /// The window does not use the startup id.
    async fn show_item_properties(&self, uris: Vec<String>, startup_id: String) {
        drop(startup_id);
        self.send(FileManagerRequest {
            paths: paths_from_uris(&uris),
            properties: true,
        });
    }
}

impl FileManager {
    /// Send one request to the window.
    ///
    /// A closed channel drops the request, and the call never panics.
    fn send(&self, request: FileManagerRequest) {
        let sender = match self.sender.lock() {
            Ok(sender) => sender,
            Err(poisoned) => poisoned.into_inner(),
        };
        let _ = sender.send(request);
    }
}
