use super::*;

/// One root with file favorites under the `sub` folder of `dir`.
pub(super) fn favorite_root(dir: &tempfile::TempDir, names: &[&str]) -> Root {
    let mut state = two_places_state(dir);
    let storage = bower_fs::Local::new();
    let sub = dir.path().join("sub");
    let files: Vec<(String, String)> = names
        .iter()
        .map(|name| {
            let path = sub.join(name);
            storage
                .write(&Location::new_local(&path), b"")
                .expect("one file favorite");
            ((*name).to_string(), path.to_string_lossy().into_owned())
        })
        .collect();
    bower_core::sidebar::set_favorite_files(&mut state.sidebar, &files, dir.path());
    Root::new(state, Theme::default(), handles())
}

/// Open the favorite-file overlay through the state, so a test holds no
/// window.
fn open_favorite_files(root: &mut Root) {
    root.state.favorite_files_open = true;
    root.state.favorite_files_cursor = 0;
    root.refresh_overlays();
}

#[test]
fn the_favorite_files_flag_derives_the_overlay_and_a_drawn_panel() {
    let dir = tempfile::tempdir().unwrap();
    let mut root = favorite_root(&dir, &["notes.txt", "todo.txt"]);
    assert_eq!(root.overlay, Overlay::None);
    open_favorite_files(&mut root);
    assert_eq!(root.overlay, Overlay::FavoriteFiles);
    assert!(root.overlay_element().is_some());
    assert_eq!(root.favorite_files.rows.len(), 2);
    assert_eq!(root.favorite_files.rows[0].name, "notes.txt");
    assert_eq!(
        root.favorite_files.rows[0].parent,
        Location::new_local(dir.path().join("sub")).to_string()
    );
    assert_eq!(root.favorite_files.lines().len(), 2);
}

#[test]
fn the_empty_favorite_files_overlay_draws_and_enter_does_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let mut root = Root::new(two_places_state(&dir), Theme::default(), handles());
    open_favorite_files(&mut root);
    assert_eq!(root.overlay, Overlay::FavoriteFiles);
    assert!(root.overlay_element().is_some());
    assert_eq!(
        root.favorite_files.lines(),
        vec![crate::favorite_files::EMPTY_ROW.to_string()]
    );
    let before = focus_pane(&root.state).map(|pane| pane.at.clone());
    assert!(root.on_key("Enter", false, false, false));
    assert!(
        root.state.favorite_files_open,
        "Enter on an empty row keeps the overlay"
    );
    assert_eq!(root.overlay, Overlay::FavoriteFiles);
    assert_eq!(focus_pane(&root.state).map(|pane| pane.at.clone()), before);
    root.open_favorite_file(0);
    assert!(root.state.favorite_files_open);
}

#[test]
fn esc_closes_only_the_favorite_files_overlay() {
    let dir = tempfile::tempdir().unwrap();
    let mut root = favorite_root(&dir, &["notes.txt", "todo.txt"]);
    open_favorite_files(&mut root);
    assert!(root.on_key("Down", false, false, false));
    assert_eq!(root.state.favorite_files_cursor, 1);
    assert!(root.on_key("Esc", false, false, false));
    assert!(!root.state.favorite_files_open);
    assert_eq!(root.overlay, Overlay::None);
    assert!(root.overlay_element().is_none());
    assert_eq!(
        root.state.favorite_files_cursor, 1,
        "Esc keeps the cursor row"
    );
    assert_eq!(root.state.sidebar.favorite_files.len(), 2);
}

#[test]
fn up_and_down_move_the_favorite_files_cursor_and_sync_the_state() {
    let dir = tempfile::tempdir().unwrap();
    let mut root = favorite_root(&dir, &["a.txt", "b.txt", "c.txt"]);
    open_favorite_files(&mut root);
    assert_eq!(root.favorite_files.cursor, 0);
    assert!(root.on_key("Down", false, false, false));
    assert_eq!(root.favorite_files.cursor, 1);
    assert_eq!(root.state.favorite_files_cursor, 1);
    assert!(root.on_key("Down", false, false, false));
    assert_eq!(root.favorite_files.cursor, 2);
    assert_eq!(root.state.favorite_files_cursor, 2);
    assert!(root.on_key("Down", false, false, false));
    assert_eq!(
        root.favorite_files.cursor, 2,
        "the cursor stops at the last row"
    );
    assert_eq!(root.state.favorite_files_cursor, 2);
    assert!(root.on_key("Up", false, false, false));
    assert_eq!(root.favorite_files.cursor, 1);
    assert_eq!(root.state.favorite_files_cursor, 1);
    assert!(root.on_key("Up", false, false, false));
    assert!(root.on_key("Up", false, false, false));
    assert_eq!(root.favorite_files.cursor, 0);
    assert_eq!(root.state.favorite_files_cursor, 0);
}

#[test]
fn enter_on_a_favorite_files_row_reveals_it_in_its_parent_folder() {
    let dir = tempfile::tempdir().unwrap();
    let mut root = favorite_root(&dir, &["notes.txt", "todo.txt"]);
    open_favorite_files(&mut root);
    assert!(root.on_key("Down", false, false, false));
    assert!(root.on_key("Enter", false, false, false));
    assert!(!root.state.favorite_files_open);
    assert_eq!(root.overlay, Overlay::None);
    let pane = focus_pane(&root.state).expect("the tab holds a pane");
    assert_eq!(pane.at, Location::new_local(dir.path().join("sub")));
    assert_eq!(pane.listing.entries[pane.cursor].name_lossy(), "todo.txt");
    assert_eq!(root.state.focus, FocusId::Pane(PaneId(1)));
}

#[test]
fn a_favorite_files_row_click_reveals_it_in_its_parent_folder() {
    let dir = tempfile::tempdir().unwrap();
    let mut root = favorite_root(&dir, &["notes.txt", "todo.txt"]);
    open_favorite_files(&mut root);
    root.open_favorite_file(1);
    assert!(!root.state.favorite_files_open);
    assert_eq!(root.overlay, Overlay::None);
    let pane = focus_pane(&root.state).expect("the tab holds a pane");
    assert_eq!(pane.at, Location::new_local(dir.path().join("sub")));
    assert_eq!(pane.listing.entries[pane.cursor].name_lossy(), "todo.txt");
    assert_eq!(root.state.focus, FocusId::Pane(PaneId(1)));
}

#[test]
fn a_favorite_files_with_a_missing_parent_reports_one_error_and_keeps_the_pane() {
    let dir = tempfile::tempdir().unwrap();
    let mut state = two_places_state(&dir);
    let missing = dir.path().join("gone").join("notes.txt");
    bower_core::sidebar::set_favorite_files(
        &mut state.sidebar,
        &[("Notes".to_string(), missing.to_string_lossy().into_owned())],
        dir.path(),
    );
    let before = focus_pane(&state).map(|pane| pane.at.clone());
    let mut root = Root::new(state, Theme::default(), handles());
    open_favorite_files(&mut root);
    assert!(root.on_key("Enter", false, false, false));
    let notices = root.notifier.snapshot();
    assert_eq!(notices.len(), 1);
    assert_eq!(notices[0].kind, NoticeKind::Error);
    assert!(!root.state.favorite_files_open);
    assert_eq!(root.overlay, Overlay::None);
    assert_eq!(focus_pane(&root.state).map(|pane| pane.at.clone()), before);
}

#[test]
fn a_favorite_files_with_no_parent_path_reports_one_error() {
    let dir = tempfile::tempdir().unwrap();
    let mut state = two_places_state(&dir);
    state.sidebar.favorite_files.push(bower_core::Place {
        name: "No parent".to_string(),
        icon: IconId::new("file"),
        at: Location::new_local("/"),
        kind: bower_core::PlaceKind::FavoriteFile,
    });
    let mut root = Root::new(state, Theme::default(), handles());
    open_favorite_files(&mut root);
    assert!(root.on_key("Enter", false, false, false));
    let notices = root.notifier.snapshot();
    assert_eq!(notices.len(), 1);
    assert_eq!(notices[0].kind, NoticeKind::Error);
    assert!(notices[0].text.contains("parent"));
    assert!(!root.state.favorite_files_open);
    assert_eq!(root.overlay, Overlay::None);
}

#[test]
fn favorite_files_overlay_derivation_keeps_one_overlay() {
    let dir = tempfile::tempdir().unwrap();
    let mut root = favorite_root(&dir, &["notes.txt"]);
    root.state.favorite_files_open = true;
    root.state.tasks_open = true;
    root.refresh_overlays();
    assert_eq!(
        root.overlay,
        Overlay::Tasks,
        "an earlier overlay keeps the layer"
    );
    root.state.tasks_open = false;
    root.refresh_overlays();
    assert_eq!(root.overlay, Overlay::FavoriteFiles);
    root.state.favorite_files_open = false;
    root.state.palette_open = true;
    root.refresh_overlays();
    assert_eq!(root.overlay, Overlay::Palette);
    root.state.palette_open = false;
    root.state.favorite_files_open = true;
    let id = bower_core::CommandId("file:create-dir");
    assert!(root.run_command(id, None));
    assert_eq!(root.overlay, Overlay::Input);
}

#[test]
fn refresh_overlays_clamps_the_favorite_files_cursor() {
    let dir = tempfile::tempdir().unwrap();
    let mut root = favorite_root(&dir, &["notes.txt", "todo.txt"]);
    root.state.favorite_files_open = true;
    root.state.favorite_files_cursor = 7;
    root.refresh_overlays();
    assert_eq!(root.favorite_files.cursor, 1);
    assert_eq!(root.state.favorite_files_cursor, 1);
    assert_eq!(root.favorite_files.first, 0);
}
