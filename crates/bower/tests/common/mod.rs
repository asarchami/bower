// A test starts a private bus and a child `busctl` process. The crate ban
// covers bower-core and bower-ui only (design section 2).

use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};

/// A private session bus for one test.
///
/// The drop stops the daemon, so a test leaves no process behind.
pub struct PrivateBus {
    /// The address of the private bus.
    pub address: String,
    daemon: Child,
}

impl PrivateBus {
    /// Start `dbus-daemon` and read the address of the bus.
    pub fn start() -> Self {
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
    pub fn connect(&self) -> zbus::blocking::Connection {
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
