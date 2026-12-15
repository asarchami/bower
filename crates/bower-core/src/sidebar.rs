//! The sidebar places: the fixed folders, the mount list, and the favorites
//! (R-6, design section 7).
//!
//! The caller reads `xdg-user-dir` and the storage mounts. This module maps
//! the values to rows, so `bower-core` touches no file system (design
//! section 2).

use std::path::{Path, PathBuf};

use bower_fs::Mount;
use bower_shared::{IconId, Location};

use crate::state::{Place, PlaceKind, SidebarState};

#[derive(Clone, Debug, Default, PartialEq)]
/// The folder paths that `xdg-user-dir` reports (design section 7).
///
/// A field is `None` when the tool names no folder. The caller reads the
/// paths and passes the values in.
pub struct FixedFolders {
    pub home: Option<Location>,
    pub desktop: Option<Location>,
    pub downloads: Option<Location>,
    pub documents: Option<Location>,
    pub pictures: Option<Location>,
    pub trash: Option<Location>,
}

/// The standard user folder names and their `xdg-user-dir` tokens, in the
/// R-6 order (design section 7).
pub const USER_FOLDERS: [(&str, &str); 4] = [
    ("Desktop", "DESKTOP"),
    ("Downloads", "DOWNLOAD"),
    ("Documents", "DOCUMENTS"),
    ("Pictures", "PICTURES"),
];

/// The inputs of one boot place list (R-148).
pub struct BootPlaces<'a> {
    /// The home folder of the user.
    pub home: &'a Location,
    /// The XDG data home folder.
    pub data_home: &'a Path,
    /// The user folder rows from `xdg-user-dir`.
    pub dirs: &'a [(&'a str, PathBuf)],
    /// The storage mount list.
    pub mounts: &'a [Mount],
    /// The path check that drops missing folders.
    pub exists: &'a dyn Fn(&Location) -> bool,
}

/// The fixed places of a boot (R-6, design section 7).
///
/// The call reads `home`, the XDG data home, the `xdg-user-dir` rows, and the
/// mount list. The caller passes the values, so the module reads no
/// environment. A folder that `dirs` omits drops, and a path that `exists`
/// rejects drops.
pub fn boot_places(places: BootPlaces<'_>) -> Vec<Place> {
    boot_places_from(&places)
}

/// Build the boot rows from one input group (R-148).
fn boot_places_from(places: &BootPlaces<'_>) -> Vec<Place> {
    let [desktop, downloads, documents, pictures] = USER_FOLDERS.map(|(name, _)| name);
    let folder = |name: &str| {
        places
            .dirs
            .iter()
            .find(|(dir, _)| *dir == name)
            .map(|(_, path)| Location::new_local(path))
    };
    let folders = FixedFolders {
        home: Some(places.home.clone()),
        desktop: folder(desktop),
        downloads: folder(downloads),
        documents: folder(documents),
        pictures: folder(pictures),
        trash: Some(Location::new_local(
            places.data_home.join("Trash").join("files"),
        )),
    };
    fixed_places(&folders, places.mounts, places.exists)
}

/// One row with a token icon and a fixed kind.
fn fixed_row(name: &str, icon: &str, at: Location) -> Place {
    Place {
        name: name.to_string(),
        icon: IconId::new(icon),
        at,
        kind: PlaceKind::Fixed,
    }
}

/// The fixed rows in the R-6 order, then one row per mount.
///
/// A folder that is `None` drops. A folder for which `exists` is false drops
/// (R-6, design section 7).
pub fn fixed_places(
    folders: &FixedFolders,
    mounts: &[Mount],
    exists: impl Fn(&Location) -> bool,
) -> Vec<Place> {
    let mut places = Vec::new();
    let mut push = |name: &str, icon: &str, at: &Option<Location>| {
        if let Some(at) = at.as_ref().filter(|at| exists(at)) {
            places.push(fixed_row(name, icon, at.clone()));
        }
    };
    push("Home", "home", &folders.home);
    push("Desktop", "desktop", &folders.desktop);
    push("Downloads", "downloads", &folders.downloads);
    push("Documents", "documents", &folders.documents);
    push("Pictures", "pictures", &folders.pictures);
    push("Trash", "trash", &folders.trash);
    places.extend(mount_places(mounts));
    places
}

/// One row per mount, in the order of the slice.
pub fn mount_places(mounts: &[Mount]) -> Vec<Place> {
    mounts
        .iter()
        .map(|mount| fixed_row(&mount.name, "mount", mount.at.clone()))
        .collect()
}

/// Replace the fixed rows and the mount rows, and keep the favorite rows.
///
/// A favorite row follows the fixed rows. The call clamps the cursor (design
/// section 7).
pub fn load_into(
    state: &mut SidebarState,
    folders: &FixedFolders,
    mounts: &[Mount],
    exists: impl Fn(&Location) -> bool,
) {
    let mut places = fixed_places(folders, mounts, exists);
    places.extend(
        state
            .places
            .iter()
            .filter(|place| place.kind == PlaceKind::Favorite)
            .cloned(),
    );
    state.places = places;
    state.clamp_cursor();
}

/// The name and the path of each favorite row, in draw order.
pub fn favorite_rows(state: &SidebarState) -> Vec<(String, String)> {
    state
        .places
        .iter()
        .filter(|place| place.kind == PlaceKind::Favorite)
        .map(|place| (place.name.clone(), place.at.to_string()))
        .collect()
}

/// Expand the stored favorite rows into favorite places, in row order (R-154, R-157).
///
/// A path that is `~` or starts with `~/` expands from `home`. Other paths
/// stay as given. The call reads no file system, so a missing path stays in
/// the list. A duplicate location drops after the first row (D-148).
pub fn favorite_places(rows: &[(String, String)], home: &Path) -> Vec<Place> {
    let mut places: Vec<Place> = Vec::new();
    for (name, path) in rows {
        let at = favorite_location(path, home);
        if places.iter().any(|place| place.at == at) {
            continue;
        }
        places.push(Place {
            name: name.clone(),
            icon: IconId::new("dir"),
            at,
            kind: PlaceKind::Favorite,
        });
    }
    places
}

/// Turn one stored favorite path into a location.
fn favorite_location(path: &str, home: &Path) -> Location {
    if path == "~" {
        return Location::new_local(home);
    }
    if let Some(rest) = path.strip_prefix("~/") {
        return Location::new_local(home.join(rest));
    }
    Location::new_local(path)
}

/// The place index of each favorite row, in draw order.
fn favorite_positions(state: &SidebarState) -> Vec<usize> {
    state
        .places
        .iter()
        .enumerate()
        .filter(|(_, place)| place.kind == PlaceKind::Favorite)
        .map(|(at, _)| at)
        .collect()
}

/// Add one favorite row at the end of the list (R-7).
///
/// A path that a favorite row already holds gives `false` (design section 7).
pub fn add_favorite(state: &mut SidebarState, name: &str, at: &Location) -> bool {
    let known = state
        .places
        .iter()
        .any(|place| place.kind == PlaceKind::Favorite && place.at == *at);
    if known {
        return false;
    }
    state.places.push(Place {
        name: name.to_string(),
        icon: IconId::new("dir"),
        at: at.clone(),
        kind: PlaceKind::Favorite,
    });
    true
}

/// Drop the favorite row at `index` and give it.
///
/// The index counts only the favorite rows, in draw order. A fixed row or a
/// missing index gives `None` (R-7).
pub fn remove_favorite(state: &mut SidebarState, index: usize) -> Option<Place> {
    let positions = favorite_positions(state);
    let at = *positions.get(index)?;
    let place = state.places.remove(at);
    state.clamp_cursor();
    Some(place)
}

/// Give the favorite row at `index` a new name (R-7).
///
/// A fixed row or a missing index gives `false`.
pub fn rename_favorite(state: &mut SidebarState, index: usize, name: &str) -> bool {
    let positions = favorite_positions(state);
    let Some(at) = positions.get(index).copied() else {
        return false;
    };
    let Some(place) = state.places.get_mut(at) else {
        return false;
    };
    place.name = name.to_string();
    true
}

/// Move the favorite row at `from` to the place `to`, in draw order (R-7).
///
/// A missing index gives `false`.
pub fn move_favorite(state: &mut SidebarState, from: usize, to: usize) -> bool {
    let positions = favorite_positions(state);
    if from >= positions.len() || to >= positions.len() {
        return false;
    }
    if from == to {
        return true;
    }
    let mut rows: Vec<Place> = positions
        .iter()
        .map(|at| state.places[*at].clone())
        .collect();
    let row = rows.remove(from);
    rows.insert(to, row);
    for (at, row) in positions.iter().zip(rows) {
        state.places[*at] = row;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::{Path, PathBuf};

    fn at(path: &str) -> Location {
        Location::new_local(Path::new(path))
    }

    fn full_folders() -> FixedFolders {
        FixedFolders {
            home: Some(at("/home/ada")),
            desktop: Some(at("/home/ada/Desktop")),
            downloads: Some(at("/home/ada/Downloads")),
            documents: Some(at("/home/ada/Documents")),
            pictures: Some(at("/home/ada/Pictures")),
            trash: Some(at("/home/ada/.local/share/Trash/files")),
        }
    }

    fn mount(name: &str, path: &str) -> Mount {
        Mount {
            at: at(path),
            name: name.to_string(),
            free: None,
        }
    }

    /// The place names in list order.
    fn place_names(places: &[Place]) -> Vec<&str> {
        places.iter().map(|place| place.name.as_str()).collect()
    }

    /// The names of the seven boot rows in order.
    fn boot_names() -> Vec<&'static str> {
        vec![
            "Home",
            "Desktop",
            "Downloads",
            "Documents",
            "Pictures",
            "Trash",
            "data",
        ]
    }

    #[test]
    fn a_boot_folder_set_gives_the_seven_rows_in_order() {
        let dirs = [
            ("Desktop", PathBuf::from("/home/ada/Desktop")),
            ("Downloads", PathBuf::from("/home/ada/Downloads")),
            ("Documents", PathBuf::from("/home/ada/Documents")),
            ("Pictures", PathBuf::from("/home/ada/Pictures")),
        ];
        let mounts = vec![mount("data", "/mnt/data")];
        let places = boot_places(BootPlaces {
            home: &at("/home/ada"),
            data_home: Path::new("/home/ada/.local/share"),
            dirs: &dirs,
            mounts: &mounts,
            exists: &|_| true,
        });
        assert_eq!(place_names(&places), boot_names());
        assert_eq!(places[0].at, at("/home/ada"));
        assert_eq!(places[5].at, at("/home/ada/.local/share/Trash/files"));
        assert_eq!(places[6].at, at("/mnt/data"));
        assert_eq!(places[6].icon, IconId::new("mount"));
    }

    #[test]
    fn a_boot_folder_that_the_slice_omits_or_the_path_check_drops() {
        let dirs = [("Documents", PathBuf::from("/home/ada/Documents"))];
        let exists = |place: &Location| place != &at("/home/ada/Documents");
        let places = boot_places(BootPlaces {
            home: &at("/home/ada"),
            data_home: Path::new("/data"),
            dirs: &dirs,
            mounts: &[],
            exists: &exists,
        });
        assert_eq!(place_names(&places), vec!["Home", "Trash"]);
        assert_eq!(places[1].at, at("/data/Trash/files"));
    }

    #[test]
    fn a_full_folder_set_builds_seven_rows_in_order() {
        let folders = full_folders();
        let mounts = vec![mount("data", "/mnt/data")];
        let places = fixed_places(&folders, &mounts, |_| true);
        assert_eq!(place_names(&places), boot_names());
        let icons: Vec<&str> = places.iter().map(|place| place.icon.as_str()).collect();
        assert_eq!(
            icons,
            vec![
                "home",
                "desktop",
                "downloads",
                "documents",
                "pictures",
                "trash",
                "mount"
            ]
        );
        assert!(places.iter().all(|place| place.kind == PlaceKind::Fixed));
    }

    #[test]
    fn a_missing_folder_and_an_absent_path_drop() {
        let folders = FixedFolders {
            desktop: None,
            ..full_folders()
        };
        let places = fixed_places(&folders, &[], |place| place != &at("/home/ada/Pictures"));
        assert_eq!(
            place_names(&places),
            vec!["Home", "Downloads", "Documents", "Trash"]
        );
    }

    #[test]
    fn two_mounts_build_two_rows_after_the_folders() {
        let folders = full_folders();
        let mounts = vec![mount("data", "/mnt/data"), mount("backup", "/mnt/backup")];
        let places = fixed_places(&folders, &mounts, |_| true);
        assert_eq!(places.len(), 8);
        assert_eq!(places[6].name, "data");
        assert_eq!(places[6].at, at("/mnt/data"));
        assert_eq!(places[6].icon, IconId::new("mount"));
        assert_eq!(places[7].name, "backup");
        assert_eq!(places[7].at, at("/mnt/backup"));
    }

    #[test]
    fn load_into_keeps_a_favorite_and_clamps_the_cursor() {
        let favorite = Place {
            name: "notes".to_string(),
            icon: IconId::new("dir"),
            at: at("/home/ada/notes"),
            kind: PlaceKind::Favorite,
        };
        let mut state = SidebarState {
            places: vec![
                Place {
                    name: "old".to_string(),
                    icon: IconId::new("dir"),
                    at: at("/old"),
                    kind: PlaceKind::Fixed,
                },
                favorite.clone(),
            ],
            cursor: 9,
            collapsed: false,
        };
        load_into(&mut state, &full_folders(), &[], |_| true);
        assert_eq!(state.places.len(), 7);
        assert_eq!(state.places[6], favorite);
        assert_eq!(state.cursor, 6);
        assert_eq!(state.current(), Some(&favorite));
    }

    /// One favorite row for a test.
    fn favorite(name: &str, path: &str) -> Place {
        Place {
            name: name.to_string(),
            icon: IconId::new("dir"),
            at: at(path),
            kind: PlaceKind::Favorite,
        }
    }

    /// One sidebar with a fixed Home row and the given favorite rows.
    fn sidebar(favorites: &[(&str, &str)]) -> SidebarState {
        let mut places = vec![fixed_row("Home", "home", at("/home/ada"))];
        for (name, path) in favorites {
            places.push(favorite(name, path));
        }
        SidebarState {
            places,
            cursor: 0,
            collapsed: false,
        }
    }

    #[test]
    fn an_add_keeps_a_known_path_out_and_appends_a_new_one() {
        let mut state = sidebar(&[("Work", "/work")]);
        assert!(!add_favorite(&mut state, "Again", &at("/work")));
        assert_eq!(state.places.len(), 2);
        assert!(add_favorite(&mut state, "Notes", &at("/notes")));
        assert_eq!(
            favorite_rows(&state),
            vec![
                ("Work".to_string(), "/work".to_string()),
                ("Notes".to_string(), "/notes".to_string()),
            ]
        );
        assert_eq!(state.places[2].kind, PlaceKind::Favorite);
    }

    #[test]
    fn a_remove_index_counts_only_the_favorite_rows() {
        let mut state = sidebar(&[("Work", "/work"), ("Notes", "/notes")]);
        let dropped = remove_favorite(&mut state, 0).expect("the first favorite row");
        assert_eq!(dropped.name, "Work");
        assert_eq!(
            remove_favorite(&mut state, 0).map(|place| place.name),
            Some("Notes".to_string())
        );
        assert!(remove_favorite(&mut state, 0).is_none());
        assert_eq!(state.places.len(), 1);
        assert_eq!(state.places[0].kind, PlaceKind::Fixed);
    }

    #[test]
    fn a_rename_changes_one_name() {
        let mut state = sidebar(&[("Work", "/work")]);
        assert!(rename_favorite(&mut state, 0, "Office"));
        assert_eq!(state.places[1].name, "Office");
        assert!(!rename_favorite(&mut state, 3, "Missing"));
    }

    #[test]
    fn favorite_places_expands_tilde_and_tilde_slash_from_home() {
        let rows = vec![
            ("Home".to_string(), "~".to_string()),
            ("Work".to_string(), "~/work".to_string()),
            ("Data".to_string(), "/mnt/data".to_string()),
        ];
        let places = favorite_places(&rows, Path::new("/home/ada"));
        assert_eq!(place_names(&places), vec!["Home", "Work", "Data"]);
        assert_eq!(places[0].at, at("/home/ada"));
        assert_eq!(places[1].at, at("/home/ada/work"));
        assert_eq!(places[2].at, at("/mnt/data"));
        assert!(places.iter().all(|place| place.kind == PlaceKind::Favorite));
        assert!(places.iter().all(|place| place.icon == IconId::new("dir")));
    }

    #[test]
    fn favorite_places_keeps_a_row_when_its_path_is_missing() {
        let rows = vec![
            ("Gone".to_string(), "/home/ada/gone".to_string()),
            ("Missing home".to_string(), "~/missing".to_string()),
        ];
        let places = favorite_places(&rows, Path::new("/home/ada"));
        assert_eq!(place_names(&places), vec!["Gone", "Missing home"]);
        assert_eq!(places[0].at, at("/home/ada/gone"));
        assert_eq!(places[1].at, at("/home/ada/missing"));
    }

    #[test]
    fn favorite_places_drops_duplicate_locations_after_the_first_row() {
        let rows = vec![
            ("Home".to_string(), "~".to_string()),
            ("Home absolute".to_string(), "/home/ada".to_string()),
            ("Data".to_string(), "/mnt/data".to_string()),
            ("Data again".to_string(), "/mnt/data".to_string()),
            ("Work".to_string(), "~/work".to_string()),
            ("Work absolute".to_string(), "/home/ada/work".to_string()),
        ];
        let places = favorite_places(&rows, Path::new("/home/ada"));
        assert_eq!(place_names(&places), vec!["Home", "Data", "Work"]);
        assert_eq!(places[0].at, at("/home/ada"));
        assert_eq!(places[1].at, at("/mnt/data"));
        assert_eq!(places[2].at, at("/home/ada/work"));
    }

    #[test]
    fn a_move_reorders_the_favorite_rows_after_the_fixed_rows() {
        let mut state = sidebar(&[("Work", "/work"), ("Notes", "/notes")]);
        assert!(move_favorite(&mut state, 0, 1));
        let names: Vec<String> = favorite_rows(&state)
            .into_iter()
            .map(|(name, _)| name)
            .collect();
        assert_eq!(names, vec!["Notes", "Work"]);
        assert_eq!(state.places[0].name, "Home");
        assert!(!move_favorite(&mut state, 0, 5));
    }
}
