//! Command tests.

use super::*;

#[test]
fn a_sidebar_cursor_step_leaves_the_pane_rows_alone() {
    let storage: Arc<dyn Storage> = Arc::new(Local);
    let tasks = TaskEngine::new(1, Arc::clone(&storage));
    let notify = Notifier::new();
    let mut state = state();
    state.focus = FocusId::Sidebar;
    state.sidebar.places = vec![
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
    let before = state
        .active_tab()
        .and_then(|tab| tab.panes.get(&tab.focus))
        .map(|pane| pane.cursor);
    {
        let preview_rules = preview::PreviewRules::default();
        let mut cx = CmdCtx {
            state: &mut state,
            storage: &storage,
            tasks: &tasks,
            notify: &notify,
            target: FocusId::Sidebar,
            shell_template: "",
            terminal_template: "",
            opener_rules: &[],
            preview: &preview_rules,
            answer: None,
        };
        assert_eq!(SidebarCursorDown.run(&mut cx), Outcome::Handled);
        // A pane command refuses the sidebar focus, so `j` cannot move a
        // hidden pane (R-13, D-32).
        assert!(matches!(CursorDown.run(&mut cx), Outcome::Rejected(_)));
    }
    assert_eq!(state.sidebar.cursor, 1);
    let after = state
        .active_tab()
        .and_then(|tab| tab.panes.get(&tab.focus))
        .map(|pane| pane.cursor);
    assert_eq!(before, after);
}
