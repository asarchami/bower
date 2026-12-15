//! Command tests.

use super::*;

#[test]
fn the_favorite_commands_hold_their_ids_and_groups() {
    let commands = sidebar_commands();
    let rows = [
        ("sidebar:favorite-add", "Add a favorite", Group::File),
        ("sidebar:favorite-remove", "Remove a favorite", Group::File),
        ("sidebar:favorite-rename", "Rename a favorite", Group::File),
        ("sidebar:favorite-move-up", "Move up", Group::File),
        ("sidebar:favorite-move-down", "Move down", Group::File),
        ("sidebar:cursor-down", "Next place", Group::Navigate),
        ("sidebar:cursor-up", "Previous place", Group::Navigate),
        ("sidebar:goto", "Open the place", Group::Navigate),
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
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    let tasks = TaskEngine::new(1, Arc::clone(&storage));
    let mut state = pane_state(dir.path(), &["a.txt"]);
    let name = dir
        .path()
        .file_name()
        .expect("the directory name")
        .to_string_lossy()
        .into_owned();
    assert_eq!(
        run_command(&FavoriteAdd, &mut state, &storage, &tasks),
        Outcome::NeedsInput(InputSpec::with_initial("Favorite name", name))
    );
}

#[test]
fn a_favorite_remove_on_a_fixed_row_is_rejected() {
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    let tasks = TaskEngine::new(1, Arc::clone(&storage));
    let mut state = sidebar_state(&[]);
    assert_eq!(
        run_command(&FavoriteRemove, &mut state, &storage, &tasks),
        Outcome::rejected("the sidebar row is not a favorite")
    );
    assert_eq!(state.sidebar.places.len(), 1);
}

#[test]
fn a_favorite_remove_drops_the_row_at_the_cursor() {
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    let tasks = TaskEngine::new(1, Arc::clone(&storage));
    let mut state = sidebar_state(&[("Work", "/work"), ("Notes", "/notes")]);
    state.sidebar.cursor = 1;
    assert_eq!(
        run_command(&FavoriteRemove, &mut state, &storage, &tasks),
        Outcome::Handled
    );
    let names: Vec<String> = crate::sidebar::favorite_rows(&state.sidebar)
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    assert_eq!(names, vec!["Notes".to_string()]);
}

#[test]
fn a_favorite_rename_asks_for_the_current_name() {
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    let tasks = TaskEngine::new(1, Arc::clone(&storage));
    let mut state = sidebar_state(&[("Work", "/work"), ("Notes", "/notes")]);
    state.sidebar.cursor = 2;
    assert_eq!(
        run_command(&FavoriteRename, &mut state, &storage, &tasks),
        Outcome::NeedsInput(InputSpec::with_initial("Favorite name", "Notes"))
    );
}

#[test]
fn a_favorite_move_down_reorders_two_rows() {
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    let tasks = TaskEngine::new(1, Arc::clone(&storage));
    let mut state = sidebar_state(&[("Work", "/work"), ("Notes", "/notes")]);
    state.sidebar.cursor = 1;
    assert_eq!(
        run_command(&FavoriteMoveDown, &mut state, &storage, &tasks),
        Outcome::Handled
    );
    assert_eq!(
        crate::sidebar::favorite_rows(&state.sidebar),
        vec![
            ("Notes".to_string(), "/notes".to_string()),
            ("Work".to_string(), "/work".to_string()),
        ]
    );
}

#[test]
fn a_favorite_move_up_reorders_two_rows() {
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    let tasks = TaskEngine::new(1, Arc::clone(&storage));
    let mut state = sidebar_state(&[("Work", "/work"), ("Notes", "/notes")]);
    state.sidebar.cursor = 2;
    assert_eq!(
        run_command(&FavoriteMoveUp, &mut state, &storage, &tasks),
        Outcome::Handled
    );
    assert_eq!(
        crate::sidebar::favorite_rows(&state.sidebar),
        vec![
            ("Notes".to_string(), "/notes".to_string()),
            ("Work".to_string(), "/work".to_string()),
        ]
    );
}
