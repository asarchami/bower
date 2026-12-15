//! Command tests.

use super::*;

#[test]
fn the_navigation_list_answers_the_ids_and_chords_of_the_table() {
    let commands = crate::nav_commands();
    let rows = crate::rows();
    assert_eq!(commands.len(), 23);
    for command in commands {
        let id = command.id().as_str();
        let row = rows
            .iter()
            .find(|row| row.id == id)
            .unwrap_or_else(|| panic!("the table holds the row {id}"));
        assert_eq!(command.title(), row.title, "{id}");
        assert_eq!(command.group(), row.group, "{id}");
        assert_eq!(command.default_keys(), row.chords, "{id}");
        assert!(!command.default_keys().is_empty(), "{id}");
    }
}

#[test]
fn a_cursor_step_moves_one_row_and_a_page_step_moves_by_page_rows() {
    let (dir, storage) = local_tree();
    for name in ["a", "b", "c", "d", "e"] {
        touch_row(&*storage, &dir.path().join(name));
    }
    let mut run = local_run(dir.path(), storage);
    assert_eq!(run.state.page_rows, 40);

    assert_eq!(run.run(&CursorDown), Outcome::Handled);
    assert_eq!(cursor_of(&run.state), 1);
    assert_eq!(run.run(&CursorUp), Outcome::Handled);
    assert_eq!(cursor_of(&run.state), 0);
    assert_eq!(run.run(&CursorBottom), Outcome::Handled);
    assert_eq!(cursor_of(&run.state), 4);
    assert_eq!(run.run(&CursorDown), Outcome::Handled);
    assert_eq!(cursor_of(&run.state), 4);
    assert_eq!(run.run(&CursorTop), Outcome::Handled);
    assert_eq!(cursor_of(&run.state), 0);

    run.state.page_rows = 2;
    assert_eq!(run.run(&CursorPageDown), Outcome::Handled);
    assert_eq!(cursor_of(&run.state), 2);
    assert_eq!(run.run(&CursorPageDown), Outcome::Handled);
    assert_eq!(cursor_of(&run.state), 4);
    assert_eq!(run.run(&CursorPageUp), Outcome::Handled);
    assert_eq!(cursor_of(&run.state), 2);
    assert_eq!(run.run(&CursorPageUp), Outcome::Handled);
    assert_eq!(cursor_of(&run.state), 0);
}

#[test]
fn entering_a_directory_moves_the_pane_and_records_the_history() {
    let (dir, storage) = local_tree();
    let sub = sub_dir(&*storage, dir.path(), "sub");
    storage
        .write(&Location::new_local(sub.join("inner.txt")), b"")
        .expect("write the inner row");
    let mut run = cursor_run(dir.path(), storage, "sub");
    assert_eq!(run.run(&PaneEnter), Outcome::Handled);
    let pane = pane_of(&run.state);
    assert_eq!(pane.at, Location::new_local(&sub));
    assert_eq!(pane.history.back_len(), 1);
    assert_eq!(rows_of(&run.state), ["inner.txt"]);
}

#[test]
fn a_text_entry_asks_for_an_open_request() {
    let (dir, storage) = local_tree();
    touch_row(&*storage, &dir.path().join("a.txt"));
    let mut run = cursor_run(dir.path(), storage, "a.txt");
    let rules = bower_config::config::Opener::default().rules;
    assert_eq!(run.with_rules(&PaneEnter, &rules), Outcome::Handled);
    let path = Location::new_local(dir.path()).join("a.txt").to_string();
    let text = open_text(&run.state);
    assert!(text.contains("xdg-open"));
    assert!(text.contains(&path));
    assert_eq!(
        run.state.open_request.as_ref().expect("the request").cwd,
        dir.path()
    );
    assert_eq!(pane_of(&run.state).at, Location::new_local(dir.path()));
}

#[test]
fn a_path_with_a_single_quote_is_rejected() {
    let dir = tempfile::tempdir().expect("the pane directory");
    let mut run = TestRun::new(pane_state(dir.path(), &["a'b.txt"]));
    let rules = bower_config::config::Opener::default().rules;
    assert_eq!(
        run.with_rules(&PaneEnter, &rules),
        Outcome::rejected("the path holds a quote character")
    );
    assert!(run.state.open_request.is_none());
}

#[test]
fn a_self_rule_rejects_a_file_as_a_directory() {
    let dir = tempfile::tempdir().expect("the pane directory");
    let mut run = TestRun::new(pane_state(dir.path(), &["a.txt"]));
    let rules = [OpenerRule {
        mime: None,
        suffix: Some("txt".to_string()),
        open: "self".to_string(),
    }];
    assert_eq!(
        run.with_rules(&PaneEnter, &rules),
        Outcome::rejected("the entry is a directory")
    );
    assert!(run.state.open_request.is_none());
}

#[test]
fn a_suffix_rule_builds_the_command_text() {
    let dir = tempfile::tempdir().expect("the pane directory");
    let mut run = TestRun::new(pane_state(dir.path(), &["a.txt"]));
    let rules = [OpenerRule {
        mime: None,
        suffix: Some("txt".to_string()),
        open: "view {path}".to_string(),
    }];
    assert_eq!(run.with_rules(&PaneEnter, &rules), Outcome::Handled);
    let path = Location::new_local(dir.path()).join("a.txt").to_string();
    let text = open_text(&run.state);
    assert!(text.contains("view"));
    assert!(text.contains(&path));
}

#[test]
fn the_parent_command_reads_the_parent_directory() {
    let (dir, storage) = local_tree();
    let sub = sub_dir(&*storage, dir.path(), "sub");
    let root_storage = Arc::clone(&storage);
    let mut run = local_run(&sub, storage);
    assert_eq!(run.run(&PaneParent), Outcome::Handled);
    assert_eq!(pane_of(&run.state).at, Location::new_local(dir.path()));
    assert_eq!(rows_of(&run.state), ["sub"]);

    let root_state = local_state(Path::new("/"), &root_storage);
    let mut root = TestRun::with_storage(root_state, root_storage);
    assert_eq!(
        root.run(&PaneParent),
        Outcome::rejected("the pane is at the root")
    );
}

#[test]
fn a_split_makes_two_panes_and_a_second_split_is_rejected() {
    let (dir, storage) = local_tree();
    touch_row(&*storage, &dir.path().join("a"));
    let mut run = local_run(dir.path(), storage);
    assert_eq!(run.run(&SplitV), Outcome::Handled);
    let tab = run.state.active_tab().expect("the active tab");
    assert_eq!(tab.len(), 2);
    assert!(matches!(
        tab.root,
        Node::Split {
            axis: Axis::Horizontal,
            ..
        }
    ));
    let new = *tab.root.leaves().last().expect("the new leaf");
    assert_eq!(
        tab.panes[&new].listing.entries.len(),
        1,
        "the new pane reads the directory"
    );
    assert_eq!(
        run.run(&SplitH),
        Outcome::rejected("the first release holds two panes (conflict)")
    );
}

#[test]
fn a_split_moves_the_focus_to_the_new_pane() {
    let (dir, storage) = local_tree();
    let mut run = local_run(dir.path(), storage);
    assert_eq!(run.run(&SplitV), Outcome::Handled);
    let tab = run.state.active_tab().expect("the tab");
    assert_eq!(tab.focus, PaneId(2));
    assert_eq!(run.state.focus, FocusId::Pane(PaneId(2)));
}

#[test]
fn a_close_from_the_sidebar_closes_the_focused_pane() {
    let (dir, storage) = local_tree();
    let state = split_state(dir.path(), &storage, Axis::Horizontal);
    let mut run = TestRun::with_storage(state, storage);
    run.state.focus = FocusId::Sidebar;
    assert_eq!(run.run(&PaneClose), Outcome::Handled);
    assert_eq!(run.state.active_tab().expect("the tab").len(), 1);
}

#[test]
fn a_pane_swap_reverses_the_two_leaves() {
    let (dir, storage) = local_tree();
    let state = split_state(dir.path(), &storage, Axis::Horizontal);
    let mut run = TestRun::with_storage(state, storage);
    let before = run.state.active_tab().expect("the tab").root.leaves();
    assert_eq!(before.len(), 2);
    assert_eq!(run.run(&PaneSwap), Outcome::Handled);
    let after = run.state.active_tab().expect("the tab").root.leaves();
    assert_eq!(after, vec![before[1], before[0]]);
    assert_eq!(run.state.active_tab().expect("the tab").focus, before[0]);
}

#[test]
fn a_pane_swap_on_one_pane_is_rejected() {
    let (dir, storage) = local_tree();
    let mut run = local_run(dir.path(), storage);
    assert_eq!(
        run.run(&PaneSwap),
        Outcome::rejected("the tab holds one pane")
    );
}

#[test]
fn a_focus_step_crosses_the_split_and_rejects_the_other_axis() {
    let (dir, storage) = local_tree();
    let mut run = local_run(dir.path(), storage);
    assert_eq!(run.run(&SplitV), Outcome::Handled);
    assert_eq!(run.state.focus, FocusId::Pane(PaneId(2)));
    assert_eq!(run.run(&FocusLeft), Outcome::Handled);
    assert_eq!(run.state.focus, FocusId::Pane(PaneId(1)));
    assert_eq!(
        run.run(&FocusUp),
        Outcome::rejected("the focus holds no second pane in that direction")
    );
    assert_eq!(run.run(&FocusNext), Outcome::Handled);
    assert_eq!(run.state.focus, FocusId::Pane(PaneId(2)));
}

#[test]
fn a_focus_step_walks_the_regions() {
    let (dir, storage) = local_tree();
    let mut run = local_run(dir.path(), storage);
    assert_eq!(run.state.focus, FocusId::Pane(PaneId(1)));

    assert_eq!(run.run(&FocusLeft), Outcome::Handled);
    assert_eq!(run.state.focus, FocusId::Sidebar);
    assert_eq!(run.run(&FocusRight), Outcome::Handled);
    assert_eq!(run.state.focus, FocusId::Pane(PaneId(1)));
}

#[test]
fn a_focus_step_stops_at_the_ends_of_the_walk() {
    let (dir, storage) = local_tree();
    let mut run = local_run(dir.path(), storage);

    run.state.focus = FocusId::Sidebar;
    assert_eq!(
        run.run(&FocusLeft),
        Outcome::rejected("the focus holds no region in that direction")
    );
    assert_eq!(run.state.focus, FocusId::Sidebar);

    run.state.focus = FocusId::Pane(PaneId(1));
    assert_eq!(
        run.run(&FocusRight),
        Outcome::rejected("the focus holds no region in that direction")
    );
    assert_eq!(run.state.focus, FocusId::Pane(PaneId(1)));
}

#[test]
fn a_side_by_side_split_leaves_the_left_pane_to_the_sidebar() {
    let (dir, storage) = local_tree();
    let state = split_state(dir.path(), &storage, Axis::Horizontal);
    let mut run = TestRun::with_storage(state, storage);

    assert_eq!(run.run(&FocusLeft), Outcome::Handled);
    assert_eq!(run.state.focus, FocusId::Sidebar);

    run.state.focus = FocusId::Pane(PaneId(2));
    assert_eq!(
        run.run(&FocusRight),
        Outcome::rejected("the focus holds no region in that direction")
    );
    assert_eq!(run.state.focus, FocusId::Pane(PaneId(2)));
}

#[test]
fn a_split_pane_crosses_before_the_regions() {
    let (dir, storage) = local_tree();
    let state = split_state(dir.path(), &storage, Axis::Horizontal);
    let mut run = TestRun::with_storage(state, storage);

    assert_eq!(run.run(&FocusRight), Outcome::Handled);
    assert_eq!(run.state.focus, FocusId::Pane(PaneId(2)));
    assert_eq!(run.run(&FocusLeft), Outcome::Handled);
    assert_eq!(run.state.focus, FocusId::Pane(PaneId(1)));
}

#[test]
fn a_vertical_split_does_not_answer_the_sideways_focus() {
    let (dir, storage) = local_tree();
    let state = split_state(dir.path(), &storage, Axis::Vertical);
    let mut run = TestRun::with_storage(state, storage);

    assert_eq!(run.run(&FocusLeft), Outcome::Handled);
    assert_eq!(run.state.focus, FocusId::Sidebar);
}

#[test]
fn a_close_gives_the_space_back_and_moves_the_app_focus() {
    let (dir, storage) = local_tree();
    let mut run = local_run(dir.path(), storage);
    assert_eq!(
        run.run(&PaneClose),
        Outcome::rejected("the last pane stays open (conflict)")
    );
    assert_eq!(run.run(&SplitV), Outcome::Handled);
    assert_eq!(run.run(&PaneClose), Outcome::Handled);
    let tab = run.state.active_tab().expect("the active tab");
    assert_eq!(tab.len(), 1);
    assert_eq!(tab.focus, PaneId(1));
    assert_eq!(run.state.focus, FocusId::Pane(PaneId(1)));
}

#[test]
fn the_history_commands_step_between_the_places() {
    let (dir, storage) = local_tree();
    let sub = sub_dir(&*storage, dir.path(), "sub");
    let mut run = cursor_run(dir.path(), storage, "sub");
    assert_eq!(run.run(&PaneEnter), Outcome::Handled);
    assert_eq!(run.run(&PaneHistoryBack), Outcome::Handled);
    assert_eq!(pane_of(&run.state).at, Location::new_local(dir.path()));
    assert_eq!(run.run(&PaneHistoryForward), Outcome::Handled);
    assert_eq!(pane_of(&run.state).at, Location::new_local(&sub));
    assert_eq!(run.run(&PaneHistoryBack), Outcome::Handled);
    assert_eq!(pane_of(&run.state).at, Location::new_local(dir.path()));
    assert_eq!(
        run.run(&PaneHistoryBack),
        Outcome::rejected("the history holds no earlier place")
    );
    assert_eq!(run.run(&PaneHistoryForward), Outcome::Handled);
    assert_eq!(pane_of(&run.state).at, Location::new_local(&sub));
    assert_eq!(
        run.run(&PaneHistoryForward),
        Outcome::rejected("the history holds no later place")
    );
}
