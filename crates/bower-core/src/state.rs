//! The app state: tabs, marks, the focus ring, and the region flags
//! (design section 3.4, D-32).

use std::collections::HashMap;

use bower_preview::{PreviewBody, PreviewKey};
use bower_shared::{Location, PaneId};

use crate::focus::FocusId;
use crate::layout::Tab;
use crate::process::ProcessSpec;

/// One icon of the theme set (design section 3.8).
///
/// The type lives in `bower-shared`, because `bower-preview` names it too
/// (D-36). This re-export keeps the wave 1 path.
pub use bower_shared::IconId;

/// The cancel flag of one task (design section 3.5).
///
/// The type lives in `bower-shared`, because `bower-fs` reads it too (D-37).
pub use bower_shared::CancelToken;

/// The kind of one sidebar row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaceKind {
    Fixed,
    Favorite,
}

/// One sidebar row (design section 7).
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub name: String,
    pub icon: IconId,
    pub at: Location,
    pub kind: PlaceKind,
}

/// The sidebar state.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SidebarState {
    pub places: Vec<Place>,
    pub cursor: usize,
    pub collapsed: bool,
}

impl SidebarState {
    pub fn current(&self) -> Option<&Place> {
        self.places.get(self.cursor)
    }

    pub fn clamp_cursor(&mut self) {
        self.cursor = self.cursor.min(self.places.len().saturating_sub(1));
    }
}

/// The preview panel state (design section 8).
///
/// A collapse and a restore keep `width`, so the panel comes back at its old
/// size (R-9).
#[derive(Clone, Debug)]
pub struct PreviewState {
    /// The body that the panel draws.
    pub body: PreviewBody,
    pub collapsed: bool,
    /// The share of the window that the panel wants (R-9).
    pub width: f32,
    /// The key of the request that the body answers. `None` means no request.
    pub key: Option<PreviewKey>,
}

impl Default for PreviewState {
    fn default() -> Self {
        Self {
            body: PreviewBody::Message("no preview".to_string()),
            collapsed: false,
            width: 0.2,
            key: None,
        }
    }
}

impl PreviewState {
    /// Flip the panel and report the new state. The width stays (R-9).
    pub fn toggle(&mut self) -> bool {
        self.collapsed = !self.collapsed;
        self.collapsed
    }

    /// Collapse the panel and report the new state. The width stays (R-9).
    pub fn collapse(&mut self) -> bool {
        self.collapsed = true;
        self.collapsed
    }

    /// Restore the panel and report the new state. The width stays (R-9).
    pub fn restore(&mut self) -> bool {
        self.collapsed = false;
        self.collapsed
    }
}

/// The marked entries. A mark belongs to the app, so it survives a tab change
/// (R-25).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MarkSet {
    rows: HashMap<Location, ()>,
}

impl MarkSet {
    pub fn insert(&mut self, at: Location) {
        self.rows.insert(at, ());
    }

    pub fn remove(&mut self, at: &Location) {
        self.rows.remove(at);
    }

    /// Flip one mark and report the new state.
    pub fn toggle(&mut self, at: Location) -> bool {
        if self.rows.remove(&at).is_some() {
            false
        } else {
            self.rows.insert(at, ());
            true
        }
    }

    pub fn contains(&self, at: &Location) -> bool {
        self.rows.contains_key(at)
    }

    pub fn clear(&mut self) {
        self.rows.clear();
    }

    pub fn len(&self) -> usize {
        self.rows.len()
    }

    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    /// The marks in a stable order, for a plan or a test.
    pub fn sorted(&self) -> Vec<Location> {
        let mut rows: Vec<Location> = self.rows.keys().cloned().collect();
        rows.sort_by(|left, right| left.path.cmp(&right.path));
        rows
    }
}

/// The visible row count of one page step before the view measures a page.
const PAGE_ROWS: usize = 40;

/// The whole app state.
#[derive(Clone, Debug)]
pub struct AppState {
    pub tabs: Vec<Tab>,
    pub active: usize,
    /// The index that `tab:select` activates (R-43, R-56).
    pub tab_select: usize,
    pub marks: MarkSet,
    pub focus: FocusId,
    pub sidebar: SidebarState,
    pub preview: PreviewState,
    pub tasks_open: bool,
    pub task_cursor: usize,
    /// True while the command palette draws (R-42).
    pub palette_open: bool,
    /// The typed query of the palette, and the `:` line (R-70).
    pub palette_query: String,
    /// The row under the palette cursor.
    pub palette_cursor: usize,
    /// The columns of every pane row (R-35).
    pub linemode: bower_config::LineMode,
    /// The visible row count of one page step (R-3).
    pub page_rows: usize,
    /// The first row of the range that `select:visual` opens (R-26).
    pub visual_start: Option<usize>,
    /// The child process that the view starts after a command run (D-43).
    ///
    /// A command never starts a child. It stores the description here, and
    /// the view reads the field after the run and clears it.
    pub open_request: Option<ProcessSpec>,
}

impl Default for AppState {
    fn default() -> Self {
        Self {
            tabs: Vec::new(),
            active: 0,
            tab_select: 0,
            marks: MarkSet::default(),
            focus: FocusId::Sidebar,
            sidebar: SidebarState::default(),
            preview: PreviewState::default(),
            tasks_open: false,
            task_cursor: 0,
            palette_open: false,
            palette_query: String::new(),
            palette_cursor: 0,
            linemode: bower_config::LineMode::default(),
            page_rows: PAGE_ROWS,
            visual_start: None,
            open_request: None,
        }
    }
}

impl AppState {
    /// A state with one tab.
    pub fn new(tab: Tab) -> Self {
        let focus = FocusId::Pane(tab.focus);
        Self {
            tabs: vec![tab],
            active: 0,
            marks: MarkSet::default(),
            focus,
            ..Self::default()
        }
    }

    pub fn active_tab(&self) -> Option<&Tab> {
        self.tabs.get(self.active)
    }

    /// Keep the task cursor inside a list of `len` tasks.
    pub fn clamp_task_cursor(&mut self, len: usize) {
        self.task_cursor = self.task_cursor.min(len.saturating_sub(1));
    }

    pub fn active_tab_mut(&mut self) -> Option<&mut Tab> {
        self.tabs.get_mut(self.active)
    }

    /// The regions in walk order: sidebar, each pane, preview (D-32).
    pub fn focus_order(&self) -> Vec<FocusId> {
        let mut order = vec![FocusId::Sidebar];
        if let Some(tab) = self.active_tab() {
            for pane in tab.root.leaves() {
                order.push(FocusId::Pane(pane));
            }
        }
        order.push(FocusId::Preview);
        order
    }

    /// The position of the focus in the walk order.
    pub fn focus_index(&self) -> Option<usize> {
        self.focus_order().iter().position(|id| *id == self.focus)
    }

    /// Move the focus one region forward and wrap at the end.
    pub fn focus_next(&mut self) -> bool {
        let order = self.focus_order();
        if order.is_empty() {
            return false;
        }
        let at = self.focus_index().map(|index| index + 1).unwrap_or(0);
        self.focus = order[at % order.len()];
        true
    }

    /// Move the focus one region backward and wrap at the start.
    pub fn focus_prev(&mut self) -> bool {
        let order = self.focus_order();
        if order.is_empty() {
            return false;
        }
        let at = self.focus_index().unwrap_or(0);
        let back = (at + order.len() - 1) % order.len();
        self.focus = order[back];
        true
    }

    /// The pane under the focus, when the focus sits on a pane.
    pub fn focused_pane(&self) -> Option<PaneId> {
        match self.focus {
            FocusId::Pane(id) => Some(id),
            _ => None,
        }
    }

    /// The key of one row, for a preview request.
    ///
    /// A panel scroll arrives in a later release, so `scroll` stays 0 (R-24).
    fn key_of(&self, pane: PaneId, index: usize) -> Option<PreviewKey> {
        let tab = self.active_tab()?;
        let pane = tab.panes.get(&pane)?;
        let entry = pane.listing.get(index)?;
        Some(PreviewKey {
            at: pane.at.join(&entry.name),
            generation: pane.listing.generation,
            scroll: 0,
        })
    }

    /// Route a hover from one pane row (R-72).
    ///
    /// Only the pane under the focus sends a request. A hover in the other
    /// pane changes no cursor and no focus, and it gives `None`.
    pub fn hover(&mut self, pane: PaneId, index: usize) -> Option<PreviewKey> {
        if self.focus != FocusId::Pane(pane) {
            return None;
        }
        self.key_of(pane, index)
    }

    /// Route a press from one pane row (R-72).
    ///
    /// A press takes the focus and moves the cursor of that pane. A press on a
    /// pane that the tab lacks, or past the last row, changes nothing.
    pub fn press(&mut self, pane: PaneId, index: usize) -> Option<PreviewKey> {
        let key = self.key_of(pane, index)?;
        let tab = self.active_tab_mut()?;
        tab.panes.get_mut(&pane)?.cursor = index;
        self.focus = FocusId::Pane(pane);
        Some(key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    use bower_shared::{Entry, Listing, TabId};

    use bower_config::LineMode;

    use crate::layout::{Axis, Pane};

    fn tab() -> Tab {
        let at = Location::new_local("/tmp");
        Tab::new(TabId(1), Pane::new(PaneId(1), Listing::empty(at, 0)))
    }

    /// A listing of two files with generation 7.
    fn two_file_listing() -> Listing {
        Listing {
            at: Location::new_local("/tmp"),
            entries: Arc::from(vec![Entry::file("a"), Entry::file("b")]),
            generation: 7,
            readable: true,
            truncated: false,
        }
    }

    /// A tab of two panes, each with two rows, and the focus on pane one.
    fn two_pane_state() -> AppState {
        let mut tab = tab();
        tab.split(Axis::Horizontal, 0.5).unwrap();
        for pane in tab.panes.values_mut() {
            pane.listing = two_file_listing();
        }
        AppState::new(tab)
    }

    fn cursor_of(state: &AppState, pane: PaneId) -> usize {
        state.active_tab().unwrap().panes.get(&pane).unwrap().cursor
    }

    #[test]
    fn a_new_state_starts_in_name_mode() {
        assert_eq!(AppState::default().linemode, LineMode::Name);
    }

    #[test]
    fn a_mark_flips_and_survives_a_tab_change() {
        let mut marks = MarkSet::default();
        let at = Location::new_local("/tmp/a");
        assert!(marks.toggle(at.clone()));
        assert!(marks.contains(&at));
        assert!(!marks.toggle(at.clone()));
        assert!(marks.is_empty());
        marks.insert(at.clone());
        assert_eq!(marks.sorted(), vec![at]);
    }

    #[test]
    fn the_walk_visits_four_regions_and_wraps() {
        let mut tab = tab();
        tab.split(Axis::Horizontal, 0.5).unwrap();
        let mut state = AppState::new(tab);
        state.focus = FocusId::Sidebar;
        assert_eq!(state.focus_order().len(), 4);
        assert!(state.focus_next());
        assert_eq!(state.focus, FocusId::Pane(PaneId(1)));
        assert!(state.focus_next());
        assert_eq!(state.focus, FocusId::Pane(PaneId(2)));
        assert!(state.focus_next());
        assert_eq!(state.focus, FocusId::Preview);
        assert!(state.focus_next());
        assert_eq!(state.focus, FocusId::Sidebar);
        assert!(state.focus_prev());
        assert_eq!(state.focus, FocusId::Preview);
    }

    #[test]
    fn the_sidebar_cursor_stays_inside() {
        let mut sidebar = SidebarState::default();
        sidebar.clamp_cursor();
        assert_eq!(sidebar.cursor, 0);
        assert!(sidebar.current().is_none());
    }

    #[test]
    fn a_hover_in_the_other_pane_sends_no_request() {
        let mut state = two_pane_state();
        assert!(state.hover(PaneId(2), 1).is_none());
        assert_eq!(state.focus, FocusId::Pane(PaneId(1)));
        assert_eq!(cursor_of(&state, PaneId(1)), 0);
        assert_eq!(cursor_of(&state, PaneId(2)), 0);
    }

    #[test]
    fn a_hover_in_the_focused_pane_names_the_row() {
        let mut state = two_pane_state();
        let key = state.hover(PaneId(1), 1).expect("the pane holds the focus");
        assert_eq!(key.generation, 7);
        assert_eq!(key.scroll, 0);
        assert_eq!(key.at.path, std::path::Path::new("/tmp/b"));
        assert_eq!(cursor_of(&state, PaneId(1)), 0);
    }

    #[test]
    fn a_press_moves_the_focus_and_the_cursor() {
        let mut state = two_pane_state();
        let key = state.press(PaneId(2), 1).expect("the pane holds two rows");
        assert_eq!(key.at.path, std::path::Path::new("/tmp/b"));
        assert_eq!(state.focus, FocusId::Pane(PaneId(2)));
        assert_eq!(cursor_of(&state, PaneId(2)), 1);
    }

    #[test]
    fn a_press_past_the_last_row_gives_none() {
        let mut state = two_pane_state();
        assert!(state.press(PaneId(2), 99).is_none());
    }

    #[test]
    fn a_collapse_keeps_the_preview_width() {
        let mut preview = PreviewState {
            width: 0.31,
            ..PreviewState::default()
        };
        assert!(preview.collapse());
        assert!(preview.collapsed);
        assert_eq!(preview.width, 0.31);
        assert!(!preview.toggle());
        assert!(!preview.collapsed);
        assert_eq!(preview.width, 0.31);
        assert!(preview.toggle());
        assert!(preview.collapsed);
        assert!(!preview.restore());
        assert!(!preview.collapsed);
        assert_eq!(preview.width, 0.31);
    }

    #[test]
    fn the_task_cursor_clamps_to_the_list_length() {
        let mut state = AppState::default();
        assert_eq!(state.task_cursor, 0);
        state.task_cursor = 4;
        state.clamp_task_cursor(3);
        assert_eq!(state.task_cursor, 2);
        state.clamp_task_cursor(0);
        assert_eq!(state.task_cursor, 0);
    }
}
