//! The sidebar places: the fixed folders, the mount list, and the favorites
//! (R-6, design section 7).
//!
//! The caller reads `xdg-user-dir` and the storage mounts. This module maps
//! the values to rows, so `bower-core` touches no file system (design
//! section 2).

use std::path::{Path, PathBuf};

use bower_fs::Mount;
use bower_shared::{IconId, Location, Scheme, UNBOUND};

use crate::state::{Place, PlaceKind, SIDEBAR_FILE_ROWS, SidebarState};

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

/// The section rank of one place row. Fixed places are 0, saved servers
/// are 1, folder favorites are 2, and file favorites are 3.
fn section_rank(kind: PlaceKind) -> u8 {
    match kind {
        PlaceKind::Fixed => 0,
        PlaceKind::Server => 1,
        PlaceKind::Favorite => 2,
        PlaceKind::FavoriteFile | PlaceKind::FavoriteFilesMore => 3,
    }
}

/// The cursor target of one section step in a place list.
///
/// A positive step moves to the first row of the next section that holds a
/// row. A negative step moves to the first row of the previous section. A
/// missing section or a boundary gives `None`.
pub fn section_step(places: &[Place], cursor: usize, step: i32) -> Option<usize> {
    let current = section_rank(places.get(cursor)?.kind);
    let ranks: Vec<u8> = places
        .iter()
        .map(|place| section_rank(place.kind))
        .collect();
    let target = if step > 0 {
        ranks.iter().copied().filter(|rank| *rank > current).min()?
    } else if step < 0 {
        ranks.iter().copied().filter(|rank| *rank < current).max()?
    } else {
        return None;
    };
    ranks.iter().position(|rank| *rank == target)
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

/// One row per saved server destination, in saved order (R-4, D-3).
///
/// A saved server row stays unbound at the remote root. The active tab
/// resolves the remote home when it connects. A duplicate destination keeps
/// the first row.
pub fn server_places(destinations: &[String]) -> Vec<Place> {
    let mut places: Vec<Place> = Vec::new();
    for destination in destinations {
        let at = Location::parse_stored(&format!("ssh://{destination}"));
        if places.iter().any(|place| same_favorite(&place.at, &at)) {
            continue;
        }
        places.push(Place {
            name: destination.clone(),
            icon: IconId::new("server"),
            at,
            kind: PlaceKind::Server,
        });
    }
    places
}

/// Expand the stored file favorite rows into places (R-162).
///
/// A path that is `~` or starts with `~/` expands from `home`. Other paths
/// stay as given. The call reads no file system, so a missing path stays in
/// the list. A duplicate location drops after the first row. A stored SSH
/// row stays unbound.
pub fn favorite_file_places(rows: &[(String, String)], home: &Path) -> Vec<Place> {
    let mut places: Vec<Place> = Vec::new();
    for (name, path) in rows {
        let at = unbound_location(&favorite_location(path, home));
        if places.iter().any(|place| same_favorite(&place.at, &at)) {
            continue;
        }
        places.push(Place {
            name: name.clone(),
            icon: IconId::new("file"),
            at,
            kind: PlaceKind::FavoriteFile,
        });
    }
    places
}

/// Rebuild the visible file rows at the end of `places` (R-162, D-163).
///
/// The call removes the old file rows and the more row. It appends the first
/// `SIDEBAR_FILE_ROWS` file favorites. It adds one more row when the list is
/// longer.
pub fn sync_favorite_files(state: &mut SidebarState) {
    state.places.retain(|place| {
        !matches!(
            place.kind,
            PlaceKind::FavoriteFile | PlaceKind::FavoriteFilesMore
        )
    });
    let visible: Vec<Place> = state
        .favorite_files
        .iter()
        .take(SIDEBAR_FILE_ROWS)
        .cloned()
        .collect();
    state.places.extend(visible);
    let rest = state.favorite_files.len().saturating_sub(SIDEBAR_FILE_ROWS);
    if rest > 0 {
        state.places.push(Place {
            name: format!("… {rest} more"),
            icon: IconId::new("more"),
            at: Location::new_local(""),
            kind: PlaceKind::FavoriteFilesMore,
        });
    }
    state.clamp_cursor();
}

/// Set the full file favorite list and rebuild the visible sidebar rows.
pub fn set_favorite_files(state: &mut SidebarState, rows: &[(String, String)], home: &Path) {
    state.favorite_files = favorite_file_places(rows, home);
    sync_favorite_files(state);
}

/// The name and the path of each file favorite row, in list order.
pub fn favorite_file_rows(state: &SidebarState) -> Vec<(String, String)> {
    state
        .favorite_files
        .iter()
        .map(|place| (place.name.clone(), place.at.to_string()))
        .collect()
}

/// Add one file favorite at the end of the list (R-161).
///
/// A path that a file favorite row already holds gives `false`. The stored
/// row stays unbound.
pub fn add_favorite_file(state: &mut SidebarState, name: &str, at: &Location) -> bool {
    let at = unbound_location(at);
    if state
        .favorite_files
        .iter()
        .any(|place| same_favorite(&place.at, &at))
    {
        return false;
    }
    state.favorite_files.push(Place {
        name: name.to_string(),
        icon: IconId::new("file"),
        at,
        kind: PlaceKind::FavoriteFile,
    });
    sync_favorite_files(state);
    true
}

/// Drop the file favorite row at `index` and give it (R-166).
///
/// A missing index gives `None`.
pub fn remove_favorite_file(state: &mut SidebarState, index: usize) -> Option<Place> {
    if index >= state.favorite_files.len() {
        return None;
    }
    let place = state.favorite_files.remove(index);
    sync_favorite_files(state);
    Some(place)
}

/// Give the file favorite row at `index` a new name (R-166).
///
/// A missing index gives `false`.
pub fn rename_favorite_file(state: &mut SidebarState, index: usize, name: &str) -> bool {
    let Some(place) = state.favorite_files.get_mut(index) else {
        return false;
    };
    place.name = name.to_string();
    sync_favorite_files(state);
    true
}

/// Move the file favorite row at `from` to the place `to` (R-166).
///
/// A missing index gives `false`.
pub fn move_favorite_file(state: &mut SidebarState, from: usize, to: usize) -> bool {
    let len = state.favorite_files.len();
    if from >= len || to >= len {
        return false;
    }
    if from != to {
        let row = state.favorite_files.remove(from);
        state.favorite_files.insert(to, row);
    }
    sync_favorite_files(state);
    true
}

/// Replace the fixed rows and the mount rows, and keep the server, favorite,
/// and file favorite rows.
///
/// Saved servers follow the fixed rows and the favorites follow the servers.
/// The file favorite rows rebuild after the favorites, so they survive a
/// mount refresh. The call clamps the cursor (design section 7).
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
            .filter(|place| place.kind == PlaceKind::Server)
            .cloned(),
    );
    places.extend(
        state
            .places
            .iter()
            .filter(|place| place.kind == PlaceKind::Favorite)
            .cloned(),
    );
    state.places = places;
    sync_favorite_files(state);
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
/// stay as given. An `ssh://<destination><path>` row gives an unbound SSH
/// location. The call reads no file system, so a missing path stays in the
/// list. A duplicate location drops after the first row (D-148).
pub fn favorite_places(rows: &[(String, String)], home: &Path) -> Vec<Place> {
    let mut places: Vec<Place> = Vec::new();
    for (name, path) in rows {
        let at = unbound_location(&favorite_location(path, home));
        if places.iter().any(|place| same_favorite(&place.at, &at)) {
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
    if path.starts_with("ssh://") {
        return Location::parse_stored(path);
    }
    if path == "~" {
        return Location::new_local(home);
    }
    if let Some(rest) = path.strip_prefix("~/") {
        return Location::new_local(home.join(rest));
    }
    Location::new_local(path)
}

/// Drop the live SSH session id from one location for storage (D-3, D-12).
fn unbound_location(at: &Location) -> Location {
    match &at.scheme {
        Scheme::Ssh { destination, .. } => Location::from_parts(
            Scheme::Ssh {
                destination: destination.clone(),
                session: UNBOUND,
            },
            at.path.clone(),
        ),
        Scheme::Local | Scheme::Archive { .. } => at.clone(),
    }
}

/// True when two locations hold the same canonical destination and path.
fn same_favorite(left: &Location, right: &Location) -> bool {
    match (&left.scheme, &right.scheme) {
        (
            Scheme::Ssh {
                destination: left_destination,
                ..
            },
            Scheme::Ssh {
                destination: right_destination,
                ..
            },
        ) => left_destination == right_destination && left.path == right.path,
        _ => left == right,
    }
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
/// The stored row stays unbound.
pub fn add_favorite(state: &mut SidebarState, name: &str, at: &Location) -> bool {
    let at = unbound_location(at);
    let known = state
        .places
        .iter()
        .any(|place| place.kind == PlaceKind::Favorite && same_favorite(&place.at, &at));
    if known {
        return false;
    }
    let insert_at = state
        .places
        .iter()
        .position(|place| {
            matches!(
                place.kind,
                PlaceKind::FavoriteFile | PlaceKind::FavoriteFilesMore
            )
        })
        .unwrap_or(state.places.len());
    state.places.insert(
        insert_at,
        Place {
            name: name.to_string(),
            icon: IconId::new("dir"),
            at,
            kind: PlaceKind::Favorite,
        },
    );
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
    fn load_into_keeps_the_favorite_files_and_the_more_row() {
        let mut state = sidebar(&[("Work", "/work")]);
        for index in 0..6 {
            assert!(add_favorite_file(
                &mut state,
                &format!("file{index}.txt"),
                &at(&format!("/home/ada/file{index}.txt"))
            ));
        }
        state.cursor = 99;
        load_into(
            &mut state,
            &full_folders(),
            &[mount("data", "/mnt/data")],
            |_| true,
        );
        assert_eq!(
            place_names(&state.places),
            vec![
                "Home",
                "Desktop",
                "Downloads",
                "Documents",
                "Pictures",
                "Trash",
                "data",
                "Work",
                "file0.txt",
                "file1.txt",
                "file2.txt",
                "file3.txt",
                "file4.txt",
                "… 1 more"
            ]
        );
        assert_eq!(state.places[8].kind, PlaceKind::FavoriteFile);
        assert_eq!(state.places[12].kind, PlaceKind::FavoriteFile);
        assert_eq!(state.places[13].kind, PlaceKind::FavoriteFilesMore);
        assert_eq!(state.cursor, 13);
        assert_eq!(state.favorite_files.len(), 6);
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
            favorite_files: Vec::new(),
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
            favorite_files: Vec::new(),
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

    /// One list of `count` file favorite rows.
    fn file_rows(count: usize) -> Vec<(String, String)> {
        (0..count)
            .map(|index| {
                (
                    format!("file{index}.txt"),
                    format!("/home/ada/file{index}.txt"),
                )
            })
            .collect()
    }

    /// The names of the visible file rows and the more row.
    fn tail_names(state: &SidebarState) -> Vec<String> {
        state
            .places
            .iter()
            .filter(|place| {
                matches!(
                    place.kind,
                    PlaceKind::FavoriteFile | PlaceKind::FavoriteFilesMore
                )
            })
            .map(|place| place.name.clone())
            .collect()
    }

    #[test]
    fn favorite_file_places_expands_tilde_and_dedupes_by_location() {
        let rows = vec![
            ("Notes".to_string(), "~/notes.txt".to_string()),
            (
                "Notes absolute".to_string(),
                "/home/ada/notes.txt".to_string(),
            ),
            ("Home".to_string(), "~".to_string()),
            ("Data".to_string(), "/mnt/data.bin".to_string()),
            ("Work".to_string(), "~/work/todo.md".to_string()),
            (
                "Work absolute".to_string(),
                "/home/ada/work/todo.md".to_string(),
            ),
        ];
        let places = favorite_file_places(&rows, Path::new("/home/ada"));
        assert_eq!(place_names(&places), vec!["Notes", "Home", "Data", "Work"]);
        assert_eq!(places[0].at, at("/home/ada/notes.txt"));
        assert_eq!(places[1].at, at("/home/ada"));
        assert_eq!(places[2].at, at("/mnt/data.bin"));
        assert_eq!(places[3].at, at("/home/ada/work/todo.md"));
        assert!(
            places
                .iter()
                .all(|place| place.kind == PlaceKind::FavoriteFile)
        );
        assert!(places.iter().all(|place| place.icon == IconId::new("file")));
    }

    #[test]
    fn favorite_file_places_keeps_a_missing_path() {
        let rows = vec![
            ("Gone".to_string(), "/home/ada/gone.txt".to_string()),
            ("Missing home".to_string(), "~/missing.txt".to_string()),
        ];
        let places = favorite_file_places(&rows, Path::new("/home/ada"));
        assert_eq!(place_names(&places), vec!["Gone", "Missing home"]);
        assert_eq!(places[0].at, at("/home/ada/gone.txt"));
        assert_eq!(places[1].at, at("/home/ada/missing.txt"));
    }

    #[test]
    fn set_favorite_files_shows_five_rows_with_no_more_row() {
        let mut state = sidebar(&[("Work", "/work")]);
        set_favorite_files(&mut state, &file_rows(5), Path::new("/home/ada"));
        assert_eq!(state.places.len(), 7);
        assert_eq!(
            place_names(&state.places),
            vec![
                "Home",
                "Work",
                "file0.txt",
                "file1.txt",
                "file2.txt",
                "file3.txt",
                "file4.txt"
            ]
        );
        assert!(
            state.places[2..]
                .iter()
                .all(|place| place.kind == PlaceKind::FavoriteFile)
        );
        assert!(
            state.places[2..]
                .iter()
                .all(|place| place.icon == IconId::new("file"))
        );
        assert_eq!(favorite_file_rows(&state), file_rows(5));
    }

    #[test]
    fn set_favorite_files_shows_five_rows_and_a_more_row_for_six() {
        let mut state = sidebar(&[("Work", "/work")]);
        set_favorite_files(&mut state, &file_rows(6), Path::new("/home/ada"));
        assert_eq!(state.places.len(), 8);
        assert_eq!(
            tail_names(&state),
            vec![
                "file0.txt",
                "file1.txt",
                "file2.txt",
                "file3.txt",
                "file4.txt",
                "… 1 more"
            ]
        );
        let more = state.places.last().expect("the more row");
        assert_eq!(more.kind, PlaceKind::FavoriteFilesMore);
        assert_eq!(more.icon, IconId::new("more"));
        assert_eq!(more.at, Location::new_local(""));
        assert_eq!(state.favorite_files.len(), 6);
        assert_eq!(favorite_file_rows(&state), file_rows(6));
    }

    #[test]
    fn set_favorite_files_names_the_count_past_five_in_the_more_row() {
        let mut state = sidebar(&[]);
        set_favorite_files(&mut state, &file_rows(8), Path::new("/home/ada"));
        let more = state.places.last().expect("the more row");
        assert_eq!(more.name, "… 3 more");
    }

    #[test]
    fn sync_favorite_files_replaces_the_old_file_rows_and_keeps_folders() {
        let mut state = sidebar(&[("Work", "/work")]);
        set_favorite_files(&mut state, &file_rows(2), Path::new("/home/ada"));
        state.favorite_files.pop();
        sync_favorite_files(&mut state);
        assert_eq!(
            place_names(&state.places),
            vec!["Home", "Work", "file0.txt"]
        );
        assert_eq!(state.places.len(), 3);
    }

    #[test]
    fn add_favorite_file_appends_one_row_and_rejects_a_duplicate() {
        let mut state = sidebar(&[("Work", "/work")]);
        assert!(add_favorite_file(
            &mut state,
            "Notes",
            &at("/home/ada/notes.txt")
        ));
        assert!(!add_favorite_file(
            &mut state,
            "Again",
            &at("/home/ada/notes.txt")
        ));
        assert_eq!(
            favorite_file_rows(&state),
            vec![("Notes".to_string(), "/home/ada/notes.txt".to_string())]
        );
        assert_eq!(state.places[2].name, "Notes");
        assert_eq!(state.places[2].kind, PlaceKind::FavoriteFile);
    }

    #[test]
    fn add_favorite_file_adds_a_more_row_after_the_fifth_row() {
        let mut state = sidebar(&[]);
        for index in 0..6 {
            assert!(add_favorite_file(
                &mut state,
                &format!("file{index}.txt"),
                &at(&format!("/home/ada/file{index}.txt"))
            ));
        }
        assert_eq!(state.places.len(), 7);
        assert_eq!(
            state.places.last().map(|place| place.name.as_str()),
            Some("… 1 more")
        );
    }

    #[test]
    fn remove_favorite_file_drops_the_row_and_rebuilds_the_more_row() {
        let mut state = sidebar(&[]);
        set_favorite_files(&mut state, &file_rows(6), Path::new("/home/ada"));
        let dropped = remove_favorite_file(&mut state, 0).expect("the first file row");
        assert_eq!(dropped.name, "file0.txt");
        assert_eq!(state.favorite_files.len(), 5);
        assert_eq!(
            tail_names(&state),
            vec![
                "file1.txt",
                "file2.txt",
                "file3.txt",
                "file4.txt",
                "file5.txt"
            ]
        );
        assert!(remove_favorite_file(&mut state, 5).is_none());
    }

    #[test]
    fn rename_favorite_file_changes_the_list_and_visible_row() {
        let mut state = sidebar(&[]);
        set_favorite_files(&mut state, &file_rows(2), Path::new("/home/ada"));
        assert!(rename_favorite_file(&mut state, 1, "Notes"));
        assert_eq!(state.favorite_files[1].name, "Notes");
        assert_eq!(state.places[2].name, "Notes");
        assert!(!rename_favorite_file(&mut state, 2, "Missing"));
    }

    #[test]
    fn move_favorite_file_reorders_the_list_and_visible_rows() {
        let mut state = sidebar(&[]);
        set_favorite_files(&mut state, &file_rows(6), Path::new("/home/ada"));
        assert!(move_favorite_file(&mut state, 4, 5));
        let names: Vec<String> = state
            .favorite_files
            .iter()
            .map(|place| place.name.clone())
            .collect();
        assert_eq!(
            names,
            vec![
                "file0.txt",
                "file1.txt",
                "file2.txt",
                "file3.txt",
                "file5.txt",
                "file4.txt"
            ]
        );
        assert_eq!(
            tail_names(&state),
            vec![
                "file0.txt",
                "file1.txt",
                "file2.txt",
                "file3.txt",
                "file5.txt",
                "… 1 more"
            ]
        );
        assert!(!move_favorite_file(&mut state, 0, 6));
    }
    #[test]
    fn section_step_jumps_between_fixed_favorites_and_file_favorites() {
        let places = vec![
            Place {
                name: "Home".to_string(),
                icon: IconId::new("home"),
                at: at("/home/ada"),
                kind: PlaceKind::Fixed,
            },
            Place {
                name: "Work".to_string(),
                icon: IconId::new("dir"),
                at: at("/work"),
                kind: PlaceKind::Favorite,
            },
            Place {
                name: "Notes".to_string(),
                icon: IconId::new("file"),
                at: at("/home/ada/notes.txt"),
                kind: PlaceKind::FavoriteFile,
            },
        ];
        assert_eq!(section_step(&places, 0, 1), Some(1));
        assert_eq!(section_step(&places, 1, 1), Some(2));
        assert_eq!(section_step(&places, 2, 1), None);
        assert_eq!(section_step(&places, 2, -1), Some(1));
        assert_eq!(section_step(&places, 1, -1), Some(0));
        assert_eq!(section_step(&places, 0, -1), None);
        assert_eq!(section_step(&places, 0, 0), None);
    }

    fn ssh_path(text: &str) -> Location {
        Location::parse_stored(text)
    }

    fn session_of(at: &Location) -> Option<SessionView> {
        match &at.scheme {
            Scheme::Ssh {
                destination,
                session,
            } => Some((destination.clone(), *session)),
            _ => None,
        }
    }

    type SessionView = (String, bower_shared::SshSession);

    #[test]
    fn ssh_sidebar_server_rows_keep_cursor_and_section_order_before_favorites() {
        let server = Place {
            name: "box".to_string(),
            icon: IconId::new("server"),
            at: ssh_path("ssh://box"),
            kind: PlaceKind::Server,
        };
        let places = vec![
            fixed_row("Home", "home", at("/home/ada")),
            server.clone(),
            favorite("Work", "/work"),
            Place {
                name: "Notes".to_string(),
                icon: IconId::new("file"),
                at: at("/home/ada/notes.txt"),
                kind: PlaceKind::FavoriteFile,
            },
        ];
        assert_eq!(section_step(&places, 0, 1), Some(1));
        assert_eq!(section_step(&places, 1, 1), Some(2));
        assert_eq!(section_step(&places, 2, 1), Some(3));
        assert_eq!(section_step(&places, 3, 1), None);
        assert_eq!(section_step(&places, 3, -1), Some(2));
        assert_eq!(section_step(&places, 2, -1), Some(1));
        assert_eq!(section_step(&places, 1, -1), Some(0));
        assert_eq!(section_step(&places, 0, -1), None);

        let servers =
            server_places(&["box".to_string(), "box".to_string(), "ada@host".to_string()]);
        assert_eq!(place_names(&servers), vec!["box", "ada@host"]);
        assert!(servers.iter().all(|place| place.kind == PlaceKind::Server));
        assert_eq!(servers[0].at, ssh_path("ssh://box"));
        assert_eq!(
            session_of(&servers[0].at),
            Some(("box".to_string(), UNBOUND))
        );

        let mut state = SidebarState {
            places: vec![
                fixed_row("Old", "home", at("/old")),
                server.clone(),
                favorite("Work", "/work"),
            ],
            cursor: 99,
            collapsed: false,
            favorite_files: Vec::new(),
        };
        load_into(&mut state, &full_folders(), &[], |_| true);
        assert_eq!(state.places.len(), 8);
        assert_eq!(state.places[6], server);
        assert_eq!(state.places[6].kind, PlaceKind::Server);
        assert_eq!(state.places[7].kind, PlaceKind::Favorite);
        assert_eq!(state.places[7].name, "Work");
        assert_eq!(state.cursor, 7);
    }

    #[test]
    fn ssh_sidebar_favorites_dedupe_by_canonical_destination_and_path() {
        let folders = vec![
            ("Work".to_string(), "ssh://box/home/ada".to_string()),
            ("Again".to_string(), "ssh://box/home/./ada".to_string()),
            ("Other".to_string(), "ssh://host/home/ada".to_string()),
            ("Home".to_string(), "~".to_string()),
            ("Home abs".to_string(), "/home/ada".to_string()),
        ];
        let places = favorite_places(&folders, Path::new("/home/ada"));
        assert_eq!(place_names(&places), vec!["Work", "Other", "Home"]);
        assert!(places.iter().all(|place| place.kind == PlaceKind::Favorite));
        assert_eq!(
            session_of(&places[0].at),
            Some(("box".to_string(), UNBOUND))
        );
        assert_eq!(
            session_of(&places[1].at),
            Some(("host".to_string(), UNBOUND))
        );
        assert_eq!(places[2].at, at("/home/ada"));
        let rows = favorite_rows(&SidebarState {
            places: places.clone(),
            ..Default::default()
        });
        assert_eq!(
            rows,
            vec![
                ("Work".to_string(), "ssh://box/home/ada".to_string()),
                ("Other".to_string(), "ssh://host/home/ada".to_string()),
                ("Home".to_string(), "/home/ada".to_string()),
            ]
        );

        let files = vec![
            (
                "Notes".to_string(),
                "ssh://box/home/ada/notes.txt".to_string(),
            ),
            (
                "Dup".to_string(),
                "ssh://box/home/ada/./notes.txt".to_string(),
            ),
            (
                "Other".to_string(),
                "ssh://host/home/ada/notes.txt".to_string(),
            ),
            ("Local".to_string(), "~/notes.txt".to_string()),
            ("Local abs".to_string(), "/home/ada/notes.txt".to_string()),
        ];
        let places = favorite_file_places(&files, Path::new("/home/ada"));
        assert_eq!(place_names(&places), vec!["Notes", "Other", "Local"]);
        assert!(
            places
                .iter()
                .all(|place| place.kind == PlaceKind::FavoriteFile)
        );
        assert_eq!(
            session_of(&places[0].at),
            Some(("box".to_string(), UNBOUND))
        );
        assert_eq!(places[2].at, at("/home/ada/notes.txt"));
    }

    #[test]
    fn ssh_sidebar_add_keeps_stored_remote_rows_unbound_and_dedupes_canonical() {
        let mut state = SidebarState::default();
        let live_folder = Location::from_parts(
            Scheme::Ssh {
                destination: "box".to_string(),
                session: bower_shared::SshSession(7),
            },
            PathBuf::from("/home/ada"),
        );
        assert!(add_favorite(&mut state, "Work", &live_folder));
        let other_session = Location::from_parts(
            Scheme::Ssh {
                destination: "box".to_string(),
                session: bower_shared::SshSession(9),
            },
            PathBuf::from("/home/ada"),
        );
        assert!(!add_favorite(&mut state, "Again", &other_session));
        assert_eq!(state.places.len(), 1);
        assert_eq!(
            session_of(&state.places[0].at),
            Some(("box".to_string(), UNBOUND))
        );

        let live_file = Location::from_parts(
            Scheme::Ssh {
                destination: "box".to_string(),
                session: bower_shared::SshSession(7),
            },
            PathBuf::from("/home/ada/notes.txt"),
        );
        assert!(add_favorite_file(&mut state, "Notes", &live_file));
        let file_other_session = Location::from_parts(
            Scheme::Ssh {
                destination: "box".to_string(),
                session: bower_shared::SshSession(10),
            },
            PathBuf::from("/home/ada/notes.txt"),
        );
        assert!(!add_favorite_file(&mut state, "Again", &file_other_session));
        assert_eq!(state.favorite_files.len(), 1);
        assert_eq!(
            session_of(&state.favorite_files[0].at),
            Some(("box".to_string(), UNBOUND))
        );
    }
}
