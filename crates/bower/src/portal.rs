//! The desktop application service (R-53, design section 12).
//!
//! The portal turns an `OpenURI` or an `OpenDirectory` request into a start of
//! the registered handler. A D-Bus activated handler answers the
//! `org.freedesktop.Application` interface. The interface gives `file:` URIs
//! or no path. The service turns each call into a `PortalRequest` and sends it
//! over a channel. The window loop reads the channel.
#![cfg(feature = "portal")]

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::mpsc::Sender;

use zbus::zvariant::OwnedValue;

use crate::file_manager;

/// The well-known bus name of the app (R-53).
///
/// The name is the application id in `assets/org.bower.Bower.desktop`.
pub const BUS_NAME: &str = "org.bower.Bower";

/// The object path of the app (R-53).
///
/// The desktop derives the path from the application id, so each dot becomes a
/// slash.
pub const OBJECT_PATH: &str = "/org/bower/Bower";

/// One request from the desktop (R-53).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PortalRequest {
    /// The local paths that the request names.
    pub paths: Vec<PathBuf>,
    /// True when the desktop sends the request as a URI list.
    pub open_uri: bool,
}

/// Turn one URI into a request (R-53).
///
/// A `file:` URI gives its local path. The path loses its percent escapes. A
/// URI with another scheme gives no path, so the window opens a tab of its
/// own. The call marks both results as a URI request.
pub fn map_uri(uri: &str) -> PortalRequest {
    let uris = [uri.to_string()];
    PortalRequest {
        paths: paths_from_uris(&uris),
        open_uri: true,
    }
}

/// Turn a list of URIs into local paths (R-53).
///
/// The function keeps a `file:` URI and drops every other scheme. The file
/// manager service holds the same mapping (R-55), so the crate keeps one
/// spelling of it.
pub fn paths_from_uris(uris: &[String]) -> Vec<PathBuf> {
    file_manager::paths_from_uris(uris)
}

/// Serve the application interface on the session bus (R-53).
///
/// The call takes the well-known name `org.bower.Bower` and adds the interface
/// at `/org/bower/Bower`. The returned connection keeps the service alive. A
/// missing bus gives the error, and the app keeps running.
pub fn serve(sender: Sender<PortalRequest>) -> zbus::Result<zbus::blocking::Connection> {
    serve_on(zbus::blocking::Connection::session()?, sender)
}

/// Serve the interface on one open connection.
///
/// The test calls this function with a connection to a private bus.
pub fn serve_on(
    connection: zbus::blocking::Connection,
    sender: Sender<PortalRequest>,
) -> zbus::Result<zbus::blocking::Connection> {
    let handler = Application {
        sender: Mutex::new(sender),
    };
    connection.object_server().at(OBJECT_PATH, handler)?;
    connection.request_name(BUS_NAME)?;
    Ok(connection)
}

/// The `org.freedesktop.Application` interface (R-53).
///
/// The sender sits behind a mutex, because the object server needs a `Sync`
/// interface.
#[derive(Debug)]
struct Application {
    sender: Mutex<Sender<PortalRequest>>,
}

#[zbus::interface(name = "org.freedesktop.Application")]
impl Application {
    /// Open one or more URIs in the window.
    ///
    /// The window does not use the platform data.
    async fn open(&self, uris: Vec<String>, platform_data: HashMap<String, OwnedValue>) {
        drop(platform_data);
        self.send(PortalRequest {
            paths: paths_from_uris(&uris),
            open_uri: true,
        });
    }

    /// Show the window with no path.
    ///
    /// The window does not use the platform data.
    async fn activate(&self, platform_data: HashMap<String, OwnedValue>) {
        drop(platform_data);
        self.send(PortalRequest {
            paths: Vec::new(),
            open_uri: false,
        });
    }
}

impl Application {
    /// Send one request to the window.
    ///
    /// A closed channel drops the request, and the call never panics.
    fn send(&self, request: PortalRequest) {
        let sender = match self.sender.lock() {
            Ok(sender) => sender,
            Err(poisoned) => poisoned.into_inner(),
        };
        let _ = sender.send(request);
    }
}
