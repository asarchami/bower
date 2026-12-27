//! The sidebar view: the place rows, the focus mark, and the drop target
//! (R-8, R-61, R-64, design sections 7 and 17).
//!
//! The view reads one `SidebarState`. A click names the place of a row, and a
//! drop on a row builds a copy or a move target (D-18).

use std::collections::BTreeSet;

use bower_config::Theme;
use bower_core::{PlaceKind, SidebarSection, SidebarState, section_of};
use bower_shared::{IconId, Location, Scheme};

// An explicit list, because the prelude glob also brings gpui's `test` name.
use crate::gpui_prelude::{
    AnyElement, Context, Div, FontWeight, InteractiveElement, IntoElement, ParentElement, Render,
    Rgba, ScrollHandle, Stateful, StatefulInteractiveElement, Styled, TestSupportExt, Window,
    anchored, deferred, div, point, px,
};
use crate::layout_metrics::{LayoutMetrics, RoleMetrics};
use crate::surface::{ResolvedSection, SectionId, resolve_section};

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

/// The compact free-space suffix of one device row (R-13).
///
/// One decimal unit keeps the text short. Whole values drop the fraction, so
/// 42 GiB reads `42G` and 1.5 KiB reads `1.5K`.
pub fn free_space_label(bytes: u64) -> String {
    const UNITS: [&str; 6] = ["B", "K", "M", "G", "T", "P"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes}B")
    } else if value >= 10.0 {
        format!("{value:.0}{}", UNITS[unit])
    } else {
        format!("{value:.1}{}", UNITS[unit])
    }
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
    /// The current directory of the active pane (R-12).
    pub active_location: Option<Location>,
    /// The SSH destinations with a ready session in the active tab (R-16).
    pub connected_destinations: BTreeSet<String>,
    /// The row that takes the reorder insertion mark (R-7).
    pub reorder_target: Option<usize>,
    /// The row index, full name, and pointer anchor of the hover tooltip (R-9).
    pub hover_tooltip: Option<(usize, String, (f32, f32))>,
    /// The vertical scroll state of the sidebar rows (R-14).
    pub scroll_handle: ScrollHandle,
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
            active_location: None,
            connected_destinations: BTreeSet::new(),
            reorder_target: None,
            hover_tooltip: None,
            scroll_handle: ScrollHandle::new(),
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

    /// The plain-text heading rows of the sidebar sections (R-4, R-5, R-6).
    ///
    /// Each heading carries its section and its anchor row. A section that
    /// holds no row gives no heading. The `Places` heading covers the fixed
    /// folders and the folder favorites.
    pub fn headings(&self) -> Vec<(usize, SidebarSection, &'static str)> {
        let anchor = |section: SidebarSection| {
            self.state
                .places
                .iter()
                .enumerate()
                .find(|(_, place)| section_of(place.kind) == section)
                .map(|(index, _)| index)
        };
        let mut headings = Vec::new();
        if let Some(index) = anchor(SidebarSection::Places) {
            headings.push((index, SidebarSection::Places, "Places"));
        }
        if self
            .state
            .places
            .iter()
            .any(|place| place.kind == PlaceKind::Device)
            && let Some(index) = anchor(SidebarSection::Devices)
        {
            headings.push((index, SidebarSection::Devices, "Devices"));
        }
        if self
            .state
            .places
            .iter()
            .any(|place| place.kind == PlaceKind::Server)
            && let Some(index) = anchor(SidebarSection::Remote)
        {
            headings.push((index, SidebarSection::Remote, "Remote"));
        }
        if self
            .state
            .places
            .iter()
            .any(|place| place.kind == PlaceKind::FavoriteFile)
            && let Some(index) = anchor(SidebarSection::FavoriteFiles)
        {
            headings.push((index, SidebarSection::FavoriteFiles, "Favorite files"));
        }
        headings
    }

    /// The icon element of one row.
    ///
    /// All rows share the single sidebar icon colour and the enlarged icon
    /// size (R-8, D-4). A missing favorite dims its icon (R-17).
    fn icon_element(&self, style: &ResolvedSection, row: &SidebarRow) -> Div {
        let colour = if self.state.missing_places.contains(&row.at) {
            style.hidden
        } else {
            style.icons.sidebar
        };
        let role = LayoutMetrics::for_text_size(style.font.size).sidebar();
        div()
            .flex_shrink_0()
            .w(role.icon_width)
            .text_size(px(style.icon_size))
            .text_color(colour)
            .child(self.row_icon(row))
    }

    /// Apply the body font of one resolved section to an element.
    fn body_font(element: Div, style: &ResolvedSection) -> Div {
        let mut element = element.text_size(px(style.font.size)).text_color(style.fg);
        if let Some(family) = &style.font.family {
            element = element.font_family(family.clone());
        }
        if let Some(weight) = style.font.weight {
            element = element.font_weight(FontWeight(weight));
        }
        element
    }

    /// The place kind of one row index.
    fn place_kind(&self, index: usize) -> Option<PlaceKind> {
        self.state.places.get(index).map(|place| place.kind)
    }

    /// The muted free-space suffix of one device row (R-13).
    fn free_suffix(&self, style: &ResolvedSection, row: &SidebarRow) -> Option<Div> {
        if self.place_kind(row.index) != Some(PlaceKind::Device) {
            return None;
        }
        let free = *self.state.device_free.get(&row.at)?;
        Some(
            div()
                .flex_shrink_0()
                .text_size(px(style.small_size))
                .text_color(style.muted)
                .child(free_space_label(free)),
        )
    }

    /// The hover-visible eject control of one device row (R-13).
    ///
    /// The control keeps its width at all times, so a hover never moves the
    /// row name (AG-2).
    fn eject_control(&self, style: &ResolvedSection, row: &SidebarRow) -> Option<Div> {
        if self.place_kind(row.index) != Some(PlaceKind::Device) {
            return None;
        }
        let colour = if self.hover == Some(row.index) {
            style.fg
        } else {
            style.clear
        };
        let role = LayoutMetrics::for_text_size(style.font.size).sidebar();
        Some(
            div()
                .flex()
                .flex_shrink_0()
                .items_center()
                .justify_center()
                .w(role.icon_width)
                .text_size(px(style.icon_size))
                .text_color(colour)
                .child(crate::icons::eject_icon()),
        )
    }

    /// One status dot of a sidebar row.
    fn indicator_dot(style: &ResolvedSection, colour: Rgba) -> Div {
        let role = LayoutMetrics::for_text_size(style.font.size).sidebar();
        div()
            .flex_shrink_0()
            .w(role.indicator_size)
            .h(role.indicator_size)
            .ml(role.indicator_gap)
            .rounded(role.indicator_size)
            .bg(colour)
    }

    /// The accent status dot of one connected remote row (R-16).
    fn remote_dot(&self, style: &ResolvedSection, row: &SidebarRow) -> Option<Div> {
        if self.place_kind(row.index) != Some(PlaceKind::Server) {
            return None;
        }
        let Scheme::Ssh { destination, .. } = &row.at.scheme else {
            return None;
        };
        if !self.connected_destinations.contains(destination) {
            return None;
        }
        Some(Self::indicator_dot(style, style.accent))
    }

    /// The subtle dot of a non-empty Trash row (R-17).
    fn trash_dot(&self, style: &ResolvedSection, row: &SidebarRow) -> Option<Div> {
        if row.icon.as_str() != "trash" || !self.state.trash_has_items {
            return None;
        }
        Some(Self::indicator_dot(style, style.accent))
    }

    /// Move the scroll container to the keyboard cursor row (R-14).
    ///
    /// The scroll handle counts the drawn children, so the call counts the
    /// headings and the visible rows before the cursor row.
    pub fn scroll_to_cursor(&self) {
        if let Some(child) = self.row_child_index(self.state.cursor) {
            self.scroll_handle.scroll_to_item(child);
        }
    }

    /// The scroll child index of one visible row (R-14).
    fn row_child_index(&self, index: usize) -> Option<usize> {
        let headings = self.headings();
        let mut child = 0usize;
        for row in self.rows() {
            if headings.iter().any(|(anchor, _, _)| *anchor == row.index) {
                child += 1;
            }
            let section = self.place_kind(row.index).map(section_of);
            if section.is_some_and(|section| self.state.collapsed_sections.contains(&section)) {
                continue;
            }
            if row.index == index {
                return Some(child);
            }
            child += 1;
        }
        None
    }

    /// The drawn bounds of one visible row: left, top, width, and height.
    pub fn row_bounds(&self, index: usize) -> Option<(f32, f32, f32, f32)> {
        let child = self.row_child_index(index)?;
        let bounds = self.scroll_handle.bounds_for_item(child)?;
        let scroll = self.scroll_handle.offset().y.as_f32();
        Some((
            bounds.left().as_f32(),
            bounds.top().as_f32() + scroll,
            bounds.size.width.as_f32(),
            bounds.size.height.as_f32(),
        ))
    }

    /// One plain-text section heading (R-6).
    fn heading_element(
        style: &ResolvedSection,
        heading_style: &ResolvedSection,
        label: &'static str,
        highlighted: bool,
    ) -> Div {
        let metrics = LayoutMetrics::for_text_size(style.font.size);
        let mut heading = div()
            .mt(metrics.heading_margin_top)
            .pt(metrics.heading_padding_top)
            .border_t(heading_style.border.width)
            .border_color(heading_style.border.color)
            .text_size(px(heading_style.heading_size))
            .text_color(heading_style.fg)
            .truncate()
            .child(label);
        if highlighted {
            heading = heading.bg(style.marked_bg);
        }
        heading
    }

    /// The heading of one anchor row, when the row starts a section (R-6).
    fn heading_for(
        &self,
        style: &ResolvedSection,
        heading_style: &ResolvedSection,
        headings: &[(usize, SidebarSection, &'static str)],
        index: usize,
    ) -> Option<Div> {
        let (_, _, label) = headings.iter().find(|(at, _, _)| *at == index)?;
        Some(Self::heading_element(
            style,
            heading_style,
            label,
            self.heading_highlight == Some(index),
        ))
    }

    /// The scroll column of the sidebar rows (R-14).
    fn rows_scroll(&self, role: &RoleMetrics) -> Stateful<Div> {
        self.scroll_container()
            .flex()
            .flex_col()
            .gap(role.gap)
            .w_full()
            .flex_1()
            .min_h(role.min_height)
    }

    /// The identified vertical scroll container of the sidebar rows (R-14).
    fn scroll_container(&self) -> Stateful<Div> {
        div()
            .id("sidebar-scroll")
            .overflow_hidden()
            .overflow_y_scroll()
            .track_scroll(&self.scroll_handle)
    }

    /// The clamped top-left origin of one hover tooltip (R-9).
    fn tooltip_origin(
        &self,
        style: &ResolvedSection,
        name: &str,
        anchor: (f32, f32),
        window_size: (f32, f32),
    ) -> (f32, f32) {
        let metrics = LayoutMetrics::for_text_size(style.font.size);
        let role = metrics.tooltip();
        let padding_x = role.padding_x.as_f32();
        let padding_y = role.padding_y.as_f32();
        let width = name.chars().count() as f32 * style.font.size + padding_x + padding_x;
        let height = style.font.size + padding_y + padding_y;
        let at = (anchor.0, anchor.1 + metrics.tooltip_gap().as_f32());
        crate::menu::clamp_menu_origin(at, (width, height), window_size)
    }

    /// The floating panel of one hover tooltip (R-9).
    fn tooltip_panel(&self, style: &ResolvedSection, name: &str) -> Div {
        let metrics = LayoutMetrics::for_text_size(style.font.size);
        let role = metrics.tooltip();
        let text = div()
            .id("sidebar-tooltip")
            .test_support()
            .child(name.to_string());
        Self::body_font(
            div()
                .flex()
                .flex_col()
                .gap(role.gap)
                .px(role.padding_x)
                .py(role.padding_y)
                .bg(style.bg)
                .border(style.border.width)
                .border_color(style.border.color)
                .rounded(style.radius)
                .opacity(style.opacity)
                .shadow(style.shadow.boxes.clone())
                .text_color(style.fg)
                .child(text),
            style,
        )
    }

    /// The floating full-name tooltip of the hovered row (R-9).
    ///
    /// The tooltip clamps inside the window bounds and takes no layout space
    /// of the sidebar (AG-2). It uses the tooltip section style.
    pub fn tooltip_element(&self, window_size: (f32, f32)) -> Option<AnyElement> {
        let (_, name, anchor) = self.hover_tooltip.as_ref()?;
        let style = resolve_section(&self.theme, SectionId::OverlayTooltip);
        let origin = self.tooltip_origin(&style, name, *anchor, window_size);
        let anchored_tooltip = anchored()
            .position(point(px(origin.0), px(origin.1)))
            .child(self.tooltip_panel(&style, name));
        let layer = div()
            .absolute()
            .top(px(0.0))
            .left(px(0.0))
            .w_full()
            .h_full()
            .child(deferred(anchored_tooltip));
        Some(layer.into_any_element())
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
        on_row: impl FnMut(usize, Div) -> AnyElement,
        on_heading: impl FnMut(usize, Div) -> AnyElement,
    ) -> Div {
        self.element_with_eject(on_row, on_heading, |index, control| {
            control
                .id(("sidebar-eject", index))
                .test_support()
                .into_any_element()
        })
    }

    /// The column of rows with the row, heading, and eject hooks (R-8, R-13).
    ///
    /// The eject hook takes the row index and the identified control of a
    /// `Devices` row. The control keeps its slot without a hover, so the row
    /// never shifts (AG-2).
    pub fn element_with_eject(
        &self,
        mut on_row: impl FnMut(usize, Div) -> AnyElement,
        mut on_heading: impl FnMut(usize, Div) -> AnyElement,
        mut on_eject: impl FnMut(usize, Stateful<Div>) -> AnyElement,
    ) -> Div {
        let style = resolve_section(&self.theme, SectionId::Sidebar);
        let heading_style = resolve_section(&self.theme, SectionId::SidebarHeading);
        let role = LayoutMetrics::for_text_size(style.font.size).sidebar();
        let rows = self.rows();
        let headings = self.headings();
        let empty = rows.is_empty();
        let mut scroll = self.rows_scroll(&role);
        for row in rows {
            if let Some(heading) = self.heading_for(&style, &heading_style, &headings, row.index) {
                scroll = scroll.child(on_heading(row.index, heading));
            }
            if self.row_is_collapsed(&row) {
                continue;
            }
            let current = self.focused && row.index == self.state.cursor;
            let active = self.active_location.as_ref() == Some(&row.at);
            let emphasis = current || active;
            let mut line = self.row_base(&style, &role, &row, emphasis);
            if let Some(control) = self.eject_control(&style, &row) {
                line = line.child(on_eject(
                    row.index,
                    control.id(("sidebar-eject", row.index)),
                ));
            }
            line = self.row_cues(line, &style, &row);
            line = self.row_background(line, &style, &row, emphasis);
            scroll = scroll.child(on_row(row.index, line));
        }
        if empty {
            let label = "Places";
            let heading = Self::heading_element(
                &style,
                &heading_style,
                label,
                self.heading_highlight == Some(0),
            );
            scroll = scroll.child(on_heading(0, heading));
        }
        self.sidebar_frame(&style, &role, scroll)
    }

    /// Wrap the scrolled rows in the sidebar surface frame.
    fn sidebar_frame(
        &self,
        style: &ResolvedSection,
        role: &RoleMetrics,
        scroll: impl IntoElement,
    ) -> Div {
        Self::body_font(
            div()
                .flex()
                .flex_col()
                .gap(role.gap)
                .w_full()
                .h_full()
                .min_w(role.min_width)
                .overflow_hidden()
                .px(role.padding_x)
                .py(role.padding_y)
                .bg(style.bg)
                .opacity(style.opacity)
                .shadow(style.shadow.boxes.clone())
                .child(scroll),
            style,
        )
    }

    /// True when the row's section is collapsed (R-15).
    fn row_is_collapsed(&self, row: &SidebarRow) -> bool {
        self.place_kind(row.index)
            .map(section_of)
            .is_some_and(|section| self.state.collapsed_sections.contains(&section))
    }

    /// Build one sidebar row without its cues or highlight (R-13, R-12).
    fn row_base(
        &self,
        style: &ResolvedSection,
        role: &RoleMetrics,
        row: &SidebarRow,
        emphasis: bool,
    ) -> Div {
        let reorder = self.reorder_target == Some(row.index);
        let missing = self.state.missing_places.contains(&row.at);
        let marker = if emphasis || reorder {
            style.border.focus_color
        } else {
            style.clear
        };
        let mut line = div()
            .flex()
            .flex_row()
            .items_center()
            .w_full()
            .min_w(role.min_width)
            .overflow_hidden()
            .gap(role.item_gap)
            .text_color(if missing { style.hidden } else { style.fg })
            .border_l(style.border.focus_width)
            .border_color(marker)
            .rounded(style.radius)
            .child(self.icon_element(style, row))
            .child(
                div()
                    .flex_1()
                    .min_w(role.min_width)
                    .truncate()
                    .id(("sidebar-name", row.index))
                    .test_support()
                    .child(row.name.clone()),
            );
        if reorder {
            line = line
                .border_t(style.border.focus_width)
                .border_color(style.border.focus_color);
        }
        line
    }

    /// Append the free-space, status, and badge cues of one row (R-13, R-16,
    /// R-17).
    fn row_cues(&self, mut line: Div, style: &ResolvedSection, row: &SidebarRow) -> Div {
        if let Some(suffix) = self.free_suffix(style, row) {
            line = line.child(suffix.id(("sidebar-free", row.index)).test_support());
        }
        if let Some(dot) = self.remote_dot(style, row) {
            line = line.child(dot.id(("sidebar-remote-dot", row.index)).test_support());
        }
        if let Some(dot) = self.trash_dot(style, row) {
            line = line.child(dot.id(("sidebar-trash-dot", row.index)).test_support());
        }
        if row.remote {
            line = line.child(
                div()
                    .flex_shrink_0()
                    .text_size(px(style.small_size))
                    .text_color(style.accent)
                    .id(("sidebar-badge", row.index))
                    .aria_label(SSH_BADGE)
                    .test_support()
                    .child(SSH_BADGE),
            );
        }
        line
    }

    /// Paint the cursor, active, or hover background of one row (D-57).
    fn row_background(
        &self,
        mut line: Div,
        style: &ResolvedSection,
        row: &SidebarRow,
        emphasis: bool,
    ) -> Div {
        if self.highlight == Some(row.index) {
            line = line.bg(style.marked_bg);
        } else if emphasis {
            line = line.bg(style.active_bg);
        } else if self.hover == Some(row.index) {
            line = line.bg(style.hover_bg);
        }
        line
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
    use crate::gpui_prelude::{AlignItems, Overflow, StyleRefinement};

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
                "{}\n[typography]\nheading_size = 10.0\n\
                 \n[icons]\ndir = \"#616263\"\nsidebar = \"#212223\"\n\
                 \n[sidebar]\n\
                 bg = \"#010203\"\n\
                 fg = \"#111213\"\n\
                 muted = \"#212223\"\n\
                 hover_bg = \"#313233\"\n\
                 active_bg = \"#414243\"\n\
                 marked_bg = \"#515253\"\n\
                 font_family = \"Iosevka\"\n\
                 font_size = 14.0\n\
                 font_weight = 600.0\n\
                 focus_color = \"#919293\"\n\
                 focus_width = 5.0\n\
                 radius = 7.0\n\
                 opacity = 0.8\n\
                 \n[sidebar.heading]\n\
                 fg = \"#717273\"\n\
                 border_color = \"#818283\"\n\
                 border_width = 4.0\n",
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

    fn assert_default_column_padding(column: &StyleRefinement) {
        assert_eq!(column.padding.left, Some(px(8.0).into()));
        assert_eq!(column.padding.right, Some(px(8.0).into()));
        assert_eq!(column.padding.top, Some(px(6.0).into()));
        assert_eq!(column.padding.bottom, Some(px(6.0).into()));
        assert_eq!(column.gap.width, Some(px(2.0).into()));
        assert_eq!(column.gap.height, Some(px(2.0).into()));
    }

    #[test]
    fn the_default_sidebar_column_and_heading_keep_the_look() {
        let theme = shipped_theme();
        let style = resolve_section(&theme, SectionId::Sidebar);
        let heading_style = resolve_section(&theme, SectionId::SidebarHeading);
        let view = SidebarView::new(state(), true, theme.clone());
        let captured = capture(&view);

        assert_eq!(captured.column.background, Some(style.bg.into()));
        assert_default_column_padding(&captured.column);
        assert_eq!(captured.column.text.font_size, Some(px(13.0).into()));
        assert_eq!(captured.column.text.color, Some(style.fg.into()));
        assert_eq!(captured.column.text.font_family, Some("monospace".into()));
        assert_eq!(captured.column.text.font_weight, Some(FontWeight(400.0)));
        assert_eq!(captured.column.opacity, Some(1.0));
        assert!(
            captured
                .column
                .box_shadow
                .as_ref()
                .is_some_and(Vec::is_empty)
        );

        let (anchor, heading) = &captured.headings[0];
        assert_eq!(*anchor, 0);
        assert_eq!(captured.headings.len(), 1);
        assert_eq!(heading.margin.top, Some(px(4.0).into()));
        assert_eq!(heading.padding.top, Some(px(6.0).into()));
        assert_eq!(heading.border_widths.top, Some(px(1.0).into()));
        assert_eq!(
            heading.border_color,
            Some(heading_style.border.color.into())
        );
        assert_eq!(
            heading.text.font_size,
            Some(px(heading_style.heading_size).into())
        );
        assert_eq!(heading.text.color, Some(heading_style.fg.into()));
    }

    #[test]
    fn the_default_sidebar_rows_and_icons_keep_the_look() {
        let theme = shipped_theme();
        let style = resolve_section(&theme, SectionId::Sidebar);
        let view = SidebarView::new(state(), true, theme.clone());
        let captured = capture(&view);

        let (index, current) = &captured.rows[0];
        assert_eq!(*index, 0);
        assert_eq!(current.gap.width, Some(px(6.0).into()));
        assert_eq!(current.border_widths.left, Some(px(2.0).into()));
        assert_eq!(current.border_color, Some(style.border.focus_color.into()));
        assert_eq!(current.corner_radii.top_left, Some(px(0.0).into()));
        assert_eq!(current.background, Some(style.active_bg.into()));
        assert_eq!(current.text.color, Some(style.fg.into()));
        assert_eq!(current.size.height, None);
        assert_eq!(current.align_items, Some(AlignItems::Center));

        let (_, idle) = &captured.rows[1];
        assert_eq!(idle.border_color, Some(style.clear.into()));
        assert_eq!(idle.background, None);
        assert_eq!(idle.size.height, None);

        let rows = view.rows();
        let mut home = view.icon_element(&style, &rows[0]);
        assert_eq!(home.style().size.width, Some(px(18.0).into()));
        assert_eq!(home.style().text.font_size, Some(px(15.0).into()));
        assert_eq!(home.style().text.color, Some(style.icons.sidebar.into()));
        let mut work = view.icon_element(&style, &rows[1]);
        assert_eq!(work.style().text.font_size, Some(px(15.0).into()));
        assert_eq!(work.style().text.color, Some(style.icons.sidebar.into()));
    }

    #[test]
    fn a_sidebar_section_override_reaches_the_drawn_sidebar() {
        let theme = sidebar_override_theme();
        let mut view = SidebarView::new(state(), true, theme);
        view.heading_highlight = Some(0);
        view.highlight = Some(1);
        view.hover = Some(2);
        let captured = capture(&view);

        assert_eq!(captured.column.background, Some(hex("#010203").into()));
        assert_default_column_padding(&captured.column);
        assert_eq!(captured.column.min_size.width, Some(px(0.0).into()));
        assert_eq!(captured.column.text.font_family.as_deref(), Some("Iosevka"));
        assert_eq!(captured.column.text.font_weight, Some(FontWeight(600.0)));
        assert_eq!(captured.column.text.font_size, Some(px(14.0).into()));
        assert_eq!(captured.column.text.color, Some(hex("#111213").into()));
        assert_eq!(captured.column.opacity, Some(0.8));

        let (_, heading) = &captured.headings[0];
        assert_eq!(heading.margin.top, Some(px(4.0).into()));
        assert_eq!(heading.padding.top, Some(px(6.0).into()));
        assert_eq!(heading.border_widths.top, Some(px(4.0).into()));
        assert_eq!(heading.border_color, Some(hex("#818283").into()));
        assert_eq!(heading.text.font_size, Some(px(10.0).into()));
        assert_eq!(heading.text.color, Some(hex("#717273").into()));
        assert_eq!(heading.background, Some(hex("#515253").into()));

        let (_, current) = &captured.rows[0];
        assert_eq!(current.background, Some(hex("#414243").into()));
        assert_eq!(current.border_color, Some(hex("#919293").into()));
        assert_eq!(current.border_widths.left, Some(px(5.0).into()));
        assert_eq!(current.gap.width, Some(px(6.0).into()));
        assert_eq!(current.corner_radii.top_left, Some(px(7.0).into()));
        assert_eq!(current.corner_radii.bottom_right, Some(px(7.0).into()));
        assert_eq!(current.text.color, Some(hex("#111213").into()));
        assert_eq!(current.align_items, Some(AlignItems::Center));

        let (_, marked) = &captured.rows[1];
        assert_eq!(marked.background, Some(hex("#515253").into()));

        let (_, hovered) = &captured.rows[2];
        assert_eq!(hovered.background, Some(hex("#313233").into()));

        let style = resolve_section(&view.theme, SectionId::Sidebar);
        let rows = view.rows();
        let mut work = view.icon_element(&style, &rows[1]);
        assert_eq!(work.style().size.width, Some(px(18.0).into()));
        assert_eq!(work.style().text.color, Some(hex("#212223").into()));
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
    fn the_merged_places_rows_take_one_plain_heading() {
        let headings = view().headings();
        assert_eq!(headings, vec![(0, SidebarSection::Places, "Places")]);
    }

    #[test]
    fn an_empty_favorites_block_adds_no_heading() {
        let state = SidebarState {
            places: vec![place("Home", "home", "/home/ada", PlaceKind::Fixed)],
            cursor: 0,
            collapsed: false,
            favorite_files: Vec::new(),
            ..SidebarState::default()
        };
        let view = SidebarView::new(state, true, Theme::default());
        assert_eq!(view.headings(), vec![(0, SidebarSection::Places, "Places")]);
    }

    #[test]
    fn the_folder_and_file_rows_take_two_plain_headings() {
        let headings = file_view().headings();
        assert_eq!(
            headings,
            vec![
                (0, SidebarSection::Places, "Places"),
                (2, SidebarSection::FavoriteFiles, "Favorite files"),
            ]
        );
    }

    #[test]
    fn the_saved_server_rows_take_the_remote_heading() {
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
        assert_eq!(
            headings,
            vec![
                (0, SidebarSection::Places, "Places"),
                (1, SidebarSection::Remote, "Remote"),
            ]
        );
    }

    #[test]
    fn devices_and_remote_headings_hide_when_their_sections_are_empty() {
        let headings = view().headings();
        assert!(!headings.iter().any(|(_, section, _)| {
            matches!(section, SidebarSection::Devices | SidebarSection::Remote)
        }));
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
        let style = resolve_section(&theme, SectionId::Sidebar);
        let mut view = SidebarView::new(state, true, theme.clone());
        view.hover = Some(1);
        let captured = capture(&view);
        let current = &captured.rows[0].1;
        assert_eq!(current.background, Some(style.active_bg.into()));
        assert_eq!(current.border_color, Some(style.border.focus_color.into()));
        let hovered = &captured.rows[1].1;
        assert_eq!(hovered.background, Some(style.hover_bg.into()));
        let idle = &captured.rows[2].1;
        assert_eq!(idle.background, None);
    }

    #[test]
    fn collapsed_sections_keep_their_headings_and_skip_their_rows() {
        let state = SidebarState {
            places: vec![
                place("Home", "home", "/home/ada", PlaceKind::Fixed),
                place("USB", "mount", "/media/usb", PlaceKind::Device),
                remote_place("box", "server", "ssh://box", PlaceKind::Server),
                place(
                    "notes.txt",
                    "file",
                    "/home/ada/notes.txt",
                    PlaceKind::FavoriteFile,
                ),
            ],
            collapsed_sections: [SidebarSection::Devices, SidebarSection::Remote]
                .into_iter()
                .collect(),
            ..SidebarState::default()
        };
        let view = SidebarView::new(state, true, Theme::default());
        let captured = capture(&view);
        let rows: Vec<usize> = captured.rows.iter().map(|(index, _)| *index).collect();
        assert_eq!(rows, vec![0, 3]);
        let anchors: Vec<usize> = captured
            .headings
            .iter()
            .map(|(anchor, _)| *anchor)
            .collect();
        assert_eq!(anchors, vec![0, 1, 2, 3]);
        assert_eq!(
            view.headings(),
            vec![
                (0, SidebarSection::Places, "Places"),
                (1, SidebarSection::Devices, "Devices"),
                (2, SidebarSection::Remote, "Remote"),
                (3, SidebarSection::FavoriteFiles, "Favorite files"),
            ]
        );
    }

    #[test]
    fn active_location_marks_the_row_without_sidebar_focus() {
        let theme = Theme::default();
        let state = state();
        let target = state.places[1].at.clone();
        let style = resolve_section(&theme, SectionId::Sidebar);
        let mut view = SidebarView::new(state, false, theme.clone());
        view.active_location = Some(target);
        let captured = capture(&view);
        let cursor = &captured.rows[0].1;
        assert_eq!(cursor.background, None);
        assert_eq!(cursor.border_color, Some(style.clear.into()));
        let active = &captured.rows[1].1;
        assert_eq!(active.background, Some(style.active_bg.into()));
        assert_eq!(active.border_color, Some(style.border.focus_color.into()));
    }

    fn device_state() -> SidebarState {
        SidebarState {
            places: vec![
                place("Home", "home", "/home/ada", PlaceKind::Fixed),
                place("USB", "mount", "/media/usb", PlaceKind::Device),
            ],
            ..SidebarState::default()
        }
    }

    #[test]
    fn device_rows_show_compact_free_space_and_eject_on_hover() {
        let theme = Theme::default();
        let at = Location::new_local("/media/usb");
        let mut state = device_state();
        state.device_free.insert(at, 42 * 1024 * 1024 * 1024);
        let mut view = SidebarView::new(state, true, theme.clone());
        let style = resolve_section(&theme, SectionId::Sidebar);
        let role = LayoutMetrics::for_text_size(style.font.size).sidebar();
        let rows = view.rows();
        assert_eq!(free_space_label(42 * 1024 * 1024 * 1024), "42G");
        assert_eq!(free_space_label(1536), "1.5K");
        assert_eq!(free_space_label(512), "512B");

        let mut suffix = view
            .free_suffix(&style, &rows[1])
            .expect("a device row shows free space");
        assert_eq!(suffix.style().text.color, Some(style.muted.into()));
        assert_eq!(
            suffix.style().text.font_size,
            Some(px(style.small_size).into())
        );
        assert!(view.free_suffix(&style, &rows[0]).is_none());

        let mut hidden = view
            .eject_control(&style, &rows[1])
            .expect("a device row shows an eject control");
        assert_eq!(hidden.style().size.width, Some(role.icon_width.into()));
        assert_eq!(
            hidden.style().text.font_size,
            Some(px(style.icon_size).into())
        );
        assert_eq!(hidden.style().text.color, Some(style.clear.into()));
        assert!(view.eject_control(&style, &rows[0]).is_none());

        view.hover = Some(1);
        let mut visible = view
            .eject_control(&style, &rows[1])
            .expect("a hovered device row shows eject");
        assert_eq!(visible.style().text.color, Some(style.fg.into()));

        let mut hooked = Vec::new();
        let _ = view.element_with_eject(
            |_, row| row.into_any_element(),
            |_, heading| heading.into_any_element(),
            |index, control| {
                hooked.push(index);
                control.test_support().into_any_element()
            },
        );
        assert_eq!(hooked, vec![1]);
    }

    #[test]
    fn remote_rows_show_an_accent_dot_only_when_connected() {
        let theme = Theme::default();
        let state = SidebarState {
            places: vec![
                remote_place("box", "server", "ssh://box", PlaceKind::Server),
                remote_place("other", "server", "ssh://other", PlaceKind::Server),
                remote_place("Remote", "dir", "ssh://box/home/ada", PlaceKind::Favorite),
            ],
            ..SidebarState::default()
        };
        let mut view = SidebarView::new(state, true, theme.clone());
        let style = resolve_section(&theme, SectionId::Sidebar);
        let role = LayoutMetrics::for_text_size(style.font.size).sidebar();
        let rows = view.rows();
        assert!(view.remote_dot(&style, &rows[0]).is_none());
        view.connected_destinations.insert("box".to_string());
        let mut dot = view
            .remote_dot(&style, &rows[0])
            .expect("a connected server row shows a dot");
        assert_eq!(dot.style().size.width, Some(role.indicator_size.into()));
        assert_eq!(dot.style().size.height, Some(role.indicator_size.into()));
        assert_eq!(dot.style().background, Some(style.accent.into()));
        assert_eq!(dot.style().margin.left, Some(role.indicator_gap.into()));
        assert!(view.remote_dot(&style, &rows[1]).is_none());
        assert!(view.remote_dot(&style, &rows[2]).is_none());
    }

    #[test]
    fn missing_favorites_dim_the_row_text_and_icon() {
        let theme = Theme::default();
        let mut state = state();
        state
            .missing_places
            .insert(Location::new_local("/home/ada/notes"));
        let view = SidebarView::new(state, true, theme.clone());
        let captured = capture(&view);
        let rows = view.rows();
        let style = resolve_section(&theme, SectionId::Sidebar);
        let dim = &captured.rows[2].1;
        assert_eq!(dim.text.color, Some(style.hidden.into()));
        let visible = &captured.rows[0].1;
        assert_eq!(visible.text.color, Some(style.fg.into()));
        let mut dim_icon = view.icon_element(&style, &rows[2]);
        assert_eq!(dim_icon.style().text.color, Some(style.hidden.into()));
        let mut normal_icon = view.icon_element(&style, &rows[0]);
        assert_eq!(
            normal_icon.style().text.color,
            Some(style.icons.sidebar.into())
        );
    }

    #[test]
    fn trash_row_shows_a_dot_only_when_trash_has_items() {
        let theme = Theme::default();
        let state = SidebarState {
            places: vec![
                place("Home", "home", "/home/ada", PlaceKind::Fixed),
                place(
                    "Trash",
                    "trash",
                    "/home/ada/.local/share/Trash/files",
                    PlaceKind::Fixed,
                ),
            ],
            ..SidebarState::default()
        };
        let mut view = SidebarView::new(state, true, theme.clone());
        let style = resolve_section(&theme, SectionId::Sidebar);
        let rows = view.rows();
        assert!(view.trash_dot(&style, &rows[1]).is_none());
        assert!(view.trash_dot(&style, &rows[0]).is_none());
        view.state.trash_has_items = true;
        let mut dot = view
            .trash_dot(&style, &rows[1])
            .expect("a non-empty Trash row shows a dot");
        assert_eq!(dot.style().background, Some(style.accent.into()));
        assert!(view.trash_dot(&style, &rows[0]).is_none());
    }

    #[test]
    fn reorder_target_marks_the_top_insertion_edge() {
        let theme = Theme::default();
        let mut view = SidebarView::new(state(), true, theme.clone());
        view.reorder_target = Some(1);
        let captured = capture(&view);
        let style = resolve_section(&theme, SectionId::Sidebar);
        let target = &captured.rows[1].1;
        assert_eq!(
            target.border_widths.top,
            Some(style.border.focus_width.into())
        );
        assert_eq!(target.border_color, Some(style.border.focus_color.into()));
        let idle = &captured.rows[0].1;
        assert_eq!(idle.border_widths.top, None);
    }

    #[test]
    fn the_column_is_a_vertical_scroll_container_and_scrolls_to_the_cursor() {
        let view = view();
        let captured = capture(&view);
        assert_eq!(captured.column.overflow.x, Some(Overflow::Hidden));
        let mut scroller = view.scroll_container();
        assert_eq!(scroller.style().overflow.y, Some(Overflow::Scroll));
        assert_eq!(scroller.style().overflow.x, Some(Overflow::Hidden));
        view.scroll_to_cursor();
    }

    #[test]
    fn hover_tooltip_uses_the_tooltip_section_and_clamps_to_the_window() {
        let theme = Theme::default();
        let mut view = SidebarView::new(state(), true, theme.clone());
        let window = (800.0, 600.0);
        assert!(view.tooltip_element(window).is_none());
        let style = resolve_section(&theme, SectionId::OverlayTooltip);
        let name = "a very long sidebar row name that truncates";
        let anchor = (795.0, 595.0);
        view.hover_tooltip = Some((1, name.to_string(), anchor));
        assert!(view.tooltip_element(window).is_some());

        let origin = view.tooltip_origin(&style, name, anchor, window);
        let margin = crate::menu::MENU_WINDOW_MARGIN;
        assert!(origin.0 >= margin);
        assert!(origin.1 >= margin);
        assert!(origin.0 < window.0);
        assert!(origin.1 < window.1);
        let corner = view.tooltip_origin(&style, name, (0.0, 0.0), window);
        assert!((corner.0 - margin).abs() < 1e-6);
        assert!((corner.1 - margin).abs() < 1e-6);

        let mut panel = view.tooltip_panel(&style, name);
        assert_eq!(panel.style().background, Some(style.bg.into()));
        assert_eq!(panel.style().text.color, Some(style.fg.into()));
        assert_eq!(
            panel.style().text.font_size,
            Some(px(style.font.size).into())
        );
        assert_eq!(
            panel.style().corner_radii.top_left,
            Some(style.radius.into())
        );
    }
}
