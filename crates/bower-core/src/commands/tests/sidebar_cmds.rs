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

#[test]
fn sidebar_focus_down_and_up_jump_between_sections() {
    let mut state = sidebar_state(&[("Work", "/work")]);
    crate::sidebar::set_favorite_files(
        &mut state.sidebar,
        &[("Notes".to_string(), "/home/ada/notes.txt".to_string())],
        Path::new("/home/ada"),
    );
    state.focus = FocusId::Sidebar;
    state.sidebar.cursor = 0;
    let mut run = TestRun::new(state);
    assert_eq!(run.run(&FocusDown), Outcome::Handled);
    assert_eq!(run.state.sidebar.cursor, 2);
    assert_eq!(run.run(&FocusDown), Outcome::Handled);
    assert_eq!(run.state.sidebar.cursor, 2);
    assert_eq!(run.run(&FocusDown), Outcome::Handled);
    assert_eq!(run.state.sidebar.cursor, 2);
    assert_eq!(run.run(&FocusUp), Outcome::Handled);
    assert_eq!(run.state.sidebar.cursor, 0);
    assert_eq!(run.run(&FocusUp), Outcome::Handled);
    assert_eq!(run.state.sidebar.cursor, 0);
    assert_eq!(run.run(&FocusUp), Outcome::Handled);
    assert_eq!(run.state.sidebar.cursor, 0);
}

#[test]
fn sidebar_goto_a_file_favorite_opens_the_parent_and_sets_the_cursor() {
    let dir = tempfile::tempdir().expect("the file directory");
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    for name in ["a.txt", "b.txt", "c.txt"] {
        touch_row(&*storage, &dir.path().join(name));
    }
    let file = Location::new_local(dir.path().join("b.txt"));
    let mut state = sidebar_state(&[]);
    crate::sidebar::set_favorite_files(
        &mut state.sidebar,
        &[("B".to_string(), file.to_string())],
        Path::new("/home/ada"),
    );
    state.sidebar.cursor = 1;
    state.focus = FocusId::Sidebar;
    let mut run = TestRun::with_storage(state, storage);
    assert_eq!(run.run(&SidebarGoto), Outcome::Handled);
    let pane = pane_of(&run.state);
    assert_eq!(pane.at, Location::new_local(dir.path()));
    assert_eq!(pane.cursor, 1);
    assert_eq!(
        pane.current().map(|entry| entry.name_lossy().into_owned()),
        Some("b.txt".to_string())
    );
    assert_eq!(run.state.focus, FocusId::Pane(PaneId(1)));
}

#[test]
fn sidebar_goto_a_file_favorite_with_a_missing_parent_is_rejected() {
    let dir = tempfile::tempdir().expect("the parent directory");
    let missing = dir.path().join("gone").join("notes.txt");
    let mut state = sidebar_state(&[]);
    crate::sidebar::set_favorite_files(
        &mut state.sidebar,
        &[("Notes".to_string(), missing.to_string_lossy().into_owned())],
        Path::new("/home/ada"),
    );
    state.sidebar.cursor = 1;
    let mut run = TestRun::new(state);
    assert!(matches!(run.run(&SidebarGoto), Outcome::Rejected(_)));
    assert_eq!(pane_of(&run.state).at, Location::new_local("/tmp"));
}

#[test]
fn sidebar_goto_a_more_row_opens_the_favorite_file_overlay() {
    let files: Vec<(String, String)> = (0..6)
        .map(|index| (format!("f{index}.txt"), format!("/home/ada/f{index}.txt")))
        .collect();
    let mut state = sidebar_state(&[]);
    crate::sidebar::set_favorite_files(&mut state.sidebar, &files, Path::new("/home/ada"));
    let more = state
        .sidebar
        .places
        .iter()
        .position(|place| place.kind == PlaceKind::FavoriteFilesMore)
        .expect("the sidebar holds the more row");
    state.sidebar.cursor = more;
    state.palette_open = true;
    state.tasks_open = true;
    state.undo_history_open = true;
    state.properties_open = true;
    state.menu_open = true;
    state.favorite_files_cursor = 3;
    let mut run = TestRun::new(state);
    assert_eq!(run.run(&SidebarGoto), Outcome::Handled);
    assert!(run.state.favorite_files_open);
    assert_eq!(run.state.favorite_files_cursor, 0);
    assert!(!run.state.palette_open);
    assert!(!run.state.tasks_open);
    assert!(!run.state.undo_history_open);
    assert!(!run.state.properties_open);
    assert!(!run.state.menu_open);
}

#[test]
fn sidebar_goto_keeps_the_folder_place_behavior() {
    let dir = tempfile::tempdir().expect("the folder directory");
    let mut state = sidebar_state(&[("Work", "/work")]);
    state.sidebar.places[1].at = Location::new_local(dir.path());
    state.sidebar.cursor = 1;
    let mut run = TestRun::new(state);
    assert_eq!(run.run(&SidebarGoto), Outcome::Handled);
    let pane = pane_of(&run.state);
    assert_eq!(pane.at, Location::new_local(dir.path()));
    assert_eq!(run.state.focus, FocusId::Pane(PaneId(1)));
}

#[test]
fn sidebar_cursor_step_skips_collapsed_section_rows() {
    let mut state = sidebar_state(&[("Work", "/work")]);
    state
        .sidebar
        .places
        .insert(1, sidebar_place("A", "/mnt/a", PlaceKind::Device));
    state.focus = FocusId::Sidebar;
    state.sidebar.cursor = 0;
    state
        .sidebar
        .collapsed_sections
        .insert(crate::state::SidebarSection::Devices);
    let mut run = TestRun::new(state);
    assert_eq!(run.run(&SidebarCursorDown), Outcome::Handled);
    assert_eq!(run.state.sidebar.cursor, 2);
    assert_eq!(run.run(&SidebarCursorUp), Outcome::Handled);
    assert_eq!(run.state.sidebar.cursor, 0);
}

#[test]
fn open_in_new_tab_opens_a_local_folder_in_a_new_tab() {
    let dir = tempfile::tempdir().expect("the folder directory");
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    touch_row(&*storage, &dir.path().join("a.txt"));
    let mut state = sidebar_state(&[]);
    state.focus = FocusId::Sidebar;
    state
        .sidebar
        .places
        .push(sidebar_place("Work", "/work", PlaceKind::Favorite));
    state.sidebar.places[1].at = Location::new_local(dir.path());
    state.sidebar.cursor = 1;
    let mut run = TestRun::with_storage(state, storage);
    assert_eq!(run.run(&SidebarOpenInNewTab), Outcome::Handled);
    assert_eq!(run.state.tabs.len(), 2);
    assert_eq!(run.state.active, 1);
    assert_eq!(run.state.tabs[1].id, TabId(2));
    let pane = pane_of(&run.state);
    assert_eq!(pane.at, Location::new_local(dir.path()));
    assert_eq!(pane.listing.entries.len(), 1);
    assert_eq!(run.state.focus, FocusId::Pane(pane.id));
    assert_eq!(
        run.state.tabs[0].focused().expect("the first pane").at,
        Location::new_local("/tmp")
    );
}

#[test]
fn open_in_new_tab_opens_a_favorite_file_at_its_parent_and_cursor() {
    let dir = tempfile::tempdir().expect("the file directory");
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    for name in ["a.txt", "b.txt", "c.txt"] {
        touch_row(&*storage, &dir.path().join(name));
    }
    let file = Location::new_local(dir.path().join("b.txt"));
    let mut state = sidebar_state(&[]);
    crate::sidebar::set_favorite_files(
        &mut state.sidebar,
        &[("B".to_string(), file.to_string())],
        Path::new("/home/ada"),
    );
    state.focus = FocusId::Sidebar;
    state.sidebar.cursor = 1;
    let mut run = TestRun::with_storage(state, storage);
    assert_eq!(run.run(&SidebarOpenInNewTab), Outcome::Handled);
    assert_eq!(run.state.tabs.len(), 2);
    assert_eq!(run.state.active, 1);
    let pane = pane_of(&run.state);
    assert_eq!(pane.at, Location::new_local(dir.path()));
    assert_eq!(pane.cursor, 1);
    assert_eq!(
        pane.current().map(|entry| entry.name_lossy().into_owned()),
        Some("b.txt".to_string())
    );
    assert_eq!(run.state.focus, FocusId::Pane(pane.id));
}

#[test]
fn open_in_new_tab_rejects_a_missing_local_folder_without_a_new_tab() {
    let dir = tempfile::tempdir().expect("the parent directory");
    let missing = dir.path().join("gone");
    let mut state = sidebar_state(&[]);
    state.focus = FocusId::Sidebar;
    state
        .sidebar
        .places
        .push(sidebar_place("Gone", "/work", PlaceKind::Favorite));
    state.sidebar.places[1].at = Location::new_local(&missing);
    state.sidebar.cursor = 1;
    let mut run = TestRun::new(state);
    assert!(matches!(
        run.run(&SidebarOpenInNewTab),
        Outcome::Rejected(_)
    ));
    assert_eq!(run.state.tabs.len(), 1);
    assert_eq!(run.state.active, 0);
    assert_eq!(pane_of(&run.state).at, Location::new_local("/tmp"));
}

#[test]
fn toggle_section_collapses_and_expands_and_expands_all_when_all_collapsed() {
    let mut state = sidebar_state(&[("Work", "/work")]);
    state
        .sidebar
        .places
        .push(sidebar_place("A", "/mnt/a", PlaceKind::Device));
    state.focus = FocusId::Sidebar;
    state.sidebar.cursor = 1;
    let mut run = TestRun::new(state);
    assert_eq!(run.run(&SidebarToggleSection), Outcome::Handled);
    assert!(
        run.state
            .sidebar
            .collapsed_sections
            .contains(&crate::state::SidebarSection::Places)
    );
    assert_eq!(run.state.sidebar.cursor, 2);
    assert!(
        crate::sidebar::visible_indices(&run.state.sidebar).contains(&run.state.sidebar.cursor)
    );
    assert_eq!(run.run(&SidebarToggleSection), Outcome::Handled);
    assert!(
        run.state
            .sidebar
            .collapsed_sections
            .contains(&crate::state::SidebarSection::Devices)
    );
    assert_eq!(run.run(&SidebarToggleSection), Outcome::Handled);
    assert!(
        !run.state
            .sidebar
            .collapsed_sections
            .contains(&crate::state::SidebarSection::Devices)
    );
    run.state.sidebar.collapsed_sections.extend([
        crate::state::SidebarSection::Places,
        crate::state::SidebarSection::Devices,
        crate::state::SidebarSection::Remote,
        crate::state::SidebarSection::FavoriteFiles,
    ]);
    assert_eq!(run.run(&SidebarToggleSection), Outcome::Handled);
    assert!(run.state.sidebar.collapsed_sections.is_empty());
    assert!(
        crate::sidebar::visible_indices(&run.state.sidebar).contains(&run.state.sidebar.cursor)
    );
}
