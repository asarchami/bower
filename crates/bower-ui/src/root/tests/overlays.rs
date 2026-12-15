use super::*;

/// Open the palette through the state, so a test holds no window.
fn open_palette(root: &mut Root) {
    root.state.palette_open = true;
    root.refresh_overlays();
}

#[test]
fn each_state_flag_derives_its_overlay() {
    let mut root = root();
    assert_eq!(root.overlay, Overlay::None);
    open_palette(&mut root);
    assert_eq!(root.overlay, Overlay::Palette);
    root.state.palette_open = false;
    root.state.tasks_open = true;
    root.refresh_overlays();
    assert_eq!(root.overlay, Overlay::Tasks);
    root.state.tasks_open = false;
    root.refresh_overlays();
    assert_eq!(root.overlay, Overlay::None);
}

#[test]
fn the_overlay_element_exists_only_while_a_panel_is_open() {
    let mut root = root();
    assert!(root.overlay_element().is_none());
    open_palette(&mut root);
    assert!(root.overlay_element().is_some());
}

#[test]
fn each_open_panel_gives_one_element() {
    let mut root = root();
    root.state.tasks_open = true;
    root.refresh_overlays();
    assert_eq!(root.overlay, Overlay::Tasks);
    assert!(root.overlay_element().is_some());
    let id = bower_core::CommandId("file:create-dir");
    assert!(root.run_command(id, None));
    assert_eq!(root.overlay, Overlay::Input);
    assert!(root.overlay_element().is_some());
}

#[test]
fn a_prefix_with_two_children_opens_the_hint_panel_after_the_delay() {
    let mut root = root();
    assert!(root.on_key("w", true, false, false));
    assert_eq!(root.overlay, Overlay::None);
    let start = root.hint_start.expect("the timer starts");
    root.tick_hint(start + std::time::Duration::from_millis(400));
    assert_eq!(root.overlay, Overlay::Hints);
    assert!(root.hint.rows.len() >= 2);
}

#[test]
fn esc_closes_the_hint_panel_and_the_pending_chord() {
    let mut root = root();
    assert!(root.on_key("w", true, false, false));
    let start = root.hint_start.expect("the timer starts");
    root.tick_hint(start + std::time::Duration::from_millis(400));
    assert_eq!(root.overlay, Overlay::Hints);
    assert!(root.on_key("Esc", false, false, false));
    assert_eq!(root.overlay, Overlay::None);
    assert!(root.dispatcher.pending.is_empty());
}

#[test]
fn esc_closes_the_open_palette() {
    let mut root = root();
    open_palette(&mut root);
    assert!(root.on_key("Esc", false, false, false));
    assert!(!root.state.palette_open);
    assert_eq!(root.overlay, Overlay::None);
}

#[test]
fn a_letter_in_the_palette_goes_to_the_query_and_not_to_the_pane() {
    let mut root = root();
    let before = focus_pane(&root.state).map(|pane| pane.cursor);
    open_palette(&mut root);
    assert!(root.on_key("j", false, false, false));
    assert_eq!(root.state.palette_query, "j");
    assert_eq!(focus_pane(&root.state).map(|pane| pane.cursor), before);
}

#[test]
fn enter_runs_the_palette_row_under_the_cursor() {
    let mut root = root();
    open_palette(&mut root);
    root.state.palette_query = "Task list".to_string();
    root.refresh_overlays();
    assert_eq!(root.palette.selected().map(|row| row.id), Some("task:list"));
    assert!(root.on_key("Enter", false, false, false));
    assert!(root.state.tasks_open);
    assert!(!root.state.palette_open);
}

/// Open the context menu at its first row (R-40).
fn open_menu(root: &mut Root) {
    root.state.menu_open = true;
    root.state.menu_cursor = 0;
    root.refresh_overlays();
}

#[test]
fn the_context_menu_opens_from_the_command() {
    let mut root = root();
    let id = bower_core::CommandId("input:context-menu");
    assert!(root.run_command(id, None));
    assert!(root.state.menu_open);
    assert_eq!(root.state.menu_cursor, 0);
    root.refresh_overlays();
    assert_eq!(root.overlay, Overlay::Menu);
    assert!(root.overlay_element().is_some());
}

#[test]
fn the_context_menu_cursor_moves_with_j_and_k() {
    let mut root = root();
    open_menu(&mut root);
    assert!(root.menu_rows().len() > 1);
    assert!(root.on_key("j", false, false, false));
    assert_eq!(root.state.menu_cursor, 1);
    assert!(root.on_key("k", false, false, false));
    assert_eq!(root.state.menu_cursor, 0);
}

#[test]
fn enter_runs_the_context_menu_row_command() {
    let mut root = root();
    open_menu(&mut root);
    let index = root
        .menu_rows()
        .iter()
        .position(|row| row.id == "file:properties")
        .expect("the menu holds the properties row");
    root.state.menu_cursor = index;
    assert!(root.on_key("Enter", false, false, false));
    assert!(root.state.properties_open);
    assert!(!root.state.menu_open);
}

#[test]
fn esc_closes_the_context_menu() {
    let mut root = root();
    open_menu(&mut root);
    assert!(root.on_key("Esc", false, false, false));
    assert!(!root.state.menu_open);
    assert_eq!(root.overlay, Overlay::None);
}

#[test]
fn an_archive_context_hides_a_rejected_menu_row_and_keeps_an_allowed_row() {
    let mut root = root();
    root.palette_context = PaletteContext { in_archive: true };
    open_menu(&mut root);
    let ids: Vec<&str> = root.menu_rows().iter().map(|row| row.id).collect();
    assert!(!ids.contains(&"file:trash"));
    assert!(ids.contains(&"file:yank"));
    root.palette_context = PaletteContext::local();
    let local: Vec<&str> = root.menu_rows().iter().map(|row| row.id).collect();
    assert!(local.contains(&"file:trash"));
}

#[test]
fn the_colon_line_runs_a_named_command() {
    let mut root = root();
    open_palette(&mut root);
    for character in ":tab:new".chars() {
        assert!(root.on_key(&character.to_string(), false, false, false));
    }
    assert!(root.on_key("Enter", false, false, false));
    assert_eq!(root.state.tabs.len(), 2);
}

#[test]
fn a_command_that_asks_opens_the_input_row() {
    let mut root = root();
    let id = bower_core::CommandId("file:create-dir");
    assert!(root.run_command(id, None));
    assert!(root.input.is_some());
    assert_eq!(root.overlay, Overlay::Input);
    assert_eq!(
        root.input_origin.map(|id| id.as_str()),
        Some("file:create-dir")
    );
}

#[test]
fn esc_closes_the_input_row() {
    let mut root = root();
    let id = bower_core::CommandId("file:create-dir");
    assert!(root.run_command(id, None));
    assert!(root.on_key("Esc", false, false, false));
    assert!(root.input.is_none());
    assert_eq!(root.overlay, Overlay::None);
}

#[test]
fn the_answered_input_row_creates_the_directory() {
    let dir = tempfile::tempdir().unwrap();
    let mut root = Root::new(entered_state(&dir), Theme::default(), handles());
    root.state.focus = FocusId::Pane(PaneId(1));
    let id = bower_core::CommandId("file:create-dir");
    assert!(root.run_command(id, None));
    for character in "alpha".chars() {
        assert!(root.on_key(&character.to_string(), false, false, false));
    }
    assert!(root.on_key("Enter", false, false, false));
    assert!(root.input.is_none());
    assert!(
        dir.path().join("alpha").is_dir(),
        "the answered row builds the directory"
    );
}

#[test]
fn the_colon_line_passes_its_argument() {
    let dir = tempfile::tempdir().unwrap();
    let mut root = Root::new(entered_state(&dir), Theme::default(), handles());
    root.state.focus = FocusId::Pane(PaneId(1));
    open_palette(&mut root);
    for character in ":file:create-dir beta".chars() {
        assert!(root.on_key(&character.to_string(), false, false, false));
    }
    assert!(root.on_key("Enter", false, false, false));
    assert!(
        dir.path().join("beta").is_dir(),
        "the argument reaches the command"
    );
}

#[test]
fn the_task_panel_takes_esc() {
    let mut root = root();
    root.state.tasks_open = true;
    root.refresh_overlays();
    assert!(root.on_key("Esc", false, false, false));
    assert!(!root.state.tasks_open);
    assert_eq!(root.overlay, Overlay::None);
}

#[test]
fn properties_and_checksum_overlays_draw_and_close_on_esc() {
    let mut root = root();
    root.state.properties = vec![Location::new_local("/tmp/one/alpha.txt")];
    root.state.properties_open = true;
    root.refresh_overlays();
    assert_eq!(root.overlay, Overlay::Properties);
    assert!(root.overlay_element().is_some());
    assert_eq!(root.properties.rows.len(), 1);
    assert!(root.on_key("Esc", false, false, false));
    assert!(!root.state.properties_open);
    assert_eq!(root.overlay, Overlay::None);
    assert!(root.overlay_element().is_none());

    root.state.checksums = vec![bower_core::state::ChecksumRow {
        at: Location::new_local("/tmp/one/alpha.txt"),
        digest: "abcd".to_string(),
    }];
    root.refresh_overlays();
    assert_eq!(root.overlay, Overlay::Checksum);
    assert!(root.overlay_element().is_some());
    assert_eq!(
        root.checksum.lines(),
        vec!["/tmp/one/alpha.txt  abcd".to_string()]
    );
    assert!(root.on_key("Esc", false, false, false));
    assert!(root.state.checksums.is_empty());
    assert_eq!(root.overlay, Overlay::None);
    assert!(root.overlay_element().is_none());
}
