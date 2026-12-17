#![allow(dead_code)]

// A test starts a private bus and a child `busctl` process. The crate ban
// covers bower-core and bower-ui only (design section 2).

use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Output;

use tempfile::TempDir;

/// The shared temporary home and XDG tree of the portal tests.
pub struct PortalTree {
    /// The temp directory guard.
    pub _temp: TempDir,
    /// The fixture root.
    pub root: PathBuf,
    /// The fake home directory.
    pub home: PathBuf,
    /// The fake data home directory.
    pub data: PathBuf,
    /// The fake config home directory.
    pub config: PathBuf,
    /// The fake bin directory.
    pub bin: PathBuf,
}

impl PortalTree {
    /// Create the temporary home, data, config, and bin directories.
    pub fn new() -> Self {
        let temp = tempfile::tempdir().expect("a temp directory");
        let root = temp.path().to_path_buf();
        let home = root.join("home");
        let data = root.join("data");
        let config = root.join("config");
        let bin = root.join("bin");
        fs::create_dir_all(&home).expect("the home directory");
        fs::create_dir_all(&bin).expect("the bin directory");
        Self {
            _temp: temp,
            root,
            home,
            data,
            config,
            bin,
        }
    }
}

/// Write one executable test file.
pub fn write_executable(path: &Path, content: &str) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("the parent directory");
    }
    fs::write(path, content).expect("the executable file");
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).expect("the executable mode");
}

/// Format the stdout and stderr of one test command.
pub fn output_text(output: &Output) -> String {
    format!(
        "stdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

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
