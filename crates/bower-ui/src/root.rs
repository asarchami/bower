//! The window root: the sidebar, the tab bar, the pane list, and the preview
//! in one view tree (design sections 1, 6, 7, and 8).
//!
//! The root holds one app state and one theme. A caller attaches the pane list
//! that the window builds, so the middle region draws a real list.

use bower_config::{LineMode, Theme};
use bower_core::{AppState, FocusId, Pane, Tab};
use bower_preview::PreviewBody;

use crate::colour::hex;
use crate::gpui_prelude::component::list::ListState;
// An explicit list, because the prelude glob also brings gpui's `test` name.
use crate::gpui_prelude::{
    Context, Div, Entity, IntoElement, ParentElement, Render, Rgba, Styled, Window, div, px,
    relative,
};
use crate::pane::{PaneDelegate, PaneView, RowSource};
use crate::preview::PreviewView;
use crate::sidebar::SidebarView;
use crate::tabbar::{TabBar, chips};

/// The width share of the sidebar (R-1).
const SIDEBAR_SHARE: f32 = 0.18;

/// The width share of the preview panel (R-1).
const PREVIEW_SHARE: f32 = 0.20;

/// The preview text before the first hover (design section 8).
pub const SELECT_ENTRY: &str = "Select an entry";

/// The row text of the focused pane of the active tab (design section 5).
///
/// The helper reads the state only, so a test proves the row set with no
/// window.
pub fn boot_rows(state: &AppState) -> Vec<String> {
    let Some(pane) = focus_pane(state) else {
        return Vec::new();
    };
    let marked = vec![false; pane.listing.entries.len()];
    let rows = RowSource::new(pane, LineMode::Name, marked);
    (0..rows.count()).map(|index| rows.label(index)).collect()
}

/// The focused pane of the active tab.
fn focus_pane(state: &AppState) -> Option<&Pane> {
    state.active_tab().and_then(Tab::focused)
}

/// The view tree of one window (design section 1).
pub struct Root {
    pub state: AppState,
    pub theme: Theme,
    /// The pane list of the active tab. `None` before the window builds it.
    pub list: Option<Entity<ListState<PaneDelegate>>>,
    pub sidebar: SidebarView,
    pub tabbar: TabBar,
    pub preview: PreviewView,
}

impl Root {
    /// Build the three regions of one app state.
    pub fn new(state: AppState, theme: Theme) -> Self {
        let focused = state.focus == FocusId::Sidebar;
        let sidebar = SidebarView::new(state.sidebar.clone(), focused, theme.clone());
        let tabbar = TabBar::new(chips(&state.tabs, state.active, &[]), theme.clone());
        let mut preview = PreviewView::new(theme.clone());
        preview.state.body = PreviewBody::Message(SELECT_ENTRY.to_string());
        Self {
            state,
            theme,
            list: None,
            sidebar,
            tabbar,
            preview,
        }
    }

    /// Attach the pane list that the window builds (design section 5).
    pub fn with_pane_list(mut self, list: Entity<ListState<PaneDelegate>>) -> Self {
        self.list = Some(list);
        self
    }

    fn colour(&self, group: &str, name: &str, fallback: &str) -> Rgba {
        let value = self.theme.color(group, name).unwrap_or(fallback);
        hex(value)
    }

    /// The middle column: the tab bar over the pane list.
    fn main_column(&self, text_colour: Rgba) -> Div {
        let body = match &self.list {
            Some(list) => div()
                .flex()
                .flex_col()
                .flex_1()
                .child(PaneView::element(list)),
            None => {
                let at = focus_pane(&self.state)
                    .map(|pane| pane.at.to_string())
                    .unwrap_or_default();
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .px(px(8.0))
                    .py(px(4.0))
                    .text_size(px(12.0))
                    .text_color(text_colour)
                    .child(at)
            }
        };
        div()
            .flex()
            .flex_col()
            .flex_1()
            .child(self.tabbar.element())
            .child(body)
    }
}

/// One region of the row: a width share, a background, and a left border.
fn region(share: f32, background: Rgba, border: Rgba, body: Div) -> Div {
    div()
        .flex()
        .flex_col()
        .h_full()
        .w(relative(share))
        .bg(background)
        .border_l_1()
        .border_color(border)
        .child(body)
}

impl Render for Root {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let background = self.colour("region", "pane_bg", "#1b1b1f");
        let border = self.colour("region", "border", "#8a8a8a");
        let text_colour = self.colour("row", "name", "#e6e6e6");
        let sidebar = self.sidebar.element();
        let preview = self.preview.element();
        let main = self.main_column(text_colour);
        div()
            .flex()
            .flex_row()
            .size_full()
            .bg(background)
            .child(region(SIDEBAR_SHARE, background, border, sidebar))
            .child(main)
            .child(region(PREVIEW_SHARE, background, border, preview))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use bower_shared::{Entry, Listing, Location, PaneId, TabId};

    use super::*;

    /// One tab with three entries.
    fn state() -> AppState {
        let at = Location::new_local("/tmp/one");
        let listing = Listing {
            at,
            entries: Arc::from(vec![
                Entry::file("alpha.txt"),
                Entry::file("beta.txt"),
                Entry::file("gamma.txt"),
            ]),
            generation: 0,
            readable: true,
            truncated: false,
        };
        AppState::new(Tab::new(TabId(1), Pane::new(PaneId(1), listing)))
    }

    #[test]
    fn the_boot_rows_hold_the_three_names_of_the_focused_pane() {
        let state = state();
        assert_eq!(boot_rows(&state), ["alpha.txt", "beta.txt", "gamma.txt"]);
    }

    #[test]
    fn one_tab_gives_one_chip_one_pane_and_the_same_rows() {
        let root = Root::new(state(), Theme::default());
        assert_eq!(root.state.tabs.len(), 1);
        assert_eq!(root.state.active_tab().map(|tab| tab.panes.len()), Some(1));
        assert_eq!(root.tabbar.chips.len(), 1);
        assert_eq!(root.tabbar.chips[0].title, "one");
        assert!(root.sidebar.rows().is_empty());
        assert!(root.list.is_none());
        assert_eq!(root.preview.rows()[0].1, SELECT_ENTRY);
        assert_eq!(
            boot_rows(&root.state),
            ["alpha.txt", "beta.txt", "gamma.txt"]
        );
    }

    #[test]
    fn a_state_without_a_tab_gives_no_rows() {
        let empty = AppState::default();
        assert!(boot_rows(&empty).is_empty());
    }
}
