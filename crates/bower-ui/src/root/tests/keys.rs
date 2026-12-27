use super::*;

#[test]
fn one_chord_runs_one_command() {
    let mut root = root();
    assert_eq!(root.state.tabs.len(), 1);
    assert!(root.on_key("t", false, false, false));
    assert_eq!(root.state.tabs.len(), 2);
    assert!(root.notifier.is_empty());
}

#[test]
fn an_unbound_key_gives_no_command_and_no_notice() {
    let mut root = root();
    assert!(!root.on_key("z", false, false, false));
    assert!(root.notifier.is_empty());
    assert_eq!(root.prompt_text(), None);
}

#[test]
fn a_waiting_prefix_writes_no_bottom_text() {
    let mut root = root();
    assert!(root.on_key("w", true, false, false));
    assert!(!root.dispatcher.pending.is_empty());
    assert_eq!(root.prompt_text(), None);
}

#[test]
fn a_stub_command_pushes_one_error_notice() {
    let mut root = root();
    assert!(root.on_key("b", true, false, false));
    let notices = root.notifier.snapshot();
    assert_eq!(notices.len(), 1);
    assert_eq!(notices[0].kind, NoticeKind::Error);
    assert!(notices[0].text.contains("sidebar:toggle"));
}

#[test]
fn a_pushed_notice_gives_one_drawn_row() {
    let mut root = root();
    assert!(root.on_key("b", true, false, false));
    let rows = root.notification_rows();
    assert_eq!(rows.len(), 1);
    assert!(rows[0].starts_with("error: "));
    assert!(rows[0].contains("sidebar:toggle"));
}

#[test]
fn a_shifted_letter_gives_the_upper_case_key() {
    assert_eq!(key_name("g", true), ("G".to_string(), false));
    assert_eq!(key_name("j", false), ("j".to_string(), false));
    assert_eq!(key_name("escape", false), ("Esc".to_string(), false));
    assert_eq!(key_name("space", true), ("Space".to_string(), true));
}

#[test]
fn a_keysym_name_gives_the_character_of_the_key() {
    assert_eq!(key_name("period", false), (".".to_string(), false));
    assert_eq!(key_name("comma", false), (",".to_string(), false));
    assert_eq!(key_name("bracketleft", false), ("[".to_string(), false));
    assert_eq!(key_name(".", false), (".".to_string(), false));
    assert_eq!(key_name(",", false), (",".to_string(), false));
    assert_eq!(key_name("slash", true), ("/".to_string(), true));
}

#[test]
fn ctrl_v_pastes_the_clipboard_into_the_input_row_at_the_caret() {
    let mut root = root();
    root.input = Some(bower_core::InputSpec::with_initial("SSH destination", ""));
    root.input_origin = Some(bower_core::CommandId("ssh:add"));
    root.input_text = "ada@".to_string();
    root.input_cursor = 4;
    root.overlay = Overlay::Input;
    root.clipboard = Arc::new(StubClipboard {
        text: Some("192.0.2.10\n".to_string()),
    });
    assert!(root.on_key("v", true, false, false));
    assert_eq!(root.input_text, "ada@192.0.2.10");
    assert_eq!(root.input_cursor, 14);
    assert!(root.notifier.is_empty());
}

#[test]
fn ctrl_v_pastes_in_the_middle_and_keeps_the_caret_after_the_text() {
    let mut root = root();
    root.input = Some(bower_core::InputSpec::with_initial("Rename", ""));
    root.input_origin = Some(bower_core::CommandId("file:rename"));
    root.input_text = "ab".to_string();
    root.input_cursor = 1;
    root.overlay = Overlay::Input;
    root.clipboard = Arc::new(StubClipboard {
        text: Some("XY".to_string()),
    });
    assert!(root.on_key("v", true, false, false));
    assert_eq!(root.input_text, "aXYb");
    assert_eq!(root.input_cursor, 3);
}

#[test]
fn a_confirm_row_ignores_ctrl_v() {
    let mut root = root();
    root.input = Some(bower_core::InputSpec {
        prompt: "Delete these entries?".to_string(),
        initial: "no".to_string(),
        confirm: true,
    });
    root.input_origin = Some(bower_core::CommandId("file:delete"));
    root.input_text = "no".to_string();
    root.overlay = Overlay::Input;
    root.clipboard = Arc::new(StubClipboard {
        text: Some("yes".to_string()),
    });
    assert!(!root.on_key("v", true, false, false));
    assert_eq!(root.input_text, "no");
}

#[test]
fn ctrl_v_without_wl_paste_shows_one_error_notice() {
    let mut root = root();
    root.input = Some(bower_core::InputSpec::with_initial("SSH destination", ""));
    root.input_origin = Some(bower_core::CommandId("ssh:add"));
    root.overlay = Overlay::Input;
    root.clipboard = Arc::new(StubClipboard { text: None });
    assert!(root.on_key("v", true, false, false));
    let notices = root.notifier.snapshot();
    assert_eq!(notices.len(), 1);
    assert!(notices[0].text.contains("wl-paste"));
    assert!(root.input_text.is_empty());
}

#[test]
fn the_input_caret_moves_and_edits_in_the_middle() {
    let mut root = root();
    root.input = Some(bower_core::InputSpec::with_initial("Rename", "abc"));
    root.input_origin = Some(bower_core::CommandId("file:rename"));
    root.input_text = "abc".to_string();
    root.input_cursor = 3;
    root.overlay = Overlay::Input;
    assert!(root.on_key("Left", false, false, false));
    assert_eq!(root.input_cursor, 2);
    assert!(root.on_key("X", false, false, false));
    assert_eq!(root.input_text, "abXc");
    assert_eq!(root.input_cursor, 3);
    assert!(root.on_key("Home", false, false, false));
    assert!(root.on_key("Delete", false, false, false));
    assert_eq!(root.input_text, "bXc");
    assert!(root.on_key("Backspace", false, false, false));
    assert_eq!(root.input_text, "bXc");
}

#[test]
fn tab_chords_switch_tabs() {
    let mut root = root();
    let tab = root.state.tabs[0].clone();
    root.state.tabs.push(tab.clone());
    root.state.tabs.push(tab);
    assert_eq!(root.state.tabs.len(), 3);
    assert!(root.on_key("2", true, false, false), "Ctrl+2 picks tab 2");
    assert_eq!(root.state.active, 1);
    assert!(
        root.on_key("L", true, false, false),
        "Ctrl+Shift+L goes next"
    );
    assert_eq!(root.state.active, 2);
    assert!(
        root.on_key("H", true, false, false),
        "Ctrl+Shift+H goes back"
    );
    assert_eq!(root.state.active, 1);
    assert!(root.on_key("1", false, false, false), "1 picks tab 1");
    assert_eq!(root.state.active, 0);
}

#[test]
fn the_context_menu_holds_the_favorite_rows_for_a_file_favorite_and_not_the_more_row() {
    let mut state = state();
    state.sidebar.places = vec![
        bower_core::Place {
            name: "Notes".to_string(),
            icon: IconId::new("file"),
            at: Location::new_local("/tmp/one/notes.txt"),
            kind: bower_core::PlaceKind::FavoriteFile,
        },
        bower_core::Place {
            name: "… 1 more".to_string(),
            icon: IconId::new("more"),
            at: Location::new_local(""),
            kind: bower_core::PlaceKind::FavoriteFilesMore,
        },
    ];
    state.sidebar.cursor = 0;
    let mut root = Root::new(state, Theme::default(), handles());
    let target = crate::menu::target_of_place(&root.state.sidebar, 0);
    root.open_menu(target, (20.0, 30.0));
    let ids: Vec<&str> = root.menu_rows().into_iter().map(|row| row.id).collect();
    for id in [
        "sidebar:favorite-remove",
        "sidebar:favorite-rename",
        "sidebar:favorite-move-up",
        "sidebar:favorite-move-down",
    ] {
        assert!(ids.contains(&id), "{id} leaves the file favorite menu");
    }
    root.state.sidebar.cursor = 1;
    let target = crate::menu::target_of_place(&root.state.sidebar, 1);
    root.open_menu(target, (20.0, 30.0));
    let ids: Vec<&str> = root.menu_rows().into_iter().map(|row| row.id).collect();
    for id in [
        "sidebar:favorite-remove",
        "sidebar:favorite-rename",
        "sidebar:favorite-move-up",
        "sidebar:favorite-move-down",
    ] {
        assert!(!ids.contains(&id), "{id} stays out of the more row menu");
    }
}

#[test]
fn split_then_ctrl_h_moves_the_focus() {
    let mut root = root();
    assert!(root.on_key("w", true, false, false));
    assert!(root.on_key("p", false, false, false));
    assert!(root.on_key("v", false, false, false));
    assert_eq!(root.state.tabs[0].panes.len(), 2, "the split adds a pane");
    root.state.focus = FocusId::Pane(PaneId(1));
    assert!(
        root.on_key("l", true, false, false),
        "Ctrl+l reaches focus:right"
    );
    assert_eq!(
        root.state.focus,
        FocusId::Pane(PaneId(2)),
        "the focus moves right"
    );
    assert!(
        root.on_key("h", true, false, false),
        "Ctrl+h reaches focus:left"
    );
    assert_eq!(
        root.state.focus,
        FocusId::Pane(PaneId(1)),
        "the focus moves back"
    );
    assert!(root.on_key("w", true, false, false));
    assert!(root.on_key("p", false, false, false));
    assert!(root.on_key("q", false, false, false));
    assert_eq!(root.state.tabs[0].panes.len(), 1, "the close drops a pane");
}

#[test]
fn the_q_key_closes_a_split_pane_before_the_tab() {
    let mut root = root();
    assert!(root.on_key("w", true, false, false));
    assert!(root.on_key("p", false, false, false));
    assert!(root.on_key("v", false, false, false));
    assert_eq!(root.state.tabs[0].panes.len(), 2);
    assert!(root.on_key("q", false, false, false));
    assert_eq!(root.state.tabs[0].panes.len(), 1);
    assert_eq!(root.state.tabs.len(), 1);
    assert!(!root.state.quit_requested);
}

#[test]
fn the_q_key_closes_the_tab_before_the_app() {
    let mut root = root();
    assert!(root.on_key("t", false, false, false));
    assert_eq!(root.state.tabs.len(), 2);
    assert!(root.on_key("q", false, false, false));
    assert_eq!(root.state.tabs.len(), 1);
    assert!(!root.state.quit_requested);
}

#[test]
fn the_q_key_asks_the_app_to_quit_on_the_last_tab() {
    let mut root = root();
    assert!(root.on_key("q", false, false, false));
    assert!(root.state.quit_requested, "q sets the quit flag");
}

#[test]
fn the_shift_q_key_quits_the_app_with_a_split_and_two_tabs() {
    let mut root = root();
    assert!(root.on_key("t", false, false, false));
    assert!(root.on_key("w", true, false, false));
    assert!(root.on_key("p", false, false, false));
    assert!(root.on_key("v", false, false, false));
    assert_eq!(root.state.tabs.len(), 2);
    assert_eq!(root.state.tabs[1].panes.len(), 2);
    assert!(root.on_key("Q", false, false, false));
    assert!(root.state.quit_requested);
    assert_eq!(root.state.tabs.len(), 2);
}

/// Open one empty-trash confirm row over `root`.
fn confirm_row(root: &mut Root, id: &bower_core::CommandId) {
    root.input = Some(bower_core::InputSpec::confirm(
        "Empty the trash? [y/N]",
        false,
    ));
    root.input_origin = Some(*id);
    root.overlay = Overlay::Input;
}

#[test]
fn a_confirm_row_takes_y_and_any_other_key_cancels() {
    let id = bower_core::CommandId("trash:empty");
    let mut root = root();
    confirm_row(&mut root, &id);
    assert!(root.on_key("n", false, false, false));
    assert!(root.input.is_none());
    assert!(root.tasks.snapshot().is_empty(), "n cancels");

    confirm_row(&mut root, &id);
    assert!(root.on_key("x", false, false, false));
    assert!(root.tasks.snapshot().is_empty(), "any other key cancels");

    confirm_row(&mut root, &id);
    assert!(root.on_key("Y", false, false, false));
    assert_eq!(root.tasks.snapshot().len(), 1, "Y runs the confirm");
}

#[test]
fn the_colon_opens_the_palette() {
    let mut root = root();
    assert!(!root.on_key("p", true, false, false), "Ctrl+p is not bound");
    assert!(!root.state.palette_open);
    assert!(root.on_key(":", false, false, false));
    assert!(root.state.palette_open, "the colon opens the palette");
}

#[test]
fn period_in_the_sidebar_is_a_silent_no_op() {
    let mut root = root();
    root.state.focus = FocusId::Sidebar;
    assert!(root.on_key(".", false, false, false));
    assert!(root.notifier.is_empty());
}

#[test]
fn closing_the_active_tab_keeps_cursor_keys_working_without_a_pane_error() {
    let mut root = root();
    assert!(root.run_command(bower_core::CommandId("tab:new"), None));
    assert!(root.run_command(bower_core::CommandId("tab:close"), None));
    assert!(root.on_key("j", false, false, false));
    assert!(root.notifier.is_empty());
}
