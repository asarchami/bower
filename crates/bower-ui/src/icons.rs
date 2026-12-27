//! The icon of a row, as a glyph from the kit set.
//!
//! The theme holds a token name for a place and for a kind. This module turns
//! that token into a kit icon, so a row reads at a glance (R-58, design 7).

use bower_config::ViewMode;
use bower_shared::{Entry, IconId, Kind};

use crate::gpui_prelude::assets::IconName;

/// The icon of one place token (design section 7).
pub fn place_icon(icon: &IconId) -> IconName {
    match icon.as_str() {
        "home" => IconName::House,
        "desktop" => IconName::Monitor,
        "downloads" => IconName::Download,
        "documents" => IconName::FileText,
        "pictures" => IconName::Image,
        "videos" => IconName::Clapperboard,
        "music" => IconName::Music,
        "trash" => IconName::Trash,
        "mount" => IconName::HardDrive,
        "server" => IconName::Server,
        "eject" => IconName::Eject,
        "dir" => IconName::Folder,
        "file" => IconName::File,
        _ => IconName::Folder,
    }
}

/// The icon of the eject control of a device row (R-13).
pub fn eject_icon() -> IconName {
    IconName::Eject
}

/// The icon of the vertical split toolbar button (R-1).
pub fn split_vertical_icon() -> IconName {
    IconName::Columns2
}

/// The icon of the horizontal split toolbar button (R-1).
pub fn split_horizontal_icon() -> IconName {
    IconName::Rows2
}

/// The icon of the search toolbar button (R-1).
pub fn search_icon() -> IconName {
    IconName::Search
}

/// The icon of the view settings toolbar button (R-1).
pub fn view_settings_icon() -> IconName {
    IconName::SlidersHorizontal
}

/// The icon of one directory view mode (R-2).
pub fn view_mode_icon(mode: ViewMode) -> IconName {
    match mode {
        ViewMode::Icons => IconName::LayoutGrid,
        ViewMode::Details => IconName::LayoutList,
        ViewMode::Columns => IconName::Columns3,
    }
}

/// The icon of the new tab button (R-9).
pub fn new_tab_icon() -> IconName {
    IconName::Plus
}

/// The chevron of an active sort column (R-3).
///
/// A reversed sort takes the down chevron, and the normal sort takes the up
/// chevron.
pub fn sort_chevron_icon(reverse: bool) -> IconName {
    if reverse {
        IconName::ChevronDown
    } else {
        IconName::ChevronUp
    }
}

/// The chevron of a folder that opens a child column (R-4).
pub fn folder_chevron_icon() -> IconName {
    IconName::ChevronRight
}

/// The icon of one kind, with the suffix of a file (R-58).
///
/// A symlink with no target takes the broken icon, matching `kind_icon` (R-4).
pub fn entry_icon(entry: &Entry) -> IconName {
    match entry.kind {
        Kind::Dir => IconName::Folder,
        Kind::Symlink if entry.link_to.is_none() => IconName::FileX,
        Kind::Symlink => IconName::Link,
        Kind::Fifo | Kind::Socket | Kind::Char | Kind::Block => IconName::Cpu,
        Kind::File => suffix_icon(&suffix_of(entry)),
    }
}

/// The icon of one file name, with the suffix of the file (R-58).
pub fn file_name_icon(name: &str) -> IconName {
    suffix_icon(&suffix_of_name(name))
}

/// The icon of one file suffix (R-58).
fn suffix_icon(suffix: &str) -> IconName {
    match suffix {
        "rs" | "go" | "py" | "js" | "ts" | "tsx" | "jsx" | "c" | "h" | "cpp" | "hpp" | "sh"
        | "lua" | "toml" | "yaml" | "yml" | "json" | "xml" | "html" | "css" | "md" => {
            IconName::FileCode
        }
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" | "bmp" => IconName::FileImage,
        "mp3" | "flac" | "ogg" | "wav" | "m4a" => IconName::FileMusic,
        "mp4" | "mkv" | "webm" | "avi" | "mov" => IconName::Clapperboard,
        "zip" | "tar" | "gz" | "tgz" | "zst" | "tzst" | "xz" | "txz" | "bz2" | "tbz2" | "7z"
        | "rar" => IconName::FileArchive,
        "txt" | "log" | "conf" | "ini" => IconName::FileText,
        _ => IconName::File,
    }
}

/// The icon of one preview body icon token (R-58).
pub fn token_icon(icon: &IconId) -> IconName {
    match icon.as_str() {
        "dir" => IconName::Folder,
        "symlink" => IconName::Link,
        "broken" => IconName::FileX,
        "file" => IconName::File,
        other => place_icon(&IconId::new(other)),
    }
}

/// The lower-case suffix of one entry name.
fn suffix_of(entry: &Entry) -> String {
    suffix_of_name(&entry.name_lossy())
}

/// The lower-case suffix of one file name.
fn suffix_of_name(name: &str) -> String {
    match name.rsplit_once('.') {
        Some((stem, suffix)) if !stem.is_empty() => suffix.to_string(),
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str) -> Entry {
        Entry::file(name)
    }

    #[test]
    fn a_directory_and_a_file_take_their_icons() {
        let mut dir = entry("src");
        dir.kind = Kind::Dir;
        assert_eq!(entry_icon(&dir), IconName::Folder);
        assert_eq!(entry_icon(&entry("Cargo.toml")), IconName::FileCode);
        assert_eq!(entry_icon(&entry("shot.png")), IconName::FileImage);
        assert_eq!(entry_icon(&entry("song.flac")), IconName::FileMusic);
        assert_eq!(entry_icon(&entry("arc.tar")), IconName::FileArchive);
        assert_eq!(entry_icon(&entry("notes.txt")), IconName::FileText);
        assert_eq!(entry_icon(&entry("thing")), IconName::File);
    }

    #[test]
    fn a_place_token_takes_its_icon() {
        assert_eq!(place_icon(&IconId::new("home")), IconName::House);
        assert_eq!(place_icon(&IconId::new("videos")), IconName::Clapperboard);
        assert_eq!(place_icon(&IconId::new("music")), IconName::Music);
        assert_eq!(place_icon(&IconId::new("trash")), IconName::Trash);
        assert_eq!(place_icon(&IconId::new("mount")), IconName::HardDrive);
        assert_eq!(place_icon(&IconId::new("server")), IconName::Server);
        assert_eq!(place_icon(&IconId::new("eject")), IconName::Eject);
        assert_eq!(place_icon(&IconId::new("unknown")), IconName::Folder);
    }

    #[test]
    fn eject_icon_takes_the_eject_glyph() {
        assert_eq!(eject_icon(), IconName::Eject);
    }

    #[test]
    fn toolbar_icons_take_their_glyphs() {
        assert_eq!(split_vertical_icon(), IconName::Columns2);
        assert_eq!(split_horizontal_icon(), IconName::Rows2);
        assert_eq!(search_icon(), IconName::Search);
        assert_eq!(view_settings_icon(), IconName::SlidersHorizontal);
        assert_eq!(new_tab_icon(), IconName::Plus);
    }

    #[test]
    fn a_view_mode_takes_its_icon() {
        assert_eq!(view_mode_icon(ViewMode::Icons), IconName::LayoutGrid);
        assert_eq!(view_mode_icon(ViewMode::Details), IconName::LayoutList);
        assert_eq!(view_mode_icon(ViewMode::Columns), IconName::Columns3);
    }

    #[test]
    fn sort_and_folder_chevrons_point_the_expected_way() {
        assert_eq!(sort_chevron_icon(false), IconName::ChevronUp);
        assert_eq!(sort_chevron_icon(true), IconName::ChevronDown);
        assert_eq!(folder_chevron_icon(), IconName::ChevronRight);
    }

    #[test]
    fn a_file_name_takes_the_same_icon_as_the_entry() {
        for name in [
            "main.rs",
            "shot.png",
            "song.flac",
            "clip.mp4",
            "arc.tar",
            "notes.txt",
            "thing",
        ] {
            assert_eq!(file_name_icon(name), entry_icon(&entry(name)), "{name}");
        }
        assert_eq!(file_name_icon("notes.txt"), IconName::FileText);
        assert_eq!(file_name_icon("Cargo.toml"), IconName::FileCode);
    }

    #[test]
    fn a_broken_symlink_takes_the_broken_icon_and_a_live_symlink_takes_the_link() {
        let mut broken = entry("dangling");
        broken.kind = Kind::Symlink;
        assert_eq!(entry_icon(&broken), IconName::FileX);
        let mut live = entry("link");
        live.kind = Kind::Symlink;
        live.link_to = Some(bower_shared::Location::new_local("/tmp/target"));
        assert_eq!(entry_icon(&live), IconName::Link);
    }

    #[test]
    fn the_new_archive_suffixes_take_the_archive_icon() {
        for name in [
            "bundle.tar.zst",
            "bundle.tzst",
            "bundle.tar.xz",
            "bundle.txz",
            "bundle.tar.bz2",
            "bundle.tbz2",
            "bundle.7z",
        ] {
            assert_eq!(entry_icon(&entry(name)), IconName::FileArchive, "{name}");
        }
    }

    #[test]
    fn a_preview_token_takes_its_icon() {
        assert_eq!(token_icon(&IconId::new("dir")), IconName::Folder);
        assert_eq!(token_icon(&IconId::new("broken")), IconName::FileX);
        assert_eq!(token_icon(&IconId::new("file")), IconName::File);
    }
}
