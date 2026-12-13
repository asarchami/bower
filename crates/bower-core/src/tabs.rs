//! The tab list: duplicate, close, rename, swap, step, and activate (R-43,
//! D-13, design section 6).
//!
//! One tab holds one pane tree and one focus. A swap moves a tab with its
//! whole tree, and the app keeps the active tab active by its id.

use bower_shared::{Listing, Location, PaneId, TabId};

use crate::layout::{Pane, Tab};
use crate::state::AppState;

/// The next free tab id: one more than the highest id in the list.
pub(crate) fn next_id(state: &AppState) -> TabId {
    let max = state.tabs.iter().map(|tab| tab.id.0).max().unwrap_or(0);
    TabId(max + 1)
}

/// The pane id of a new tab: one more than the highest pane id in the list.
fn next_pane_id(state: &AppState) -> PaneId {
    let max = state
        .tabs
        .iter()
        .flat_map(|tab| tab.panes.keys())
        .map(|id| id.0)
        .max()
        .unwrap_or(0);
    PaneId(max + 1)
}

/// Append a tab at the directory of the active pane and activate it (R-43).
///
/// The new tab holds one pane and an empty listing at that directory. A state
/// without a tab gives `None`.
pub fn duplicate(state: &mut AppState, id: TabId) -> Option<usize> {
    let at = state.active_tab()?.focused()?.at.clone();
    let pane = Pane::new(next_pane_id(state), Listing::empty(at, 0));
    state.tabs.push(Tab::new(id, pane));
    state.active = state.tabs.len() - 1;
    Some(state.active)
}

/// Remove one tab from the list (R-43).
///
/// The active index stays inside the list. A close of the last tab opens one
/// tab at `home`, because the window stays open (design section 6).
pub fn close(state: &mut AppState, index: usize, home: &Location) -> bool {
    if index >= state.tabs.len() {
        return false;
    }
    state.tabs.remove(index);
    if state.tabs.is_empty() {
        let pane = Pane::new(PaneId(1), Listing::empty(home.clone(), 0));
        state.tabs.push(Tab::new(next_id(state), pane));
        state.active = 0;
        return true;
    }
    if index < state.active {
        state.active -= 1;
    }
    state.active = state.active.min(state.tabs.len() - 1);
    true
}

/// Close every tab except the active one (R-94).
///
/// The active tab keeps its panes, its listing, and its cursor. A list with
/// one tab closes nothing, and the call answers 0.
pub fn close_others(state: &mut AppState) -> usize {
    if state.tabs.len() < 2 {
        return 0;
    }
    let Some(active) = state.tabs.get(state.active).cloned() else {
        return 0;
    };
    let closed = state.tabs.len() - 1;
    state.tabs = vec![active];
    state.active = 0;
    closed
}

/// Set the title of one tab (R-43, R-56).
///
/// An empty title or an index outside the list gives `false`.
pub fn rename(state: &mut AppState, index: usize, title: &str) -> bool {
    if title.is_empty() {
        return false;
    }
    match state.tabs.get_mut(index) {
        Some(tab) => {
            tab.title = title.to_string();
            true
        }
        None => false,
    }
}

/// Swap two tabs and keep the active tab active by its id.
///
/// An index outside the list gives `false`.
pub fn swap(state: &mut AppState, first: usize, second: usize) -> bool {
    if first >= state.tabs.len() || second >= state.tabs.len() {
        return false;
    }
    let active = state.active_tab().map(|tab| tab.id);
    state.tabs.swap(first, second);
    if let Some(id) = active
        && let Some(index) = state.tabs.iter().position(|tab| tab.id == id)
    {
        state.active = index;
    }
    true
}

/// Move the active index forward and wrap at the end (R-43).
pub fn next(state: &mut AppState) -> usize {
    if !state.tabs.is_empty() {
        state.active = (state.active + 1) % state.tabs.len();
    }
    state.active
}

/// Move the active index back and wrap at the start (R-43).
pub fn prev(state: &mut AppState) -> usize {
    if !state.tabs.is_empty() {
        state.active = (state.active + state.tabs.len() - 1) % state.tabs.len();
    }
    state.active
}

/// Make one tab active (R-43).
///
/// An index outside the list gives `false`.
pub fn activate(state: &mut AppState, index: usize) -> bool {
    if index >= state.tabs.len() {
        return false;
    }
    state.active = index;
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::Axis;

    fn pane(id: u64, path: &str) -> Pane {
        Pane::new(PaneId(id), Listing::empty(Location::new_local(path), 0))
    }

    fn one_tab_state() -> AppState {
        AppState::new(Tab::new(TabId(1), pane(1, "/tmp")))
    }

    /// Two tabs: the first holds two panes and the second holds one pane.
    fn two_tab_state() -> AppState {
        let mut first = Tab::new(TabId(1), pane(1, "/tmp"));
        first.split(Axis::Horizontal, 0.5).expect("the first split");
        let second = Tab::new(TabId(2), pane(3, "/var"));
        let mut state = AppState::new(first);
        state.tabs.push(second);
        state
    }

    #[test]
    fn a_swap_keeps_both_pane_trees_and_the_active_tab() {
        let mut state = two_tab_state();
        let first_tree = state.tabs[0].root.leaves();
        let second_tree = state.tabs[1].root.leaves();
        assert!(swap(&mut state, 0, 1));
        assert_eq!(state.tabs[0].id, TabId(2));
        assert_eq!(state.tabs[1].id, TabId(1));
        assert_eq!(state.tabs[0].root.leaves(), second_tree);
        assert_eq!(state.tabs[1].root.leaves(), first_tree);
        assert_eq!(state.tabs[0].panes.len(), 1);
        assert_eq!(state.tabs[1].panes.len(), 2);
        assert_eq!(state.active, 1);
        assert_eq!(state.active_tab().expect("the active tab").id, TabId(1));
    }

    #[test]
    fn a_close_of_the_last_tab_opens_the_home_directory() {
        let mut state = one_tab_state();
        let home = Location::new_local("/home/test");
        assert!(close(&mut state, 0, &home));
        assert_eq!(state.tabs.len(), 1);
        assert_eq!(state.active, 0);
        let tab = state.active_tab().expect("the new tab");
        assert_eq!(tab.focused().expect("the pane").at, home);
        assert!(tab.focused().expect("the pane").listing.is_empty());
        assert!(!close(&mut state, 4, &home));
    }

    #[test]
    fn a_close_keeps_the_active_index_inside_the_list() {
        let mut state = two_tab_state();
        state.active = 1;
        assert!(close(&mut state, 0, &Location::new_local("/home/test")));
        assert_eq!(state.tabs.len(), 1);
        assert_eq!(state.active, 0);
        assert_eq!(state.tabs[0].id, TabId(2));
    }

    #[test]
    fn a_close_others_keeps_the_active_tab() {
        let mut state = one_tab_state();
        state.tabs.push(state.tabs[0].clone());
        state.tabs.push(state.tabs[0].clone());
        state.active = 1;
        let kept = state.tabs[1].id;
        assert_eq!(close_others(&mut state), 2);
        assert_eq!(state.tabs.len(), 1);
        assert_eq!(state.tabs[0].id, kept);
        assert_eq!(state.active, 0);
        assert_eq!(close_others(&mut state), 0);
    }

    #[test]
    fn a_duplicate_copies_the_active_directory_and_activates_the_tab() {
        let at = Location::new_local("/tmp/work");
        let pane = Pane::new(PaneId(1), Listing::empty(at.clone(), 3));
        let mut state = AppState::new(Tab::new(TabId(1), pane));
        let index = duplicate(&mut state, TabId(2)).expect("one new tab");
        assert_eq!(index, 1);
        assert_eq!(state.active, 1);
        let tab = state.active_tab().expect("the new tab");
        assert_eq!(tab.id, TabId(2));
        assert_eq!(tab.len(), 1);
        assert_eq!(tab.focused().expect("the pane").at, at);
        assert!(tab.focused().expect("the pane").listing.is_empty());
    }

    #[test]
    fn a_duplicate_without_a_tab_gives_none() {
        let mut state = AppState::default();
        assert!(duplicate(&mut state, TabId(1)).is_none());
    }

    #[test]
    fn an_empty_title_fails_and_a_real_title_changes_the_tab() {
        let mut state = one_tab_state();
        assert!(!rename(&mut state, 0, ""));
        assert!(rename(&mut state, 0, "Work"));
        assert_eq!(state.tabs[0].title, "Work");
        assert!(!rename(&mut state, 4, "Work"));
    }

    #[test]
    fn a_step_wraps_and_an_outside_activation_fails() {
        let mut state = two_tab_state();
        assert_eq!(next(&mut state), 1);
        assert_eq!(next(&mut state), 0);
        assert_eq!(prev(&mut state), 1);
        assert_eq!(prev(&mut state), 0);
        assert!(!activate(&mut state, 2));
        assert!(activate(&mut state, 1));
        assert_eq!(state.active, 1);
    }
}
