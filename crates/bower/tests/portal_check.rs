// The test starts the binary in a temporary XDG home. The crate ban covers
// bower-core and bower-ui only (design section 2).
#![allow(clippy::disallowed_methods)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use tempfile::TempDir;

mod common;

use common::PrivateBus;

/// The frontend bus name of the portal (R-225).
const FRONTEND_NAME: &str = "org.freedesktop.portal.Desktop";

/// The frontend object path of the portal.
const FRONTEND_PATH: &str = "/org/freedesktop/portal/desktop";

/// One fake portal frontend with a FileChooser version property.
struct FakeFrontend {
    version: u32,
}

#[zbus::interface(name = "org.freedesktop.portal.FileChooser")]
impl FakeFrontend {
    #[zbus(property, name = "version")]
    fn version(&self) -> u32 {
        self.version
    }
}

/// A temporary HOME and XDG tree with a fake `systemctl` (R-232).
struct Fixture {
    _temp: TempDir,
    root: PathBuf,
    home: PathBuf,
    data: PathBuf,
    config: PathBuf,
    bin: PathBuf,
}

impl Fixture {
    fn new(systemctl_state: &str, systemctl_exit: i32) -> Self {
        let temp = tempfile::tempdir().expect("a temp directory");
        let root = temp.path().to_path_buf();
        let home = root.join("home");
        let data = root.join("data");
        let config = root.join("config");
        let bin = root.join("bin");
        fs::create_dir_all(&home).expect("the home directory");
        fs::create_dir_all(&bin).expect("the bin directory");
        write_executable(
            &bin.join("systemctl"),
            &format!("#!/bin/sh\nprintf '%s\\n' '{systemctl_state}'\nexit {systemctl_exit}\n"),
        );
        Self {
            _temp: temp,
            root,
            home,
            data,
            config,
            bin,
        }
    }

    fn portal_config_dir(&self) -> PathBuf {
        self.config.join("xdg-desktop-portal")
    }

    fn portals_conf(&self) -> PathBuf {
        self.portal_config_dir().join("portals.conf")
    }

    fn hyprland_conf(&self) -> PathBuf {
        self.portal_config_dir().join("hyprland-portals.conf")
    }

    fn portal_file(&self) -> PathBuf {
        self.data.join("xdg-desktop-portal/portals/bower.portal")
    }

    fn dbus_file(&self) -> PathBuf {
        self.data
            .join("dbus-1/services/org.freedesktop.impl.portal.desktop.bower.service")
    }

    fn unit_file(&self) -> PathBuf {
        self.config.join("systemd/user/bower-portal.service")
    }

    fn write_portal_config(&self, path: &Path, file_chooser: &str) {
        fs::create_dir_all(self.portal_config_dir()).expect("the portal config directory");
        fs::write(
            path,
            format!("[preferred]\norg.freedesktop.impl.portal.FileChooser={file_chooser}\n"),
        )
        .expect("the portal configuration");
    }

    fn write_file(&self, path: &Path, text: &str) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("the parent directory");
        }
        fs::write(path, text).expect("the file");
    }

    fn command(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_bower"));
        command
            .arg("--portal-check")
            .env_clear()
            .env("HOME", &self.home)
            .env("XDG_DATA_HOME", &self.data)
            .env("XDG_CONFIG_HOME", &self.config)
            .env("XDG_STATE_HOME", self.root.join("state"))
            .env("XDG_RUNTIME_DIR", self.root.join("runtime"))
            .env("XDG_CURRENT_DESKTOP", "Hyprland")
            .env("PATH", format!("{}:/usr/bin:/bin", self.bin.display()))
            .env(
                "DBUS_SESSION_BUS_ADDRESS",
                format!("unix:path={}", self.root.join("no-bus").display()),
            );
        command
    }
}

fn write_executable(path: &Path, content: &str) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("the parent directory");
    }
    fs::write(path, content).expect("the executable file");
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).expect("the executable mode");
}

fn text(output: &Output) -> String {
    format!(
        "stdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

fn assert_success(output: &Output) {
    assert!(
        output.status.success(),
        "the diagnostic failed with {:?}\n{}",
        output.status.code(),
        text(output)
    );
}

fn start_fake_frontend(bus: &PrivateBus, version: u32) -> zbus::blocking::Connection {
    let connection = bus.connect();
    connection
        .request_name(FRONTEND_NAME)
        .expect("the frontend name is valid");
    let _ = connection
        .object_server()
        .at(FRONTEND_PATH, FakeFrontend { version })
        .expect("the frontend object exports");
    connection
}

#[test]
fn portal_check_reports_paths_backend_variables_and_trace_commands() {
    let fixture = Fixture::new("active", 0);
    fixture.write_portal_config(&fixture.hyprland_conf(), "bower;gtk");
    fixture.write_file(&fixture.portal_file(), "[portal]\n");
    fixture.write_file(&fixture.dbus_file(), "[D-BUS Service]\n");
    let output = fixture.command().output().expect("the binary runs");
    assert_success(&output);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains(&format!(
            "Active portal config: {}",
            fixture.hyprland_conf().display()
        )),
        "{stdout}"
    );
    assert!(
        stdout.contains(&format!(
            "Portal file: {} (installed)",
            fixture.portal_file().display()
        )),
        "{stdout}"
    );
    assert!(
        stdout.contains(&format!(
            "D-Bus service: {} (installed)",
            fixture.dbus_file().display()
        )),
        "{stdout}"
    );
    assert!(
        stdout.contains(&format!(
            "Systemd unit: {} (not installed)",
            fixture.unit_file().display()
        )),
        "{stdout}"
    );
    assert!(
        stdout.contains("Active FileChooser backend: bower;gtk"),
        "{stdout}"
    );
    assert!(stdout.contains("Portal owner: unavailable"), "{stdout}");
    assert!(
        stdout.contains("Frontend FileChooser version: unavailable"),
        "{stdout}"
    );
    assert!(
        stdout.contains("Systemd user unit bower-portal.service: active"),
        "{stdout}"
    );
    assert!(stdout.contains("XDG_CURRENT_DESKTOP=Hyprland"), "{stdout}");
    assert!(!fixture.config.join("bower").exists(), "no bower config");
    assert!(!fixture.data.join("bower").exists(), "no bower data");
    assert!(
        stdout.contains("dbus-monitor --session \"interface=org.freedesktop.portal.FileChooser\""),
        "{stdout}"
    );
    assert!(
        stdout.contains("busctl --user monitor org.freedesktop.portal.Desktop"),
        "{stdout}"
    );
    assert!(
        stdout.contains("busctl --user introspect org.freedesktop.portal.Desktop"),
        "{stdout}"
    );
    assert!(!stdout.contains("Warning: Bower is the active"), "{stdout}");
}

#[test]
fn portal_check_uses_portals_conf_when_the_desktop_file_is_absent() {
    let fixture = Fixture::new("active", 0);
    fixture.write_portal_config(&fixture.portals_conf(), "gtk");
    let output = fixture.command().output().expect("the binary runs");
    assert_success(&output);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains(&format!(
            "Active portal config: {}",
            fixture.portals_conf().display()
        )),
        "{stdout}"
    );
    assert!(
        stdout.contains("Active FileChooser backend: gtk"),
        "{stdout}"
    );
}

#[test]
fn portal_check_warns_when_the_bower_unit_is_failed() {
    let fixture = Fixture::new("failed", 3);
    fixture.write_portal_config(&fixture.portals_conf(), "bower;gtk");
    let output = fixture.command().output().expect("the binary runs");
    assert_success(&output);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("Systemd user unit bower-portal.service: failed"),
        "{stdout}"
    );
    assert!(
        stdout.contains("Warning: Bower is the active FileChooser backend"),
        "{stdout}"
    );
    assert!(stdout.contains("response 2"), "{stdout}");
}

#[test]
fn portal_check_reads_owner_and_frontend_version_from_a_private_bus() {
    let bus = PrivateBus::start();
    let _frontend = start_fake_frontend(&bus, 3);
    let fixture = Fixture::new("active", 0);
    fixture.write_portal_config(&fixture.portals_conf(), "bower;gtk");
    let output = fixture
        .command()
        .env("DBUS_SESSION_BUS_ADDRESS", &bus.address)
        .output()
        .expect("the binary runs");
    assert_success(&output);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let owner_line = stdout
        .lines()
        .find(|line| line.starts_with("Portal owner: "))
        .expect("a portal owner line");
    assert!(
        owner_line
            .trim_start_matches("Portal owner: ")
            .starts_with(':'),
        "{stdout}"
    );
    assert!(
        stdout.contains("Frontend FileChooser version: 3"),
        "{stdout}"
    );
    assert!(stdout.contains("Version 4 is absent"), "{stdout}");
    assert!(stdout.contains("Electron"), "{stdout}");
}
