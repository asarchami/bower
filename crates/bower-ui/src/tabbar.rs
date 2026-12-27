//! The tab bar: one chip for each tab (R-56, design section 6).
//!
//! A chip shows the index, a dot when a task runs in the tab, and the title.
//! A digit from `1` to `9` selects a tab (R-56).

use bower_config::Theme;
use bower_core::Tab;
use bower_shared::Scheme;

// An explicit list, because the prelude glob also brings gpui's `test` name.
use crate::gpui_prelude::{
    AnyElement, Context, Div, FontWeight, InteractiveElement, IntoElement, ParentElement, Pixels,
    Render, Rgba, Role, Stateful, StatefulInteractiveElement, Styled, Window, div, px,
};
use crate::surface::{self, ResolvedSurface};

/// The marker text of a tab that holds a remote pane or SSH session (R-6, R-15).
pub const REMOTE_MARKER: &str = "SSH";

/// The element id of the new-tab button (R-9).
pub const ADD_BUTTON_ID: &str = "tab-add";

/// The tooltip text of the new-tab button (R-9).
pub const ADD_TOOLTIP: &str = "New tab";

#[derive(Clone, Debug, PartialEq, Eq)]
/// One drawn chip of the tab bar.
pub struct TabChip {
    /// The displayed index of the tab, from 1.
    pub index: usize,
    /// The displayed title of the tab.
    pub title: String,
    /// True when the tab is active.
    pub active: bool,
    /// True when a task runs in the tab.
    pub task: bool,
    /// True when the tab holds a remote pane or an SSH session (R-6, R-15).
    pub remote: bool,
}

/// The text of one chip: the index, the title, and a dot for a task.
///
/// A chip without a title reads as the index alone, for example `"1"`.
pub fn chip_text(chip: &TabChip) -> String {
    let mut text = chip.index.to_string();
    if !chip.title.is_empty() {
        text.push(' ');
        text.push_str(&chip.title);
    }
    if chip.remote {
        text.push(' ');
        text.push_str(REMOTE_MARKER);
    }
    if chip.task {
        text.push_str(" *");
    }
    text
}

/// The displayed title of one tab (R-125).
///
/// An archive pane shows the display form of the pane location, so the title
/// holds the archive name and the path inside the archive. A local pane keeps
/// the tab title.
fn tab_title(tab: &Tab) -> String {
    match tab.focused().map(|pane| &pane.at) {
        Some(at) if matches!(at.scheme, Scheme::Archive { .. }) => at.to_string(),
        _ => tab.title.clone(),
    }
}

/// True when one tab shows the remote marker (R-6, R-15).
fn tab_remote(tab: &Tab) -> bool {
    !tab.ssh_sessions.is_empty()
        || matches!(
            tab.focused().map(|pane| &pane.at.scheme),
            Some(Scheme::Ssh { .. })
        )
}

/// One chip for each tab, in tab order.
///
/// The index starts at 1. A tab without an entry in `task_tabs` shows no dot.
pub fn chips(tabs: &[Tab], active: usize, task_tabs: &[bool]) -> Vec<TabChip> {
    tabs.iter()
        .enumerate()
        .map(|(index, tab)| TabChip {
            index: index + 1,
            title: tab_title(tab),
            active: index == active,
            task: task_tabs.get(index).copied().unwrap_or(false),
            remote: tab_remote(tab),
        })
        .collect()
}

/// The tab index of a digit, for `1` to `9` (R-56).
///
/// A different character, or an index past the list, gives `None`.
pub fn selected_by_digit(chip_count: usize, digit: char) -> Option<usize> {
    let value = digit.to_digit(10)?;
    if value == 0 {
        return None;
    }
    let index = (value - 1) as usize;
    if index < chip_count {
        Some(index)
    } else {
        None
    }
}

/// The tab bar of the window (R-56).
pub struct TabBar {
    /// The chips of the tab bar, in tab order.
    pub chips: Vec<TabChip>,
    /// The theme of the window.
    pub theme: Theme,
    /// The chip under the pointer, when a chip draws a hover tint (R-183).
    pub hover: Option<usize>,
    /// True when the pointer is over the new-tab button (R-9).
    pub add_hover: bool,
}

impl TabBar {
    /// Build the tab bar from one chip list and one theme.
    pub fn new(chips: Vec<TabChip>, theme: Theme) -> Self {
        Self {
            chips,
            theme,
            hover: None,
            add_hover: false,
        }
    }

    /// The background colour of one chip: active, hover, or none (R-183).
    pub fn chip_background(&self, index: usize) -> Option<Rgba> {
        let style = surface::resolve(&self.theme, "tabbar");
        self.chip_background_with(&style, index)
    }

    /// The background colour of one chip from a resolved tab bar style.
    fn chip_background_with(&self, style: &ResolvedSurface, index: usize) -> Option<Rgba> {
        let chip = self.chips.get(index)?;
        if chip.active {
            Some(style.active_bg)
        } else if self.hover == Some(index) {
            Some(style.hover_bg)
        } else {
            None
        }
    }

    /// The background colour of the new-tab button on hover (R-9).
    pub fn add_background(&self) -> Option<Rgba> {
        let style = surface::resolve(&self.theme, "tabbar");
        self.add_background_with(&style)
    }

    /// The background colour of the new-tab button from a resolved style.
    fn add_background_with(&self, style: &ResolvedSurface) -> Option<Rgba> {
        self.add_hover.then_some(style.hover_bg)
    }

    /// The tooltip text of the new-tab button while the pointer is over it
    /// (R-9).
    pub fn add_tooltip(&self) -> Option<&'static str> {
        self.add_hover.then_some(ADD_TOOLTIP)
    }

    /// The new-tab button at the right end of the bar (R-9).
    fn add_button(&self, style: &ResolvedSurface) -> Stateful<Div> {
        let mut button = div()
            .id(ADD_BUTTON_ID)
            .flex()
            .flex_row()
            .items_center()
            .justify_center()
            .w(style.shape.add_button_size)
            .h(style.shape.add_button_size)
            .rounded(style.radius)
            .text_size(px(style.shape.icon_size))
            .text_color(style.fg)
            .role(Role::Button)
            .aria_label(ADD_TOOLTIP)
            .child(crate::icons::new_tab_icon());
        if let Some(background) = self.add_background_with(style) {
            button = button.bg(background);
        }
        button
    }

    /// The row of chips and the new-tab button.
    pub fn element(&self) -> AnyElement {
        self.element_with(
            |_, chip| chip.into_any_element(),
            |row| row.into_any_element(),
        )
    }

    /// The row of chips, with one hook on each chip and one hook on the row
    /// (R-9, R-178, R-183).
    ///
    /// `on_chip` takes the chip index and the drawn chip. `on_bar` takes the
    /// drawn row, which covers the empty area of the bar. The new-tab button
    /// takes its default hook. The root attaches the pointer listeners there,
    /// so this module names no view of the window.
    pub fn element_with(
        &self,
        on_chip: impl FnMut(usize, Div) -> AnyElement,
        on_bar: impl FnOnce(Div) -> AnyElement,
    ) -> AnyElement {
        self.element_with_add(on_chip, on_bar, |add| add.into_any_element())
    }

    /// The row of chips, with one hook on each chip, one hook on the row, and
    /// one hook on the new-tab button (R-9, R-178, R-183).
    ///
    /// `on_chip` takes the chip index and the drawn chip. `on_bar` takes the
    /// drawn row, which covers the empty area of the bar. `on_add` takes the
    /// drawn new-tab button at the right end of the bar. The root attaches
    /// the pointer listeners there, so this module names no view of the
    /// window.
    pub fn element_with_add(
        &self,
        mut on_chip: impl FnMut(usize, Div) -> AnyElement,
        on_bar: impl FnOnce(Div) -> AnyElement,
        on_add: impl FnOnce(Stateful<Div>) -> AnyElement,
    ) -> AnyElement {
        let style = surface::resolve(&self.theme, "tabbar");
        let mut chips_row = div().flex().flex_row().flex_1().gap(style.shape.gap);
        for (index, chip) in self.chips.iter().enumerate() {
            let chip_row = self.chip_row(&style, index, chip);
            chips_row = chips_row.child(on_chip(index, chip_row));
        }
        let row = self
            .styled_row(&style)
            .child(chips_row)
            .child(on_add(self.add_button(&style)));
        on_bar(row)
    }

    /// The outer row of the tab bar with its surface style (R-9).
    fn styled_row(&self, style: &ResolvedSurface) -> Div {
        let mut row = div()
            .flex()
            .flex_row()
            .gap(style.shape.gap)
            .px(style.shape.padding_x)
            .py(style.shape.padding_y)
            .rounded(style.radius)
            .bg(style.bg)
            .opacity(style.opacity)
            .shadow(style.shadow.boxes.clone())
            .text_size(px(style.font.size));
        if let Some(family) = &style.font.family {
            row = row.font_family(family.clone());
        }
        if let Some(weight) = style.font.weight {
            row = row.font_weight(FontWeight::from(weight));
        }
        let border_set = self
            .theme
            .surface
            .get("tabbar")
            .is_some_and(|over| over.border.width.is_some() || over.border.color.is_some());
        if border_set {
            row = row
                .border(style.border.width)
                .border_color(style.border.color);
        }
        row
    }

    /// One chip row with its active, hover, or plain background (R-178, R-183).
    fn chip_row(&self, style: &ResolvedSurface, index: usize, chip: &TabChip) -> Div {
        let mut chip_row = div()
            .flex()
            .flex_row()
            .px(style.shape.item_padding_x)
            .py(style.shape.item_padding_y)
            .text_size(px(style.font.size))
            .text_color(if chip.active {
                style.fg
            } else {
                style.muted_fg
            })
            .child(chip_text(chip));
        if style.shape.height != Pixels::default() {
            chip_row = chip_row.h(style.shape.height);
        }
        if let Some(background) = self.chip_background_with(style, index) {
            chip_row = chip_row.bg(background);
        }
        chip_row
    }
}

impl Render for TabBar {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        self.element()
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use bower_config::defaults;
    use bower_core::{AppState, Pane, rename};
    use bower_shared::{Listing, Location, PaneId, TabId};

    use super::*;
    use crate::colour::{self, token};
    use crate::gpui_prelude::test::{TestSupportExt, TestWindowExt};
    use crate::gpui_prelude::{
        AppContext, Bounds, StyleRefinement, TestAppContext, WindowBounds, WindowOptions,
    };

    fn theme_with(text: &str) -> Theme {
        Theme::from_text(Path::new("/tmp/theme-tabbar.toml"), text).expect("the theme text parses")
    }

    fn shipped() -> Theme {
        theme_with(defaults::THEME_TEXT)
    }

    fn drawn(bar: &TabBar) -> (StyleRefinement, Vec<StyleRefinement>) {
        let mut row_style = None;
        let mut chip_styles = Vec::new();
        let _ = bar.element_with(
            |_, mut chip| {
                chip_styles.push(chip.style().clone());
                chip.into_any_element()
            },
            |mut row| {
                row_style = Some(row.style().clone());
                row.into_any_element()
            },
        );
        (row_style.expect("the bar row draws"), chip_styles)
    }

    fn tab(id: u64, path: &str) -> Tab {
        let pane = Pane::new(PaneId(id), Listing::empty(Location::new_local(path), 0));
        Tab::new(TabId(id), pane)
    }

    fn archive_tab(id: u64, container: &str, inner: &str) -> Tab {
        let at = Location::from_parts(
            Scheme::Archive {
                container: PathBuf::from(container),
            },
            PathBuf::from(inner),
        );
        let pane = Pane::new(PaneId(id), Listing::empty(at, 0));
        Tab::new(TabId(id), pane)
    }

    fn three_tabs() -> Vec<Tab> {
        vec![tab(1, "/tmp/one"), tab(2, "/tmp/two"), tab(3, "/tmp/three")]
    }

    #[test]
    fn three_tabs_give_three_chips_with_an_index_and_a_title() {
        let chips = chips(&three_tabs(), 1, &[false, true, false]);
        assert_eq!(chips.len(), 3);
        let texts: Vec<String> = chips.iter().map(chip_text).collect();
        assert_eq!(texts, ["1 one", "2 two *", "3 three"]);
        assert_eq!(chips[0].index, 1);
        assert_eq!(chips[2].index, 3);
        assert_eq!(chips[2].title, "three");
    }

    #[test]
    fn the_active_chip_follows_the_active_index() {
        let chips = chips(&three_tabs(), 1, &[false, true, false]);
        assert!(!chips[0].active);
        assert!(chips[1].active);
        assert!(!chips[2].active);
    }

    #[test]
    fn only_the_chip_with_a_task_shows_a_dot() {
        let chips = chips(&three_tabs(), 0, &[false, true, false]);
        assert!(!chips[0].task);
        assert!(chips[1].task);
        assert!(!chips[2].task);
        assert!(!chip_text(&chips[0]).ends_with('*'));
    }

    #[test]
    fn a_missing_task_entry_shows_no_dot() {
        let chips = chips(&three_tabs(), 0, &[true]);
        assert!(chips[0].task);
        assert!(!chips[1].task);
        assert_eq!(chip_text(&chips[1]), "2 two");
    }

    #[test]
    fn a_chip_without_a_title_reads_as_the_index() {
        let chip = TabChip {
            index: 1,
            title: String::new(),
            active: false,
            task: false,
            remote: false,
        };
        assert_eq!(chip_text(&chip), "1");
    }

    #[test]
    fn a_digit_selects_a_tab_inside_the_list() {
        assert_eq!(selected_by_digit(3, '2'), Some(1));
        assert_eq!(selected_by_digit(3, '1'), Some(0));
        assert_eq!(selected_by_digit(9, '9'), Some(8));
    }

    #[test]
    fn a_digit_outside_the_list_gives_none() {
        assert_eq!(selected_by_digit(3, '9'), None);
        assert_eq!(selected_by_digit(0, '1'), None);
    }

    #[test]
    fn a_character_that_is_not_a_digit_gives_none() {
        assert_eq!(selected_by_digit(3, 'x'), None);
        assert_eq!(selected_by_digit(3, '0'), None);
    }

    #[test]
    fn archive_tab_title_names_the_archive_and_the_inner_path() {
        let mut tab = archive_tab(1, "/tmp/a.zip", "/inner/sub");
        tab.title = "cached".to_string();
        let chips = chips(&[tab], 0, &[]);
        assert_eq!(chips[0].title, "archive:/tmp/a.zip:/inner/sub");
        assert!(chip_text(&chips[0]).contains("a.zip"));
        assert!(chip_text(&chips[0]).contains("/inner/sub"));
    }

    #[test]
    fn a_hovered_chip_takes_the_theme_hover_tint_and_the_active_chip_keeps_its_own() {
        let theme = Theme::default();
        let mut bar = TabBar::new(chips(&three_tabs(), 1, &[]), theme.clone());
        assert_eq!(bar.hover, None);
        assert_eq!(bar.chip_background(0), None);
        assert_eq!(
            bar.chip_background(1),
            Some(token(&theme, "row", "cursor_bg"))
        );
        bar.hover = Some(2);
        assert_eq!(
            bar.chip_background(2),
            Some(token(&theme, "row", "hover_bg"))
        );
        assert_eq!(bar.chip_background(0), None);
        bar.hover = Some(1);
        assert_eq!(
            bar.chip_background(1),
            Some(token(&theme, "row", "cursor_bg"))
        );
        assert_eq!(bar.chip_background(9), None);
    }

    #[test]
    fn element_with_calls_one_hook_for_each_chip_and_the_bar() {
        let bar = TabBar::new(chips(&three_tabs(), 1, &[]), Theme::default());
        let mut seen = Vec::new();
        let mut bar_seen = false;
        let _ = bar.element_with(
            |index, chip| {
                seen.push(index);
                chip.into_any_element()
            },
            |row| {
                bar_seen = true;
                row.into_any_element()
            },
        );
        assert_eq!(seen, vec![0, 1, 2]);
        assert!(bar_seen);
    }

    fn remote_tab(id: u64, destination: &str, path: &str) -> Tab {
        let at = Location::from_parts(
            Scheme::Ssh {
                destination: destination.to_string(),
                session: bower_shared::SshSession(1),
            },
            PathBuf::from(path),
        );
        let pane = Pane::new(PaneId(id), Listing::empty(at, 0));
        Tab::new(TabId(id), pane)
    }

    #[test]
    fn ssh_pointer_tab_chip_marks_a_remote_tab() {
        let mut remote = remote_tab(2, "box", "/home/ada");
        remote.title = "remote".to_string();
        let local = tab(1, "/tmp/one");
        let chips = chips(&[local, remote], 0, &[]);
        assert!(!chips[0].remote);
        assert!(chips[1].remote);
        assert_eq!(chip_text(&chips[0]), "1 one");
        assert_eq!(chip_text(&chips[1]), "2 remote SSH");
        assert_eq!(REMOTE_MARKER, "SSH");
    }

    #[test]
    fn ssh_pointer_tab_marker_stays_when_a_remote_session_tab_shows_a_local_pane() {
        let mut local = tab(1, "/tmp/one");
        local.ssh_sessions.insert(
            bower_shared::SshSession(3),
            bower_core::SshSessionEntry {
                destination: "box".to_string(),
                state: bower_core::SshState::Ready,
            },
        );
        let chips = chips(&[local], 0, &[]);
        assert!(chips[0].remote);
        assert!(chip_text(&chips[0]).contains(REMOTE_MARKER));
    }

    #[test]
    fn a_rename_changes_the_chip_text() {
        let mut state = AppState::new(tab(1, "/tmp/work"));
        let before = chip_text(&chips(&state.tabs, 0, &[])[0]);
        assert!(rename(&mut state, 0, "Design"));
        let after = chip_text(&chips(&state.tabs, 0, &[])[0]);
        assert_eq!(before, "1 work");
        assert_eq!(after, "1 Design");
    }
    #[test]
    fn the_default_tab_bar_keeps_the_current_look_and_no_corner_radius() {
        let theme = shipped();
        let bar = TabBar::new(chips(&three_tabs(), 1, &[]), theme.clone());
        let (row, chips) = drawn(&bar);

        assert_eq!(row.padding.left, Some(px(8.0).into()));
        assert_eq!(row.padding.right, Some(px(8.0).into()));
        assert_eq!(row.padding.top, Some(px(4.0).into()));
        assert_eq!(row.padding.bottom, Some(px(4.0).into()));
        assert_eq!(row.gap.width, Some(px(4.0).into()));
        assert_eq!(row.corner_radii.top_left, Some(px(0.0).into()));
        assert_eq!(row.corner_radii.top_right, Some(px(0.0).into()));
        assert_eq!(row.corner_radii.bottom_left, Some(px(0.0).into()));
        assert_eq!(row.corner_radii.bottom_right, Some(px(0.0).into()));
        assert_eq!(
            row.background,
            Some(token(&theme, "region", "pane_bg").into())
        );
        assert_eq!(row.text.font_family, None);
        assert_eq!(row.text.font_weight, None);
        assert_eq!(row.border_widths.top, None);
        assert_eq!(row.border_widths.left, None);

        assert_eq!(chips.len(), 3);
        for chip in &chips {
            assert_eq!(chip.padding.left, Some(px(8.0).into()));
            assert_eq!(chip.padding.right, Some(px(8.0).into()));
            assert_eq!(chip.padding.top, Some(px(2.0).into()));
            assert_eq!(chip.padding.bottom, Some(px(2.0).into()));
            assert_eq!(chip.text.font_size, Some(px(12.0).into()));
        }
        assert_eq!(
            chips[1].text.color,
            Some(token(&theme, "row", "name").into())
        );
        assert_eq!(
            chips[0].text.color,
            Some(token(&theme, "row", "meta").into())
        );
        assert_eq!(
            chips[1].background,
            Some(token(&theme, "row", "cursor_bg").into())
        );
        assert_eq!(chips[0].background, None);
        assert_eq!(chips[2].background, None);
    }

    #[test]
    fn a_tabbar_surface_override_reaches_the_bar_and_the_chips() {
        let mut text = defaults::THEME_TEXT.to_string();
        text.push_str(
            "\n[surface.tabbar]\n\
             bg = \"#101112\"\n\
             fg = \"#202122\"\n\
             muted_fg = \"#303132\"\n\
             active_bg = \"#404142\"\n\
             hover_bg = \"#505152\"\n\
             font.family = \"Iosevka\"\n\
             font.size = 15.0\n\
             font.weight = 600.0\n\
             border.color = \"#606162\"\n\
             border.width = 2.0\n\
             radius = 5.0\n\
             opacity = 0.9\n\
             shape.padding_x = 11.0\n\
             shape.padding_y = 12.0\n\
             shape.item_padding_x = 13.0\n\
             shape.item_padding_y = 14.0\n\
             shape.gap = 15.0\n\
             shape.height = 24.0\n",
        );
        let theme = theme_with(&text);
        let mut bar = TabBar::new(chips(&three_tabs(), 1, &[]), theme);
        bar.hover = Some(2);
        let (row, chips) = drawn(&bar);

        assert_eq!(row.padding.left, Some(px(11.0).into()));
        assert_eq!(row.padding.right, Some(px(11.0).into()));
        assert_eq!(row.padding.top, Some(px(12.0).into()));
        assert_eq!(row.padding.bottom, Some(px(12.0).into()));
        assert_eq!(row.gap.width, Some(px(15.0).into()));
        assert_eq!(row.corner_radii.top_left, Some(px(5.0).into()));
        assert_eq!(row.corner_radii.top_right, Some(px(5.0).into()));
        assert_eq!(row.corner_radii.bottom_left, Some(px(5.0).into()));
        assert_eq!(row.corner_radii.bottom_right, Some(px(5.0).into()));
        assert_eq!(row.background, Some(colour::hex("#101112").into()));
        assert_eq!(row.opacity, Some(0.9));
        assert_eq!(row.text.font_family.as_deref(), Some("Iosevka"));
        assert_eq!(row.text.font_weight, Some(FontWeight::from(600.0)));
        assert_eq!(row.text.font_size, Some(px(15.0).into()));
        assert_eq!(row.border_widths.top, Some(px(2.0).into()));
        assert_eq!(row.border_widths.right, Some(px(2.0).into()));
        assert_eq!(row.border_widths.bottom, Some(px(2.0).into()));
        assert_eq!(row.border_widths.left, Some(px(2.0).into()));
        assert_eq!(row.border_color, Some(colour::hex("#606162").into()));

        for chip in &chips {
            assert_eq!(chip.padding.left, Some(px(13.0).into()));
            assert_eq!(chip.padding.right, Some(px(13.0).into()));
            assert_eq!(chip.padding.top, Some(px(14.0).into()));
            assert_eq!(chip.padding.bottom, Some(px(14.0).into()));
            assert_eq!(chip.text.font_size, Some(px(15.0).into()));
            assert_eq!(chip.size.height, Some(px(24.0).into()));
        }
        assert_eq!(chips[1].text.color, Some(colour::hex("#202122").into()));
        assert_eq!(chips[0].text.color, Some(colour::hex("#303132").into()));
        assert_eq!(chips[1].background, Some(colour::hex("#404142").into()));
        assert_eq!(chips[2].background, Some(colour::hex("#505152").into()));
    }

    fn add_style(bar: &TabBar) -> StyleRefinement {
        let mut add = None;
        let _ = bar.element_with_add(
            |_, chip| chip.into_any_element(),
            |row| row.into_any_element(),
            |mut control| {
                add = Some(control.style().clone());
                control.into_any_element()
            },
        );
        add.expect("the add button draws")
    }

    #[test]
    fn the_new_tab_button_takes_the_hover_tint_and_tooltip() {
        let theme = Theme::default();
        let style = surface::resolve(&theme, "tabbar");
        let mut bar = TabBar::new(chips(&three_tabs(), 0, &[]), theme.clone());
        assert!(!bar.add_hover);
        assert_eq!(bar.add_background(), None);
        assert_eq!(bar.add_tooltip(), None);

        let idle = add_style(&bar);
        assert_eq!(idle.background, None);
        assert_eq!(idle.size.width, Some(style.shape.add_button_size.into()));
        assert_eq!(idle.size.height, Some(style.shape.add_button_size.into()));
        assert_eq!(idle.text.font_size, Some(px(style.shape.icon_size).into()));

        bar.add_hover = true;
        assert_eq!(bar.add_background(), Some(token(&theme, "row", "hover_bg")));
        assert_eq!(bar.add_tooltip(), Some("New tab"));
        let hovered = add_style(&bar);
        assert_eq!(
            hovered.background,
            Some(token(&theme, "row", "hover_bg").into())
        );
    }

    #[test]
    fn element_with_add_keeps_the_chips_and_hooks_the_add_button() {
        let bar = TabBar::new(chips(&three_tabs(), 1, &[]), Theme::default());
        let mut seen_chips = Vec::new();
        let mut seen_bar = false;
        let mut seen_add = 0;
        let _ = bar.element_with_add(
            |index, chip| {
                seen_chips.push(index);
                chip.into_any_element()
            },
            |row| {
                seen_bar = true;
                row.into_any_element()
            },
            |add| {
                seen_add += 1;
                add.into_any_element()
            },
        );
        assert_eq!(seen_chips, vec![0, 1, 2]);
        assert!(seen_bar);
        assert_eq!(seen_add, 1);
    }

    struct TabBarProbe {
        bar: TabBar,
    }

    impl Render for TabBarProbe {
        fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
            div().w_full().child(self.bar.element_with_add(
                |index, chip| {
                    chip.id(("probe-chip", index))
                        .test_support()
                        .into_any_element()
                },
                |row| row.id("tab-bar").w_full().test_support().into_any_element(),
                |add| add.test_support().into_any_element(),
            ))
        }
    }

    #[gpui_kit::test]
    fn the_new_tab_button_draws_on_the_right_and_keeps_the_chips_on_the_left(
        cx: &mut TestAppContext,
    ) {
        let theme = Theme::default();
        let bar = TabBar::new(chips(&three_tabs(), 0, &[]), theme.clone());
        let (window, _view) = cx.update(|cx| {
            gpui_kit::init(cx);
            let bounds = Bounds::maximized(None, cx);
            gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    ..Default::default()
                },
                cx,
                |_, cx| cx.new(|_| TabBarProbe { bar }),
            )
            .expect("the test window opens")
        });
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.render_frame(cx);
            let bar_bounds = window.find("tab-bar").bounds();
            let add_bounds = window.find(ADD_BUTTON_ID).bounds();
            let first = window.find(("probe-chip", 0usize)).bounds();
            let second = window.find(("probe-chip", 1usize)).bounds();
            let third = window.find(("probe-chip", 2usize)).bounds();
            let style = surface::resolve(&theme, "tabbar");
            let expected_right = bar_bounds.right() - style.shape.padding_x;
            let gap = (expected_right - add_bounds.right()).as_f32().abs();
            assert!(
                gap < 1.0,
                "the add button must sit at the right edge: {gap}"
            );
            assert!(
                add_bounds.left() > third.right(),
                "the add button must follow the chips"
            );
            assert!(second.left() > first.right());
            assert!(third.left() > second.right());
        })
        .expect("the tab bar frame draws");
    }
}
