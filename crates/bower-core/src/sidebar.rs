//! The sidebar places: the fixed folders, the mount list, and the favorites
//! (R-6, design section 7).
//!
//! The caller reads `xdg-user-dir` and the storage mounts. This module maps
//! the values to rows, so `bower-core` touches no file system (design
//! section 2).

use bower_fs::Mount;
use bower_shared::{IconId, Location};

use crate::state::{Place, PlaceKind, SidebarState};

/// The folder paths that `xdg-user-dir` reports (design section 7).
///
/// A field is `None` when the tool names no folder. The caller reads the
/// paths and passes the values in.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FixedFolders {
    pub home: Option<Location>,
    pub desktop: Option<Location>,
    pub downloads: Option<Location>,
    pub documents: Option<Location>,
    pub pictures: Option<Location>,
    pub trash: Option<Location>,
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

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

    #[test]
    fn a_full_folder_set_builds_seven_rows_in_order() {
        let folders = full_folders();
        let mounts = vec![mount("data", "/mnt/data")];
        let places = fixed_places(&folders, &mounts, |_| true);
        let names: Vec<&str> = places.iter().map(|place| place.name.as_str()).collect();
        assert_eq!(
            names,
            vec![
                "Home",
                "Desktop",
                "Downloads",
                "Documents",
                "Pictures",
                "Trash",
                "data"
            ]
        );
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
        let names: Vec<&str> = places.iter().map(|place| place.name.as_str()).collect();
        assert_eq!(names, vec!["Home", "Downloads", "Documents", "Trash"]);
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
}
