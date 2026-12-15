use super::*;

/// One persistence hook that records each call.
#[derive(Default)]
struct RecordingPersist {
    sessions: Mutex<Vec<AppState>>,
    favorites: Mutex<Vec<Vec<(String, String)>>>,
}

impl RecordingPersist {
    fn sessions(&self) -> Vec<AppState> {
        lock_value(&self.sessions).clone()
    }

    fn favorite_saves(&self) -> Vec<Vec<(String, String)>> {
        lock_value(&self.favorites).clone()
    }

    fn last_favorites(&self) -> Option<Vec<(String, String)>> {
        lock_value(&self.favorites).last().cloned()
    }
}

impl Persist for RecordingPersist {
    fn session(&self, state: &AppState) {
        lock_value(&self.sessions).push(state.clone());
    }

    fn favorites(&self, rows: &[(String, String)]) {
        lock_value(&self.favorites).push(rows.to_vec());
    }
}

/// One root with a recording persist hook and the session restore flag.
fn recording_root(state: AppState, session_restore: bool) -> (Arc<RecordingPersist>, Root) {
    let persist = Arc::new(RecordingPersist::default());
    let concrete = Arc::clone(&persist);
    let hook: Arc<dyn Persist> = concrete;
    let mut window_handles = handles();
    window_handles.persist = hook;
    window_handles.session_restore = session_restore;
    let root = Root::new(state, Theme::default(), window_handles);
    (persist, root)
}

/// Assert that the last favorite save holds the current favorite rows.
fn assert_last_favorite_save(persist: &RecordingPersist, root: &Root) {
    assert_eq!(
        persist.last_favorites(),
        Some(bower_core::sidebar::favorite_rows(&root.state.sidebar))
    );
}

#[test]
fn each_handled_favorite_command_saves_the_rows() {
    let dir = tempfile::tempdir().unwrap();
    let (persist, mut root) = recording_root(two_places_state(&dir), true);
    assert!(persist.favorite_saves().is_empty());

    let added = bower_core::Answer::new("Favorite name", "Added");
    assert!(root.run_command(bower_core::CommandId("sidebar:favorite-add"), Some(&added)));
    assert_last_favorite_save(&persist, &root);

    root.state.sidebar.cursor = 1;
    let renamed = bower_core::Answer::new("Favorite name", "Renamed");
    assert!(root.run_command(
        bower_core::CommandId("sidebar:favorite-rename"),
        Some(&renamed),
    ));
    assert_last_favorite_save(&persist, &root);

    root.state.sidebar.cursor = 1;
    assert!(root.run_command(bower_core::CommandId("sidebar:favorite-move-down"), None));
    assert_last_favorite_save(&persist, &root);

    root.state.sidebar.cursor = 2;
    assert!(root.run_command(bower_core::CommandId("sidebar:favorite-move-up"), None));
    assert_last_favorite_save(&persist, &root);

    root.state.sidebar.cursor = 1;
    assert!(root.run_command(bower_core::CommandId("sidebar:favorite-remove"), None));
    assert_last_favorite_save(&persist, &root);

    assert_eq!(
        persist.favorite_saves().len(),
        5,
        "each handled favorite command saves one time"
    );
    assert!(
        persist.sessions().is_empty(),
        "a favorite command saves no session"
    );
}

#[test]
fn a_rejected_favorite_command_saves_no_favorites() {
    let dir = tempfile::tempdir().unwrap();
    let (persist, mut root) = recording_root(two_places_state(&dir), true);
    root.state.sidebar.cursor = 0;
    assert!(root.run_command(bower_core::CommandId("sidebar:favorite-remove"), None));
    assert!(
        persist.favorite_saves().is_empty(),
        "a rejected favorite command writes no rows"
    );
    assert!(persist.sessions().is_empty());
}

#[test]
fn a_quit_saves_the_session_once() {
    let (persist, mut root) = recording_root(state(), true);
    assert!(root.run_command(bower_core::CommandId("app:quit"), None));
    root.save_session();
    let sessions = persist.sessions();
    assert_eq!(sessions.len(), 1);
    assert!(sessions[0].quit_requested);
}

#[test]
fn a_drop_saves_the_session_once() {
    let (persist, root) = recording_root(state(), true);
    drop(root);
    assert_eq!(persist.sessions().len(), 1);
}

#[test]
fn a_drop_after_a_quit_saves_the_session_once() {
    let (persist, mut root) = recording_root(state(), true);
    assert!(root.run_command(bower_core::CommandId("app:quit"), None));
    root.save_session();
    assert_eq!(persist.sessions().len(), 1);
    drop(root);
    assert_eq!(persist.sessions().len(), 1, "the drop saves no second copy");
}

#[test]
fn restore_false_skips_the_session_save() {
    let (persist, mut root) = recording_root(state(), false);
    assert!(root.run_command(bower_core::CommandId("app:quit"), None));
    root.save_session();
    drop(root);
    assert!(persist.sessions().is_empty());
}
