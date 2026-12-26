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

use bower_config::{Config, Theme, defaults};
use bower_core::sidebar::USER_FOLDERS;
use bower_core::{Place, PlaceKind};
use bower_fs::elevated::ElevatedStorage;
use bower_fs::{Mount, Router, Storage};
use bower_shared::{IconId, Location};
use bower_ui::picker::PickerRunConfig;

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

/// The source of the picker place rows (D-235).
///
/// The source keeps the storage, the home and data home folders, and the
/// saved favorite rows. Each [`PickerPlaceSource::places`] call recomputes
/// the rows from the current mounts and user dirs, so a hotplug refresh keeps
/// `"Root"` and the favorites.
pub struct PickerPlaceSource {
    storage: Arc<dyn Storage>,
    home: Location,
    data_home: PathBuf,
    favorite_folders: Vec<(String, String)>,
    favorite_files: Vec<(String, String)>,
}

impl PickerPlaceSource {
    /// Recompute the picker place rows from the current mounts, user dirs,
    /// and saved favorites.
    pub fn places(&self) -> Vec<Place> {
        let mounts = self.storage.mounts().unwrap_or_default();
        let dirs = user_dirs();
        picker_places(PickerPlaceInput {
            home: &self.home,
            data_home: &self.data_home,
            dirs: &dirs,
            mounts: &mounts,
            favorite_folders: &self.favorite_folders,
            favorite_files: &self.favorite_files,
        })
    }
}

/// The binary-side adapter for the portal picker inputs (D-235).
///
/// The adapter reads the storage backend, the place rows, the theme, and the
/// favorites of the user. `bower-portal` and `bower-ui` keep no settings read
/// of their own (D-235).
pub struct PortalAdapter {
    /// The storage backend of the picker.
    pub storage: Arc<dyn Storage>,
    /// The place rows of the picker.
    pub places: Vec<Place>,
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
        let config = config_dir();
        let theme = Theme::from_path(&config.join(defaults::THEME_FILE)).unwrap_or_else(|error| {
            eprintln!("the theme file does not load: {error}");
            Theme::from_text(Path::new(defaults::THEME_FILE), defaults::THEME_TEXT)
                .unwrap_or_default()
        });
        let config =
            Config::from_path(&config.join(defaults::CONFIG_FILE)).unwrap_or_else(|error| {
                eprintln!("the config does not load: {error}");
                Config::default()
            });
        let storage: Arc<dyn Storage> = Arc::new(Router::with_elevated(Some(Box::new(
            ElevatedStorage::new(),
        ))));
        let favorites_path = favorites::favorites_path(Some(data_home.clone()));
        let rows = favorites::load_or_migrate(&favorites_path, &config.favorites.items);
        let place_source = PickerPlaceSource {
            storage: Arc::clone(&storage),
            home: home.clone(),
            data_home,
            favorite_folders: rows.folders,
            favorite_files: rows.files,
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

/// Build the picker place rows from the mounts, user dirs, and favorites
/// (D-235).
struct PickerPlaceInput<'a> {
    home: &'a Location,
    data_home: &'a Path,
    dirs: &'a [(&'a str, PathBuf)],
    mounts: &'a [Mount],
    favorite_folders: &'a [(String, String)],
    favorite_files: &'a [(String, String)],
}

fn picker_places(input: PickerPlaceInput<'_>) -> Vec<Place> {
    let exists = |at: &Location| std::fs::metadata(&at.path).is_ok();
    let places = bower_core::sidebar::boot_places(bower_core::sidebar::BootPlaces {
        home: input.home,
        data_home: input.data_home,
        dirs: input.dirs,
        mounts: input.mounts,
        exists: &exists,
    });
    let favorites = (input.favorite_folders, input.favorite_files);
    assemble_picker_places(places, favorites, &input.home.path)
}

/// The favorite folder rows and file rows of the picker places.
type PickerFavorites<'a> = (&'a [(String, String)], &'a [(String, String)]);

/// Keep the picker places: no Trash, one root row before mounts, then
/// folder favorites and file favorites.
fn assemble_picker_places(
    mut places: Vec<Place>,
    favorites: PickerFavorites<'_>,
    home: &Path,
) -> Vec<Place> {
    let (favorite_folders, favorite_files) = favorites;
    places.retain(|place| !(place.kind == PlaceKind::Fixed && place.name == "Trash"));
    let root = Location::new_local("/");
    if !places.iter().any(|place| place.at == root) {
        let index = places
            .iter()
            .position(|place| place.icon == IconId::new("mount"))
            .unwrap_or(places.len());
        places.insert(
            index,
            Place {
                name: "Root".to_string(),
                icon: IconId::new("mount"),
                at: root,
                kind: PlaceKind::Fixed,
            },
        );
    }
    places.extend(bower_core::sidebar::favorite_places(favorite_folders, home));
    places.extend(bower_core::sidebar::favorite_file_places(
        favorite_files,
        home,
    ));
    places
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(name: &str, icon: &str, at: &str) -> Place {
        Place {
            name: name.to_string(),
            icon: IconId::new(icon),
            at: Location::new_local(at),
            kind: PlaceKind::Fixed,
        }
    }

    #[test]
    fn recomputing_picker_places_keeps_root_user_dirs_and_favorites_when_mounts_change() {
        let temp = tempfile::tempdir().expect("a temp directory");
        let home_path = temp.path().join("home");
        let data_home = temp.path().join("data");
        let documents = home_path.join("Documents");
        let work = temp.path().join("work");
        let usb_a = temp.path().join("usb-a");
        let usb_b = temp.path().join("usb-b");
        for dir in [&home_path, &data_home, &documents, &work, &usb_a, &usb_b] {
            std::fs::create_dir_all(dir).expect("the test directory");
        }
        let home = Location::new_local(&home_path);
        let dirs = vec![("Documents", documents.clone())];
        let favorites = vec![("Work".to_string(), work.display().to_string())];
        let files = vec![(
            "notes.txt".to_string(),
            home_path.join("notes.txt").display().to_string(),
        )];
        let mount = |name: &str, at: &Path| Mount {
            at: Location::new_local(at),
            name: name.to_string(),
            free: None,
        };
        let compute = |mounts: &[Mount]| {
            picker_places(PickerPlaceInput {
                home: &home,
                data_home: &data_home,
                dirs: &dirs,
                mounts,
                favorite_folders: &favorites,
                favorite_files: &files,
            })
        };
        let before = compute(&[mount("USB A", &usb_a)]);
        let after = compute(&[mount("USB B", &usb_b)]);
        let names = |places: &[Place]| {
            places
                .iter()
                .map(|place| place.name.clone())
                .collect::<Vec<String>>()
        };
        assert_eq!(
            names(&before),
            ["Home", "Documents", "Root", "USB A", "Work", "notes.txt"]
        );
        assert_eq!(
            names(&after),
            ["Home", "Documents", "Root", "USB B", "Work", "notes.txt"]
        );
        assert_eq!(after.iter().filter(|place| place.name == "Root").count(), 1);
    }

    #[test]
    fn picker_places_drop_trash_and_keep_root_before_mounts() {
        let places = vec![
            place("Home", "home", "/home/ada"),
            place("Trash", "trash", "/data/Trash/files"),
            place("USB", "mount", "/media/usb"),
        ];
        let favorites = vec![("Work".to_string(), "/work".to_string())];
        let files = vec![("notes.txt".to_string(), "/home/ada/notes.txt".to_string())];
        let rows = assemble_picker_places(places, (&favorites, &files), Path::new("/home/ada"));
        let names: Vec<&str> = rows.iter().map(|place| place.name.as_str()).collect();
        assert_eq!(names, ["Home", "Root", "USB", "Work", "notes.txt"]);
        assert_eq!(rows[1].at, Location::new_local("/"));
        assert_eq!(rows[3].kind, PlaceKind::Favorite);
        assert_eq!(rows[4].kind, PlaceKind::FavoriteFile);
        assert!(rows.iter().all(|place| place.name != "Trash"));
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
