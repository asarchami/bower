//! The screen reader names and the focus walk (design section 14, N-7, D-32).
//!
//! The kit reports the AccessKit roles. This module holds the name of each
//! region, the name of one row, and the walk order of the focus ring. A view
//! reads a constant or a function, so no view holds a lone name.

use bower_core::{AppState, FocusId};
use bower_shared::PaneId;

/// The name of the sidebar region (design section 14).
pub const REGION_SIDEBAR: &str = "Sidebar";
/// The name of the file pane region (design section 14).
pub const REGION_PANE: &str = "Files pane";
/// The name of the tab bar region.
pub const REGION_TABS: &str = "Tab bar";
/// The name of the task list region (design section 13).
pub const REGION_TASKS: &str = "Task list";

/// The state word of a marked row (R-25).
pub const ROW_MARKED: &str = "marked";
/// The state word of the row under the cursor.
pub const ROW_CURRENT: &str = "current";
/// The action text of a running task (R-30).
pub const CANCEL_ACTION: &str = "cancel";

/// The screen reader name of the current-search query field (N-42).
pub const SEARCH_FIELD: &str = "Search";
/// The screen reader name of the current-search confirm button (N-42).
pub const SEARCH_OK: &str = "OK";
/// The screen reader name of the current-search select-all button (N-42).
pub const SEARCH_SELECT_ALL: &str = "Select all";
/// The screen reader name of the recursive-search query field (N-42).
pub const RECURSIVE_SEARCH_FIELD: &str = "Recursive search";

/// Append one state word to a screen reader name.
fn add_state(text: &mut String, state: &str) {
    text.push_str(", ");
    text.push_str(state);
}

/// The name of one pane stop.
///
/// The first two panes read as a word, so a stop names no digit.
fn pane_name(id: PaneId) -> String {
    match id.0 {
        1 => "Pane one".to_string(),
        2 => "Pane two".to_string(),
        other => format!("Pane {other}"),
    }
}

/// The screen reader name of one row (design section 14).
///
/// The name takes `, marked` and `, current` when each holds, in that order.
pub fn row_label(name: &str, marked: bool, current: bool) -> String {
    let mut text = name.to_string();
    if marked {
        add_state(&mut text, ROW_MARKED);
    }
    if current {
        add_state(&mut text, ROW_CURRENT);
    }
    text
}

/// The screen reader name of one recursive result row (N-42).
///
/// The name holds the file name and its parent path. A current row takes
/// `, current`.
pub fn recursive_row_label(name: &str, dir: &str, current: bool) -> String {
    let mut text = format!("{name}, {dir}");
    if current {
        add_state(&mut text, ROW_CURRENT);
    }
    text
}

/// The walk order of the focus ring, one name per stop (design section 14).
///
/// The order comes from `AppState::focus_order`. The stop that holds the focus
/// takes `, focused`.
pub fn focus_stops(state: &AppState) -> Vec<String> {
    state
        .focus_order()
        .into_iter()
        .map(|id| {
            let mut stop = match id {
                FocusId::Sidebar => REGION_SIDEBAR.to_string(),
                FocusId::Pane(pane) | FocusId::Breadcrumb(pane) => pane_name(pane),
            };
            if id == state.focus {
                add_state(&mut stop, "focused");
            }
            stop
        })
        .collect()
}

/// The four region names in draw order.
pub fn region_names() -> [&'static str; 4] {
    [REGION_SIDEBAR, REGION_PANE, REGION_TABS, REGION_TASKS]
}

#[cfg(test)]
mod tests {
    use super::*;
    use bower_core::{Axis, Pane, Tab};
    use bower_shared::{Listing, Location, TabId};

    /// One tab of two panes, with the focus on pane one.
    fn split_state() -> AppState {
        let at = Location::new_local("/tmp");
        let mut tab = Tab::new(TabId(1), Pane::new(PaneId(1), Listing::empty(at, 0)));
        tab.split(Axis::Horizontal, 0.5)
            .expect("one split is allowed");
        AppState::new(tab)
    }

    #[test]
    fn the_four_region_names_follow_the_draw_order() {
        assert_eq!(
            region_names(),
            ["Sidebar", "Files pane", "Tab bar", "Task list"]
        );
    }

    #[test]
    fn the_region_names_hold_the_design_text() {
        let names = region_names();
        for name in ["Sidebar", "Files pane"] {
            assert!(names.contains(&name), "the region names lack {name}");
        }
    }

    #[test]
    fn a_marked_row_names_the_mark() {
        assert_eq!(row_label("notes.txt", true, false), "notes.txt, marked");
    }

    #[test]
    fn a_current_row_names_the_cursor() {
        assert_eq!(row_label("notes.txt", false, true), "notes.txt, current");
        assert_eq!(
            row_label("notes.txt", true, true),
            "notes.txt, marked, current"
        );
        assert_eq!(row_label("notes.txt", false, false), "notes.txt");
    }

    #[test]
    fn a_recursive_row_names_the_file_the_parent_and_the_cursor() {
        assert_eq!(
            recursive_row_label("notes.txt", "/work/docs", false),
            "notes.txt, /work/docs"
        );
        assert_eq!(
            recursive_row_label("notes.txt", "/work/docs", true),
            "notes.txt, /work/docs, current"
        );
        assert_eq!(RECURSIVE_SEARCH_FIELD, "Recursive search");
    }

    #[test]
    fn one_split_gives_three_focus_stops() {
        let stops = focus_stops(&split_state());
        assert_eq!(stops, ["Sidebar", "Pane one, focused", "Pane two"]);
    }

    #[test]
    fn the_focused_stop_names_the_focus() {
        let mut state = split_state();
        state.focus = FocusId::Pane(PaneId(2));
        let stops = focus_stops(&state);
        assert_eq!(stops.len(), 3);
        assert_eq!(stops[2], "Pane two, focused");
        assert!(!stops[1].ends_with(", focused"));
    }

    #[test]
    fn a_state_without_a_tab_walks_the_sidebar() {
        let stops = focus_stops(&AppState::default());
        assert_eq!(stops, ["Sidebar, focused"]);
    }
}
