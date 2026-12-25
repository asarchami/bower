//! The read-only portal diagnostic of `bower --portal-check` (R-232, C-48,
//! D-233).
//!
//! The report names the active user portal configuration and the install file
//! paths. It names the portal owner, the FileChooser backend, the frontend
//! version, the systemd user unit state, and the session variables. It prints
//! the live trace commands. The report makes no file write and starts no
//! window.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

/// The systemd user unit name of the portal backend (R-230).
pub const UNIT_NAME: &str = "bower-portal.service";

/// The frontend FileChooser interface of the portal (R-225).
const FRONTEND_FILE_CHOOSER_INTERFACE: &str = "org.freedesktop.portal.FileChooser";

/// The frontend object path of the portal (R-225).
const FRONTEND_OBJECT_PATH: &str = "/org/freedesktop/portal/desktop";

/// The FileChooser key of the active portal configuration (D-224).
const FILE_CHOOSER_KEY: &str = "org.freedesktop.impl.portal.FileChooser";

/// The backend name in the FileChooser preference list (D-225).
const BACKEND_NAME: &str = "bower";

/// The session variables that affect portal routing (R-232, A-108).
const SESSION_VARIABLES: [&str; 11] = [
    "XDG_CURRENT_DESKTOP",
    "XDG_SESSION_TYPE",
    "WAYLAND_DISPLAY",
    "DISPLAY",
    "DBUS_SESSION_BUS_ADDRESS",
    "XDG_RUNTIME_DIR",
    "XDG_CONFIG_HOME",
    "XDG_DATA_HOME",
    "GTK_USE_PORTAL",
    "GDK_DEBUG",
    "QT_QPA_PLATFORMTHEME",
];

/// The portal configuration and install paths of one user (R-230, R-232).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PortalPaths {
    /// The active user portal configuration file (D-224).
    pub active_config: PathBuf,
    /// The installed `.portal` file (R-230).
    pub portal_file: PathBuf,
    /// The installed D-Bus activation service file (R-230).
    pub dbus_file: PathBuf,
    /// The installed systemd user unit file (R-230).
    pub unit_file: PathBuf,
}

impl PortalPaths {
    /// Resolve the paths from the process environment (R-232).
    pub fn resolve() -> Self {
        let home = env_path("HOME").unwrap_or_else(|| PathBuf::from("/"));
        let data_home = bower_shared::paths::data_home(None);
        let config_home = env_path("XDG_CONFIG_HOME").unwrap_or_else(|| home.join(".config"));
        let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
        Self::resolve_with(&data_home, &config_home, &desktop)
    }

    /// Resolve the paths from explicit XDG directories and desktop name
    /// (D-224).
    pub fn resolve_with(data_home: &Path, config_home: &Path, desktop: &str) -> Self {
        let config_dir = config_home.join("xdg-desktop-portal");
        let desktop_config = desktop
            .split(':')
            .map(str::trim)
            .filter(|token| !token.is_empty())
            .map(str::to_lowercase)
            .map(|token| config_dir.join(format!("{token}-portals.conf")))
            .find(|path| path.is_file());
        let active_config = desktop_config.unwrap_or_else(|| config_dir.join("portals.conf"));
        Self {
            active_config,
            portal_file: data_home.join("xdg-desktop-portal/portals/bower.portal"),
            dbus_file: data_home.join(format!("dbus-1/services/{}.service", crate::BUS_NAME)),
            unit_file: config_home.join("systemd/user").join(UNIT_NAME),
        }
    }
}

/// The facts from the session bus (R-232).
struct FrontendFacts {
    owner: String,
    version: String,
    version_warning: Option<String>,
}

impl FrontendFacts {
    /// Both facts share one unavailable reason.
    fn unavailable(reason: &str) -> Self {
        Self {
            owner: format!("unavailable ({reason})"),
            version: format!("unavailable ({reason})"),
            version_warning: None,
        }
    }
}

/// Print one portal diagnostic report (R-232, D-233).
pub fn report() -> String {
    let paths = PortalPaths::resolve();
    let backend = file_chooser_backend_at(&paths.active_config);
    let facts = frontend_facts();
    let unit_state = unit_state();
    let mut lines = install_lines(&paths);
    lines.push(format!("Portal owner: {}", facts.owner));
    let backend_text = backend.as_deref().unwrap_or("(missing)");
    lines.push(format!("Active FileChooser backend: {backend_text}"));
    lines.push(format!("Frontend FileChooser version: {}", facts.version));
    if let Some(warning) = &facts.version_warning {
        lines.push(warning.clone());
    }
    lines.push(format!("Systemd user unit {UNIT_NAME}: {unit_state}"));
    if bower_is_selected(backend.as_deref()) && unit_state != "active" {
        lines.push(format!(
            "Warning: Bower is the active FileChooser backend and {UNIT_NAME} is {unit_state}. \
             A FileChooser call fails with response 2."
        ));
    }
    lines.extend(session_lines());
    lines.extend(trace_lines());
    lines.join("\n")
}

/// The active config and install-file rows of the report.
fn install_lines(paths: &PortalPaths) -> Vec<String> {
    vec![
        format!("Active portal config: {}", paths.active_config.display()),
        "Install files:".to_string(),
        format!(
            "  Portal file: {} ({})",
            paths.portal_file.display(),
            file_status(&paths.portal_file)
        ),
        format!(
            "  D-Bus service: {} ({})",
            paths.dbus_file.display(),
            file_status(&paths.dbus_file)
        ),
        format!(
            "  Systemd unit: {} ({})",
            paths.unit_file.display(),
            file_status(&paths.unit_file)
        ),
    ]
}

/// The session variable rows of the report.
fn session_lines() -> Vec<String> {
    let mut lines = vec!["Session variables:".to_string()];
    for name in SESSION_VARIABLES {
        let value = std::env::var(name)
            .ok()
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| "(unset)".to_string());
        lines.push(format!("  {name}={}", one_line(&value)));
    }
    lines
}

/// The live trace command rows of the report.
fn trace_lines() -> Vec<String> {
    vec![
        "Live trace commands:".to_string(),
        "  dbus-monitor --session \"interface=org.freedesktop.portal.FileChooser\"".to_string(),
        "  busctl --user monitor org.freedesktop.portal.Desktop".to_string(),
        format!(
            "  busctl --user introspect org.freedesktop.portal.Desktop {FRONTEND_OBJECT_PATH} \
             {FRONTEND_FILE_CHOOSER_INTERFACE}"
        ),
    ]
}

/// Read the `org.freedesktop.impl.portal.FileChooser` value of `[preferred]`
/// (D-224, R-232).
pub fn file_chooser_backend(text: &str) -> Option<String> {
    let mut in_preferred = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') && line.ends_with(']') {
            in_preferred = line == "[preferred]";
            continue;
        }
        if !in_preferred {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        if key.trim() == FILE_CHOOSER_KEY {
            let value = value.trim();
            if !value.is_empty() {
                return Some(value.to_string());
            }
        }
    }
    None
}

/// Read one configuration file and select the FileChooser backend.
fn file_chooser_backend_at(path: &Path) -> Option<String> {
    let text = std::fs::read_to_string(path).ok()?;
    file_chooser_backend(&text)
}

/// True when the backend list names Bower (D-225).
fn bower_is_selected(backend: Option<&str>) -> bool {
    backend.is_some_and(|value| value.split(';').any(|name| name.trim() == BACKEND_NAME))
}

/// Give the warning of a frontend FileChooser version below 4 (R-232).
pub fn version_warning(version: u32) -> Option<String> {
    if version >= 4 {
        return None;
    }
    Some(format!(
        "Warning: the frontend FileChooser version {version} is below version 4. \
         Version 4 is absent, so Electron may fall back to another dialog."
    ))
}

/// Read the portal owner and frontend version from the session bus.
fn frontend_facts() -> FrontendFacts {
    let builder = match zbus::blocking::connection::Builder::session() {
        Ok(builder) => builder.method_timeout(Duration::from_secs(2)),
        Err(error) => {
            return FrontendFacts::unavailable(&one_line(&format!("session bus: {error}")));
        }
    };
    let connection = match builder.build() {
        Ok(connection) => connection,
        Err(error) => {
            return FrontendFacts::unavailable(&one_line(&format!("session bus: {error}")));
        }
    };
    let owner = portal_owner(&connection);
    let (version, version_warning) = frontend_version(&connection);
    FrontendFacts {
        owner,
        version,
        version_warning,
    }
}

/// Read the bus owner of `org.freedesktop.portal.Desktop` (R-232).
fn portal_owner(connection: &zbus::blocking::Connection) -> String {
    let proxy = match zbus::blocking::fdo::DBusProxy::new(connection) {
        Ok(proxy) => proxy,
        Err(error) => return format!("unavailable ({})", one_line(&error.to_string())),
    };
    let name = match zbus::names::BusName::from_static_str(crate::FRONTEND_BUS_NAME) {
        Ok(name) => name,
        Err(error) => return format!("unavailable ({})", one_line(&error.to_string())),
    };
    match proxy.get_name_owner(name) {
        Ok(owner) => owner.as_str().to_string(),
        Err(zbus::fdo::Error::NameHasNoOwner(_)) => "none".to_string(),
        Err(error) => format!("unavailable ({})", one_line(&error.to_string())),
    }
}

/// Read the frontend `org.freedesktop.portal.FileChooser` version property
/// (R-232).
fn frontend_version(connection: &zbus::blocking::Connection) -> (String, Option<String>) {
    let proxy = match zbus::blocking::Proxy::new(
        connection,
        crate::FRONTEND_BUS_NAME,
        FRONTEND_OBJECT_PATH,
        FRONTEND_FILE_CHOOSER_INTERFACE,
    ) {
        Ok(proxy) => proxy,
        Err(error) => {
            return (
                format!("unavailable ({})", one_line(&error.to_string())),
                None,
            );
        }
    };
    match proxy.get_property::<u32>("version") {
        Ok(version) => (version.to_string(), version_warning(version)),
        Err(error) => (
            format!("unavailable ({})", one_line(&error.to_string())),
            None,
        ),
    }
}

/// Read the systemd user unit state of the portal backend (R-232).
fn unit_state() -> String {
    let output = match Command::new("systemctl")
        .args(["--user", "is-active", UNIT_NAME])
        .output()
    {
        Ok(output) => output,
        Err(error) => return format!("unavailable ({})", one_line(&error.to_string())),
    };
    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if !stdout.is_empty() {
        return one_line(&stdout);
    }
    if output.status.success() {
        return "active".to_string();
    }
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    if !stderr.is_empty() {
        return format!("unavailable ({})", one_line(&stderr));
    }
    format!("unavailable (exit {})", output.status.code().unwrap_or(-1))
}

/// The install state of one file path.
fn file_status(path: &Path) -> &'static str {
    if path.is_file() {
        "installed"
    } else {
        "not installed"
    }
}

/// Read one non-empty path environment variable.
fn env_path(name: &str) -> Option<PathBuf> {
    std::env::var_os(name)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

/// Replace line breaks so one value stays on one line.
fn one_line(text: &str) -> String {
    text.replace(['\n', '\r'], " ")
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    /// One temporary configuration tree with a drop cleanup.
    struct TestConfig {
        root: PathBuf,
    }

    impl TestConfig {
        fn new(label: &str) -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let root = std::env::temp_dir().join(format!(
                "bower-portal-check-{label}-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed),
            ));
            std::fs::create_dir_all(root.join("xdg-desktop-portal")).unwrap();
            Self { root }
        }

        fn config_home(&self) -> &Path {
            &self.root
        }

        fn config(&self, name: &str) -> PathBuf {
            self.root.join("xdg-desktop-portal").join(name)
        }

        fn write(&self, name: &str) {
            std::fs::write(self.config(name), "[preferred]\n").unwrap();
        }
    }

    impl Drop for TestConfig {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    #[test]
    fn portal_check_resolves_first_existing_colon_desktop_config() {
        let dir = TestConfig::new("colon-order");
        dir.write("hyprland-portals.conf");
        dir.write("wlroots-portals.conf");
        dir.write("portals.conf");
        let paths =
            PortalPaths::resolve_with(Path::new("/data"), dir.config_home(), "Hyprland:wlroots");
        assert_eq!(paths.active_config, dir.config("hyprland-portals.conf"));
    }

    #[test]
    fn portal_check_ignores_empty_colon_tokens() {
        let dir = TestConfig::new("colon-empty");
        dir.write("wlroots-portals.conf");
        let paths = PortalPaths::resolve_with(Path::new("/data"), dir.config_home(), ":wlroots:");
        assert_eq!(paths.active_config, dir.config("wlroots-portals.conf"));
        let padded =
            PortalPaths::resolve_with(Path::new("/data"), dir.config_home(), " :WLROOTS: ");
        assert_eq!(padded.active_config, dir.config("wlroots-portals.conf"));
    }

    #[test]
    fn portal_check_falls_back_to_portals_conf_when_tokens_have_no_config() {
        let dir = TestConfig::new("colon-fallback");
        dir.write("portals.conf");
        let paths =
            PortalPaths::resolve_with(Path::new("/data"), dir.config_home(), "Hyprland:wlroots");
        assert_eq!(paths.active_config, dir.config("portals.conf"));
    }

    #[test]
    fn portal_check_reads_the_file_chooser_backend_of_preferred() {
        let text = "[preferred]\norg.freedesktop.impl.portal.FileChooser=bower;gtk\n";
        assert_eq!(file_chooser_backend(text), Some("bower;gtk".to_string()));
        let other = "[preferred]\ndefault=gtk\n";
        assert_eq!(file_chooser_backend(other), None);
        let no_section = "org.freedesktop.impl.portal.FileChooser=bower;gtk\n";
        assert_eq!(file_chooser_backend(no_section), None);
    }

    #[test]
    fn portal_check_warns_for_frontend_version_three() {
        let warning = version_warning(3).expect("a warning");
        assert!(warning.contains("version 4"), "{warning}");
        assert!(warning.contains("Electron"), "{warning}");
        assert_eq!(version_warning(4), None);
    }

    #[test]
    fn portal_check_selects_bower_from_the_backend_list() {
        assert!(bower_is_selected(Some("bower;gtk")));
        assert!(bower_is_selected(Some("gtk;bower")));
        assert!(!bower_is_selected(Some("gtk")));
        assert!(!bower_is_selected(None));
    }
}
