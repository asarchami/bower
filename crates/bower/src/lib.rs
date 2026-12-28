//! The app: the binary, the argument path, the single instance socket, and the
//! session file (design section 1).
//!
//! This crate may call `std::fs` and `std::env`. It holds no gpui import.

// The bower crate writes the session file itself (R-44, D-26).
#![allow(clippy::disallowed_methods)]

pub mod atomic;
pub mod cli;
pub mod crash;
pub mod favorites;
pub mod file_manager;
pub mod frecency;
pub mod instance;
pub mod persist;
#[cfg(feature = "portal")]
pub mod portal;
pub mod servers;
pub mod session;

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use bower_config::{Config, SidebarPersist, Theme, defaults};
use bower_core::sidebar::USER_FOLDERS;
use bower_core::{FixedFolders, SidebarState};
use bower_fs::elevated::ElevatedStorage;
use bower_fs::{Router, Storage};
use bower_shared::{Location, Scheme};
use bower_ui::picker::{PickerPlaces, PickerRunConfig};

/// The home directory of the user, or the root directory.
pub fn home_dir() -> PathBuf {
    match std::env::var_os("HOME") {
        Some(value) if !value.is_empty() => PathBuf::from(value),
        _ => PathBuf::from("/"),
    }
}

/// The config directory of the app: `$XDG_CONFIG_HOME/bower` or
/// `~/.config/bower`.
pub fn config_dir() -> PathBuf {
    match std::env::var_os("XDG_CONFIG_HOME") {
        Some(value) if !value.is_empty() => PathBuf::from(value).join("bower"),
        _ => home_dir().join(".config").join("bower"),
    }
}

/// The folder rows of the sidebar, from `user-dirs.dirs` (R-6, R-13).
///
/// The call reads `$XDG_CONFIG_HOME/user-dirs.dirs` when the file exists. It
/// spawns `xdg-user-dir` only when the file does not exist. A failed call or
/// an empty answer drops that row.
pub fn user_dirs() -> Vec<(&'static str, PathBuf)> {
    let home = home_dir();
    let path = user_dirs_path(std::env::var_os("XDG_CONFIG_HOME").as_deref(), &home);
    match std::fs::read_to_string(&path) {
        Ok(text) => parse_user_dirs(&text, &home),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => user_dirs_from_tool(),
        Err(_) => Vec::new(),
    }
}

/// The path of the XDG user directories file for one config home.
fn user_dirs_path(config_home: Option<&OsStr>, home: &Path) -> PathBuf {
    match config_home {
        Some(value) if !value.is_empty() => Path::new(value).join("user-dirs.dirs"),
        _ => home.join(".config").join("user-dirs.dirs"),
    }
}

/// Read the folder rows from the `xdg-user-dir` tool.
fn user_dirs_from_tool() -> Vec<(&'static str, PathBuf)> {
    let mut dirs = Vec::new();
    for (name, token) in USER_FOLDERS {
        let Ok(output) = std::process::Command::new("xdg-user-dir")
            .arg(token)
            .output()
        else {
            continue;
        };
        if !output.status.success() {
            continue;
        }
        let path = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if path.is_empty() {
            continue;
        }
        dirs.push((name, PathBuf::from(path)));
    }
    dirs
}

/// Parse the text of one `user-dirs.dirs` file (R-13).
///
/// The parser reads the `XDG_<KEY>_DIR` lines of `USER_FOLDERS`. It expands
/// `$HOME` and `${HOME}` against `home`. A relative path joins `home`. A line
/// that names `$HOME` or `$HOME/` disables that folder. The parser ignores
/// comments and malformed lines.
pub fn parse_user_dirs(text: &str, home: &Path) -> Vec<(&'static str, PathBuf)> {
    let mut rows: [Option<PathBuf>; USER_FOLDERS.len()] = Default::default();
    for line in text.lines() {
        let line = strip_comment(line).trim();
        if line.is_empty() {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let Some(index) = user_folder_index(key.trim()) else {
            continue;
        };
        let Some(path) = parse_user_dir_value(value.trim(), home) else {
            continue;
        };
        rows[index] = Some(path);
    }
    USER_FOLDERS
        .iter()
        .zip(rows)
        .filter_map(|((name, _), path)| path.map(|path| (*name, path)))
        .collect()
}

/// Remove a `#` comment from one line, outside quotes.
fn strip_comment(line: &str) -> &str {
    let mut quote = None;
    for (index, character) in line.char_indices() {
        match (quote, character) {
            (None, '"' | '\'') => quote = Some(character),
            (Some(open), character) if character == open => quote = None,
            (None, '#') => return &line[..index],
            _ => {}
        }
    }
    line
}

/// The index of one `XDG_<KEY>_DIR` key in `USER_FOLDERS`.
fn user_folder_index(key: &str) -> Option<usize> {
    let token = key.strip_prefix("XDG_")?.strip_suffix("_DIR")?;
    USER_FOLDERS.iter().position(|(_, folder)| *folder == token)
}

/// Turn one `user-dirs.dirs` value into a local path.
fn parse_user_dir_value(value: &str, home: &Path) -> Option<PathBuf> {
    let value = unquote(value.trim());
    if value.is_empty() || matches!(value, "$HOME" | "$HOME/" | "${HOME}" | "${HOME}/") {
        return None;
    }
    if let Some(rest) = value
        .strip_prefix("${HOME}/")
        .or_else(|| value.strip_prefix("$HOME/"))
        .or_else(|| value.strip_prefix("~/"))
    {
        let rest = rest.trim_start_matches('/');
        if rest.is_empty() {
            return None;
        }
        return Some(home.join(rest));
    }
    let path = Path::new(value);
    if path.is_absolute() {
        Some(path.to_path_buf())
    } else {
        Some(home.join(path))
    }
}

/// Remove one pair of matching quotes from a value.
fn unquote(value: &str) -> &str {
    for quote in ['"', '\''] {
        if let Some(inner) = value
            .strip_prefix(quote)
            .and_then(|rest| rest.strip_suffix(quote))
        {
            return inner;
        }
    }
    value
}

/// The source of the picker sidebar rows (D-235).
///
/// The source keeps the storage, the home and data home folders, the saved
/// server destinations, the favorite rows, and the saved sidebar order. Each
/// [`PickerPlaceSource::places`] call rebuilds the same sidebar state that the
/// main window draws.
pub struct PickerPlaceSource {
    storage: Arc<dyn Storage>,
    home: Location,
    data_home: PathBuf,
    favorite_folders: Vec<(String, String)>,
    favorite_files: Vec<(String, String)>,
    server_destinations: Vec<String>,
    sidebar_order: SidebarPersist,
}

impl PickerPlaceSource {
    /// Recompute the sidebar rows and cues from the current mounts, user dirs,
    /// saved servers, favorites, and sidebar order.
    pub fn places(&self) -> PickerPlaces {
        let mounts = self.storage.mounts().unwrap_or_default();
        let dirs = user_dirs();
        let folder = |name: &str| {
            dirs.iter()
                .find(|(dir, _)| *dir == name)
                .map(|(_, path)| Location::new_local(path))
        };
        let folders = FixedFolders {
            home: Some(self.home.clone()),
            desktop: folder("Desktop"),
            downloads: folder("Downloads"),
            documents: folder("Documents"),
            pictures: folder("Pictures"),
            videos: folder("Videos"),
            music: folder("Music"),
            trash: Some(Location::new_local(
                self.data_home.join("Trash").join("files"),
            )),
        };
        let exists = |at: &Location| std::fs::metadata(&at.path).is_ok();
        let mut sidebar = SidebarState::default();
        sidebar.places.extend(bower_core::sidebar::server_places(
            &self.server_destinations,
        ));
        sidebar.places.extend(bower_core::sidebar::favorite_places(
            &self.favorite_folders,
            &self.home.path,
        ));
        bower_core::sidebar::set_favorite_files(
            &mut sidebar,
            &self.favorite_files,
            &self.home.path,
        );
        bower_core::sidebar::load_into(
            &mut sidebar,
            &folders,
            &mounts,
            &self.sidebar_order,
            exists,
        );
        sidebar.missing_places = sidebar
            .places
            .iter()
            .filter(|place| {
                matches!(
                    place.kind,
                    bower_core::PlaceKind::Favorite | bower_core::PlaceKind::FavoriteFile
                )
            })
            .filter(|place| matches!(place.at.scheme, Scheme::Local))
            .filter(|place| !exists(&place.at))
            .map(|place| place.at.clone())
            .collect();
        let trash = self.data_home.join("Trash").join("files");
        sidebar.trash_has_items =
            std::fs::read_dir(trash).is_ok_and(|mut entries| entries.next().is_some());
        PickerPlaces::from(sidebar)
    }
}

/// Read the picker theme over one loaded config (R-7, R-9, AG-2).
///
/// The fallback theme also receives the config mode.
fn picker_theme(dir: &Path, config: &Config) -> Theme {
    let mut theme = Theme::from_path(&dir.join(defaults::THEME_FILE)).unwrap_or_else(|error| {
        eprintln!("the theme file does not load: {error}");
        Theme::from_text(Path::new(defaults::THEME_FILE), defaults::THEME_TEXT).unwrap_or_default()
    });
    theme.mode = config.general.theme;
    theme
}

/// The binary-side adapter for the portal picker inputs (D-235).
///
/// The adapter reads the storage backend, the sidebar rows, the theme, and the
/// favorites of the user. `bower-portal` and `bower-ui` keep no settings read
/// of their own (D-235).
pub struct PortalAdapter {
    /// The storage backend of the picker.
    pub storage: Arc<dyn Storage>,
    /// The sidebar place rows and cues of the picker.
    pub places: PickerPlaces,
    /// The home folder of the user.
    pub home: Location,
    /// The theme of the picker windows.
    pub theme: Theme,
    place_source: PickerPlaceSource,
}

impl PortalAdapter {
    /// Read the picker inputs from the XDG home and the user files (D-235).
    pub fn load() -> Self {
        let home = Location::new_local(home_dir());
        let data_home = bower_shared::paths::data_home(None);
        let config_dir = config_dir();
        let config =
            Config::from_path(&config_dir.join(defaults::CONFIG_FILE)).unwrap_or_else(|error| {
                eprintln!("the config does not load: {error}");
                Config::default()
            });
        let theme = picker_theme(&config_dir, &config);
        let storage: Arc<dyn Storage> = Arc::new(Router::with_elevated(Some(Box::new(
            ElevatedStorage::new(),
        ))));
        let favorites_path = favorites::favorites_path(Some(data_home.clone()));
        let rows = favorites::load_or_migrate(&favorites_path, &config.favorites.items);
        let servers_path = servers::servers_path(Some(data_home.clone()));
        let server_destinations: Vec<String> = servers::load_servers(&servers_path)
            .into_iter()
            .map(|row| row.destination)
            .collect();
        let sidebar_path = persist::sidebar_path(Some(data_home.clone()));
        let (sidebar_order, sidebar_warning) = persist::load_sidebar(&sidebar_path);
        if let Some(line) = sidebar_warning {
            eprintln!("{line}");
        }
        let place_source = PickerPlaceSource {
            storage: Arc::clone(&storage),
            home: home.clone(),
            data_home,
            favorite_folders: rows.folders,
            favorite_files: rows.files,
            server_destinations,
            sidebar_order,
        };
        let places = place_source.places();
        Self {
            storage,
            places,
            home,
            theme,
            place_source,
        }
    }

    /// Turn the adapter into the picker boot inputs.
    pub fn into_run_config(self) -> bower_portal::boot::PickerBoot {
        let config = PickerRunConfig {
            storage: self.storage,
            places: self.places,
            home: self.home,
            theme: self.theme,
        };
        let place_source = self.place_source;
        bower_portal::boot::PickerBoot::new(config, move || place_source.places())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picker_theme_uses_the_light_mode_from_the_config() {
        let temp = tempfile::tempdir().expect("a temp directory");
        let config_path = temp.path().join(defaults::CONFIG_FILE);
        std::fs::write(&config_path, "[general]\ntheme = \"light\"\n").expect("the config file");
        let config = Config::from_path(&config_path).expect("the config parses");
        let theme = picker_theme(temp.path(), &config);
        assert_eq!(theme.mode, bower_config::ThemeMode::Light);
    }

    #[test]
    fn picker_places_match_the_main_sidebar_sections_and_cues() {
        let temp = tempfile::tempdir().expect("a temp directory");
        let home_path = temp.path().join("home");
        let data_home = temp.path().join("data");
        let work = temp.path().join("work");
        std::fs::create_dir_all(&home_path).expect("the test directory");
        std::fs::create_dir_all(&data_home).expect("the test directory");
        std::fs::create_dir_all(&work).expect("the test directory");
        std::fs::create_dir_all(data_home.join("Trash").join("files"))
            .expect("the trash directory");
        let source = PickerPlaceSource {
            storage: Arc::new(bower_fs::Local::new()),
            home: Location::new_local(&home_path),
            data_home,
            favorite_folders: vec![("Work".to_string(), work.display().to_string())],
            favorite_files: vec![(
                "notes.txt".to_string(),
                home_path.join("missing.txt").display().to_string(),
            )],
            server_destinations: vec!["ssh://box".to_string()],
            sidebar_order: SidebarPersist::default(),
        };
        let places = source.places();
        let names: Vec<&str> = places.places.iter().map(|p| p.name.as_str()).collect();
        assert!(names.contains(&"Home"));
        assert!(names.contains(&"Trash"));
        assert!(names.contains(&"Work"));
        assert!(names.contains(&"ssh://box"));
        let kinds: Vec<bower_core::PlaceKind> =
            places.places.iter().map(|place| place.kind).collect();
        assert!(kinds.contains(&bower_core::PlaceKind::Server));
        assert!(
            places
                .missing_places
                .contains(&Location::new_local(home_path.join("missing.txt")))
        );
    }

    #[test]
    fn picker_places_keep_root_when_mounts_change() {
        let temp = tempfile::tempdir().expect("a temp directory");
        let home_path = temp.path().join("home");
        let data_home = temp.path().join("data");
        std::fs::create_dir_all(&home_path).expect("the test directory");
        std::fs::create_dir_all(&data_home).expect("the test directory");
        let source = PickerPlaceSource {
            storage: Arc::new(bower_fs::Local::new()),
            home: Location::new_local(&home_path),
            data_home,
            favorite_folders: Vec::new(),
            favorite_files: Vec::new(),
            server_destinations: Vec::new(),
            sidebar_order: SidebarPersist::default(),
        };
        let places = source.places();
        assert_eq!(
            places
                .places
                .iter()
                .filter(|place| place.at == Location::new_local("/"))
                .count(),
            1
        );
    }

    #[test]
    fn parse_user_dirs_reads_the_standard_entries_in_folder_order() {
        let home = Path::new("/home/ada");
        let text = "\
# written by xdg-user-dirs-update
XDG_PICTURES_DIR=\"Pictures\"
XDG_DESKTOP_DIR=\"$HOME/Desktop\"
XDG_DOWNLOAD_DIR=\"${HOME}/Downloads\"
XDG_DOCUMENTS_DIR=\"/srv/Documents\"
XDG_VIDEOS_DIR=\"$HOME/Videos\"
XDG_MUSIC_DIR=\"$HOME/Music\"
";
        assert_eq!(
            parse_user_dirs(text, home),
            vec![
                ("Desktop", PathBuf::from("/home/ada/Desktop")),
                ("Downloads", PathBuf::from("/home/ada/Downloads")),
                ("Documents", PathBuf::from("/srv/Documents")),
                ("Pictures", PathBuf::from("/home/ada/Pictures")),
                ("Videos", PathBuf::from("/home/ada/Videos")),
                ("Music", PathBuf::from("/home/ada/Music")),
            ]
        );
    }

    #[test]
    fn parse_user_dirs_ignores_disabled_and_malformed_lines() {
        let home = Path::new("/home/ada");
        let text = "\
XDG_DESKTOP_DIR=\"$HOME/\"
XDG_DOWNLOAD_DIR=\"$HOME\"
XDG_DOCUMENTS_DIR=\"${HOME}/\"
XDG_PICTURES_DIR=\"$HOME/Docs #1\" # inline comment
XDG_BOGUS_DIR=\"/nope\"
not an assignment
";
        assert_eq!(
            parse_user_dirs(text, home),
            vec![("Pictures", PathBuf::from("/home/ada/Docs #1"))]
        );
    }

    #[test]
    fn parse_user_dirs_handles_quoted_and_comment_lines() {
        let home = Path::new("/home/ada");
        let text = "\
# XDG_DESKTOP_DIR=\"$HOME/Hidden\"
XDG_DESKTOP_DIR='Documents'
XDG_DOWNLOAD_DIR=$HOME/Downloads # trailing comment
";
        assert_eq!(
            parse_user_dirs(text, home),
            vec![
                ("Desktop", PathBuf::from("/home/ada/Documents")),
                ("Downloads", PathBuf::from("/home/ada/Downloads")),
            ]
        );
    }

    #[test]
    fn the_user_dirs_path_uses_the_xdg_config_home_without_the_app_folder() {
        let home = Path::new("/home/ada");
        assert_eq!(
            user_dirs_path(Some(OsStr::new("/tmp/config")), home),
            PathBuf::from("/tmp/config/user-dirs.dirs")
        );
        assert_eq!(
            user_dirs_path(None, home),
            PathBuf::from("/home/ada/.config/user-dirs.dirs")
        );
        assert_eq!(
            user_dirs_path(Some(OsStr::new("")), home),
            PathBuf::from("/home/ada/.config/user-dirs.dirs")
        );
    }
}
