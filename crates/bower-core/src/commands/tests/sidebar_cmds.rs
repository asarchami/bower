//! Command tests.

use super::*;

#[test]
fn a_sidebar_cursor_step_leaves_the_pane_rows_alone() {
    let mut run = TestRun::new(state());
    run.state.focus = FocusId::Sidebar;
    run.state.sidebar.places = vec![
        Place {
            name: "Home".to_string(),
            icon: bower_shared::IconId::new("home"),
            at: Location::new_local("/tmp"),
            kind: PlaceKind::Fixed,
        },
        Place {
            name: "Work".to_string(),
            icon: bower_shared::IconId::new("dir"),
            at: Location::new_local("/var"),
            kind: PlaceKind::Favorite,
        },
    ];
    let before = run
        .state
        .active_tab()
        .and_then(|tab| tab.panes.get(&tab.focus))
        .map(|pane| pane.cursor);
    assert_eq!(run.run(&SidebarCursorDown), Outcome::Handled);
    // A pane command refuses the sidebar focus, so `j` cannot move a
    // hidden pane (R-13, D-32).
    assert!(matches!(run.run(&CursorDown), Outcome::Rejected(_)));
    assert_eq!(run.state.sidebar.cursor, 1);
    let after = run
        .state
        .active_tab()
        .and_then(|tab| tab.panes.get(&tab.focus))
        .map(|pane| pane.cursor);
    assert_eq!(before, after);
}
