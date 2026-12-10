// The test starts a private bus and a child `busctl` process. The crate ban
// covers bower-core and bower-ui only (design section 2).
#![cfg(feature = "portal")]
#![allow(clippy::disallowed_methods)]

use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use bower::portal::{self, PortalRequest};

/// The interface name of the desktop application (R-53).
const INTERFACE: &str = "org.freedesktop.Application";

/// A private session bus for one test.
///
/// The drop stops the daemon, so a test leaves no process behind.
struct PrivateBus {
    address: String,
    daemon: Child,
}

impl PrivateBus {
    /// Start `dbus-daemon` and read the address of the bus.
    fn start() -> Self {
        let mut daemon = Command::new("dbus-daemon")
            .args(["--session", "--nofork", "--print-address=1"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("dbus-daemon starts");
        let stdout = daemon.stdout.take().expect("the address pipe");
        let mut line = String::new();
        BufReader::new(stdout)
            .read_line(&mut line)
            .expect("the bus address line");
        Self {
            address: line.trim().to_string(),
            daemon,
        }
    }

    /// Open one connection to the private bus.
    fn connect(&self) -> zbus::blocking::Connection {
        zbus::blocking::connection::Builder::address(self.address.as_str())
            .expect("the address parses")
            .build()
            .expect("the connection opens")
    }
}

impl Drop for PrivateBus {
    fn drop(&mut self) {
        let _ = self.daemon.kill();
        let _ = self.daemon.wait();
    }
}

/// Call `Open` through `busctl` with one URI.
///
/// A failed call stops the test, because `busctl` exits with an error.
fn busctl_open(bus: &PrivateBus, uri: &str) {
    let output = Command::new("busctl")
        .args([
            "--address",
            &bus.address,
            "call",
            portal::BUS_NAME,
            portal::OBJECT_PATH,
            INTERFACE,
            "Open",
            "asa{sv}",
            "1",
            uri,
            "0",
        ])
        .output()
        .expect("busctl runs");
    assert!(
        output.status.success(),
        "busctl Open failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

/// Call `Activate` through `busctl`.
fn busctl_activate(bus: &PrivateBus) {
    let output = Command::new("busctl")
        .args([
            "--address",
            &bus.address,
            "call",
            portal::BUS_NAME,
            portal::OBJECT_PATH,
            INTERFACE,
            "Activate",
            "a{sv}",
            "0",
        ])
        .output()
        .expect("busctl runs");
    assert!(
        output.status.success(),
        "busctl Activate failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

/// Wait for one request from the service.
fn receive(receiver: &Receiver<PortalRequest>) -> PortalRequest {
    receiver
        .recv_timeout(Duration::from_secs(10))
        .expect("a request arrives")
}

#[test]
fn paths_from_uris_maps_file_uris_and_drops_other_schemes() {
    let uris = vec![
        "file:///tmp/a%20b".to_string(),
        "file:///home/user/notes.txt".to_string(),
        "https://example.com/x".to_string(),
    ];
    let paths = portal::paths_from_uris(&uris);
    assert_eq!(
        paths,
        vec![
            PathBuf::from("/tmp/a b"),
            PathBuf::from("/home/user/notes.txt"),
        ]
    );
}

#[test]
fn map_uri_gives_the_decoded_path() {
    let request = portal::map_uri("file:///tmp/a%20b");
    assert_eq!(request.paths, vec![PathBuf::from("/tmp/a b")]);
    assert!(request.open_uri);
}

#[test]
fn map_uri_for_a_web_uri_gives_no_path() {
    let request = portal::map_uri("https://example.com/x");
    assert!(request.paths.is_empty());
    assert!(request.open_uri);
}

#[test]
fn open_delivers_the_decoded_path_through_a_private_bus() {
    let bus = PrivateBus::start();
    let (sender, receiver) = channel();
    let _connection = portal::serve_on(bus.connect(), sender).expect("the service serves");

    busctl_open(&bus, "file:///tmp/a%20b");

    let request = receive(&receiver);
    assert_eq!(request.paths, vec![PathBuf::from("/tmp/a b")]);
    assert!(request.open_uri);
}

#[test]
fn activate_delivers_a_request_with_no_path() {
    let bus = PrivateBus::start();
    let (sender, receiver) = channel();
    let _connection = portal::serve_on(bus.connect(), sender).expect("the service serves");

    busctl_activate(&bus);

    let request = receive(&receiver);
    assert_eq!(
        request,
        PortalRequest {
            paths: Vec::new(),
            open_uri: false,
        }
    );
}

#[test]
fn a_closed_channel_drops_the_request_and_the_call_replies() {
    let bus = PrivateBus::start();
    let (sender, receiver) = channel();
    drop(receiver);
    let _connection = portal::serve_on(bus.connect(), sender).expect("the service serves");

    // A successful `busctl` exit proves that the handler replies after the
    // channel closes.
    busctl_open(&bus, "file:///tmp/a");
}
