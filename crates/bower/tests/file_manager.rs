// A test starts a private bus and a child `busctl` process. The crate ban
// covers bower-core and bower-ui only (design section 2).
#![allow(clippy::disallowed_methods)]

use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use bower::file_manager::{self, FileManagerRequest};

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

/// Call one method of the service through `busctl`.
///
/// A failed call stops the test, because `busctl` exits with an error.
fn busctl_call(bus: &PrivateBus, method: &str, uri: &str) {
    let output = Command::new("busctl")
        .args([
            "--address",
            &bus.address,
            "call",
            file_manager::BUS_NAME,
            file_manager::OBJECT_PATH,
            file_manager::BUS_NAME,
            method,
            "ass",
            "1",
            uri,
            "",
        ])
        .output()
        .expect("busctl runs");
    assert!(
        output.status.success(),
        "busctl {method} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

/// Wait for one request from the service.
fn receive(receiver: &Receiver<FileManagerRequest>) -> FileManagerRequest {
    receiver
        .recv_timeout(Duration::from_secs(10))
        .expect("a request arrives")
}

#[test]
fn paths_from_uris_maps_file_uris_and_drops_other_schemes() {
    let uris = vec![
        "file:///tmp/a%20b".to_string(),
        "file:///home/user/notes.txt".to_string(),
        "file:///srv/%C3%A9".to_string(),
        "http://example.com/x".to_string(),
    ];
    let paths = file_manager::paths_from_uris(&uris);
    assert_eq!(
        paths,
        vec![
            PathBuf::from("/tmp/a b"),
            PathBuf::from("/home/user/notes.txt"),
            PathBuf::from("/srv/é"),
        ]
    );
}

#[test]
fn show_items_delivers_the_path_through_a_private_bus() {
    let bus = PrivateBus::start();
    let (sender, receiver) = channel();
    let _connection = file_manager::serve_on(bus.connect(), sender).expect("the service serves");

    busctl_call(&bus, "ShowItems", "file:///tmp/a%20b");

    let request = receive(&receiver);
    assert_eq!(request.paths, vec![PathBuf::from("/tmp/a b")]);
    assert!(!request.properties);
}

#[test]
fn show_item_properties_delivers_the_request_flag() {
    let bus = PrivateBus::start();
    let (sender, receiver) = channel();
    let _connection = file_manager::serve_on(bus.connect(), sender).expect("the service serves");

    busctl_call(&bus, "ShowItemProperties", "file:///home/user/notes.txt");

    let request = receive(&receiver);
    assert_eq!(request.paths, vec![PathBuf::from("/home/user/notes.txt")]);
    assert!(request.properties);
}

#[test]
fn a_closed_channel_drops_the_request_and_the_call_replies() {
    let bus = PrivateBus::start();
    let (sender, receiver) = channel();
    drop(receiver);
    let _connection = file_manager::serve_on(bus.connect(), sender).expect("the service serves");

    // A successful `busctl` exit proves that the handler replies after the
    // channel closes.
    busctl_call(&bus, "ShowItems", "file:///tmp/a");
}
