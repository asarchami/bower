//! The sidebar view: the place rows, the focus mark, and the drop target
//! (R-8, R-61, R-64, design sections 7 and 17).
//!
//! The view reads one `SidebarState`. A click names the place of a row, and a
//! drop on a row builds a copy or a move target (D-18).

use bower_config::Theme;
use bower_core::{PlaceKind, SidebarState};
use bower_shared::{IconId, Location, Scheme};

use crate::colour::{radius, token};
// An explicit list, because the prelude glob also brings gpui's `test` name.
use crate::gpui_prelude::{
    AnyElement, Context, Div, InteractiveElement, IntoElement, ParentElement, Render, Styled,
    TestSupportExt, Window, div, px,
};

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

    /// The heading rows before the favorite blocks (R-7, R-162).
    ///
    /// The folder favorites follow the fixed rows and the file favorites
    /// follow the folder favorites (design section 7). Each block with a row
    /// holds one heading.
    pub fn headings(&self) -> Vec<(usize, &'static str)> {
        let rows = self.rows();
        let mut headings = Vec::new();
        if let Some(row) = rows.iter().find(|row| row.favorite && !row.file_favorite) {
            headings.push((row.index, "★ Favorites"));
        }
        if let Some(row) = rows.iter().find(|row| row.file_favorite) {
            headings.push((row.index, "★ Favorite files"));
        }
        headings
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
        let text_colour = token(&self.theme, "row", "name");
        let cursor_colour = token(&self.theme, "row", "cursor_bg");
        let mark_colour = token(&self.theme, "row", "marked_bg");
        let border_colour = token(&self.theme, "region", "border");
        let meta_colour = token(&self.theme, "row", "meta");
        let headings = self.headings();
        let accent = token(&self.theme, "palette", "accent");
        let transparent = token(&self.theme, "palette", "transparent");
        let focus_width = px(self.theme.border.focus_width);
        let border_width = px(self.theme.border.width);
        let row_radius = radius(&self.theme, "row");
        let mut column = div()
            .flex()
            .flex_col()
            .gap(px(2.0))
            .w_full()
            .min_w(px(0.0))
            .overflow_hidden()
            .px(px(8.0))
            .py(px(6.0));
        for row in self.rows() {
            if let Some((_, label)) = headings.iter().find(|(at, _)| *at == row.index) {
                let mut heading = div()
                    .mt(px(4.0))
                    .pt(px(6.0))
                    .border_t(border_width)
                    .border_color(border_colour)
                    .text_size(px(11.0))
                    .text_color(meta_colour)
                    .truncate()
                    .child(*label);
                if self.heading_highlight == Some(row.index) {
                    heading = heading.bg(mark_colour);
                }
                column = column.child(on_heading(row.index, heading));
            }
            let icon_colour = token(&self.theme, "icon", &row.icon.to_string());
            // The bar marks the row that a key press moves (R-13). Every row
            // holds the bar width, so the text never shifts.
            let current = self.focused && row.index == self.state.cursor;
            let mut line = div()
                .flex()
                .flex_row()
                .w_full()
                .min_w(px(0.0))
                .overflow_hidden()
                .gap(px(6.0))
                .text_size(px(12.0))
                .text_color(text_colour)
                .border_l(focus_width)
                .border_color(if current { accent.into() } else { transparent })
                .rounded(row_radius)
                .child(
                    div()
                        .flex_shrink_0()
                        .w(px(16.0))
                        .text_color(icon_colour)
                        .child(self.row_icon(&row)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .truncate()
                        .id(("sidebar-name", row.index))
                        .test_support()
                        .child(row.name),
                );
            if current {
                line = line.bg(cursor_colour);
            } else if self.hover == Some(row.index) {
                // A row under the pointer reads a light tint, and the cursor
                // row keeps its own colour (D-57).
                line = line.bg(token(&self.theme, "row", "hover_bg"));
            }
            if self.highlight == Some(row.index) {
                line = line.bg(mark_colour);
            }
            column = column.child(on_row(row.index, line));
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
    use bower_core::Place;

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
        }
    }

    fn view() -> SidebarView {
        SidebarView::new(state(), true, Theme::default())
    }

    fn file_view() -> SidebarView {
        SidebarView::new(file_state(), true, Theme::default())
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
    fn the_folder_and_file_rows_take_two_headings() {
        let headings = file_view().headings();
        assert_eq!(headings, vec![(1, "★ Favorites"), (2, "★ Favorite files")]);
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
                alias: "host".to_string(),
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
}
