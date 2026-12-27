//! Command tests.

use super::*;

#[test]
fn the_favorite_commands_hold_their_ids_and_groups() {
    let commands = sidebar_commands();
    let rows = [
        (
            "sidebar:favorite-add",
            "Add current directory to Favorites",
            Group::File,
        ),
        ("file:favorite-add", "Add to Favorites", Group::File),
        ("sidebar:favorite-remove", "Remove a favorite", Group::File),
        ("sidebar:favorite-rename", "Rename a favorite", Group::File),
        ("sidebar:favorite-move-up", "Move up", Group::File),
        ("sidebar:favorite-move-down", "Move down", Group::File),
        ("sidebar:cursor-down", "Next place", Group::Navigate),
        ("sidebar:cursor-up", "Previous place", Group::Navigate),
        ("sidebar:goto", "Open the place", Group::Navigate),
        (
            "sidebar:open-in-new-tab",
            "Open in new tab",
            Group::Navigate,
        ),
        ("sidebar:toggle-section", "Toggle section", Group::Navigate),
    ];
    assert_eq!(commands.len(), rows.len());
    for (command, (id, title, group)) in commands.iter().zip(rows) {
        assert_eq!(command.id().as_str(), id);
        assert_eq!(command.title(), title);
        assert_eq!(command.group(), group);
        assert!(!command.default_keys().is_empty());
    }
}

#[test]
fn a_favorite_add_asks_for_the_name_of_the_pane_directory() {
    let dir = tempfile::tempdir().expect("the pane directory");
    let mut run = TestRun::new(pane_state(dir.path(), &["a.txt"])).favorite_prompts(true, false);
    let name = dir
        .path()
        .file_name()
        .expect("the directory name")
        .to_string_lossy()
        .into_owned();
    assert_eq!(
        run.run(&FavoriteAdd),
        Outcome::NeedsInput(InputSpec::with_initial("Favorite name", name))
    );
}

#[test]
fn a_favorite_add_uses_the_directory_name_when_prompts_are_off() {
    let dir = tempfile::tempdir().expect("the pane directory");
    let mut run = TestRun::new(pane_state(dir.path(), &["a.txt"]));
    let name = dir
        .path()
        .file_name()
        .expect("the directory name")
        .to_string_lossy()
        .into_owned();
    let at = Location::new_local(dir.path());
    assert_eq!(run.run(&FavoriteAdd), Outcome::Handled);
    assert_eq!(
        crate::sidebar::favorite_rows(&run.state.sidebar),
        vec![(name, at.to_string())]
    );
    assert_eq!(
        run.run(&FavoriteAdd),
        Outcome::rejected("the place is already a favorite")
    );
}

#[test]
fn a_favorite_remove_on_a_fixed_row_is_rejected() {
    let mut run = TestRun::new(sidebar_state(&[]));
    assert_eq!(
        run.run(&FavoriteRemove),
        Outcome::rejected("the sidebar row is not a favorite")
    );
    assert_eq!(run.state.sidebar.places.len(), 1);
}

#[test]
fn a_favorite_remove_asks_for_confirmation_with_the_row_name() {
    let mut run = TestRun::new(sidebar_state(&[("Work", "/work"), ("Notes", "/notes")]));
    run.state.sidebar.cursor = 2;
    assert_eq!(
        run.run(&FavoriteRemove),
        Outcome::NeedsInput(InputSpec::confirm("Remove favorite Notes? [y/N]", false))
    );
    assert_eq!(crate::sidebar::favorite_rows(&run.state.sidebar).len(), 2);
}

#[test]
fn a_favorite_remove_no_answer_keeps_the_row() {
    let mut run = TestRun::new(sidebar_state(&[("Work", "/work"), ("Notes", "/notes")]));
    run.state.sidebar.cursor = 2;
    assert_eq!(
        run.with_answer(&FavoriteRemove, "Remove favorite Notes? [y/N]", "no"),
        Outcome::Handled
    );
    assert_eq!(
        crate::sidebar::favorite_rows(&run.state.sidebar),
        vec![
            ("Work".to_string(), "/work".to_string()),
            ("Notes".to_string(), "/notes".to_string()),
        ]
    );
}

#[test]
fn a_favorite_remove_drops_the_row_at_the_cursor() {
    let mut run = TestRun::new(sidebar_state(&[("Work", "/work"), ("Notes", "/notes")]));
    run.state.sidebar.cursor = 1;
    assert_eq!(
        run.with_answer(&FavoriteRemove, "Remove favorite Work? [y/N]", "yes"),
        Outcome::Handled
    );
    let names: Vec<String> = crate::sidebar::favorite_rows(&run.state.sidebar)
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    assert_eq!(names, vec!["Notes".to_string()]);
}

#[test]
fn a_favorite_rename_asks_for_the_current_name() {
    let mut run = TestRun::new(sidebar_state(&[("Work", "/work"), ("Notes", "/notes")]));
    run.state.sidebar.cursor = 2;
    assert_eq!(
        run.run(&FavoriteRename),
        Outcome::NeedsInput(InputSpec::with_initial("Favorite name", "Notes"))
    );
}

#[test]
fn a_favorite_move_down_reorders_two_rows() {
    let mut run = TestRun::new(sidebar_state(&[("Work", "/work"), ("Notes", "/notes")]));
    run.state.sidebar.cursor = 1;
    assert_eq!(run.run(&FavoriteMoveDown), Outcome::Handled);
    assert_eq!(
        crate::sidebar::favorite_rows(&run.state.sidebar),
        vec![
            ("Notes".to_string(), "/notes".to_string()),
            ("Work".to_string(), "/work".to_string()),
        ]
    );
}

#[test]
fn a_favorite_move_up_reorders_two_rows() {
    let mut run = TestRun::new(sidebar_state(&[("Work", "/work"), ("Notes", "/notes")]));
    run.state.sidebar.cursor = 2;
    assert_eq!(run.run(&FavoriteMoveUp), Outcome::Handled);
    assert_eq!(
        crate::sidebar::favorite_rows(&run.state.sidebar),
        vec![
            ("Notes".to_string(), "/notes".to_string()),
            ("Work".to_string(), "/work".to_string()),
        ]
    );
}

/// One state with a fixed row, the folder rows, and the file rows.
fn sidebar_with_files(folders: &[(&str, &str)], files: &[(&str, &str)]) -> AppState {
    let mut state = sidebar_state(folders);
    let rows: Vec<(String, String)> = files
        .iter()
        .map(|(name, path)| (name.to_string(), path.to_string()))
        .collect();
    crate::sidebar::set_favorite_files(
        &mut state.sidebar,
        &rows,
        std::path::Path::new("/home/ada"),
    );
    state
}

#[test]
fn the_favorite_remove_row_holds_the_catalog_metadata() {
    let row = crate::rows()
        .iter()
        .find(|row| row.id == "sidebar:favorite-remove")
        .expect("the catalog holds the favorite remove row");
    assert_eq!(row.title, "Remove a favorite");
    assert_eq!(row.group, Group::File);
    assert_eq!(row.section, "sidebar");
    assert_eq!(row.chords, &["d", "Delete"]);
    assert_eq!(FavoriteRemove.default_keys(), &["d", "Delete"]);
}

#[test]
fn the_delete_key_reaches_favorite_remove_in_the_sidebar_section() {
    let bindings = crate::build_keymap(
        &bower_config::Keymap::default(),
        &crate::full_registry(),
        "\\",
    )
    .expect("the default chords build");
    for chord in ["d", "Delete"] {
        let sequence = crate::parse_sequence(chord).expect("the chord parses");
        assert_eq!(
            bindings.lookup(crate::Section::Sidebar, &sequence),
            Some(CommandId("sidebar:favorite-remove")),
            "{chord}"
        );
    }
}

#[test]
fn the_double_comma_and_comma_chords_resolve_together() {
    let bindings = crate::build_keymap(
        &bower_config::Keymap::default(),
        &crate::full_registry(),
        "\\",
    )
    .expect("the default chords build");
    let cases = [
        (",,", "input:context-menu"),
        (",l", "pane:follow-link"),
        (",M", "device:mount"),
        (",U", "device:unmount"),
        (",X", "device:eject"),
    ];
    for (chord, id) in cases {
        let sequence = crate::parse_sequence(chord).expect("the chord parses");
        assert_eq!(
            bindings.lookup(crate::Section::Mgr, &sequence),
            Some(CommandId(id)),
            "{chord}"
        );
    }
    let comma = crate::parse_sequence(",").expect("the comma parses");
    assert_eq!(bindings.lookup(crate::Section::Mgr, &comma), None);
    assert!(bindings.is_prefix(crate::Section::Mgr, &comma));
    for (chord, id) in [
        ("t", "sidebar:open-in-new-tab"),
        ("Ctrl+Enter", "sidebar:open-in-new-tab"),
        ("z", "sidebar:toggle-section"),
    ] {
        let sequence = crate::parse_sequence(chord).expect("the chord parses");
        assert_eq!(
            bindings.lookup(crate::Section::Sidebar, &sequence),
            Some(CommandId(id)),
            "{chord}"
        );
    }
}

#[test]
fn the_file_favorite_add_row_holds_the_catalog_metadata() {
    let row = crate::rows()
        .iter()
        .find(|row| row.id == "file:favorite-add")
        .expect("the catalog holds the file favorite add row");
    assert_eq!(row.title, "Add to Favorites");
    assert_eq!(row.group, Group::File);
    assert_eq!(row.section, "mgr");
    assert_eq!(row.chords, &["Ctrl+w A"]);
    assert_eq!(row.requirement, "R-161");
    assert_eq!(FavoriteFileAdd.default_keys(), &["Ctrl+w A"]);
}

#[test]
fn a_file_favorite_add_adds_a_directory_to_folder_favorites() {
    let dir = tempfile::tempdir().expect("the pane directory");
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    sub_dir(&*storage, dir.path(), "sub");
    let state = local_state(dir.path(), &storage);
    let mut run = TestRun::with_storage(state, storage);
    let sub = Location::new_local(dir.path().join("sub"));
    assert_eq!(run.run(&FavoriteFileAdd), Outcome::Handled);
    assert_eq!(
        crate::sidebar::favorite_rows(&run.state.sidebar),
        vec![("sub".to_string(), sub.to_string())]
    );
    assert!(run.state.sidebar.favorite_files.is_empty());
}

#[test]
fn a_file_favorite_add_asks_the_directory_prompt_for_a_directory() {
    let dir = tempfile::tempdir().expect("the pane directory");
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    sub_dir(&*storage, dir.path(), "sub");
    let state = local_state(dir.path(), &storage);
    let mut run = TestRun::with_storage(state, storage).favorite_prompts(true, false);
    assert_eq!(
        run.run(&FavoriteFileAdd),
        Outcome::NeedsInput(InputSpec::with_initial("Favorite name", "sub"))
    );
    assert_eq!(
        run.with_answer(&FavoriteFileAdd, "Favorite name", "Projects"),
        Outcome::Handled
    );
    let sub = Location::new_local(dir.path().join("sub"));
    assert_eq!(
        crate::sidebar::favorite_rows(&run.state.sidebar),
        vec![("Projects".to_string(), sub.to_string())]
    );
}

#[test]
fn a_folder_favorite_add_inserts_before_visible_file_favorites() {
    let mut state = sidebar_with_files(
        &[("Work", "/work")],
        &[("notes.txt", "/home/ada/notes.txt")],
    );
    let docs = Location::new_local("/docs");
    assert!(crate::sidebar::add_favorite(
        &mut state.sidebar,
        "Docs",
        &docs
    ));
    let kinds: Vec<PlaceKind> = state
        .sidebar
        .places
        .iter()
        .map(|place| place.kind)
        .collect();
    let work = kinds
        .iter()
        .position(|kind| *kind == PlaceKind::Favorite)
        .expect("folder row");
    let file = kinds
        .iter()
        .position(|kind| *kind == PlaceKind::FavoriteFile)
        .expect("file row");
    assert_eq!(
        state.sidebar.places[work + 1].name,
        "Docs",
        "the new folder row follows the folder favorites"
    );
    assert!(
        work + 1 < file,
        "the new folder row sits before file favorites"
    );
}

#[test]
fn a_file_favorite_add_asks_with_the_file_name_and_adds_the_row() {
    let dir = tempfile::tempdir().expect("the pane directory");
    let mut run =
        TestRun::new(pane_state(dir.path(), &["notes.txt"])).favorite_prompts(false, true);
    assert_eq!(
        run.run(&FavoriteFileAdd),
        Outcome::NeedsInput(InputSpec::with_initial("Favorite file name", "notes.txt"))
    );
    assert_eq!(
        run.with_answer(&FavoriteFileAdd, "Favorite file name", "My notes"),
        Outcome::Handled
    );
    let at = Location::new_local(dir.path().join("notes.txt"));
    assert_eq!(
        crate::sidebar::favorite_file_rows(&run.state.sidebar),
        vec![("My notes".to_string(), at.to_string())]
    );
    assert_eq!(run.state.sidebar.places.len(), 1);
    assert_eq!(run.state.sidebar.places[0].kind, PlaceKind::FavoriteFile);
    assert_eq!(
        run.state.sidebar.places[0].icon,
        bower_shared::IconId::new("file")
    );
}

#[test]
fn a_file_favorite_add_uses_the_file_name_when_prompts_are_off() {
    let dir = tempfile::tempdir().expect("the pane directory");
    let mut run = TestRun::new(pane_state(dir.path(), &["notes.txt"]));
    let at = Location::new_local(dir.path().join("notes.txt"));
    assert_eq!(run.run(&FavoriteFileAdd), Outcome::Handled);
    assert_eq!(
        crate::sidebar::favorite_file_rows(&run.state.sidebar),
        vec![("notes.txt".to_string(), at.to_string())]
    );
    assert_eq!(
        run.run(&FavoriteFileAdd),
        Outcome::rejected("the file is already a favorite")
    );
}

#[test]
fn a_file_favorite_add_rejects_a_duplicate_path() {
    let dir = tempfile::tempdir().expect("the pane directory");
    let mut run =
        TestRun::new(pane_state(dir.path(), &["notes.txt"])).favorite_prompts(false, true);
    assert_eq!(
        run.with_answer(&FavoriteFileAdd, "Favorite file name", "First"),
        Outcome::Handled
    );
    assert_eq!(
        run.with_answer(&FavoriteFileAdd, "Favorite file name", "Second"),
        Outcome::rejected("the file is already a favorite")
    );
    let rows = crate::sidebar::favorite_file_rows(&run.state.sidebar);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].0, "First");
}

#[test]
fn a_favorite_remove_drops_a_file_row_at_the_cursor() {
    let mut run = TestRun::new(sidebar_with_files(
        &[("Work", "/work")],
        &[("a.txt", "/home/ada/a.txt"), ("b.txt", "/home/ada/b.txt")],
    ));
    run.state.sidebar.cursor = 3;
    assert_eq!(
        run.with_answer(&FavoriteRemove, "Remove favorite b.txt? [y/N]", "yes"),
        Outcome::Handled
    );
    assert_eq!(
        crate::sidebar::favorite_file_rows(&run.state.sidebar),
        vec![("a.txt".to_string(), "/home/ada/a.txt".to_string())]
    );
    assert_eq!(
        crate::sidebar::favorite_rows(&run.state.sidebar),
        vec![("Work".to_string(), "/work".to_string())]
    );
}

#[test]
fn a_favorite_remove_drops_a_folder_row_when_file_rows_follow() {
    let mut run = TestRun::new(sidebar_with_files(
        &[("Work", "/work")],
        &[("a.txt", "/home/ada/a.txt")],
    ));
    run.state.sidebar.cursor = 1;
    assert_eq!(
        run.with_answer(&FavoriteRemove, "Remove favorite Work? [y/N]", "yes"),
        Outcome::Handled
    );
    assert!(crate::sidebar::favorite_rows(&run.state.sidebar).is_empty());
    assert_eq!(
        crate::sidebar::favorite_file_rows(&run.state.sidebar).len(),
        1
    );
}

#[test]
fn a_favorite_rename_renames_a_file_row_at_the_cursor() {
    let mut run = TestRun::new(sidebar_with_files(
        &[],
        &[("a.txt", "/home/ada/a.txt"), ("b.txt", "/home/ada/b.txt")],
    ));
    run.state.sidebar.cursor = 1;
    assert_eq!(
        run.run(&FavoriteRename),
        Outcome::NeedsInput(InputSpec::with_initial("Favorite name", "a.txt"))
    );
    assert_eq!(
        run.with_answer(&FavoriteRename, "Favorite name", "Alpha"),
        Outcome::Handled
    );
    assert_eq!(
        crate::sidebar::favorite_file_rows(&run.state.sidebar)[0].0,
        "Alpha"
    );
    assert_eq!(run.state.sidebar.places[1].name, "Alpha");
}

#[test]
fn a_favorite_move_down_reorders_two_file_rows() {
    let mut run = TestRun::new(sidebar_with_files(
        &[],
        &[("a.txt", "/home/ada/a.txt"), ("b.txt", "/home/ada/b.txt")],
    ));
    run.state.sidebar.cursor = 1;
    assert_eq!(run.run(&FavoriteMoveDown), Outcome::Handled);
    assert_eq!(
        crate::sidebar::favorite_file_rows(&run.state.sidebar),
        vec![
            ("b.txt".to_string(), "/home/ada/b.txt".to_string()),
            ("a.txt".to_string(), "/home/ada/a.txt".to_string()),
        ]
    );
    assert_eq!(run.state.sidebar.places[1].name, "b.txt");
}

#[test]
fn a_favorite_move_up_reorders_two_file_rows() {
    let mut run = TestRun::new(sidebar_with_files(
        &[],
        &[("a.txt", "/home/ada/a.txt"), ("b.txt", "/home/ada/b.txt")],
    ));
    run.state.sidebar.cursor = 2;
    assert_eq!(run.run(&FavoriteMoveUp), Outcome::Handled);
    assert_eq!(
        crate::sidebar::favorite_file_rows(&run.state.sidebar),
        vec![
            ("b.txt".to_string(), "/home/ada/b.txt".to_string()),
            ("a.txt".to_string(), "/home/ada/a.txt".to_string()),
        ]
    );
    assert_eq!(run.state.sidebar.places[1].name, "b.txt");
}

#[test]
fn the_directory_add_is_hidden_from_the_palette() {
    assert!(!crate::commands::FavoriteAdd.in_palette());
    assert!(crate::commands::FavoriteFileAdd.in_palette());
}

#[test]
fn a_move_reorders_places_devices_and_remote_rows() {
    let mut state = sidebar_state(&[("Work", "/work"), ("Notes", "/notes")]);
    state.sidebar.places.extend(crate::sidebar::mount_places(&[
        bower_fs::Mount {
            at: Location::new_local("/mnt/a"),
            name: "A".to_string(),
            free: None,
        },
        bower_fs::Mount {
            at: Location::new_local("/mnt/b"),
            name: "B".to_string(),
            free: None,
        },
    ]));
    state.sidebar.places.extend(crate::sidebar::server_places(&[
        "box".to_string(),
        "host".to_string(),
    ]));
    let mut run = TestRun::new(state);
    run.state.sidebar.cursor = 0;
    assert_eq!(run.run(&FavoriteMoveDown), Outcome::Handled);
    assert_eq!(run.state.sidebar.cursor, 1);
    assert_eq!(run.state.sidebar.places[0].name, "Work");
    assert_eq!(run.state.sidebar.places[1].name, "Home");

    run.state.sidebar.cursor = 2;
    assert_eq!(run.run(&FavoriteMoveUp), Outcome::Handled);
    assert_eq!(run.state.sidebar.cursor, 1);
    assert_eq!(run.state.sidebar.places[1].name, "Notes");
    assert_eq!(run.state.sidebar.places[2].name, "Home");

    run.state.sidebar.cursor = 3;
    assert_eq!(run.run(&FavoriteMoveDown), Outcome::Handled);
    assert_eq!(run.state.sidebar.cursor, 4);
    assert_eq!(run.state.sidebar.places[3].name, "B");
    assert_eq!(run.state.sidebar.places[4].name, "A");

    run.state.sidebar.cursor = 5;
    assert_eq!(run.run(&FavoriteMoveDown), Outcome::Handled);
    assert_eq!(run.state.sidebar.cursor, 6);
    assert_eq!(run.state.sidebar.places[5].name, "host");
    assert_eq!(run.state.sidebar.places[6].name, "box");

    run.state.sidebar.cursor = 6;
    assert_eq!(run.run(&FavoriteMoveUp), Outcome::Handled);
    assert_eq!(run.state.sidebar.cursor, 5);
    assert_eq!(run.state.sidebar.places[5].name, "box");
    assert_eq!(run.state.sidebar.places[6].name, "host");
}

#[test]
fn a_move_at_a_section_edge_keeps_the_order_and_the_cursor() {
    let mut run = TestRun::new(sidebar_state(&[("Work", "/work")]));
    run.state.sidebar.cursor = 0;
    assert_eq!(run.run(&FavoriteMoveUp), Outcome::Handled);
    assert_eq!(run.state.sidebar.cursor, 0);
    assert_eq!(run.state.sidebar.places[0].name, "Home");
    run.state.sidebar.cursor = 1;
    assert_eq!(run.run(&FavoriteMoveDown), Outcome::Handled);
    assert_eq!(run.state.sidebar.cursor, 1);
    assert_eq!(run.state.sidebar.places[1].name, "Work");
}

#[test]
fn a_move_does_not_swap_a_file_row_with_the_more_row() {
    let six = [
        ("f0.txt", "/home/ada/f0.txt"),
        ("f1.txt", "/home/ada/f1.txt"),
        ("f2.txt", "/home/ada/f2.txt"),
        ("f3.txt", "/home/ada/f3.txt"),
        ("f4.txt", "/home/ada/f4.txt"),
        ("f5.txt", "/home/ada/f5.txt"),
    ];
    let mut run = TestRun::new(sidebar_with_files(&[], &six));
    let more = run
        .state
        .sidebar
        .places
        .iter()
        .position(|place| place.kind == PlaceKind::FavoriteFilesMore)
        .expect("the sidebar holds the more row");
    run.state.sidebar.cursor = more - 1;
    assert_eq!(run.run(&FavoriteMoveDown), Outcome::Handled);
    assert_eq!(
        run.state.sidebar.places[more].kind,
        PlaceKind::FavoriteFilesMore
    );
}

#[test]
fn the_more_row_rejects_the_favorite_commands() {
    let six = [
        ("f0.txt", "/home/ada/f0.txt"),
        ("f1.txt", "/home/ada/f1.txt"),
        ("f2.txt", "/home/ada/f2.txt"),
        ("f3.txt", "/home/ada/f3.txt"),
        ("f4.txt", "/home/ada/f4.txt"),
        ("f5.txt", "/home/ada/f5.txt"),
    ];
    let mut run = TestRun::new(sidebar_with_files(&[], &six));
    let more = run
        .state
        .sidebar
        .places
        .iter()
        .position(|place| place.kind == PlaceKind::FavoriteFilesMore)
        .expect("the sidebar holds the more row");
    run.state.sidebar.cursor = more;
    let before = crate::sidebar::favorite_file_rows(&run.state.sidebar);
    assert_eq!(
        run.run(&FavoriteRemove),
        Outcome::rejected("the sidebar row is not a favorite")
    );
    assert_eq!(
        run.run(&FavoriteRename),
        Outcome::rejected("the sidebar row is not a favorite")
    );
    assert_eq!(
        run.run(&FavoriteMoveUp),
        Outcome::rejected("the sidebar row is not a favorite")
    );
    assert_eq!(
        run.run(&FavoriteMoveDown),
        Outcome::rejected("the sidebar row is not a favorite")
    );
    assert_eq!(
        crate::sidebar::favorite_file_rows(&run.state.sidebar),
        before
    );
}
