//! The tab bar: one chip for each tab (R-56, design section 6).
//!
//! A chip shows the index, a dot when a task runs in the tab, and the title.
//! A digit from `1` to `9` selects a tab (R-56).

use bower_config::Theme;
use bower_core::Tab;
use bower_shared::Scheme;

use crate::colour::token;
// An explicit list, because the prelude glob also brings gpui's `test` name.
use crate::gpui_prelude::{
    Context, Div, IntoElement, ParentElement, Render, Styled, Window, div, px,
};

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
}

impl TabBar {
    /// Build the tab bar from one chip list and one theme.
    pub fn new(chips: Vec<TabChip>, theme: Theme) -> Self {
        Self { chips, theme }
    }

    /// The row of chips.
    pub fn element(&self) -> Div {
        let text_colour = token(&self.theme, "row", "name");
        let muted_colour = token(&self.theme, "row", "meta");
        let active_bg = token(&self.theme, "row", "cursor_bg");
        let mut row = div().flex().flex_row().gap(px(4.0)).px(px(8.0)).py(px(4.0));
        for chip in &self.chips {
            let mut chip_row = div()
                .flex()
                .flex_row()
                .px(px(8.0))
                .py(px(2.0))
                .text_size(px(12.0))
                .text_color(if chip.active {
                    text_colour
                } else {
                    muted_colour
                })
                .child(chip_text(chip));
            if chip.active {
                chip_row = chip_row.bg(active_bg);
            }
            row = row.child(chip_row);
        }
        row
    }
}

impl Render for TabBar {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        self.element()
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use bower_core::{AppState, Pane, rename};
    use bower_shared::{Listing, Location, PaneId, TabId};

    use super::*;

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
    fn a_rename_changes_the_chip_text() {
        let mut state = AppState::new(tab(1, "/tmp/work"));
        let before = chip_text(&chips(&state.tabs, 0, &[])[0]);
        assert!(rename(&mut state, 0, "Design"));
        let after = chip_text(&chips(&state.tabs, 0, &[])[0]);
        assert_eq!(before, "1 work");
        assert_eq!(after, "1 Design");
    }
}
