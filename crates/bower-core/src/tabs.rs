//! The tab list: duplicate, close, rename, swap, step, and activate (R-43,
//! D-13, design section 6).
//!
//! One tab holds one pane tree and one focus. A swap moves a tab with its
//! whole tree, and the app keeps the active tab active by its id.

use bower_shared::{Listing, PaneId, TabId};

use crate::FocusId;
use crate::layout::{Pane, Tab};
use crate::ssh::bind_in_tab;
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
    let source = state.active_tab()?.focused()?.at.clone();
    let pane_id = next_pane_id(state);
    let defaults = state.config.pane_defaults.clone();
    let pane = Pane::with_defaults(pane_id, Listing::empty(source.clone(), 0), defaults);
    let mut tab = Tab::new(id, pane);
    let bound = bind_in_tab(&mut tab, &mut state.next_ssh_session, &source);
    if bound != source {
        let pane = tab
            .panes
            .get_mut(&pane_id)
            .expect("the new tab holds its pane");
        pane.at = bound.clone();
        pane.listing = Listing::empty(bound, 0);
    }
    state.tabs.push(tab);
    state.active = state.tabs.len() - 1;
    Some(state.active)
}

/// Remove one tab from the list (R-43, R-95).
///
/// The active index stays inside the list. The last tab stays open, because
/// the window holds no view without a tab.
pub fn close(state: &mut AppState, index: usize) -> bool {
    if index >= state.tabs.len() || state.tabs.len() < 2 {
        return false;
    }
    state.tabs.remove(index);
    if index < state.active {
        state.active -= 1;
    }
    state.active = state.active.min(state.tabs.len() - 1);
    sync_focus_to_active_tab(state);
    true
}

/// Move a stale pane focus to the focused pane of the active tab.
fn sync_focus_to_active_tab(state: &mut AppState) {
    let Some(tab) = state.tabs.get(state.active) else {
        return;
    };
    let valid = match state.focus {
        FocusId::Pane(id) | FocusId::Breadcrumb(id) => tab.panes.contains_key(&id),
        FocusId::Sidebar => true,
    };
    if !valid {
        state.focus = FocusId::Pane(tab.focus);
    }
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
    sync_focus_to_active_tab(state);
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
        sync_focus_to_active_tab(state);
    }
    state.active
}

/// Move the active index back and wrap at the start (R-43).
pub fn prev(state: &mut AppState) -> usize {
    if !state.tabs.is_empty() {
        state.active = (state.active + state.tabs.len() - 1) % state.tabs.len();
        sync_focus_to_active_tab(state);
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
    sync_focus_to_active_tab(state);
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::{Axis, PaneDefaults};
    use bower_fs::SortKey;
    use bower_shared::Location;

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
    fn closing_the_active_tab_moves_a_pane_focus_to_the_new_active_tab() {
        let mut state = two_tab_state();
        state.active = 1;
        state.focus = FocusId::Pane(PaneId(3));
        assert!(close(&mut state, 1));
        assert_eq!(state.active, 0);
        assert_eq!(state.focus, FocusId::Pane(PaneId(1)));
    }

    #[test]
    fn switching_tabs_moves_a_pane_focus_to_the_new_active_tab() {
        let mut state = two_tab_state();
        state.focus = FocusId::Pane(PaneId(1));
        assert!(activate(&mut state, 1));
        assert_eq!(state.focus, FocusId::Pane(PaneId(3)));
        state.focus = FocusId::Pane(PaneId(3));
        assert_eq!(next(&mut state), 0);
        assert_eq!(state.focus, FocusId::Pane(PaneId(1)));
        assert_eq!(prev(&mut state), 1);
        assert_eq!(state.focus, FocusId::Pane(PaneId(3)));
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
    fn a_close_of_the_last_tab_is_rejected() {
        let mut state = one_tab_state();
        assert!(!close(&mut state, 0));
        assert_eq!(state.tabs.len(), 1);
        assert_eq!(state.active, 0);
        assert!(!close(&mut state, 4));
    }

    #[test]
    fn a_close_keeps_the_active_index_inside_the_list() {
        let mut state = two_tab_state();
        state.active = 1;
        assert!(close(&mut state, 0));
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
    fn a_duplicate_inherits_the_pane_defaults() {
        let at = Location::new_local("/tmp/work");
        let pane = Pane::new(PaneId(1), Listing::empty(at, 0));
        let mut state = AppState::new(Tab::new(TabId(1), pane));
        state.config.pane_defaults = PaneDefaults {
            show_hidden: true,
            sort: SortKey::Size,
            reverse: true,
            view_mode: bower_config::ViewMode::Icons,
            details_columns: vec![
                bower_config::DetailsColumn::Size,
                bower_config::DetailsColumn::Modified,
                bower_config::DetailsColumn::Permissions,
            ],
            ..PaneDefaults::default()
        };
        let index = duplicate(&mut state, TabId(2)).expect("one new tab");
        let pane = state.tabs[index].focused().expect("the new pane");
        assert!(pane.show_hidden);
        assert_eq!(pane.sort, SortKey::Size);
        assert!(pane.reverse);
        assert_eq!(pane.view_mode, bower_config::ViewMode::Icons);
        assert_eq!(
            pane.details_columns,
            vec![
                bower_config::DetailsColumn::Size,
                bower_config::DetailsColumn::Modified,
                bower_config::DetailsColumn::Permissions,
            ]
        );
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
