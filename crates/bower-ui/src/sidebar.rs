//! The sidebar view: the place rows, the focus mark, and the drop target
//! (R-8, R-61, R-64, design sections 7 and 17).
//!
//! The view reads one `SidebarState`. A click names the place of a row, and a
//! drop on a row builds a copy or a move target (D-18).

use bower_config::Theme;
use bower_core::{PlaceKind, SidebarState};
use bower_shared::{IconId, Location, Scheme};

use crate::colour::token;
// An explicit list, because the prelude glob also brings gpui's `test` name.
use crate::gpui_prelude::{
    AnyElement, Context, Div, FontWeight, InteractiveElement, IntoElement, ParentElement, Render,
    StatefulInteractiveElement, Styled, TestSupportExt, Window, div, px,
};
use crate::surface::{self, ResolvedSurface};

/// The badge text of one remote favorite or saved server row (R-11, R-14).
pub const SSH_BADGE: &str = "SSH";

#[derive(Clone, Debug, PartialEq)]
/// One drawn row of the sidebar.
pub struct SidebarRow {
    /// The index of the place in the sidebar.
    pub index: usize,
    /// The name of the place.
    pub name: String,
    /// The icon of the place.
    pub icon: IconId,
    /// True when the place is a favorite.
    pub favorite: bool,
    /// True when the place is a file favorite.
    pub file_favorite: bool,
    /// True when the row is a remote favorite or a saved server (R-11).
    pub remote: bool,
    /// The location of the place.
    pub at: Location,
}

#[derive(Clone, Debug, PartialEq)]
/// The place that takes the entries of one drop (R-61, D-18).
///
/// A plain drop copies, and a `Shift` drop moves.
pub struct DropTarget {
    /// The directory that takes the entries.
    pub at: Location,
    /// True for a copy, and false for a move.
    pub copy: bool,
}

/// The sidebar view of the window.
pub struct SidebarView {
    /// The sidebar state of the app.
    pub state: SidebarState,
    /// True when the sidebar holds the app focus.
    pub focused: bool,
    /// The row under a drag, when a drag marks one.
    pub highlight: Option<usize>,
    /// The heading anchor row under a favorite drag (R-224).
    pub heading_highlight: Option<usize>,
    /// The row under the pointer, when the sidebar draws a hover (D-57).
    pub hover: Option<usize>,
    /// The theme of the window.
    pub theme: Theme,
}

impl SidebarView {
    /// Build the sidebar view from one state, focus flag, and theme.
    pub fn new(state: SidebarState, focused: bool, theme: Theme) -> Self {
        Self {
            state,
            focused,
            highlight: None,
            heading_highlight: None,
            hover: None,
            theme,
        }
    }

    /// One row for each place, in draw order (design section 7).
    pub fn rows(&self) -> Vec<SidebarRow> {
        self.state
            .places
            .iter()
            .enumerate()
            .map(|(index, place)| SidebarRow {
                index,
                name: place.name.clone(),
                icon: place.icon.clone(),
                favorite: matches!(place.kind, PlaceKind::Favorite | PlaceKind::FavoriteFile),
                file_favorite: place.kind == PlaceKind::FavoriteFile,
                remote: matches!(place.at.scheme, Scheme::Ssh { .. }),
                at: place.at.clone(),
            })
            .collect()
    }

    /// The place of the row at `index`, for a click on it (R-8).
    ///
    /// A missing index gives `None`.
    pub fn click(&self, index: usize) -> Option<Location> {
        self.state.places.get(index).map(|place| place.at.clone())
    }

    /// Mark the row under the pointer during a drag (R-64).
    pub fn drag_over(&mut self, index: usize) {
        self.highlight = Some(index);
    }

    /// Treat one heading as the drop target under the pointer (R-224).
    pub fn drag_over_heading(&mut self, anchor: usize) {
        self.heading_highlight = Some(anchor);
    }

    /// Drop the mark when the pointer leaves the rows (R-65).
    pub fn drag_leave(&mut self) {
        self.highlight = None;
        self.heading_highlight = None;
    }

    /// The target of a drop on the row at `index` (R-61, R-64).
    ///
    /// A row that does not hold a directory of this backend gives `None`.
    /// A plain drop copies, and a `Shift` drop moves (D-18).
    pub fn drop_on(&self, index: usize, shift: bool) -> Option<DropTarget> {
        let place = self.state.places.get(index)?;
        if matches!(
            place.kind,
            PlaceKind::FavoriteFile | PlaceKind::FavoriteFilesMore
        ) {
            return None;
        }
        if place.at.scheme != Scheme::Local {
            return None;
        }
        Some(DropTarget {
            at: place.at.clone(),
            copy: !shift,
        })
    }

    /// The one-character glyph of a place token.
    ///
    /// The glyph carries the place at a glance, and the row name follows it.
    pub fn place_glyph(icon: &IconId) -> &'static str {
        match icon.as_str() {
            "home" => "~",
            "desktop" => "▣",
            "downloads" => "↓",
            "documents" => "▤",
            "pictures" => "▦",
            "trash" => "⌫",
            "mount" => "⏏",
            "dir" => "▸",
            "file" => "•",
            "more" => "…",
            _ => "·",
        }
    }

    /// The glyph of one row. A file favorite takes the same icon as the main
    /// pane row for its file name (R-58, R-162).
    pub fn row_icon(&self, row: &SidebarRow) -> crate::gpui_prelude::assets::IconName {
        if row.file_favorite {
            let name = row
                .at
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| row.name.clone());
            crate::icons::file_name_icon(&name)
        } else {
            crate::icons::place_icon(&row.icon)
        }
    }

    /// The heading rows before the favorite blocks (R-4, R-7, R-162).
    ///
    /// The saved server rows hold their own SSH section before the favorites
    /// (design section 7). The folder favorites follow it, and the file
    /// favorites follow the folder favorites. Each block with a row holds one
    /// heading.
    pub fn headings(&self) -> Vec<(usize, &'static str)> {
        let rows = self.rows();
        let mut headings = Vec::new();
        if let Some((index, _)) = self
            .state
            .places
            .iter()
            .enumerate()
            .find(|(_, place)| place.kind == PlaceKind::Server)
        {
            headings.push((index, "SSH"));
        }
        if let Some(row) = rows.iter().find(|row| row.favorite && !row.file_favorite) {
            headings.push((row.index, "★ Favorites"));
        }
        if let Some(row) = rows.iter().find(|row| row.file_favorite) {
            headings.push((row.index, "★ Favorite files"));
        }
        if !rows.iter().any(|row| row.favorite) {
            headings.push((rows.len(), "★ Favorites"));
        }
        headings
    }

    /// The icon element of one row.
    fn icon_element(&self, style: &ResolvedSurface, row: &SidebarRow) -> Div {
        let class = row.icon.as_str();
        let colour = style
            .icon
            .get(class)
            .copied()
            .unwrap_or_else(|| token(&self.theme, "icon", class));
        div()
            .flex_shrink_0()
            .w(style.shape.icon_width)
            .text_color(colour)
            .child(self.row_icon(row))
    }

    /// Apply the body font of one resolved surface to an element.
    fn body_font(element: Div, style: &ResolvedSurface) -> Div {
        let mut element = element.text_size(px(style.font.size)).text_color(style.fg);
        if let Some(family) = &style.font.family {
            element = element.font_family(family.clone());
        }
        if let Some(weight) = style.font.weight {
            element = element.font_weight(FontWeight(weight));
        }
        element
    }

    /// The column of rows, with no mouse binding.
    ///
    /// The row at the cursor reads `row/cursor_bg` and an accent bar when the
    /// sidebar holds the focus (R-13). The row under a drag reads
    /// `row/marked_bg` (R-64).
    pub fn element(&self) -> Div {
        self.element_with(
            |_, row| row.into_any_element(),
            |_, heading| heading.into_any_element(),
        )
    }

    /// The column of rows, with one hook on each row (R-8, R-72, D-47).
    ///
    /// `on_row` takes the row index and the drawn row, and `on_heading` takes
    /// the heading anchor row and the drawn heading. The root attaches pointer
    /// listeners there, so this module names no view of the window.
    pub fn element_with(
        &self,
        mut on_row: impl FnMut(usize, Div) -> AnyElement,
        mut on_heading: impl FnMut(usize, Div) -> AnyElement,
    ) -> Div {
        let style = surface::resolve(&self.theme, "sidebar");
        let headings = self.headings();
        let transparent = token(&self.theme, "palette", "transparent");
        let mut column = Self::body_font(
            div()
                .flex()
                .flex_col()
                .gap(style.shape.gap)
                .w_full()
                .h_full()
                .min_w(style.shape.min_width)
                .overflow_hidden()
                .px(style.shape.padding_x)
                .py(style.shape.padding_y)
                .bg(style.bg)
                .opacity(style.opacity)
                .shadow(style.shadow.boxes.clone()),
            &style,
        );
        for row in self.rows() {
            if let Some((_, label)) = headings.iter().find(|(at, _)| *at == row.index) {
                let mut heading = div()
                    .mt(style.heading.margin_top)
                    .pt(style.heading.padding_top)
                    .border_t(style.heading.border_width)
                    .border_color(style.heading.border_color)
                    .text_size(px(style.heading.size))
                    .text_color(style.heading.color)
                    .truncate()
                    .child(*label);
                if self.heading_highlight == Some(row.index) {
                    heading = heading.bg(style.marked_bg);
                }
                column = column.child(on_heading(row.index, heading));
            }
            // The bar marks the row that a key press moves (R-13). Every row
            // holds the bar width, so the text never shifts.
            let current = self.focused && row.index == self.state.cursor;
            let marker_colour = if current {
                style.border.focus_color
            } else {
                transparent
            };
            let mut line = div()
                .flex()
                .flex_row()
                .items_center()
                .w_full()
                .min_w(style.shape.min_width)
                .overflow_hidden()
                .gap(style.shape.item_gap)
                .text_color(style.fg)
                .border_l(style.border.focus_width)
                .border_color(marker_colour)
                .rounded(style.radius)
                .child(self.icon_element(&style, &row))
                .child(
                    div()
                        .flex_1()
                        .min_w(style.shape.min_width)
                        .truncate()
                        .id(("sidebar-name", row.index))
                        .test_support()
                        .child(row.name),
                );
            if row.remote {
                // The badge sits inside the row, so it keeps the row hover and
                // focus styles (R-11, R-14).
                line = line.child(
                    div()
                        .flex_shrink_0()
                        .text_size(px(style.heading.size))
                        .text_color(style.accent)
                        .id(("sidebar-badge", row.index))
                        .aria_label(SSH_BADGE)
                        .test_support()
                        .child(SSH_BADGE),
                );
            }
            if self.highlight == Some(row.index) {
                line = line.bg(style.marked_bg);
            } else if current {
                line = line.bg(style.active_bg);
            } else if self.hover == Some(row.index) {
                // A row under the pointer reads a light tint, and the cursor
                // row keeps its own colour (D-57).
                line = line.bg(style.hover_bg);
            }
            column = column.child(on_row(row.index, line));
        }
        let row_count = self.rows().len();
        for (anchor, label) in headings.iter().filter(|(at, _)| *at >= row_count) {
            let mut heading = div()
                .mt(style.heading.margin_top)
                .pt(style.heading.padding_top)
                .border_t(style.heading.border_width)
                .border_color(style.heading.border_color)
                .text_size(px(style.heading.size))
                .text_color(style.heading.color)
                .truncate()
                .child(*label);
            if self.heading_highlight == Some(*anchor) {
                heading = heading.bg(style.marked_bg);
            }
            column = column.child(on_heading(*anchor, heading));
        }
        column
    }
}

impl Render for SidebarView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        self.element()
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use bower_config::defaults;
    use bower_core::Place;

    use crate::colour::hex;
    use crate::gpui_prelude::{AlignItems, StyleRefinement};

    use super::*;

    fn place(name: &str, icon: &str, path: &str, kind: PlaceKind) -> Place {
        Place {
            name: name.to_string(),
            icon: IconId::new(icon),
            at: Location::new_local(path),
            kind,
        }
    }

    fn state() -> SidebarState {
        SidebarState {
            places: vec![
                place("Home", "home", "/home/ada", PlaceKind::Fixed),
                place("Work", "dir", "/home/ada/work", PlaceKind::Favorite),
                place("Notes", "dir", "/home/ada/notes", PlaceKind::Favorite),
            ],
            cursor: 0,
            collapsed: false,
            favorite_files: Vec::new(),
            ..SidebarState::default()
        }
    }

    fn file_state() -> SidebarState {
        SidebarState {
            places: vec![
                place("Home", "home", "/home/ada", PlaceKind::Fixed),
                place("Work", "dir", "/home/ada/work", PlaceKind::Favorite),
                place(
                    "notes.txt",
                    "file",
                    "/home/ada/notes.txt",
                    PlaceKind::FavoriteFile,
                ),
                place(
                    "… 2 more",
                    "more",
                    "/home/ada",
                    PlaceKind::FavoriteFilesMore,
                ),
            ],
            cursor: 0,
            collapsed: false,
            favorite_files: vec![place(
                "notes.txt",
                "file",
                "/home/ada/notes.txt",
                PlaceKind::FavoriteFile,
            )],
            ..SidebarState::default()
        }
    }

    fn view() -> SidebarView {
        SidebarView::new(state(), true, Theme::default())
    }

    fn file_view() -> SidebarView {
        SidebarView::new(file_state(), true, Theme::default())
    }

    fn shipped_theme() -> Theme {
        Theme::from_text(Path::new("/tmp/theme.toml"), defaults::THEME_TEXT)
            .expect("the shipped theme parses")
    }

    fn sidebar_override_theme() -> Theme {
        Theme::from_text(
            Path::new("/tmp/sidebar-theme.toml"),
            &format!(
                "{}\n[surface.sidebar]\n\
                 bg = \"#010203\"\n\
                 fg = \"#111213\"\n\
                 muted_fg = \"#212223\"\n\
                 hover_bg = \"#313233\"\n\
                 active_bg = \"#414243\"\n\
                 marked_bg = \"#515253\"\n\
                 icon.dir = \"#616263\"\n\
                 font.family = \"Iosevka\"\n\
                 font.size = 14.0\n\
                 font.weight = 600.0\n\
                 heading.size = 10.0\n\
                 heading.color = \"#717273\"\n\
                 heading.margin_top = 2.0\n\
                 heading.padding_top = 3.0\n\
                 heading.border_color = \"#818283\"\n\
                 heading.border_width = 4.0\n\
                 border.focus_color = \"#919293\"\n\
                 border.focus_width = 5.0\n\
                 radius = 7.0\n\
                 shape.padding_x = 11.0\n\
                 shape.padding_y = 12.0\n\
                 shape.gap = 8.0\n\
                 shape.item_gap = 9.0\n\
                 shape.icon_width = 15.0\n\
                 shape.min_width = 13.0\n\
                 opacity = 0.8\n",
                defaults::THEME_TEXT
            ),
        )
        .expect("the sidebar theme parses")
    }

    struct Captured {
        column: StyleRefinement,
        rows: Vec<(usize, StyleRefinement)>,
        headings: Vec<(usize, StyleRefinement)>,
    }

    fn capture(view: &SidebarView) -> Captured {
        let mut rows = Vec::new();
        let mut headings = Vec::new();
        let mut column = view.element_with(
            |index, mut row| {
                rows.push((index, row.style().clone()));
                row.into_any_element()
            },
            |anchor, mut heading| {
                headings.push((anchor, heading.style().clone()));
                heading.into_any_element()
            },
        );
        Captured {
            column: column.style().clone(),
            rows,
            headings,
        }
    }

    #[test]
    fn the_default_sidebar_keeps_the_surface_map_look() {
        let theme = shipped_theme();
        let view = SidebarView::new(state(), true, theme.clone());
        let captured = capture(&view);
        let bg = token(&theme, "region", "sidebar_bg");
        let fg = token(&theme, "row", "name");
        let meta = token(&theme, "row", "meta");
        let accent = token(&theme, "palette", "accent");
        let cursor_bg = token(&theme, "row", "cursor_bg");
        let transparent = token(&theme, "palette", "transparent");

        assert_eq!(captured.column.background, Some(bg.into()));
        assert_eq!(captured.column.padding.left, Some(px(8.0).into()));
        assert_eq!(captured.column.padding.right, Some(px(8.0).into()));
        assert_eq!(captured.column.padding.top, Some(px(6.0).into()));
        assert_eq!(captured.column.padding.bottom, Some(px(6.0).into()));
        assert_eq!(captured.column.gap.width, Some(px(2.0).into()));
        assert_eq!(captured.column.gap.height, Some(px(2.0).into()));
        assert_eq!(captured.column.text.font_size, Some(px(12.0).into()));
        assert_eq!(captured.column.text.color, Some(fg.into()));
        assert_eq!(captured.column.text.font_family, None);
        assert_eq!(captured.column.text.font_weight, None);
        assert_eq!(captured.column.opacity, Some(1.0));
        assert!(
            captured
                .column
                .box_shadow
                .as_ref()
                .is_some_and(Vec::is_empty)
        );

        let (anchor, heading) = &captured.headings[0];
        assert_eq!(*anchor, 1);
        assert_eq!(heading.margin.top, Some(px(4.0).into()));
        assert_eq!(heading.padding.top, Some(px(6.0).into()));
        assert_eq!(heading.border_widths.top, Some(px(1.0).into()));
        assert_eq!(heading.border_color, Some(meta.into()));
        assert_eq!(heading.text.font_size, Some(px(11.0).into()));
        assert_eq!(heading.text.color, Some(meta.into()));

        let (index, current) = &captured.rows[0];
        assert_eq!(*index, 0);
        assert_eq!(current.gap.width, Some(px(6.0).into()));
        assert_eq!(current.border_widths.left, Some(px(2.0).into()));
        assert_eq!(current.border_color, Some(accent.into()));
        assert_eq!(current.corner_radii.top_left, Some(px(0.0).into()));
        assert_eq!(current.background, Some(cursor_bg.into()));
        assert_eq!(current.text.color, Some(fg.into()));
        assert_eq!(current.size.height, None);
        assert_eq!(current.align_items, Some(AlignItems::Center));

        let (_, idle) = &captured.rows[1];
        assert_eq!(idle.border_color, Some(transparent.into()));
        assert_eq!(idle.background, None);
        assert_eq!(idle.size.height, None);

        let style = surface::resolve(&theme, "sidebar");
        let rows = view.rows();
        let mut home = view.icon_element(&style, &rows[0]);
        assert_eq!(home.style().size.width, Some(px(18.0).into()));
        assert_eq!(
            home.style().text.color,
            Some(token(&theme, "icon", "home").into())
        );
        let mut work = view.icon_element(&style, &rows[1]);
        assert_eq!(
            work.style().text.color,
            Some(token(&theme, "icon", "dir").into())
        );
    }

    #[test]
    fn a_sidebar_surface_override_reaches_the_drawn_sidebar() {
        let theme = sidebar_override_theme();
        let mut view = SidebarView::new(state(), true, theme);
        view.heading_highlight = Some(1);
        view.highlight = Some(1);
        view.hover = Some(2);
        let captured = capture(&view);

        assert_eq!(captured.column.background, Some(hex("#010203").into()));
        assert_eq!(captured.column.padding.left, Some(px(11.0).into()));
        assert_eq!(captured.column.padding.right, Some(px(11.0).into()));
        assert_eq!(captured.column.padding.top, Some(px(12.0).into()));
        assert_eq!(captured.column.padding.bottom, Some(px(12.0).into()));
        assert_eq!(captured.column.gap.width, Some(px(8.0).into()));
        assert_eq!(captured.column.gap.height, Some(px(8.0).into()));
        assert_eq!(captured.column.min_size.width, Some(px(13.0).into()));
        assert_eq!(captured.column.text.font_family.as_deref(), Some("Iosevka"));
        assert_eq!(captured.column.text.font_weight, Some(FontWeight(600.0)));
        assert_eq!(captured.column.text.font_size, Some(px(14.0).into()));
        assert_eq!(captured.column.text.color, Some(hex("#111213").into()));
        assert_eq!(captured.column.opacity, Some(0.8));

        let (_, heading) = &captured.headings[0];
        assert_eq!(heading.margin.top, Some(px(2.0).into()));
        assert_eq!(heading.padding.top, Some(px(3.0).into()));
        assert_eq!(heading.border_widths.top, Some(px(4.0).into()));
        assert_eq!(heading.border_color, Some(hex("#818283").into()));
        assert_eq!(heading.text.font_size, Some(px(10.0).into()));
        assert_eq!(heading.text.color, Some(hex("#717273").into()));
        assert_eq!(heading.background, Some(hex("#515253").into()));

        let (_, current) = &captured.rows[0];
        assert_eq!(current.background, Some(hex("#414243").into()));
        assert_eq!(current.border_color, Some(hex("#919293").into()));
        assert_eq!(current.border_widths.left, Some(px(5.0).into()));
        assert_eq!(current.gap.width, Some(px(9.0).into()));
        assert_eq!(current.corner_radii.top_left, Some(px(7.0).into()));
        assert_eq!(current.corner_radii.bottom_right, Some(px(7.0).into()));
        assert_eq!(current.text.color, Some(hex("#111213").into()));
        assert_eq!(current.align_items, Some(AlignItems::Center));

        let (_, marked) = &captured.rows[1];
        assert_eq!(marked.background, Some(hex("#515253").into()));

        let (_, hovered) = &captured.rows[2];
        assert_eq!(hovered.background, Some(hex("#313233").into()));

        let style = surface::resolve(&view.theme, "sidebar");
        let rows = view.rows();
        let mut work = view.icon_element(&style, &rows[1]);
        assert_eq!(work.style().size.width, Some(px(15.0).into()));
        assert_eq!(work.style().text.color, Some(hex("#616263").into()));
    }

    #[test]
    fn three_places_give_three_rows_with_a_name_an_icon_and_a_favorite_flag() {
        let rows = view().rows();
        assert_eq!(rows.len(), 3);
        let names: Vec<&str> = rows.iter().map(|row| row.name.as_str()).collect();
        assert_eq!(names, ["Home", "Work", "Notes"]);
        assert_eq!(rows[0].icon, IconId::new("home"));
        assert_eq!(rows[2].icon, IconId::new("dir"));
        assert!(!rows[0].favorite);
        assert!(rows[1].favorite);
        assert_eq!(rows[2].index, 2);
        assert_eq!(rows[2].at, Location::new_local("/home/ada/notes"));
    }

    #[test]
    fn the_favorite_rows_take_one_heading() {
        let headings = view().headings();
        assert_eq!(headings, vec![(1, "★ Favorites")]);
    }

    #[test]
    fn an_empty_favorites_block_still_has_a_heading_target() {
        let state = SidebarState {
            places: vec![place("Home", "home", "/home/ada", PlaceKind::Fixed)],
            cursor: 0,
            collapsed: false,
            favorite_files: Vec::new(),
            ..SidebarState::default()
        };
        let view = SidebarView::new(state, true, Theme::default());
        assert_eq!(view.headings(), vec![(1, "★ Favorites")]);
    }

    #[test]
    fn the_folder_and_file_rows_take_two_headings() {
        let headings = file_view().headings();
        assert_eq!(headings, vec![(1, "★ Favorites"), (2, "★ Favorite files")]);
    }

    #[test]
    fn the_saved_server_rows_take_their_own_ssh_heading() {
        let state = SidebarState {
            places: vec![
                place("Home", "home", "/home/ada", PlaceKind::Fixed),
                remote_place("box", "server", "ssh://box", PlaceKind::Server),
                place("Work", "dir", "/home/ada/work", PlaceKind::Favorite),
            ],
            cursor: 0,
            collapsed: false,
            favorite_files: Vec::new(),
            ..SidebarState::default()
        };
        let headings = SidebarView::new(state, true, Theme::default()).headings();
        assert_eq!(headings, vec![(1, "SSH"), (2, "★ Favorites")]);
    }

    #[test]
    fn the_file_favorite_rows_set_the_file_favorite_flag() {
        let rows = file_view().rows();
        assert!(rows[1].favorite);
        assert!(!rows[1].file_favorite);
        assert!(rows[2].favorite);
        assert!(rows[2].file_favorite);
        assert!(!rows[3].favorite);
        assert!(!rows[3].file_favorite);
    }

    #[test]
    fn a_file_favorite_row_takes_the_main_pane_file_icon() {
        let view = file_view();
        let rows = view.rows();
        assert_eq!(
            view.row_icon(&rows[2]),
            crate::icons::entry_icon(&bower_shared::Entry::file("notes.txt"))
        );
        assert_eq!(
            view.row_icon(&rows[2]),
            crate::gpui_prelude::assets::IconName::FileText
        );
    }

    #[test]
    fn the_file_and_more_tokens_take_their_glyphs() {
        assert_eq!(SidebarView::place_glyph(&IconId::new("file")), "•");
        assert_eq!(SidebarView::place_glyph(&IconId::new("more")), "…");
    }

    #[test]
    fn a_file_favorite_and_the_more_row_refuse_a_drop() {
        let view = file_view();
        assert_eq!(view.drop_on(2, false), None);
        assert_eq!(view.drop_on(2, true), None);
        assert_eq!(view.drop_on(3, false), None);
        assert!(view.drop_on(1, false).is_some());
    }

    #[test]
    fn a_click_gives_the_location_of_the_row_and_a_missing_index_gives_none() {
        let view = view();
        assert_eq!(view.click(1), Some(Location::new_local("/home/ada/work")));
        assert_eq!(view.click(9), None);
    }

    #[test]
    fn a_drag_over_a_heading_sets_its_highlight_and_a_leave_clears_it() {
        let mut view = file_view();
        view.drag_over_heading(2);
        assert_eq!(view.heading_highlight, Some(2));
        view.drag_leave();
        assert_eq!(view.heading_highlight, None);
    }

    #[test]
    fn a_drag_over_a_row_sets_the_highlight_and_a_leave_clears_it() {
        let mut view = view();
        assert_eq!(view.highlight, None);
        view.drag_over(2);
        assert_eq!(view.highlight, Some(2));
        view.drag_leave();
        assert_eq!(view.highlight, None);
    }

    #[test]
    fn a_plain_drop_copies_and_a_shift_drop_moves() {
        let view = view();
        let copy = view.drop_on(0, false).expect("the first row takes a drop");
        assert_eq!(copy.at, Location::new_local("/home/ada"));
        assert!(copy.copy);
        let moved = view.drop_on(0, true).expect("the first row takes a drop");
        assert!(!moved.copy);
        assert_eq!(view.drop_on(9, false), None);
    }

    #[test]
    fn a_place_outside_the_local_backend_refuses_a_drop() {
        let mut state = state();
        state.places[0].at = Location::from_parts(
            Scheme::Ssh {
                destination: "host".to_string(),
                session: bower_shared::UNBOUND,
            },
            "/home/ada".into(),
        );
        let view = SidebarView::new(state, true, Theme::default());
        assert_eq!(view.drop_on(0, false), None);
    }

    #[test]
    fn a_focused_view_and_an_unfocused_view_hold_the_same_rows() {
        let focused = view();
        let unfocused = SidebarView::new(state(), false, Theme::default());
        assert_eq!(focused.rows(), unfocused.rows());
        assert_eq!(focused.state.cursor, unfocused.state.cursor);
    }

    fn remote_place(name: &str, icon: &str, path: &str, kind: PlaceKind) -> Place {
        Place {
            name: name.to_string(),
            icon: IconId::new(icon),
            at: Location::parse_stored(path),
            kind,
        }
    }

    #[test]
    fn ssh_pointer_remote_badge_marks_server_and_favorite_rows_only() {
        let state = SidebarState {
            places: vec![
                remote_place("Home", "home", "/home/ada", PlaceKind::Fixed),
                remote_place("box", "server", "ssh://box", PlaceKind::Server),
                remote_place("Remote", "dir", "ssh://box/home/ada", PlaceKind::Favorite),
                remote_place("Notes", "dir", "/home/ada/notes", PlaceKind::Favorite),
                remote_place(
                    "remote.txt",
                    "file",
                    "ssh://box/home/ada/remote.txt",
                    PlaceKind::FavoriteFile,
                ),
            ],
            cursor: 0,
            collapsed: false,
            favorite_files: Vec::new(),
            ..SidebarState::default()
        };
        let rows = SidebarView::new(state, true, Theme::default()).rows();
        let remote: Vec<bool> = rows.iter().map(|row| row.remote).collect();
        assert_eq!(remote, vec![false, true, true, false, true]);
        assert_eq!(SSH_BADGE, "SSH");
    }

    #[test]
    fn ssh_pointer_remote_badge_reuses_the_row_hover_and_focus_style() {
        let theme = Theme::default();
        let state = SidebarState {
            places: vec![
                remote_place("box", "server", "ssh://box", PlaceKind::Server),
                remote_place("Remote", "dir", "ssh://box/home/ada", PlaceKind::Favorite),
                remote_place("Notes", "dir", "/home/ada/notes", PlaceKind::Favorite),
            ],
            cursor: 0,
            collapsed: false,
            favorite_files: Vec::new(),
            ..SidebarState::default()
        };
        let mut view = SidebarView::new(state, true, theme.clone());
        view.hover = Some(1);
        let captured = capture(&view);
        let current = &captured.rows[0].1;
        assert_eq!(
            current.background,
            Some(token(&theme, "row", "cursor_bg").into())
        );
        assert_eq!(
            current.border_color,
            Some(token(&theme, "palette", "accent").into())
        );
        let hovered = &captured.rows[1].1;
        assert_eq!(
            hovered.background,
            Some(token(&theme, "row", "hover_bg").into())
        );
        let idle = &captured.rows[2].1;
        assert_eq!(idle.background, None);
    }
}
