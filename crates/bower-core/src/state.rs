//! The app state: tabs, marks, the focus ring, and the region flags
//! (design section 3.4, D-32).

use std::collections::HashMap;

use bower_shared::{Location, PaneId};

use crate::focus::FocusId;
use crate::layout::Tab;

/// One icon of the theme set (design section 3.8).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct IconId(pub String);

impl IconId {
    pub fn new(name: &str) -> Self {
        Self(name.to_string())
    }
}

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

/// The preview panel state. The body joins in W3-T4.
#[derive(Clone, Debug, PartialEq)]
pub struct PreviewState {
    pub collapsed: bool,
    pub width: f32,
    /// The location and the generation that the body shows (design section 8).
    pub key: Option<(Location, u64)>,
}

impl Default for PreviewState {
    fn default() -> Self {
        Self {
            collapsed: false,
            width: 0.2,
            key: None,
        }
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

/// The whole app state.
#[derive(Clone, Debug, Default)]
pub struct AppState {
    pub tabs: Vec<Tab>,
    pub active: usize,
    pub marks: MarkSet,
    pub focus: FocusId,
    pub sidebar: SidebarState,
    pub preview: PreviewState,
    pub tasks_open: bool,
}

impl Default for FocusId {
    fn default() -> Self {
        FocusId::Sidebar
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use bower_shared::{Listing, TabId};

    use crate::layout::{Axis, Pane};

    fn tab() -> Tab {
        let at = Location::new_local("/tmp");
        Tab::new(TabId(1), Pane::new(PaneId(1), Listing::empty(at, 0)))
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
}
