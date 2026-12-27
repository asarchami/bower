//! The status bar: one line of fields from the cursor entry and the pane
//! (R-135, N-24, D-110).
//!
//! The bar reads one `StatusInfo` from memory. It makes no file system call,
//! and it takes no focus (R-135).

use std::time::SystemTime;

use bower_config::Theme;
use bower_core::state::StatusInfo;
use bower_shared::format::{size_label, stamp_label};
use bower_shared::{Kind, Location};

use crate::gpui_prelude::{Div, FontWeight, ParentElement, Styled, div, px};
use crate::layout_metrics::LayoutMetrics;
use crate::pane::trash_meta_label;
use crate::surface::{SectionId, resolve_section};

/// The text of a field that the entry does not hold (R-135).
pub const UNKNOWN: &str = "-";

/// The most characters that the name field keeps (R-135).
const NAME_CHARS: usize = 32;

/// The separator between two fields.
const SEPARATOR: &str = " · ";

#[derive(Clone, Debug, PartialEq, Eq)]
/// The fields of the bar (R-135, R-4, R-7).
pub struct StatusFields {
    /// The name of the cursor entry.
    pub name: String,
    /// The kind of the cursor entry.
    pub kind: String,
    /// The size of the cursor entry.
    pub size: String,
    /// The computed size of the cursor directory (R-126).
    pub folder_size: String,
    /// The mode of the cursor entry.
    pub mode: String,
    /// The change time of the cursor entry.
    pub changed: String,
    /// The marked count of the pane.
    pub marks: String,
    /// The item count of the pane.
    pub items: String,
    /// The path of the cursor entry.
    pub path: String,
    /// The symlink target or broken-symlink marker of the cursor entry (R-4).
    pub link: Option<String>,
    /// The Trash origin and deletion date of the cursor entry (R-9).
    pub trash: Option<String>,
    /// The free and total bytes of the pane file system (R-4).
    pub disk_space: Option<String>,
    /// The badge of a listing that stopped at its row cap (R-7).
    pub truncated: Option<String>,
}

impl StatusFields {
    /// The fields of a pane that holds no entry (R-135).
    ///
    /// The path is unknown, so the bar names no path. The counts are zero.
    pub fn empty() -> Self {
        Self {
            name: UNKNOWN.to_string(),
            kind: UNKNOWN.to_string(),
            size: UNKNOWN.to_string(),
            folder_size: UNKNOWN.to_string(),
            mode: UNKNOWN.to_string(),
            changed: UNKNOWN.to_string(),
            marks: marked_label(0),
            items: item_label(0),
            path: UNKNOWN.to_string(),
            link: None,
            trash: None,
            disk_space: None,
            truncated: None,
        }
    }

    /// The fields of one status value (R-135).
    ///
    /// A field that the value lacks reads `-`.
    pub fn new(info: &StatusInfo) -> Self {
        let trash = if info.trash_original.is_some() || info.trash_deleted_at.is_some() {
            Some((info.trash_original.clone(), info.trash_deleted_at))
        } else {
            None
        };
        Self::with_extras(info, info.link_to.clone(), trash)
    }

    /// The fields of one status value with symlink and Trash metadata (R-4, R-9).
    pub fn with_extras(
        info: &StatusInfo,
        link_to: Option<Location>,
        trash: Option<(Option<Location>, Option<SystemTime>)>,
    ) -> Self {
        let link = if info.kind == Kind::Symlink.label() {
            Some(match link_to.as_ref() {
                Some(target) => format!("-> {target}"),
                None => "(broken symlink)".to_string(),
            })
        } else {
            None
        };
        let trash = trash
            .and_then(|(original, deleted_at)| trash_meta_label(original.as_ref(), deleted_at));
        Self {
            name: short_name(&info.name),
            kind: info.kind.clone(),
            size: info.size.map_or_else(|| UNKNOWN.to_string(), size_label),
            folder_size: info
                .folder_size
                .map_or_else(|| UNKNOWN.to_string(), size_label),
            mode: info.mode.clone().unwrap_or_else(|| UNKNOWN.to_string()),
            changed: info
                .changed
                .map_or_else(|| UNKNOWN.to_string(), |at| stamp_label(Some(at))),
            marks: marked_label(info.marks),
            items: item_label(info.items),
            path: info.path.to_string(),
            link,
            trash,
            disk_space: disk_space_label(info.free_space, info.total_space),
            truncated: info.truncated.then(|| "truncated (100k+)".to_string()),
        }
    }

    /// The one text line of the bar, from the name to the path.
    ///
    /// The disk space and the truncation badge follow the path only when
    /// they are present (R-4, R-7).
    pub fn line(&self) -> String {
        let mut parts = vec![
            self.name.as_str(),
            self.kind.as_str(),
            self.size.as_str(),
            self.folder_size.as_str(),
            self.mode.as_str(),
            self.changed.as_str(),
            self.marks.as_str(),
            self.items.as_str(),
            self.path.as_str(),
        ];
        if let Some(link) = self.link.as_deref() {
            parts.push(link);
        }
        if let Some(trash) = self.trash.as_deref() {
            parts.push(trash);
        }
        if let Some(disk_space) = self.disk_space.as_deref() {
            parts.push(disk_space);
        }
        if let Some(truncated) = self.truncated.as_deref() {
            parts.push(truncated);
        }
        parts.join(SEPARATOR)
    }
}

/// The status bar view (R-135).
pub struct StatusView {
    /// The fields of the bar.
    pub fields: StatusFields,
}

impl StatusView {
    /// The bar of one status value (R-135).
    ///
    /// A `None` value draws the unknown path and the zero counts.
    pub fn new(info: Option<StatusInfo>) -> Self {
        Self {
            fields: info
                .as_ref()
                .map_or_else(StatusFields::empty, StatusFields::new),
        }
    }

    /// The bar of one status value with symlink and Trash metadata (R-4, R-9).
    pub fn with_extras(
        info: Option<StatusInfo>,
        link_to: Option<Location>,
        trash: Option<(Option<Location>, Option<SystemTime>)>,
    ) -> Self {
        Self {
            fields: match info {
                Some(info) => StatusFields::with_extras(&info, link_to, trash),
                None => StatusFields::empty(),
            },
        }
    }

    /// The bar of a pane that holds no entry (R-135).
    pub fn empty() -> Self {
        Self {
            fields: StatusFields::empty(),
        }
    }

    /// The one text line of the bar.
    pub fn text(&self) -> String {
        self.fields.line()
    }

    /// The bar element.
    ///
    /// The height argument stays in the shell call shape. The resolved status
    /// surface sets the row height and the visual style.
    pub fn element(&self, theme: &Theme, _height: f32) -> Div {
        let style = resolve_section(theme, SectionId::MainStatus);
        let metrics = LayoutMetrics::for_text_size(style.font.size);
        let role = metrics.status();
        let mut bar = div()
            .flex()
            .flex_row()
            .flex_shrink_0()
            .h(role.height)
            .w_full()
            .items_center()
            .px(role.padding_x)
            .rounded(style.radius)
            .bg(style.bg)
            .border_t(style.border.width)
            .border_color(style.border.color)
            .opacity(style.opacity)
            .shadow(style.shadow.boxes.clone())
            .text_size(px(style.font.size))
            .text_color(style.fg)
            .whitespace_nowrap()
            .text_ellipsis();
        if let Some(family) = &style.font.family {
            bar = bar.font_family(family.clone());
        }
        if let Some(weight) = style.font.weight {
            bar = bar.font_weight(FontWeight::from(weight));
        }
        bar.child(self.text())
    }
}

/// The disk space field of the bar (R-4).
///
/// A file system that reports only the free bytes shows those bytes alone.
fn disk_space_label(free_space: Option<u64>, total_space: Option<u64>) -> Option<String> {
    match (free_space, total_space) {
        (Some(free), Some(total)) => {
            Some(format!("{} / {} free", size_label(free), size_label(total)))
        }
        (Some(free), None) => Some(format!("{} free", size_label(free))),
        _ => None,
    }
}

/// Shorten a long name with `…` at the end (R-135).
fn short_name(name: &str) -> String {
    if name.chars().count() <= NAME_CHARS {
        return name.to_string();
    }
    let mut short: String = name.chars().take(NAME_CHARS - 1).collect();
    short.push('…');
    short
}

/// The mark count field.
fn marked_label(marks: usize) -> String {
    format!("{marks} marked")
}

/// The item count field.
fn item_label(items: usize) -> String {
    format!("{items} items")
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};
    use std::sync::Arc;
    use std::time::{Duration, SystemTime};

    use bower_config::defaults;
    use bower_core::{AppState, Pane, Tab};
    use bower_shared::{Entry, Kind, Listing, Location, PaneId, Perms, Scheme, TabId};

    use super::*;
    use crate::colour;
    use crate::gpui_prelude::Styled;

    fn theme_with(text: &str) -> Theme {
        Theme::from_text(Path::new("/tmp/theme-status.toml"), text).expect("the theme text parses")
    }

    fn shipped() -> Theme {
        theme_with(defaults::THEME_TEXT)
    }

    /// One tab with two entries. The cursor sits on the first one.
    fn state() -> AppState {
        let at = Location::new_local("/tmp/one");
        let mut alpha = Entry::file("alpha.txt");
        alpha.size = 1536;
        alpha.perms = Some(Perms::new(0o644));
        alpha.modified = Some(SystemTime::UNIX_EPOCH + Duration::from_secs(1_709_210_096));
        let mut beta = Entry::file("beta.txt");
        beta.size = 10;
        let listing = Listing {
            at,
            entries: Arc::from(vec![alpha, beta]),
            generation: 0,
            readable: true,
            truncated: false,
        };
        AppState::new(Tab::new(TabId(1), Pane::new(PaneId(1), listing)))
    }

    #[test]
    fn the_bar_names_the_eight_fields_of_the_cursor_entry() {
        let view = StatusView::new(state().status());
        assert_eq!(view.fields.name, "alpha.txt");
        assert_eq!(view.fields.kind, "file");
        assert_eq!(view.fields.size, "1.5 KiB");
        assert_eq!(view.fields.folder_size, UNKNOWN);
        assert_eq!(view.fields.mode, "rw-r--r--");
        assert_eq!(view.fields.changed, "2024-02-29 12:34");
        assert_eq!(view.fields.marks, "0 marked");
        assert_eq!(view.fields.items, "2 items");
        assert_eq!(view.fields.path, "/tmp/one");
        assert_eq!(view.text().split(SEPARATOR).count(), 9);
        assert!(view.text().contains("alpha.txt"));
    }

    #[test]
    fn the_bar_keeps_nine_fields_without_disk_space_or_truncated() {
        let view = StatusView::new(state().status());
        assert_eq!(view.fields.disk_space, None);
        assert_eq!(view.fields.truncated, None);
        assert_eq!(view.text().split(SEPARATOR).count(), 9);
    }

    #[test]
    fn the_bar_shows_free_and_total_disk_space() {
        let mut state = state();
        state.disk_space.insert(
            PaneId(1),
            bower_fs::DiskSpace {
                free: 1024 * 1024,
                total: 4 * 1024 * 1024,
            },
        );
        let view = StatusView::new(state.status());
        assert_eq!(
            view.fields.disk_space.as_deref(),
            Some("1.0 MiB / 4.0 MiB free")
        );
        assert_eq!(view.text().split(SEPARATOR).count(), 10);
        assert!(view.text().contains("1.0 MiB / 4.0 MiB free"));
    }

    #[test]
    fn the_bar_shows_free_space_when_the_total_is_absent() {
        let mut state = state();
        state.disk_space.insert(
            PaneId(1),
            bower_fs::DiskSpace {
                free: 2048,
                total: 0,
            },
        );
        let mut info = state
            .status()
            .unwrap_or_else(|| panic!("the pane holds a row"));
        info.total_space = None;
        let view = StatusView::new(Some(info));
        assert_eq!(view.fields.disk_space.as_deref(), Some("2.0 KiB free"));
        assert!(view.text().contains("2.0 KiB free"));
        assert!(!view.text().contains(" / "));
    }

    #[test]
    fn a_truncated_listing_shows_the_truncated_badge() {
        let at = Location::new_local("/tmp/one");
        let listing = Listing {
            at,
            entries: Arc::from(vec![Entry::file("alpha.txt")]),
            generation: 0,
            readable: true,
            truncated: true,
        };
        let state = AppState::new(Tab::new(TabId(1), Pane::new(PaneId(1), listing)));
        let view = StatusView::new(state.status());
        assert_eq!(view.fields.truncated.as_deref(), Some("truncated (100k+)"));
        assert_eq!(view.text().split(SEPARATOR).count(), 10);
        assert!(view.text().contains("truncated (100k+)"));
    }

    #[test]
    fn the_bar_shows_the_truncated_badge_after_the_disk_space() {
        let at = Location::new_local("/tmp/one");
        let listing = Listing {
            at,
            entries: Arc::from(vec![Entry::file("alpha.txt")]),
            generation: 0,
            readable: true,
            truncated: true,
        };
        let mut state = AppState::new(Tab::new(TabId(1), Pane::new(PaneId(1), listing)));
        state.disk_space.insert(
            PaneId(1),
            bower_fs::DiskSpace {
                free: 4096,
                total: 16384,
            },
        );
        let view = StatusView::new(state.status());
        assert_eq!(view.text().split(SEPARATOR).count(), 11);
        let text = view.text();
        let space_at = text
            .find("4.0 KiB / 16.0 KiB free")
            .unwrap_or_else(|| panic!("the disk space shows"));
        let trunc_at = text
            .find("truncated (100k+)")
            .unwrap_or_else(|| panic!("the badge shows"));
        assert!(space_at < trunc_at);
    }

    #[test]
    fn the_bar_shows_the_folder_size_of_the_cursor_directory() {
        let at = Location::new_local("/tmp/one");
        let mut folder = Entry::file("sub");
        folder.kind = bower_shared::Kind::Dir;
        let listing = Listing {
            at: at.clone(),
            entries: Arc::from(vec![folder]),
            generation: 0,
            readable: true,
            truncated: false,
        };
        let mut state = AppState::new(Tab::new(TabId(1), Pane::new(PaneId(1), listing)));
        assert_eq!(StatusView::new(state.status()).fields.folder_size, UNKNOWN);
        state.dir_sizes.insert(at.join("sub"), 2048);
        let view = StatusView::new(state.status());
        assert_eq!(view.fields.folder_size, "2.0 KiB");
        assert!(view.text().contains("2.0 KiB"));
    }

    #[test]
    fn an_empty_pane_shows_an_unknown_path_and_zero_counts() {
        let view = StatusView::empty();
        assert_eq!(view.fields.name, UNKNOWN);
        assert_eq!(view.fields.path, UNKNOWN);
        assert_eq!(view.fields.items, "0 items");
        assert_eq!(view.fields.marks, "0 marked");
        assert!(view.text().contains("0 items"));
        assert!(view.text().contains("0 marked"));
    }

    #[test]
    fn an_empty_pane_shows_the_pane_path_and_the_counts() {
        let at = Location::new_local("/tmp/empty");
        let listing = Listing::empty(at.clone(), 0);
        let mut state = AppState::new(Tab::new(TabId(1), Pane::new(PaneId(1), listing)));
        state.marks.insert(at.join("ghost"));
        let view = StatusView::new(state.status());
        assert_eq!(view.fields.name, UNKNOWN);
        assert_eq!(view.fields.kind, UNKNOWN);
        assert_eq!(view.fields.size, UNKNOWN);
        assert_eq!(view.fields.folder_size, UNKNOWN);
        assert_eq!(view.fields.mode, UNKNOWN);
        assert_eq!(view.fields.changed, UNKNOWN);
        assert_eq!(view.fields.path, "/tmp/empty");
        assert_eq!(view.fields.items, "0 items");
        assert_eq!(view.fields.marks, "1 marked");
        assert!(view.text().contains("/tmp/empty"));
    }

    #[test]
    fn a_missing_status_draws_the_empty_bar() {
        assert_eq!(StatusView::new(None).text(), StatusView::empty().text());
    }

    #[test]
    fn the_bar_reads_zero_marked_before_a_mark() {
        let view = StatusView::new(state().status());
        assert_eq!(view.fields.marks, "0 marked");
    }

    #[test]
    fn the_bar_follows_a_cursor_move() {
        let mut state = state();
        let before = StatusView::new(state.status()).text();
        assert!(state.press(PaneId(1), 1));
        let after = StatusView::new(state.status()).text();
        assert_ne!(before, after);
        assert!(after.contains("beta.txt"));
        assert!(!after.contains("alpha.txt"));
    }

    #[test]
    fn the_bar_follows_a_mark_change() {
        let mut state = state();
        assert_eq!(StatusView::new(state.status()).fields.marks, "0 marked");
        state.marks.toggle(Location::new_local("/tmp/one/beta.txt"));
        assert_eq!(StatusView::new(state.status()).fields.marks, "1 marked");
    }

    #[test]
    fn archive_status_row_names_the_archive_and_the_inner_path() {
        let at = Location::from_parts(
            Scheme::Archive {
                container: PathBuf::from("/tmp/a.zip"),
            },
            PathBuf::from("/inner/sub"),
        );
        let listing = Listing {
            at: at.clone(),
            entries: Arc::from(vec![Entry::file("alpha.txt")]),
            generation: 0,
            readable: true,
            truncated: false,
        };
        let state = AppState::new(Tab::new(TabId(1), Pane::new(PaneId(1), listing)));
        let view = StatusView::new(state.status());
        assert_eq!(view.fields.path, "archive:/tmp/a.zip:/inner/sub");
        assert!(view.text().contains("a.zip"));
        assert!(view.text().contains("/inner/sub"));
    }

    fn symlink_state(link_to: Option<Location>) -> AppState {
        let at = Location::new_local("/tmp/one");
        let mut link = Entry::file("link.txt");
        link.kind = Kind::Symlink;
        link.link_to = link_to;
        let listing = Listing {
            at,
            entries: Arc::from(vec![link]),
            generation: 0,
            readable: true,
            truncated: false,
        };
        AppState::new(Tab::new(TabId(1), Pane::new(PaneId(1), listing)))
    }

    #[test]
    fn the_bar_shows_a_symlink_target() {
        let target = Location::new_local("/tmp/target");
        let symlink = symlink_state(Some(target.clone()));
        let view = StatusView::with_extras(symlink.status(), Some(target), None);
        assert_eq!(view.fields.link.as_deref(), Some("-> /tmp/target"));
        assert!(view.text().contains("-> /tmp/target"));
        let plain = state();
        let ignored = StatusView::with_extras(
            plain.status(),
            Some(Location::new_local("/tmp/other")),
            None,
        );
        assert_eq!(ignored.fields.link, None);
    }

    #[test]
    fn the_bar_marks_a_broken_symlink() {
        let state = symlink_state(None);
        let view = StatusView::with_extras(state.status(), None, None);
        assert_eq!(view.fields.link.as_deref(), Some("(broken symlink)"));
        assert!(view.text().contains("(broken symlink)"));
    }

    #[test]
    fn the_bar_shows_trash_origin_and_deletion_date() {
        let state = state();
        let original = Location::new_local("/home/ada/alpha.txt");
        let deleted_at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_709_210_096);
        let view = StatusView::with_extras(
            state.status(),
            None,
            Some((Some(original), Some(deleted_at))),
        );
        assert_eq!(
            view.fields.trash.as_deref(),
            Some("from /home/ada/alpha.txt · deleted 2024-02-29 12:34")
        );
        assert!(
            view.text()
                .contains("from /home/ada/alpha.txt · deleted 2024-02-29 12:34")
        );
    }

    #[test]
    fn a_long_name_shortens_with_one_ellipsis() {
        let long = "a".repeat(40);
        let short = short_name(&long);
        assert_eq!(short.chars().count(), NAME_CHARS);
        assert!(short.ends_with('…'));
        assert_eq!(short_name("alpha.txt"), "alpha.txt");
    }

    #[test]
    fn the_bar_top_border_follows_the_theme_width() {
        let mut theme = Theme::from_text(Path::new("/tmp/theme.toml"), defaults::THEME_TEXT)
            .unwrap_or_else(|error| panic!("the shipped theme parses: {error}"));
        theme.metrics.border_width = Some(3.0);
        let mut element = StatusView::empty().element(&theme, 22.0);
        assert_eq!(element.style().border_widths.top, Some(px(3.0).into()));
    }
    #[test]
    fn the_default_status_bar_keeps_the_current_look_and_no_corner_radius() {
        let theme = shipped();
        let resolved = resolve_section(&theme, SectionId::MainStatus);
        let mut bar = StatusView::empty().element(&theme, 22.0);
        let style = bar.style();

        assert_eq!(style.size.height, Some(px(22.0).into()));
        assert_eq!(style.padding.left, Some(px(8.0).into()));
        assert_eq!(style.padding.right, Some(px(8.0).into()));
        assert_eq!(style.corner_radii.top_left, Some(px(0.0).into()));
        assert_eq!(style.corner_radii.top_right, Some(px(0.0).into()));
        assert_eq!(style.corner_radii.bottom_left, Some(px(0.0).into()));
        assert_eq!(style.corner_radii.bottom_right, Some(px(0.0).into()));
        assert_eq!(style.background, Some(resolved.bg.into()));
        assert_eq!(style.border_widths.top, Some(px(1.0).into()));
        assert_eq!(style.border_color, Some(resolved.border.color.into()));
        assert_eq!(style.text.font_size, Some(px(resolved.font.size).into()));
        assert_eq!(style.text.color, Some(resolved.fg.into()));
        assert_eq!(style.text.font_family, Some("monospace".into()));
        assert_eq!(style.text.font_weight, Some(FontWeight::from(400.0)));
    }

    #[test]
    fn a_status_section_override_reaches_the_bar() {
        let mut text = defaults::THEME_TEXT.to_string();
        text.push_str(
            "\n[main.status]\n\
             bg = \"#101112\"\n\
             fg = \"#202122\"\n\
             font_family = \"Iosevka\"\n\
             font_size = 15.0\n\
             font_weight = 500.0\n\
             border_color = \"#303132\"\n\
             border_width = 3.0\n\
             radius = 4.0\n\
             opacity = 0.8\n",
        );
        let theme = theme_with(&text);
        let mut bar = StatusView::empty().element(&theme, 22.0);
        let style = bar.style();

        assert_eq!(style.size.height, Some(px(22.0).into()));
        assert_eq!(style.padding.left, Some(px(8.0).into()));
        assert_eq!(style.padding.right, Some(px(8.0).into()));
        assert_eq!(style.corner_radii.top_left, Some(px(4.0).into()));
        assert_eq!(style.corner_radii.top_right, Some(px(4.0).into()));
        assert_eq!(style.corner_radii.bottom_left, Some(px(4.0).into()));
        assert_eq!(style.corner_radii.bottom_right, Some(px(4.0).into()));
        assert_eq!(style.background, Some(colour::hex("#101112").into()));
        assert_eq!(style.opacity, Some(0.8));
        assert_eq!(style.border_widths.top, Some(px(3.0).into()));
        assert_eq!(style.border_color, Some(colour::hex("#303132").into()));
        assert_eq!(style.text.font_size, Some(px(15.0).into()));
        assert_eq!(style.text.color, Some(colour::hex("#202122").into()));
        assert_eq!(style.text.font_family.as_deref(), Some("Iosevka"));
        assert_eq!(style.text.font_weight, Some(FontWeight::from(500.0)));
    }
}
