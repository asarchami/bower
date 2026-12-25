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
pub mod instance;
pub mod persist;
#[cfg(feature = "portal")]
pub mod portal;
pub mod servers;
pub mod session;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use bower_config::{Config, Theme, defaults};
use bower_core::{Place, PlaceKind};
use bower_fs::elevated::ElevatedStorage;
use bower_fs::{Router, Storage};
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

/// The folder rows of the sidebar, from `xdg-user-dir` (R-6).
///
/// A failed call or an empty answer drops that row.
pub fn user_dirs() -> Vec<(&'static str, PathBuf)> {
    let mut dirs = Vec::new();
    for (name, token) in bower_core::sidebar::USER_FOLDERS {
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
        let places = picker_places(PickerPlaceInput {
            storage: &storage,
            home: &home,
            data_home: &data_home,
            favorite_folders: &rows.folders,
            favorite_files: &rows.files,
        });
        Self {
            storage,
            places,
            home,
            theme,
        }
    }

    /// Turn the adapter into the picker window boot config.
    pub fn into_run_config(self) -> PickerRunConfig {
        PickerRunConfig {
            storage: self.storage,
            places: self.places,
            home: self.home,
            theme: self.theme,
        }
    }
}

/// Build the picker place rows from the mounts, user dirs, and favorites
/// (D-235).
struct PickerPlaceInput<'a> {
    storage: &'a Arc<dyn Storage>,
    home: &'a Location,
    data_home: &'a Path,
    favorite_folders: &'a [(String, String)],
    favorite_files: &'a [(String, String)],
}

fn picker_places(input: PickerPlaceInput<'_>) -> Vec<Place> {
    let mounts = input.storage.mounts().unwrap_or_default();
    let dirs = user_dirs();
    let exists = |at: &Location| std::fs::metadata(&at.path).is_ok();
    let places = bower_core::sidebar::boot_places(bower_core::sidebar::BootPlaces {
        home: input.home,
        data_home: input.data_home,
        dirs: &dirs,
        mounts: &mounts,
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
}
