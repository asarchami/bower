// The test starts temporary directories and child scripts. The crate ban
// covers bower-core and bower-ui only (design section 2).
#![allow(clippy::disallowed_methods)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use tempfile::TempDir;

/// The D-Bus name of the Bower portal backend (R-225, R-230).
const DBUS_NAME: &str = "org.freedesktop.impl.portal.desktop.bower";

/// The FileChooser key line in the user portal configuration (D-225).
const FILE_CHOOSER_LINE: &str = "org.freedesktop.impl.portal.FileChooser=bower;gtk";

/// A temporary HOME and XDG tree with a fake `systemctl` (R-230, C-48).
struct Fixture {
    _temp: TempDir,
    root: PathBuf,
    home: PathBuf,
    data: PathBuf,
    config: PathBuf,
    bin: PathBuf,
    path_bin: PathBuf,
    systemctl_log: PathBuf,
    systemctl_exit: i32,
}

impl Fixture {
    fn new() -> Self {
        let temp = tempfile::tempdir().expect("a temp directory");
        let root = temp.path().to_path_buf();
        let home = root.join("home");
        let data = root.join("data");
        let config = root.join("config");
        let bin = root.join("bin");
        let path_bin = root.join("path-bin");
        let systemctl_log = root.join("systemctl.log");
        fs::create_dir_all(&home).expect("the home directory");
        fs::create_dir_all(&bin).expect("the bin directory");
        fs::create_dir_all(&path_bin).expect("the path bin directory");
        write_executable(
            &path_bin.join("systemctl"),
            "#!/bin/sh\nprintf '%s\\n' \"$*\" >> \"$FAKE_SYSTEMCTL_LOG\"\nexit \"${FAKE_SYSTEMCTL_EXIT:-0}\"\n",
        );
        Self {
            _temp: temp,
            root,
            home,
            data,
            config,
            bin,
            path_bin,
            systemctl_log,
            systemctl_exit: 0,
        }
    }

    /// The path of the install script in the repository.
    fn script() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .expect("the crates directory")
            .parent()
            .expect("the repository root")
            .join("scripts/install-file-picker.sh")
    }

    /// Build one script command with the temporary HOME and XDG tree.
    fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new("bash");
        command
            .arg(Self::script())
            .args(args)
            .env_clear()
            .env("PATH", format!("{}:/usr/bin:/bin", self.path_bin.display()))
            .env("HOME", &self.home)
            .env("XDG_DATA_HOME", &self.data)
            .env("XDG_CONFIG_HOME", &self.config)
            .env("XDG_CURRENT_DESKTOP", "Hyprland")
            .env("FAKE_SYSTEMCTL_LOG", &self.systemctl_log)
            .env("FAKE_SYSTEMCTL_EXIT", self.systemctl_exit.to_string());
        command
    }

    /// Run the script with an explicit absolute BOWER_BIN value.
    fn run_with_bin(&self, args: &[&str], binary: &Path) -> Output {
        self.command(args)
            .env("BOWER_BIN", binary)
            .output()
            .expect("the install script runs")
    }

    /// Create one executable fake bower binary under the fixture root.
    fn binary(&self, name: &str) -> PathBuf {
        let path = self.bin.join(name);
        write_executable(&path, "#!/bin/sh\nexit 0\n");
        path
    }

    fn portal_file(&self) -> PathBuf {
        self.data.join("xdg-desktop-portal/portals/bower.portal")
    }

    fn dbus_file(&self) -> PathBuf {
        self.data
            .join(format!("dbus-1/services/{DBUS_NAME}.service"))
    }

    fn unit_file(&self) -> PathBuf {
        self.config.join("systemd/user/bower-portal.service")
    }

    fn portals_conf(&self) -> PathBuf {
        self.config.join("xdg-desktop-portal/portals.conf")
    }

    fn hyprland_conf(&self) -> PathBuf {
        self.config.join("xdg-desktop-portal/hyprland-portals.conf")
    }

    fn toolkit_env(&self) -> PathBuf {
        self.config.join("environment.d/bower-portals.conf")
    }

    fn mimeapps(&self) -> PathBuf {
        self.config.join("mimeapps.list")
    }

    fn firefox_profile(&self) -> PathBuf {
        self.root.join("firefox-profile")
    }

    fn systemctl_calls(&self) -> Vec<String> {
        fs::read_to_string(&self.systemctl_log)
            .unwrap_or_default()
            .lines()
            .map(str::to_string)
            .collect()
    }

    fn backup_paths(&self) -> Vec<PathBuf> {
        fn walk(dir: &Path, found: &mut Vec<PathBuf>) {
            let Ok(entries) = fs::read_dir(dir) else {
                return;
            };
            for entry in entries {
                let path = entry.expect("a directory entry").path();
                if path.is_dir() {
                    walk(&path, found);
                } else if path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name.ends_with(".bak"))
                {
                    found.push(path);
                }
            }
        }
        let mut found = Vec::new();
        walk(&self.root, &mut found);
        found
    }
}

fn write_executable(path: &Path, content: &str) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("the parent directory");
    }
    fs::write(path, content).expect("the script file");
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).expect("the executable mode");
}

fn expected_portal_file() -> String {
    format!(
        "[portal]\nDBusName={DBUS_NAME}\nInterfaces=org.freedesktop.impl.portal.FileChooser\nUseIn=Hyprland\n"
    )
}

fn expected_dbus_service(binary: &Path) -> String {
    format!(
        "[D-BUS Service]\nName={DBUS_NAME}\nExec={} __portal\nSystemdService=bower-portal.service\n",
        binary.display()
    )
}

fn expected_unit(binary: &Path) -> String {
    format!(
        "[Unit]\nDescription=Bower file chooser portal backend\n[Service]\nType=dbus\nBusName={DBUS_NAME}\nExecStart={} __portal\n[Install]\nWantedBy=default.target\n",
        binary.display()
    )
}

fn expected_toolkit_env() -> String {
    "# Bower file chooser portal environment routes (R-231, D-228).\nGTK_USE_PORTAL=1\nGDK_DEBUG=portals\nQT_QPA_PLATFORMTHEME=xdgdesktopportal\n".to_string()
}

fn expected_mimeapps() -> String {
    "[Default Applications]\ninode/directory=org.bower.Bower.desktop\n".to_string()
}

fn expected_firefox_user_js() -> String {
    "// Bower file picker portal preference (R-231, D-228).\nuser_pref(\"widget.use-xdg-desktop-portal.file-picker\", 1);\n".to_string()
}

fn output_text(output: &Output) -> String {
    format!(
        "stdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

fn assert_success(output: &Output) {
    assert!(
        output.status.success(),
        "the script failed with {:?}\n{}",
        output.status.code(),
        output_text(output)
    );
}

fn assert_installed(fixture: &Fixture, binary: &Path) {
    assert_eq!(
        fs::read_to_string(fixture.portal_file()).expect("the portal file"),
        expected_portal_file()
    );
    assert_eq!(
        fs::read_to_string(fixture.dbus_file()).expect("the D-Bus service file"),
        expected_dbus_service(binary)
    );
    assert_eq!(
        fs::read_to_string(fixture.unit_file()).expect("the systemd user unit"),
        expected_unit(binary)
    );
}

#[test]
fn portal_install_writes_files_and_creates_config() {
    let fixture = Fixture::new();
    let binary = fixture.binary("bower");
    let output = fixture.run_with_bin(&["--install", "--no-restart"], &binary);
    assert_success(&output);

    assert_installed(&fixture, &binary);
    assert_eq!(
        fs::read_to_string(fixture.portals_conf()).expect("the portal config"),
        format!("[preferred]\n{FILE_CHOOSER_LINE}\n")
    );
    assert!(!fixture.hyprland_conf().exists());
    assert!(!fixture.systemctl_log.exists());
}

#[test]
fn portal_install_keeps_other_portal_keys_comments_and_one_backup() {
    let fixture = Fixture::new();
    let config_dir = fixture
        .portals_conf()
        .parent()
        .expect("the config dir")
        .to_path_buf();
    fs::create_dir_all(&config_dir).expect("the config directory");
    let original = "# User portal settings.\n[preferred]\ndefault=hyprland\norg.freedesktop.impl.portal.FileChooser=gtk\norg.freedesktop.impl.portal.Screenshot=hyprland;gtk\n\n# Keep this comment.\norg.freedesktop.impl.portal.Access=gtk\n";
    fs::write(fixture.portals_conf(), original).expect("the original config");
    let binary = fixture.binary("bower");

    for _ in 0..2 {
        let output = fixture.run_with_bin(&["--install", "--no-restart"], &binary);
        assert_success(&output);
    }

    let expected = original.replace(
        "org.freedesktop.impl.portal.FileChooser=gtk",
        FILE_CHOOSER_LINE,
    );
    let config = fs::read_to_string(fixture.portals_conf()).expect("the edited config");
    assert_eq!(config, expected);
    assert_eq!(config.matches(FILE_CHOOSER_LINE).count(), 1);
    assert!(config.contains("default=hyprland"));
    assert!(config.contains("# Keep this comment."));
    assert!(!config.contains("default=gtk"));
    assert_eq!(
        fs::read_to_string(config_dir.join("portals.conf.bak")).expect("the backup"),
        original
    );
    let backups = fixture.backup_paths();
    assert_eq!(backups.len(), 1, "the backups are {backups:?}");
    assert_installed(&fixture, &binary);
}

#[test]
fn portal_install_edits_desktop_specific_config_and_restores_on_uninstall() {
    let fixture = Fixture::new();
    let config_dir = fixture
        .hyprland_conf()
        .parent()
        .expect("the config dir")
        .to_path_buf();
    fs::create_dir_all(&config_dir).expect("the config directory");
    let desktop_original = "# Hyprland portal config.\n[preferred]\ndefault=hyprland\norg.freedesktop.impl.portal.Screenshot=hyprland\n";
    let base_original = "# Base config stays.\n[preferred]\ndefault=gtk\n";
    fs::write(fixture.hyprland_conf(), desktop_original).expect("the desktop config");
    fs::write(fixture.portals_conf(), base_original).expect("the base config");
    let binary = fixture.binary("bower");

    let output = fixture.run_with_bin(&["--install", "--no-restart"], &binary);
    assert_success(&output);

    let desktop = fs::read_to_string(fixture.hyprland_conf()).expect("the desktop config");
    assert_eq!(desktop, format!("{desktop_original}{FILE_CHOOSER_LINE}\n"));
    assert_eq!(
        fs::read_to_string(fixture.portals_conf()).expect("the base config"),
        base_original
    );
    assert_eq!(
        fs::read_to_string(config_dir.join("hyprland-portals.conf.bak")).expect("the backup"),
        desktop_original
    );
    assert!(!config_dir.join("portals.conf.bak").exists());

    let output = fixture.run_with_bin(&["--uninstall", "--no-restart"], &binary);
    assert_success(&output);
    assert_eq!(
        fs::read_to_string(fixture.hyprland_conf()).expect("the restored desktop config"),
        desktop_original
    );
    assert_eq!(
        fs::read_to_string(fixture.portals_conf()).expect("the base config"),
        base_original
    );
    assert!(fixture.backup_paths().is_empty());
}

#[test]
fn portal_install_adds_preferred_section_and_keeps_other_sections() {
    let fixture = Fixture::new();
    let config_dir = fixture
        .portals_conf()
        .parent()
        .expect("the config dir")
        .to_path_buf();
    fs::create_dir_all(&config_dir).expect("the config directory");
    let original = "# Other interface configuration.\n[other]\norg.freedesktop.impl.portal.FileChooser=gtk\nkey=value\n";
    fs::write(fixture.portals_conf(), original).expect("the original config");
    let binary = fixture.binary("bower");

    let output = fixture.run_with_bin(&["--install", "--no-restart"], &binary);
    assert_success(&output);

    assert_eq!(
        fs::read_to_string(fixture.portals_conf()).expect("the edited config"),
        format!("{original}[preferred]\n{FILE_CHOOSER_LINE}\n")
    );
    assert_eq!(
        fs::read_to_string(config_dir.join("portals.conf.bak")).expect("the backup"),
        original
    );
}

#[test]
fn portal_install_inserts_key_into_existing_preferred_section() {
    let fixture = Fixture::new();
    let config_dir = fixture
        .portals_conf()
        .parent()
        .expect("the config dir")
        .to_path_buf();
    fs::create_dir_all(&config_dir).expect("the config directory");
    let original = "# Top comment.\n[preferred]\ndefault=hyprland\n\n[other]\nkey=value\n";
    fs::write(fixture.portals_conf(), original).expect("the original config");
    let binary = fixture.binary("bower");

    let output = fixture.run_with_bin(&["--install", "--no-restart"], &binary);
    assert_success(&output);

    assert_eq!(
        fs::read_to_string(fixture.portals_conf()).expect("the edited config"),
        format!(
            "# Top comment.\n[preferred]\ndefault=hyprland\n\n{FILE_CHOOSER_LINE}\n[other]\nkey=value\n"
        )
    );
    assert_eq!(
        fs::read_to_string(config_dir.join("portals.conf.bak")).expect("the backup"),
        original
    );
}

#[test]
fn portal_install_resolves_bower_bin_first() {
    let fixture = Fixture::new();
    let explicit = fixture.binary("explicit-bower");
    write_executable(&fixture.path_bin.join("bower"), "#!/bin/sh\nexit 0\n");
    write_executable(
        &fixture.home.join(".local/bin/bower"),
        "#!/bin/sh\nexit 0\n",
    );

    let output = fixture.run_with_bin(&["--install", "--no-restart"], &explicit);
    assert_success(&output);
    assert_installed(&fixture, &explicit);
}

#[test]
fn portal_install_resolves_bower_on_path() {
    let fixture = Fixture::new();
    let on_path = fixture.path_bin.join("bower");
    write_executable(&on_path, "#!/bin/sh\nexit 0\n");
    write_executable(
        &fixture.home.join(".local/bin/bower"),
        "#!/bin/sh\nexit 0\n",
    );

    let output = fixture
        .command(&["--install", "--no-restart"])
        .output()
        .expect("the install script runs");
    assert_success(&output);
    assert_installed(&fixture, &on_path);
}

#[test]
fn portal_install_resolves_home_local_bin() {
    let fixture = Fixture::new();
    let home_bin = fixture.home.join(".local/bin/bower");
    write_executable(&home_bin, "#!/bin/sh\nexit 0\n");

    let output = fixture
        .command(&["--install", "--no-restart"])
        .output()
        .expect("the install script runs");
    assert_success(&output);
    assert_installed(&fixture, &home_bin);
}

#[test]
fn portal_install_fails_with_one_message_without_binary() {
    let fixture = Fixture::new();

    let output = fixture
        .command(&["--install", "--no-restart"])
        .output()
        .expect("the install script runs");
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(stderr.lines().count(), 1, "stderr is {stderr:?}");
    assert!(stderr.contains("Error:"));
    assert!(!fixture.portal_file().exists());
    assert!(!fixture.dbus_file().exists());
    assert!(!fixture.unit_file().exists());
    assert!(!fixture.portals_conf().exists());
}

#[test]
fn portal_install_uninstall_restores_backup_and_removes_files() {
    let fixture = Fixture::new();
    let config_dir = fixture
        .portals_conf()
        .parent()
        .expect("the config dir")
        .to_path_buf();
    fs::create_dir_all(&config_dir).expect("the config directory");
    let original = "# Keep these settings.\n[preferred]\ndefault=hyprland\norg.freedesktop.impl.portal.Access=gtk\n";
    fs::write(fixture.portals_conf(), original).expect("the original config");
    let binary = fixture.binary("bower");

    let output = fixture.run_with_bin(&["--install", "--no-restart"], &binary);
    assert_success(&output);
    assert_eq!(
        fs::read_to_string(config_dir.join("portals.conf.bak")).expect("the backup"),
        original
    );

    let output = fixture.run_with_bin(&["--uninstall", "--no-restart"], &binary);
    assert_success(&output);
    assert!(!fixture.portal_file().exists());
    assert!(!fixture.dbus_file().exists());
    assert!(!fixture.unit_file().exists());
    assert_eq!(
        fs::read_to_string(fixture.portals_conf()).expect("the restored config"),
        original
    );
    assert!(fixture.backup_paths().is_empty());
}

#[test]
fn portal_install_uninstall_removes_created_config() {
    let fixture = Fixture::new();
    let binary = fixture.binary("bower");

    let output = fixture.run_with_bin(&["--install", "--no-restart"], &binary);
    assert_success(&output);
    assert!(fixture.portals_conf().exists());

    let output = fixture.run_with_bin(&["--uninstall", "--no-restart"], &binary);
    assert_success(&output);
    assert!(!fixture.portal_file().exists());
    assert!(!fixture.dbus_file().exists());
    assert!(!fixture.unit_file().exists());
    assert!(!fixture.portals_conf().exists());
    assert!(fixture.backup_paths().is_empty());
}

#[test]
fn portal_install_uninstall_leaves_unrelated_config() {
    let fixture = Fixture::new();
    let config_dir = fixture
        .portals_conf()
        .parent()
        .expect("the config dir")
        .to_path_buf();
    fs::create_dir_all(&config_dir).expect("the config directory");
    let original = "# User config.\n[preferred]\ndefault=hyprland\n";
    fs::write(fixture.portals_conf(), original).expect("the original config");
    let binary = fixture.binary("bower");

    let output = fixture.run_with_bin(&["--uninstall", "--no-restart"], &binary);
    assert_success(&output);
    assert_eq!(
        fs::read_to_string(fixture.portals_conf()).expect("the untouched config"),
        original
    );
    assert!(!fixture.portal_file().exists());
    assert!(!fixture.dbus_file().exists());
    assert!(!fixture.unit_file().exists());
    assert!(fixture.backup_paths().is_empty());
}

#[test]
fn portal_install_restart_calls_systemctl_and_prints_rollback() {
    let fixture = Fixture::new();
    let binary = fixture.binary("bower");

    let output = fixture.run_with_bin(&["--install"], &binary);
    assert_success(&output);
    assert_eq!(
        fixture.systemctl_calls(),
        vec![
            "--user daemon-reload",
            "--user enable bower-portal.service",
            "--user restart bower-portal.service",
            "--user restart xdg-desktop-portal.service",
        ]
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert_eq!(
        stdout.matches("Rollback:").count(),
        1,
        "stdout is {stdout:?}"
    );
    assert!(stdout.contains("--uninstall"));
}

#[test]
fn portal_install_no_restart_skips_systemctl() {
    let fixture = Fixture::new();
    let binary = fixture.binary("bower");

    let output = fixture.run_with_bin(&["--install", "--no-restart"], &binary);
    assert_success(&output);
    assert!(fixture.systemctl_calls().is_empty());
}

#[test]
fn portal_install_idempotent_rerun_does_not_restart() {
    let fixture = Fixture::new();
    let binary = fixture.binary("bower");

    let output = fixture.run_with_bin(&["--install"], &binary);
    assert_success(&output);
    assert_eq!(fixture.systemctl_calls().len(), 4);

    let output = fixture.run_with_bin(&["--install"], &binary);
    assert_success(&output);
    assert_eq!(fixture.systemctl_calls().len(), 4);
    assert!(String::from_utf8_lossy(&output.stdout).contains("already installed"));
}

#[test]
fn portal_install_restart_failure_prints_unit_and_rollback() {
    let mut fixture = Fixture::new();
    fixture.systemctl_exit = 1;
    let binary = fixture.binary("bower");

    let output = fixture.run_with_bin(&["--install"], &binary);
    assert!(!output.status.success());
    let text = output_text(&output);
    assert!(
        text.contains("systemd user manager reload"),
        "text is {text}"
    );
    assert!(text.contains("Rollback:"), "text is {text}");
    assert!(text.contains("--uninstall --no-restart"), "text is {text}");
    assert_eq!(fixture.systemctl_calls().len(), 1);
    assert_installed(&fixture, &binary);
    assert!(fixture.portals_conf().exists());
}

#[test]
fn portal_install_uses_home_xdg_fallback_paths() {
    let fixture = Fixture::new();
    let binary = fixture.binary("bower");

    let output = fixture
        .command(&["--install", "--no-restart"])
        .env("BOWER_BIN", &binary)
        .env_remove("XDG_DATA_HOME")
        .env_remove("XDG_CONFIG_HOME")
        .output()
        .expect("the install script runs");
    assert_success(&output);

    let data = fixture.home.join(".local/share");
    let config = fixture.home.join(".config");
    assert_eq!(
        fs::read_to_string(data.join("xdg-desktop-portal/portals/bower.portal"))
            .expect("the fallback portal file"),
        expected_portal_file()
    );
    assert_eq!(
        fs::read_to_string(data.join(format!("dbus-1/services/{DBUS_NAME}.service")))
            .expect("the fallback D-Bus service"),
        expected_dbus_service(&binary)
    );
    assert_eq!(
        fs::read_to_string(config.join("systemd/user/bower-portal.service"))
            .expect("the fallback systemd unit"),
        expected_unit(&binary)
    );
    assert_eq!(
        fs::read_to_string(config.join("xdg-desktop-portal/portals.conf"))
            .expect("the fallback portal config"),
        format!("[preferred]\n{FILE_CHOOSER_LINE}\n")
    );
}

#[test]
fn portal_install_backs_up_changed_managed_file() {
    let fixture = Fixture::new();
    let binary = fixture.binary("bower");
    let portal_file = fixture.portal_file();
    fs::create_dir_all(portal_file.parent().expect("the portal dir"))
        .expect("the portal directory");
    let original = "[portal]\nInterfaces=old\n";
    fs::write(&portal_file, original).expect("the original portal file");

    let output = fixture.run_with_bin(&["--install", "--no-restart"], &binary);
    assert_success(&output);
    let backup = portal_file.with_file_name("bower.portal.bak");
    assert_eq!(
        fs::read_to_string(&backup).expect("the portal file backup"),
        original
    );
    assert_eq!(
        fs::read_to_string(&portal_file).expect("the portal file"),
        expected_portal_file()
    );

    let output = fixture.run_with_bin(&["--uninstall", "--no-restart"], &binary);
    assert_success(&output);
    assert_eq!(
        fs::read_to_string(&portal_file).expect("the restored portal file"),
        original
    );
    assert!(!backup.exists());
}

#[test]
fn portal_install_uninstall_restarts_portal() {
    let fixture = Fixture::new();
    let binary = fixture.binary("bower");

    let output = fixture.run_with_bin(&["--install", "--no-restart"], &binary);
    assert_success(&output);
    let output = fixture.run_with_bin(&["--uninstall"], &binary);
    assert_success(&output);
    assert_eq!(
        fixture.systemctl_calls(),
        vec![
            "--user disable --now bower-portal.service",
            "--user daemon-reload",
            "--user restart xdg-desktop-portal.service",
        ]
    );
}

#[test]
fn portal_install_check_reports_missing_then_installed() {
    let fixture = Fixture::new();
    let binary = fixture.binary("bower");

    let output = fixture.run_with_bin(&["--check"], &binary);
    assert!(!output.status.success());
    assert!(!fixture.portal_file().exists());
    assert!(!fixture.dbus_file().exists());
    assert!(!fixture.unit_file().exists());
    assert!(!fixture.portals_conf().exists());

    let output = fixture.run_with_bin(&["--install", "--no-restart"], &binary);
    assert_success(&output);
    let output = fixture.run_with_bin(&["--check"], &binary);
    assert_success(&output);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains(&fixture.portals_conf().display().to_string()));
    assert!(stdout.contains("(installed)"));
    assert!(stdout.contains("(set)"));
}

#[test]
fn portal_install_route_toolkits_writes_env_file_and_prints_firefox_steps() {
    let fixture = Fixture::new();

    let output = fixture
        .command(&["--route-toolkits"])
        .output()
        .expect("the install script runs");
    assert_success(&output);
    assert_eq!(
        fs::read_to_string(fixture.toolkit_env()).expect("the toolkit environment file"),
        expected_toolkit_env()
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("about:config"), "stdout is {stdout:?}");
    assert!(
        stdout.contains("widget.use-xdg-desktop-portal.file-picker"),
        "stdout is {stdout:?}"
    );
    assert!(stdout.contains("Reversal:"), "stdout is {stdout:?}");
    assert!(stdout.contains("--uninstall"), "stdout is {stdout:?}");
    assert!(!fixture.portal_file().exists());
    assert!(!fixture.mimeapps().exists());
    assert!(fixture.backup_paths().is_empty());

    let output = fixture
        .command(&["--uninstall", "--no-restart"])
        .output()
        .expect("the install script runs");
    assert_success(&output);
    assert!(!fixture.toolkit_env().exists());
    assert!(fixture.backup_paths().is_empty());
}

#[test]
fn portal_install_route_toolkits_backs_up_and_restores_existing_file() {
    let fixture = Fixture::new();
    let env_file = fixture.toolkit_env();
    fs::create_dir_all(env_file.parent().expect("the env dir")).expect("the env directory");
    let original = "GTK_USE_PORTAL=0\nQT_QPA_PLATFORMTHEME=gtk\n";
    fs::write(&env_file, original).expect("the original env file");

    for _ in 0..2 {
        let output = fixture
            .command(&["--route-toolkits"])
            .output()
            .expect("the install script runs");
        assert_success(&output);
    }

    assert_eq!(
        fs::read_to_string(&env_file).expect("the edited env file"),
        expected_toolkit_env()
    );
    assert_eq!(
        fs::read_to_string(env_file.with_file_name("bower-portals.conf.bak"))
            .expect("the env file backup"),
        original
    );
    let backups = fixture.backup_paths();
    assert_eq!(backups.len(), 1, "the backups are {backups:?}");

    let output = fixture
        .command(&["--uninstall", "--no-restart"])
        .output()
        .expect("the install script runs");
    assert_success(&output);
    assert_eq!(
        fs::read_to_string(&env_file).expect("the restored env file"),
        original
    );
    assert!(fixture.backup_paths().is_empty());
}

#[test]
fn portal_install_firefox_profile_updates_user_js_with_backup_and_restores() {
    let fixture = Fixture::new();
    let profile = fixture.firefox_profile();
    fs::create_dir_all(&profile).expect("the profile directory");
    let user_js = profile.join("user.js");
    let original = "// User settings.\nuser_pref(\"browser.startup.homepage\", \"about:blank\");\nuser_pref(\"widget.use-xdg-desktop-portal.file-picker\", 0);\n";
    fs::write(&user_js, original).expect("the original user.js");
    let profile_arg = profile.display().to_string();

    let output = fixture
        .command(&["--firefox-profile", &profile_arg])
        .output()
        .expect("the install script runs");
    assert_success(&output);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("Reversal:"), "stdout is {stdout:?}");
    assert!(stdout.contains("--firefox-profile"), "stdout is {stdout:?}");

    let output = fixture
        .command(&["--firefox-profile", &profile_arg])
        .output()
        .expect("the install script runs");
    assert_success(&output);

    let expected = original.replace(
        "user_pref(\"widget.use-xdg-desktop-portal.file-picker\", 0);",
        "user_pref(\"widget.use-xdg-desktop-portal.file-picker\", 1);",
    );
    assert_eq!(
        fs::read_to_string(&user_js).expect("the edited user.js"),
        expected
    );
    assert_eq!(
        fs::read_to_string(profile.join("user.js.bak")).expect("the user.js backup"),
        original
    );
    let backups = fixture.backup_paths();
    assert_eq!(backups.len(), 1, "the backups are {backups:?}");
    assert!(!fixture.toolkit_env().exists());

    let output = fixture
        .command(&[
            "--uninstall",
            "--firefox-profile",
            &profile_arg,
            "--no-restart",
        ])
        .output()
        .expect("the install script runs");
    assert_success(&output);
    assert_eq!(
        fs::read_to_string(&user_js).expect("the restored user.js"),
        original
    );
    assert!(fixture.backup_paths().is_empty());
}

#[test]
fn portal_install_firefox_profile_creates_user_js_and_uninstall_removes_it() {
    let fixture = Fixture::new();
    let profile = fixture.firefox_profile();
    fs::create_dir_all(&profile).expect("the profile directory");
    let profile_arg = profile.display().to_string();
    let user_js = profile.join("user.js");

    let output = fixture
        .command(&["--firefox-profile", &profile_arg])
        .output()
        .expect("the install script runs");
    assert_success(&output);
    assert_eq!(
        fs::read_to_string(&user_js).expect("the created user.js"),
        expected_firefox_user_js()
    );
    assert!(fixture.backup_paths().is_empty());

    let output = fixture
        .command(&[
            "--uninstall",
            "--firefox-profile",
            &profile_arg,
            "--no-restart",
        ])
        .output()
        .expect("the install script runs");
    assert_success(&output);
    assert!(!user_js.exists());
    assert!(profile.is_dir());
    assert!(fixture.backup_paths().is_empty());
}

#[test]
fn portal_install_firefox_profile_appends_missing_preference() {
    let fixture = Fixture::new();
    let profile = fixture.firefox_profile();
    fs::create_dir_all(&profile).expect("the profile directory");
    let user_js = profile.join("user.js");
    let original =
        "// Keep these prefs.\nuser_pref(\"browser.startup.homepage\", \"about:blank\");\n";
    fs::write(&user_js, original).expect("the original user.js");
    let profile_arg = profile.display().to_string();

    let output = fixture
        .command(&["--firefox-profile", &profile_arg])
        .output()
        .expect("the install script runs");
    assert_success(&output);

    let expected =
        format!("{original}user_pref(\"widget.use-xdg-desktop-portal.file-picker\", 1);\n");
    assert_eq!(
        fs::read_to_string(&user_js).expect("the edited user.js"),
        expected
    );
    assert_eq!(
        fs::read_to_string(profile.join("user.js.bak")).expect("the user.js backup"),
        original
    );
}

#[test]
fn portal_install_firefox_profile_absent_prints_steps_and_writes_nothing() {
    let fixture = Fixture::new();
    let profile = fixture.root.join("missing-profile");
    let profile_arg = profile.display().to_string();

    let output = fixture
        .command(&["--firefox-profile", &profile_arg])
        .output()
        .expect("the install script runs");
    assert_success(&output);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("about:config"), "stdout is {stdout:?}");
    assert!(
        stdout.contains("widget.use-xdg-desktop-portal.file-picker"),
        "stdout is {stdout:?}"
    );
    assert!(!profile.exists());
    assert!(fixture.backup_paths().is_empty());
}

#[test]
fn portal_install_without_helper_flags_writes_no_helper_files_or_profiles() {
    let fixture = Fixture::new();
    let binary = fixture.binary("bower");
    let profile = fixture.home.join(".mozilla/firefox/default");
    fs::create_dir_all(&profile).expect("the default profile directory");
    let user_js = profile.join("user.js");
    let original = "user_pref(\"browser.startup.homepage\", \"about:blank\");\n";
    fs::write(&user_js, original).expect("the untouched user.js");

    let output = fixture.run_with_bin(&["--install", "--no-restart"], &binary);
    assert_success(&output);
    assert!(!fixture.toolkit_env().exists());
    assert!(!fixture.mimeapps().exists());
    assert_eq!(
        fs::read_to_string(&user_js).expect("the untouched user.js"),
        original
    );
    assert!(fixture.backup_paths().is_empty());

    let output = fixture
        .command(&["--route-toolkits"])
        .output()
        .expect("the install script runs");
    assert_success(&output);
    assert_eq!(
        fs::read_to_string(&user_js).expect("the untouched user.js"),
        original
    );
    assert!(!profile.join("user.js.bak").exists());
}

#[test]
fn portal_install_default_files_edits_mimeapps_and_keeps_entries_and_service() {
    let fixture = Fixture::new();
    let mimeapps = fixture.mimeapps();
    fs::create_dir_all(mimeapps.parent().expect("the config dir")).expect("the config directory");
    let original = "# User defaults.\n[Default Applications]\ninode/directory=org.kde.dolphin.desktop\napplication/pdf=org.gnome.Evince.desktop\ntext/plain=org.gnome.TextEditor.desktop;\n\n[Added Associations]\ninode/directory=org.gnome.Nautilus.desktop\n\n[Removed Associations]\nimage/png=org.gimp.GIMP.desktop;\n";
    fs::write(&mimeapps, original).expect("the original mimeapps.list");
    let service = fixture
        .data
        .join("dbus-1/services/org.freedesktop.FileManager1.service");
    write_executable(
        &service,
        "[D-BUS Service]\nName=org.freedesktop.FileManager1\n",
    );
    let service_original = fs::read_to_string(&service).expect("the FileManager1 service");

    let output = fixture
        .command(&["--default-files"])
        .output()
        .expect("the install script runs");
    assert_success(&output);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("Reversal:"), "stdout is {stdout:?}");
    assert!(stdout.contains("--uninstall"), "stdout is {stdout:?}");

    let output = fixture
        .command(&["--default-files"])
        .output()
        .expect("the install script runs");
    assert_success(&output);

    let expected = original.replace(
        "inode/directory=org.kde.dolphin.desktop",
        "inode/directory=org.bower.Bower.desktop",
    );
    assert_eq!(
        fs::read_to_string(&mimeapps).expect("the edited mimeapps.list"),
        expected
    );
    assert_eq!(
        fs::read_to_string(fixture.config.join("mimeapps.list.bak"))
            .expect("the mimeapps.list backup"),
        original
    );
    let backups = fixture.backup_paths();
    assert_eq!(backups.len(), 1, "the backups are {backups:?}");
    assert_eq!(
        fs::read_to_string(&service).expect("the FileManager1 service"),
        service_original
    );

    let output = fixture
        .command(&["--uninstall", "--no-restart"])
        .output()
        .expect("the install script runs");
    assert_success(&output);
    assert_eq!(
        fs::read_to_string(&mimeapps).expect("the restored mimeapps.list"),
        original
    );
    assert_eq!(
        fs::read_to_string(&service).expect("the FileManager1 service"),
        service_original
    );
    assert!(fixture.backup_paths().is_empty());
}

#[test]
fn portal_install_default_files_creates_file_and_uninstall_removes_it() {
    let fixture = Fixture::new();

    let output = fixture
        .command(&["--default-files"])
        .output()
        .expect("the install script runs");
    assert_success(&output);
    assert_eq!(
        fs::read_to_string(fixture.mimeapps()).expect("the created mimeapps.list"),
        expected_mimeapps()
    );
    assert!(fixture.backup_paths().is_empty());

    let output = fixture
        .command(&["--uninstall", "--no-restart"])
        .output()
        .expect("the install script runs");
    assert_success(&output);
    assert!(!fixture.mimeapps().exists());
    assert!(fixture.backup_paths().is_empty());
}

#[test]
fn portal_install_default_files_adds_default_section_and_keeps_other_sections() {
    let fixture = Fixture::new();
    let mimeapps = fixture.mimeapps();
    fs::create_dir_all(mimeapps.parent().expect("the config dir")).expect("the config directory");
    let original = "[Added Associations]\ntext/plain=org.gnome.TextEditor.desktop;\ninode/directory=org.gnome.Nautilus.desktop\n";
    fs::write(&mimeapps, original).expect("the original mimeapps.list");

    let output = fixture
        .command(&["--default-files"])
        .output()
        .expect("the install script runs");
    assert_success(&output);

    assert_eq!(
        fs::read_to_string(&mimeapps).expect("the edited mimeapps.list"),
        format!("{original}{}", expected_mimeapps())
    );
    assert_eq!(
        fs::read_to_string(fixture.config.join("mimeapps.list.bak"))
            .expect("the mimeapps.list backup"),
        original
    );
}

#[test]
fn portal_install_default_files_failure_keeps_entry_and_prints_reversal() {
    let fixture = Fixture::new();
    let mimeapps = fixture.mimeapps();
    let config_dir = mimeapps.parent().expect("the config dir").to_path_buf();
    fs::create_dir_all(&config_dir).expect("the config directory");
    let original = "[Default Applications]\ninode/directory=org.gnome.Nautilus.desktop\n";
    fs::write(&mimeapps, original).expect("the original mimeapps.list");
    fs::set_permissions(&config_dir, fs::Permissions::from_mode(0o555))
        .expect("the read-only config directory");

    let output = fixture
        .command(&["--default-files"])
        .output()
        .expect("the install script runs");
    fs::set_permissions(&config_dir, fs::Permissions::from_mode(0o755))
        .expect("the writable config directory");

    assert!(!output.status.success());
    let text = output_text(&output);
    assert!(
        text.contains(&mimeapps.display().to_string()),
        "text is {text}"
    );
    assert!(text.contains("Reversal:"), "text is {text}");
    assert_eq!(
        fs::read_to_string(&mimeapps).expect("the unchanged mimeapps.list"),
        original
    );
    assert!(fixture.backup_paths().is_empty());
}

#[test]
fn portal_install_uninstall_restores_all_helper_backups() {
    let fixture = Fixture::new();
    let binary = fixture.binary("bower");
    let env_file = fixture.toolkit_env();
    fs::create_dir_all(env_file.parent().expect("the env dir")).expect("the env directory");
    let env_original = "GTK_USE_PORTAL=0\n";
    fs::write(&env_file, env_original).expect("the original env file");
    let mimeapps = fixture.mimeapps();
    fs::create_dir_all(mimeapps.parent().expect("the config dir")).expect("the config directory");
    let mime_original = "[Default Applications]\ninode/directory=org.gnome.Nautilus.desktop\n";
    fs::write(&mimeapps, mime_original).expect("the original mimeapps.list");
    let profile = fixture.firefox_profile();
    fs::create_dir_all(&profile).expect("the profile directory");
    let user_js = profile.join("user.js");
    let user_original = "user_pref(\"browser.startup.homepage\", \"about:blank\");\n";
    fs::write(&user_js, user_original).expect("the original user.js");
    let profile_arg = profile.display().to_string();

    let output = fixture.run_with_bin(
        &[
            "--install",
            "--no-restart",
            "--route-toolkits",
            "--default-files",
            "--firefox-profile",
            &profile_arg,
        ],
        &binary,
    );
    assert_success(&output);
    assert_installed(&fixture, &binary);
    assert_eq!(
        fs::read_to_string(&env_file).expect("the edited env file"),
        expected_toolkit_env()
    );
    assert_eq!(
        fs::read_to_string(&mimeapps).expect("the edited mimeapps.list"),
        format!("[Default Applications]\ninode/directory=org.bower.Bower.desktop\n")
    );
    assert_eq!(
        fs::read_to_string(&user_js).expect("the edited user.js"),
        format!("{user_original}user_pref(\"widget.use-xdg-desktop-portal.file-picker\", 1);\n")
    );
    let backups = fixture.backup_paths();
    assert_eq!(backups.len(), 3, "the backups are {backups:?}");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("about:config"), "stdout is {stdout:?}");
    assert!(stdout.contains("Reversal:"), "stdout is {stdout:?}");

    let output = fixture
        .command(&[
            "--uninstall",
            "--firefox-profile",
            &profile_arg,
            "--no-restart",
        ])
        .output()
        .expect("the install script runs");
    assert_success(&output);
    assert!(!fixture.portal_file().exists());
    assert!(!fixture.dbus_file().exists());
    assert!(!fixture.unit_file().exists());
    assert!(!fixture.portals_conf().exists());
    assert_eq!(
        fs::read_to_string(&env_file).expect("the restored env file"),
        env_original
    );
    assert_eq!(
        fs::read_to_string(&mimeapps).expect("the restored mimeapps.list"),
        mime_original
    );
    assert_eq!(
        fs::read_to_string(&user_js).expect("the restored user.js"),
        user_original
    );
    assert!(fixture.backup_paths().is_empty());
}

#[test]
fn portal_install_uninstall_removes_fresh_helper_files() {
    let fixture = Fixture::new();
    let binary = fixture.binary("bower");
    let profile = fixture.firefox_profile();
    fs::create_dir_all(&profile).expect("the profile directory");
    let profile_arg = profile.display().to_string();

    let output = fixture.run_with_bin(
        &[
            "--install",
            "--no-restart",
            "--route-toolkits",
            "--default-files",
            "--firefox-profile",
            &profile_arg,
        ],
        &binary,
    );
    assert_success(&output);
    assert!(fixture.toolkit_env().exists());
    assert!(fixture.mimeapps().exists());
    assert!(profile.join("user.js").exists());
    assert!(fixture.backup_paths().is_empty());

    let output = fixture
        .command(&[
            "--uninstall",
            "--firefox-profile",
            &profile_arg,
            "--no-restart",
        ])
        .output()
        .expect("the install script runs");
    assert_success(&output);
    assert!(!fixture.portal_file().exists());
    assert!(!fixture.dbus_file().exists());
    assert!(!fixture.unit_file().exists());
    assert!(!fixture.portals_conf().exists());
    assert!(!fixture.toolkit_env().exists());
    assert!(!fixture.mimeapps().exists());
    assert!(!profile.join("user.js").exists());
    assert!(fixture.backup_paths().is_empty());
}
