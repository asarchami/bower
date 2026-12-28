//! The disk persistence adapter for the session, favorites, servers, frecency,
//! sidebar, and config files (R-152, R-155, R-7, R-15, N-30, D-150, D-2).
//!
//! A call writes one file. A failed write prints one line and keeps the old
//! file (N-30).

use std::io;
use std::path::{Path, PathBuf};

use bower_config::{
    ServerRow, SidebarPersist, ThemeMode, parse_sidebar, sidebar_text, update_general_theme_text,
};
use bower_core::AppState;
use bower_core::frecency::FrecencyRow;
use bower_shared::Location;

use crate::atomic::write_atomic;
use crate::favorites;
use crate::frecency;
use crate::servers;
use crate::session;

/// The sidebar data file path: `<data_home>/bower/sidebar.toml` (R-7, R-15,
/// D-2).
///
/// A `None` value reads `$XDG_DATA_HOME`. A missing value falls back to
/// `$HOME/.local/share`. The rule matches `favorites::favorites_path`.
pub fn sidebar_path(data_home: Option<PathBuf>) -> PathBuf {
    bower_shared::paths::data_home(data_home)
        .join("bower")
        .join("sidebar.toml")
}

/// Load the sidebar order and collapse state from the data file (R-7, R-15,
/// N-1, D-2).
///
/// A missing file gives the default value and no reason. A malformed file
/// gives the default value and one warning line, so the caller logs it.
pub fn load_sidebar(path: &Path) -> (SidebarPersist, Option<String>) {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return (SidebarPersist::default(), None);
        }
        Err(error) => {
            return (
                SidebarPersist::default(),
                Some(error_line("cannot read the sidebar file", path, &error)),
            );
        }
    };
    match parse_sidebar(&text, path) {
        Ok(data) => (data, None),
        Err(error) => (
            SidebarPersist::default(),
            Some(error_line("cannot read the sidebar file", path, &error)),
        ),
    }
}

/// Save the sidebar order and collapse state with one atomic write (R-7,
/// R-15, N-1, D-2).
///
/// A failed write keeps the old file.
pub fn save_sidebar(path: &Path, data: &SidebarPersist) -> io::Result<()> {
    let text = sidebar_text(data).map_err(|error| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("cannot format the sidebar data: {error}"),
        )
    })?;
    write_atomic(path, &text)
}

/// The disk paths that the app writes (design section 5).
#[derive(Clone, Debug)]
pub struct DiskPersist {
    /// The session file path from `session::session_path`.
    pub session_path: PathBuf,
    /// The favorites file path from `favorites::favorites_path`.
    pub favorites_path: PathBuf,
    /// The servers file path from `servers::servers_path`.
    pub servers_path: PathBuf,
    /// The frecency file path from `frecency::frecency_path`.
    pub frecency_path: PathBuf,
    /// The sidebar file path from `sidebar_path`.
    pub sidebar_path: PathBuf,
    /// The config file path that holds `general.theme` (R-8, A-6, D-7).
    pub config_path: PathBuf,
    /// The home directory for favorite path shortening and remote pane
    /// session fallback.
    pub home: PathBuf,
}

impl DiskPersist {
    /// Save the session once. A failure prints one line (R-152, N-30).
    pub fn session(&self, state: &AppState) {
        let home = Location::new_local(&self.home);
        if let Err(error) = session::save(state, &self.session_path, &home) {
            report("cannot save the session", &self.session_path, &error);
        }
    }

    /// Save the folder and file rows once. A failure prints one line (R-155,
    /// R-167, N-30, D-162).
    pub fn favorites(&self, folders: &[(String, String)], files: &[(String, String)]) {
        if let Err(error) = favorites::save_rows(&self.favorites_path, folders, files, &self.home) {
            report("cannot save the favorites", &self.favorites_path, &error);
        }
    }

    /// Save the server rows once. A failure prints one line (R-4, A-5, N-30).
    pub fn servers(&self, rows: &[ServerRow]) {
        if let Err(error) = servers::save_servers(&self.servers_path, rows) {
            report("cannot save the servers", &self.servers_path, &error);
        }
    }

    /// Save the frecency rows once. A failure prints one line (R-2, A-2, N-30).
    pub fn frecency(&self, rows: &[FrecencyRow]) {
        if let Err(error) = frecency::save(&self.frecency_path, rows) {
            report("cannot save the frecency", &self.frecency_path, &error);
        }
    }

    /// Save the sidebar order and collapse state once. A failure prints one
    /// line (R-7, R-15, N-1, D-2).
    pub fn sidebar(&self, data: &SidebarPersist) {
        if let Err(error) = save_sidebar(&self.sidebar_path, data) {
            report("cannot save the sidebar", &self.sidebar_path, &error);
        }
    }

    /// Save `general.theme` in `config.toml` with one atomic write (R-8, A-6,
    /// D-7).
    ///
    /// A missing file starts from an empty document, so the write creates one.
    /// A failure returns an error and keeps the old file.
    pub fn theme_mode(&self, mode: ThemeMode) -> Result<(), String> {
        let text = match std::fs::read_to_string(&self.config_path) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
            Err(error) => {
                return Err(error_line(
                    "cannot read the config file",
                    &self.config_path,
                    &error,
                ));
            }
        };
        let text = update_general_theme_text(&text, mode).map_err(|error| {
            error_line("cannot edit the config file", &self.config_path, &error)
        })?;
        write_atomic(&self.config_path, &text)
            .map_err(|error| error_line("cannot save the config file", &self.config_path, &error))
    }
}

/// Print one error line (N-30).
fn report(action: &str, path: &Path, error: &dyn std::fmt::Display) {
    eprintln!("{}", error_line(action, path, error));
}

/// Build one error line with the action, the path, and the reason.
fn error_line(action: &str, path: &Path, error: &dyn std::fmt::Display) -> String {
    format!("{action} {}: {error}", path.display()).replace(['\n', '\r'], " ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    use bower_config::Config;
    use bower_core::{AppState, Pane, Tab};
    use bower_shared::{Listing, Location, PaneId, TabId};

    use crate::favorites::save_rows;

    /// One app state with one tab at `dir`.
    fn state_at(dir: &Path) -> AppState {
        let pane = Pane::new(PaneId(1), Listing::empty(Location::new_local(dir), 0));
        AppState::new(Tab::new(TabId(1), pane))
    }

    /// One adapter with paths under `dir`.
    fn adapter(dir: &Path, home: &Path) -> DiskPersist {
        DiskPersist {
            session_path: dir.join("state").join("bower").join("session.toml"),
            favorites_path: dir.join("data").join("bower").join("favorites.toml"),
            servers_path: dir.join("data").join("bower").join("servers.toml"),
            frecency_path: dir.join("state").join("bower").join("frecency.toml"),
            sidebar_path: dir.join("data").join("bower").join("sidebar.toml"),
            config_path: dir.join("config").join("bower").join("config.toml"),
            home: home.to_path_buf(),
        }
    }

    /// Run the probe test in a child process and give its stderr.
    fn probe_stderr(scenario: &str) -> String {
        let output = std::process::Command::new(std::env::current_exe().expect("the test binary"))
            .args([
                "--exact",
                "persist::tests::probe_error_report",
                "--nocapture",
            ])
            .env("BOWER_PERSIST_PROBE", scenario)
            .output()
            .expect("the probe process");
        assert!(output.status.success(), "the probe test must pass");
        String::from_utf8_lossy(&output.stderr).into_owned()
    }

    /// Set the mode of one directory.
    fn set_mode(path: &Path, mode: u32) {
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).expect("the directory mode");
    }

    #[test]
    fn probe_error_report() {
        let Ok(scenario) = std::env::var("BOWER_PERSIST_PROBE") else {
            return;
        };
        let dir = tempfile::tempdir().expect("a temp directory");
        let persist = adapter(dir.path(), Path::new("/home/ada"));
        match scenario.as_str() {
            "session" => {
                let parent = persist.session_path.parent().expect("the session parent");
                fs::create_dir_all(parent).expect("the session parent dir");
                fs::write(&persist.session_path, "old session").expect("the old session");
                set_mode(parent, 0o555);
                persist.session(&state_at(dir.path()));
                set_mode(parent, 0o755);
            }
            "favorites" => {
                let parent = persist
                    .favorites_path
                    .parent()
                    .expect("the favorites parent");
                fs::create_dir_all(parent).expect("the favorites parent dir");
                fs::write(&persist.favorites_path, "items = []\n").expect("the old favorites");
                set_mode(parent, 0o555);
                persist.favorites(
                    &[("Home".to_string(), "~".to_string())],
                    &[("notes.txt".to_string(), "~/notes.txt".to_string())],
                );
                set_mode(parent, 0o755);
            }
            "sidebar" => {
                let parent = persist.sidebar_path.parent().expect("the sidebar parent");
                fs::create_dir_all(parent).expect("the sidebar parent dir");
                fs::write(&persist.sidebar_path, "places = []\n").expect("the old sidebar file");
                set_mode(parent, 0o555);
                persist.sidebar(&SidebarPersist::default());
                set_mode(parent, 0o755);
            }
            other => panic!("unknown probe scenario: {other}"),
        }
    }

    #[test]
    fn a_session_save_writes_once_and_loads_back() {
        let dir = tempfile::tempdir().expect("a temp directory");
        let persist = adapter(dir.path(), Path::new("/home/ada"));
        let state = state_at(dir.path());
        persist.session(&state);
        let text = fs::read_to_string(&persist.session_path).expect("the session file");
        assert!(text.contains("[[tabs]]"));
        let (session, reason) = session::load(&persist.session_path);
        assert!(reason.is_none(), "{reason:?}");
        assert_eq!(
            session.expect("the session file"),
            session::from_state(&state, &Location::new_local("/home/ada"))
        );
    }

    #[test]
    fn a_favorites_save_shortens_home_paths_in_both_lists_once() {
        let dir = tempfile::tempdir().expect("a temp directory");
        let home = dir.path().join("home").join("ada");
        let persist = adapter(dir.path(), &home);
        let folders = vec![
            ("Home".to_string(), home.to_string_lossy().into_owned()),
            (
                "Work".to_string(),
                home.join("work").to_string_lossy().into_owned(),
            ),
            ("Etc".to_string(), "/etc".to_string()),
        ];
        let files = vec![
            (
                "notes.txt".to_string(),
                home.join("notes.txt").to_string_lossy().into_owned(),
            ),
            (
                "todo.md".to_string(),
                home.join("work")
                    .join("todo.md")
                    .to_string_lossy()
                    .into_owned(),
            ),
            ("data.txt".to_string(), "/opt/data.txt".to_string()),
        ];
        persist.favorites(&folders, &files);
        let parent = persist
            .favorites_path
            .parent()
            .expect("the favorites parent");
        assert_eq!(
            fs::read_dir(parent).expect("the favorites dir").count(),
            1,
            "one data file stays"
        );
        let loaded = favorites::load_or_migrate(&persist.favorites_path, &[]);
        assert_eq!(
            loaded,
            favorites::FavoriteRows {
                folders: vec![
                    ("Home".to_string(), "~".to_string()),
                    ("Work".to_string(), "~/work".to_string()),
                    ("Etc".to_string(), "/etc".to_string()),
                ],
                files: vec![
                    ("notes.txt".to_string(), "~/notes.txt".to_string()),
                    ("todo.md".to_string(), "~/work/todo.md".to_string()),
                    ("data.txt".to_string(), "/opt/data.txt".to_string()),
                ],
            }
        );
    }

    #[test]
    fn a_failed_session_save_keeps_the_old_file_and_no_temp_file() {
        let dir = tempfile::tempdir().expect("a temp directory");
        let persist = adapter(dir.path(), Path::new("/home/ada"));
        let parent = persist.session_path.parent().expect("the session parent");
        fs::create_dir_all(parent).expect("the session parent dir");
        fs::write(&persist.session_path, "old session").expect("the old session");
        set_mode(parent, 0o555);
        persist.session(&state_at(dir.path()));
        set_mode(parent, 0o755);
        assert_eq!(
            fs::read_to_string(&persist.session_path).expect("the old session"),
            "old session"
        );
        assert_eq!(
            fs::read_dir(parent).expect("the session dir").count(),
            1,
            "no temp file stays"
        );
    }

    #[test]
    fn a_failed_favorites_save_keeps_the_old_file_and_no_temp_file() {
        let dir = tempfile::tempdir().expect("a temp directory");
        let persist = adapter(dir.path(), Path::new("/home/ada"));
        let parent = persist
            .favorites_path
            .parent()
            .expect("the favorites parent");
        fs::create_dir_all(parent).expect("the favorites parent dir");
        fs::write(&persist.favorites_path, "items = []\n").expect("the old favorites");
        set_mode(parent, 0o555);
        persist.favorites(
            &[("Home".to_string(), "~".to_string())],
            &[("notes.txt".to_string(), "~/notes.txt".to_string())],
        );
        set_mode(parent, 0o755);
        assert_eq!(
            fs::read_to_string(&persist.favorites_path).expect("the old favorites"),
            "items = []\n"
        );
        assert_eq!(
            fs::read_dir(parent).expect("the favorites dir").count(),
            1,
            "no temp file stays"
        );
    }

    #[test]
    fn a_failed_session_save_reports_one_line() {
        let stderr = probe_stderr("session");
        assert_eq!(stderr.lines().count(), 1, "{stderr:?}");
        assert!(stderr.contains("session.toml"), "{stderr:?}");
    }

    #[test]
    fn a_failed_favorites_save_reports_one_line() {
        let stderr = probe_stderr("favorites");
        assert_eq!(stderr.lines().count(), 1, "{stderr:?}");
        assert!(stderr.contains("favorites.toml"), "{stderr:?}");
    }

    #[test]
    fn an_error_line_replaces_line_breaks() {
        let line = error_line(
            "cannot save",
            Path::new("/tmp/favorites.toml"),
            &"line one\r\nline two",
        );
        assert_eq!(line, "cannot save /tmp/favorites.toml: line one  line two");
        assert_eq!(line.lines().count(), 1);
    }

    #[test]
    fn the_favorites_save_uses_the_given_rows_and_home() {
        let dir = tempfile::tempdir().expect("a temp directory");
        let home = dir.path().join("ada");
        let path = dir.path().join("favorites.toml");
        let folders = vec![("Home".to_string(), home.to_string_lossy().into_owned())];
        let files = vec![(
            "notes.txt".to_string(),
            home.join("notes.txt").to_string_lossy().into_owned(),
        )];
        save_rows(&path, &folders, &files, &home).expect("the direct write");
        assert_eq!(
            fs::read_to_string(&path).expect("the data file"),
            "items = [\n  { name = \"Home\", path = \"~\" },\n]\nfiles = [\n  { name = \"notes.txt\", path = \"~/notes.txt\" },\n]\n"
        );
    }

    #[test]
    fn a_frecency_save_writes_rows_once_and_loads_back() {
        let dir = tempfile::tempdir().expect("a temp directory");
        let persist = adapter(dir.path(), Path::new("/home/ada"));
        let rows = vec![FrecencyRow {
            path: dir.path().join("work"),
            score: 3.5,
            last_visit: 1_700_000_000,
        }];
        persist.frecency(&rows);
        let parent = persist.frecency_path.parent().expect("the frecency parent");
        assert_eq!(
            fs::read_dir(parent).expect("the frecency dir").count(),
            1,
            "one data file stays"
        );
        let loaded = frecency::load(&persist.frecency_path);
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].path, rows[0].path);
        assert_eq!(loaded[0].score, rows[0].score);
        assert_eq!(loaded[0].last_visit, rows[0].last_visit);
    }

    #[test]
    fn a_data_home_gives_its_sidebar_file() {
        assert_eq!(
            sidebar_path(Some(PathBuf::from("/data"))),
            PathBuf::from("/data/bower/sidebar.toml")
        );
    }

    #[test]
    fn a_missing_sidebar_file_gives_the_default_and_no_reason() {
        let dir = tempfile::tempdir().expect("a temp directory");
        let path = dir.path().join("bower").join("sidebar.toml");
        let (data, reason) = load_sidebar(&path);
        assert_eq!(data, SidebarPersist::default());
        assert!(reason.is_none(), "{reason:?}");
        assert!(!path.exists(), "a missing file stays missing");
    }

    #[test]
    fn a_sidebar_save_then_a_load_round_trips_the_order_and_collapse() {
        let dir = tempfile::tempdir().expect("a temp directory");
        let path = dir.path().join("sidebar.toml");
        let data = SidebarPersist {
            places: vec!["downloads".to_string(), "home".to_string()],
            devices: vec!["disk:/mnt/a".to_string()],
            collapsed: vec!["places".to_string(), "remote".to_string()],
        };
        save_sidebar(&path, &data).expect("the sidebar write");
        let (loaded, reason) = load_sidebar(&path);
        assert!(reason.is_none(), "{reason:?}");
        assert_eq!(loaded, data);
    }

    #[test]
    fn a_malformed_sidebar_file_gives_the_default_and_a_warning() {
        let dir = tempfile::tempdir().expect("a temp directory");
        let path = dir.path().join("sidebar.toml");
        fs::write(&path, "places = [\n").expect("the malformed sidebar file");
        let (data, reason) = load_sidebar(&path);
        assert_eq!(data, SidebarPersist::default());
        let reason = reason.expect("a warning line");
        assert_eq!(reason.lines().count(), 1, "{reason:?}");
        assert!(reason.contains("sidebar.toml"), "{reason:?}");
    }

    #[test]
    fn a_disk_sidebar_save_writes_once_and_loads_back() {
        let dir = tempfile::tempdir().expect("a temp directory");
        let persist = adapter(dir.path(), Path::new("/home/ada"));
        let data = SidebarPersist {
            places: vec!["home".to_string(), "favorite:/work".to_string()],
            devices: vec!["disk:/mnt/usb".to_string()],
            collapsed: vec!["favorite_files".to_string()],
        };
        persist.sidebar(&data);
        let parent = persist.sidebar_path.parent().expect("the sidebar parent");
        assert_eq!(
            fs::read_dir(parent).expect("the sidebar dir").count(),
            1,
            "one data file stays"
        );
        let (loaded, reason) = load_sidebar(&persist.sidebar_path);
        assert!(reason.is_none(), "{reason:?}");
        assert_eq!(loaded, data);
    }

    #[test]
    fn a_failed_sidebar_save_reports_one_line() {
        let stderr = probe_stderr("sidebar");
        assert_eq!(stderr.lines().count(), 1, "{stderr:?}");
        assert!(stderr.contains("sidebar.toml"), "{stderr:?}");
    }

    #[test]
    fn a_theme_mode_write_changes_the_theme_and_keeps_comments() {
        let dir = tempfile::tempdir().expect("a temp directory");
        let persist = adapter(dir.path(), Path::new("/home/ada"));
        let parent = persist.config_path.parent().expect("the config parent");
        fs::create_dir_all(parent).expect("the config parent dir");
        fs::write(
            &persist.config_path,
            "# keep this comment\n[general]\ntheme = \"dark\"\nauto_hide_single_tab = true # inline note\n",
        )
        .expect("the old config");
        persist
            .theme_mode(ThemeMode::Light)
            .expect("the theme write");
        let text = fs::read_to_string(&persist.config_path).expect("the config text");
        assert!(text.contains("# keep this comment"), "{text:?}");
        assert!(
            text.contains("auto_hide_single_tab = true # inline note"),
            "{text:?}"
        );
        let config = Config::from_path(&persist.config_path).expect("the config loads");
        assert_eq!(config.general.theme, ThemeMode::Light);
        assert!(config.general.auto_hide_single_tab);
        assert_eq!(
            fs::read_dir(parent).expect("the config dir").count(),
            1,
            "no temp file stays"
        );
    }

    #[test]
    fn a_theme_mode_write_creates_a_missing_config_file() {
        let dir = tempfile::tempdir().expect("a temp directory");
        let persist = adapter(dir.path(), Path::new("/home/ada"));
        assert!(!persist.config_path.exists());
        persist
            .theme_mode(ThemeMode::Light)
            .expect("the theme write");
        let config = Config::from_path(&persist.config_path).expect("the config loads");
        assert_eq!(config.general.theme, ThemeMode::Light);
        let parent = persist.config_path.parent().expect("the config parent");
        assert_eq!(
            fs::read_dir(parent).expect("the config dir").count(),
            1,
            "no temp file stays"
        );
    }

    #[test]
    fn a_failed_theme_mode_write_returns_an_error_and_keeps_the_old_file() {
        let dir = tempfile::tempdir().expect("a temp directory");
        let persist = adapter(dir.path(), Path::new("/home/ada"));
        let parent = persist.config_path.parent().expect("the config parent");
        fs::create_dir_all(parent).expect("the config parent dir");
        let old = "[general]\ntheme = \"dark\"\n";
        fs::write(&persist.config_path, old).expect("the old config");
        set_mode(parent, 0o555);
        let result = persist.theme_mode(ThemeMode::Light);
        set_mode(parent, 0o755);
        let error = result.expect_err("the write must fail");
        assert!(error.contains("config.toml"), "{error:?}");
        assert_eq!(
            fs::read_to_string(&persist.config_path).expect("the old config"),
            old
        );
        assert_eq!(
            fs::read_dir(parent).expect("the config dir").count(),
            1,
            "no temp file stays"
        );
    }

    #[test]
    fn session_ssh_server_save_round_trip() {
        let dir = tempfile::tempdir().expect("a temp directory");
        let persist = adapter(dir.path(), Path::new("/home/ada"));
        let rows = vec![
            ServerRow {
                destination: "ada@box".to_string(),
            },
            ServerRow {
                destination: "alias".to_string(),
            },
        ];
        persist.servers(&rows);
        assert_eq!(servers::load_servers(&persist.servers_path), rows);
        assert_eq!(
            fs::read_to_string(&persist.servers_path).expect("the servers file"),
            "servers = [\n  { destination = \"ada@box\" },\n  { destination = \"alias\" },\n]\n"
        );
    }
}
