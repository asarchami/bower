use super::*;

use bower_config::ServerRow;
use bower_core::frecency::FrecencyRow;
use bower_core::{
    CmdCtx, Command, CommandId, Group, Outcome, PlaceKind, SshSessionEntry, SshState,
};
use bower_shared::SshSession;

/// One recorded favorite save: the folder rows and the file rows.
type FavoriteSave = (Vec<(String, String)>, Vec<(String, String)>);

/// One persistence hook that records each call.
#[derive(Default)]
struct RecordingPersist {
    sessions: Mutex<Vec<AppState>>,
    favorites: Mutex<Vec<FavoriteSave>>,
    servers: Mutex<Vec<Vec<ServerRow>>>,
    frecency: Mutex<Vec<Vec<FrecencyRow>>>,
    sidebar: Mutex<Vec<bower_config::SidebarPersist>>,
}

impl RecordingPersist {
    fn sessions(&self) -> Vec<AppState> {
        lock_value(&self.sessions).clone()
    }

    fn favorite_saves(&self) -> Vec<FavoriteSave> {
        lock_value(&self.favorites).clone()
    }

    fn server_saves(&self) -> Vec<Vec<ServerRow>> {
        lock_value(&self.servers).clone()
    }

    fn frecency_saves(&self) -> Vec<Vec<FrecencyRow>> {
        lock_value(&self.frecency).clone()
    }

    fn sidebar_saves(&self) -> Vec<bower_config::SidebarPersist> {
        lock_value(&self.sidebar).clone()
    }

    fn last_favorites(&self) -> Option<FavoriteSave> {
        lock_value(&self.favorites).last().cloned()
    }
}

impl Persist for RecordingPersist {
    fn session(&self, state: &AppState) {
        lock_value(&self.sessions).push(state.clone());
    }

    fn favorites(&self, folders: &[(String, String)], files: &[(String, String)]) {
        lock_value(&self.favorites).push((folders.to_vec(), files.to_vec()));
    }

    fn servers(&self, rows: &[ServerRow]) {
        lock_value(&self.servers).push(rows.to_vec());
    }

    fn frecency(&self, rows: &[FrecencyRow]) {
        lock_value(&self.frecency).push(rows.to_vec());
    }

    fn sidebar(&self, data: &bower_config::SidebarPersist) {
        lock_value(&self.sidebar).push(data.clone());
    }
}

/// A stand-in for the saved-server remove command (R-4).
struct TestRemoveServer;

impl Command for TestRemoveServer {
    fn id(&self) -> CommandId {
        CommandId("ssh:test-remove-server")
    }

    fn title(&self) -> &'static str {
        "Remove saved server"
    }

    fn group(&self) -> Group {
        Group::File
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &[]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        let cursor = cx.state.sidebar.cursor;
        let Some(place) = cx.state.sidebar.places.get(cursor) else {
            return Outcome::rejected("the sidebar holds no row");
        };
        if place.kind != PlaceKind::Server {
            return Outcome::rejected("the row is not a saved server");
        }
        cx.state.sidebar.places.remove(cursor);
        cx.state.sidebar.clamp_cursor();
        Outcome::Handled
    }
}

/// One root with a recording persist hook, the session restore flag, and the
/// favorite prompt flags.
fn recording_root_with_prompts(
    state: AppState,
    session_restore: bool,
    favorite_prompt_dir: bool,
    favorite_prompt_file: bool,
) -> (Arc<RecordingPersist>, Root) {
    let persist = Arc::new(RecordingPersist::default());
    let concrete = Arc::clone(&persist);
    let hook: Arc<dyn Persist> = concrete;
    let mut window_handles = handles();
    window_handles.persist = hook;
    window_handles.session_restore = session_restore;
    window_handles.favorite_prompt_dir = favorite_prompt_dir;
    window_handles.favorite_prompt_file = favorite_prompt_file;
    let root = Root::new(state, Theme::default(), window_handles);
    (persist, root)
}

/// One root with a recording persist hook and the session restore flag.
fn recording_root(state: AppState, session_restore: bool) -> (Arc<RecordingPersist>, Root) {
    recording_root_with_prompts(state, session_restore, false, false)
}

/// Assert that the last favorite save holds both current favorite row lists.
fn assert_last_favorite_save(persist: &RecordingPersist, root: &Root) {
    assert_eq!(
        persist.last_favorites(),
        Some((
            bower_core::sidebar::favorite_rows(&root.state.sidebar),
            bower_core::sidebar::favorite_file_rows(&root.state.sidebar),
        ))
    );
}

#[test]
fn each_handled_favorite_command_saves_the_rows() {
    let dir = tempfile::tempdir().unwrap();
    let (persist, mut root) =
        recording_root_with_prompts(two_places_state(&dir), true, true, false);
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
    let confirmed = bower_core::Answer::new("Remove favorite Renamed? [y/N]", "yes");
    assert!(root.run_command(
        bower_core::CommandId("sidebar:favorite-remove"),
        Some(&confirmed),
    ));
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
fn a_handled_favorite_command_saves_both_row_lists() {
    let dir = tempfile::tempdir().unwrap();
    let (persist, mut root) = recording_root(two_places_state(&dir), true);
    let home = dir.path();
    let notes = home.join("notes.txt");
    let notes_text = notes.to_string_lossy().into_owned();
    bower_core::sidebar::set_favorite_files(
        &mut root.state.sidebar,
        &[("notes.txt".to_string(), notes_text.clone())],
        home,
    );
    root.state.sidebar.cursor = 1;
    let renamed = bower_core::Answer::new("Favorite name", "Renamed");
    assert!(root.run_command(
        bower_core::CommandId("sidebar:favorite-rename"),
        Some(&renamed),
    ));
    let (folders, files) = persist.last_favorites().expect("the favorite save");
    assert_eq!(
        folders,
        bower_core::sidebar::favorite_rows(&root.state.sidebar)
    );
    assert_eq!(
        files,
        bower_core::sidebar::favorite_file_rows(&root.state.sidebar)
    );
    assert_eq!(files, vec![("notes.txt".to_string(), notes_text)]);
    assert_eq!(persist.favorite_saves().len(), 1);
}

#[test]
fn a_handled_file_favorite_add_saves_both_row_lists() {
    let dir = tempfile::tempdir().unwrap();
    let (persist, mut root) = recording_root_with_prompts(entered_state(&dir), true, false, true);
    root.state.focus = FocusId::Pane(PaneId(1));
    let index = focus_pane(&root.state)
        .expect("the tab holds a pane")
        .listing
        .entries
        .iter()
        .position(|entry| entry.name_lossy() == "top.txt")
        .expect("the folder holds top.txt");
    focus_pane_mut(&mut root.state)
        .expect("the tab holds a pane")
        .cursor = index;
    let answer = bower_core::Answer::new("Favorite file name", "Top");
    assert!(root.run_command(bower_core::CommandId("file:favorite-add"), Some(&answer),));
    assert_last_favorite_save(&persist, &root);
    let (folders, files) = persist.last_favorites().expect("the favorite save");
    assert!(folders.is_empty());
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].0, "Top");
    assert!(files[0].1.ends_with("top.txt"));
    assert_eq!(persist.favorite_saves().len(), 1);
}

#[test]
fn a_favorite_add_with_prompts_off_saves_without_an_input_row() {
    let dir = tempfile::tempdir().unwrap();
    let (persist, mut root) = recording_root(entered_state(&dir), true);
    assert!(root.run_command(bower_core::CommandId("sidebar:favorite-add"), None));
    assert!(root.input.is_none(), "the folder add shows no input row");
    assert_last_favorite_save(&persist, &root);

    let index = focus_pane(&root.state)
        .expect("the tab holds a pane")
        .listing
        .entries
        .iter()
        .position(|entry| entry.name_lossy() == "top.txt")
        .expect("the folder holds top.txt");
    focus_pane_mut(&mut root.state)
        .expect("the tab holds a pane")
        .cursor = index;
    assert!(root.run_command(bower_core::CommandId("file:favorite-add"), None));
    assert!(root.input.is_none(), "the file add shows no input row");
    assert_last_favorite_save(&persist, &root);

    let (folders, files) = persist.last_favorites().expect("the favorite save");
    let directory_name = dir
        .path()
        .file_name()
        .expect("the directory name")
        .to_string_lossy()
        .into_owned();
    assert_eq!(folders.len(), 1);
    assert_eq!(folders[0].0, directory_name);
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].0, "top.txt");
    assert!(files[0].1.ends_with("top.txt"));
    assert_eq!(persist.favorite_saves().len(), 2);
    assert!(
        persist.sessions().is_empty(),
        "a favorite add saves no session"
    );
}

#[test]
fn a_directory_favorite_add_saves_the_folder_list() {
    let dir = tempfile::tempdir().unwrap();
    let (persist, mut root) = recording_root(entered_state(&dir), true);
    root.state.focus = FocusId::Pane(PaneId(1));
    let index = focus_pane(&root.state)
        .expect("the tab holds a pane")
        .listing
        .entries
        .iter()
        .position(|entry| entry.name_lossy() == "sub")
        .expect("the folder holds the sub directory");
    focus_pane_mut(&mut root.state)
        .expect("the tab holds a pane")
        .cursor = index;
    assert!(root.run_command(bower_core::CommandId("file:favorite-add"), None));
    assert_last_favorite_save(&persist, &root);
    let (folders, files) = persist.last_favorites().expect("the favorite save");
    assert_eq!(folders.len(), 1);
    assert_eq!(folders[0].0, "sub");
    assert!(files.is_empty());
    assert_eq!(persist.favorite_saves().len(), 1);
    assert!(persist.sessions().is_empty());
}

#[test]
fn a_favorite_remove_no_answer_keeps_the_row() {
    let dir = tempfile::tempdir().unwrap();
    let (persist, mut root) = recording_root(two_places_state(&dir), true);
    root.state.sidebar.cursor = 1;
    let before = bower_core::sidebar::favorite_rows(&root.state.sidebar);
    let confirmed = bower_core::Answer::new("Remove favorite Work? [y/N]", "no");
    assert!(root.run_command(
        bower_core::CommandId("sidebar:favorite-remove"),
        Some(&confirmed),
    ));
    assert_eq!(
        bower_core::sidebar::favorite_rows(&root.state.sidebar),
        before
    );
    if let Some((folders, files)) = persist.last_favorites() {
        assert_eq!(folders, before);
        assert!(files.is_empty());
    }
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
#[test]
fn a_favorite_drop_saves_the_new_lists_once() {
    let dir = tempfile::tempdir().unwrap();
    let (persist, mut root) = recording_root(entered_state(&dir), true);
    root.state.sidebar.places = vec![bower_core::Place {
        name: "Work".to_string(),
        icon: bower_shared::IconId::new("dir"),
        at: Location::new_local("/work"),
        kind: bower_core::PlaceKind::Favorite,
    }];
    let top = focus_pane(&root.state)
        .expect("the tab holds a pane")
        .listing
        .entries
        .iter()
        .position(|entry| entry.name_lossy() == "top.txt")
        .expect("the folder holds top.txt");
    assert!(root.begin_pane_drag(
        PaneId(1),
        top,
        (10.0, 10.0),
        crate::drag_ui::DragMods::default()
    ));
    let start = Instant::now();
    assert!(root.drag_sidebar_heading(0, (30.0, 30.0), crate::drag_ui::DragMods::default(), start));
    assert!(root.drag_release((30.0, 30.0), crate::drag_ui::DragMods::default()));
    let saves = persist.favorite_saves();
    assert_eq!(saves.len(), 1, "the drop saves the favorites one time");
    let (folders, files) = saves[0].clone();
    assert_eq!(folders.len(), 1);
    assert_eq!(folders[0].0, "Work");
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].0, "top.txt");
    assert!(persist.sessions().is_empty());
}

#[test]
fn a_handled_ssh_add_and_server_remove_save_the_server_rows() {
    let dir = tempfile::tempdir().unwrap();
    let mut state = two_places_state(&dir);
    state.focus = FocusId::Sidebar;
    let favorite_before = bower_core::sidebar::favorite_rows(&state.sidebar);
    let (persist, mut root) = recording_root(state, true);
    root.dispatcher
        .registry
        .add(Box::new(TestRemoveServer))
        .unwrap();

    let answer = bower_core::Answer::new("SSH destination", "ada@box");
    assert!(root.run_command(CommandId("ssh:add"), Some(&answer)));
    assert_eq!(
        persist.server_saves(),
        vec![vec![ServerRow {
            destination: "ada@box".to_string(),
        }]]
    );
    assert_eq!(root.state.tabs[0].ssh_sessions.len(), 1);
    let live_session = *root.state.tabs[0]
        .ssh_sessions
        .keys()
        .next()
        .expect("the live session");
    assert_eq!(
        root.state.tabs[0]
            .ssh_sessions
            .get(&live_session)
            .expect("the live session")
            .destination,
        "ada@box"
    );

    root.state.sidebar.cursor = root
        .state
        .sidebar
        .places
        .iter()
        .position(|place| place.kind == PlaceKind::Server)
        .expect("the saved server row");
    assert!(root.run_command(CommandId("ssh:test-remove-server"), None));
    let saves = persist.server_saves();
    assert_eq!(saves.len(), 2);
    assert!(saves[1].is_empty(), "the removed row leaves the saved list");
    assert!(
        root.state
            .sidebar
            .places
            .iter()
            .all(|place| place.kind != PlaceKind::Server)
    );
    assert_eq!(
        root.state.tabs[0].ssh_sessions.len(),
        1,
        "the live connection stays"
    );
    assert!(root.state.tabs[0].ssh_sessions.contains_key(&live_session));
    assert_eq!(
        bower_core::sidebar::favorite_rows(&root.state.sidebar),
        favorite_before
    );
    assert!(
        persist.favorite_saves().is_empty(),
        "a server change saves no favorites"
    );
    assert!(persist.sessions().is_empty());
}

#[test]
fn a_saved_server_remove_keeps_a_remote_live_pane_and_its_favorite() {
    let dir = tempfile::tempdir().unwrap();
    let mut state = two_places_state(&dir);
    state.focus = FocusId::Sidebar;
    let remote = Location::from_parts(
        Scheme::Ssh {
            destination: "box".to_string(),
            session: SshSession(9),
        },
        PathBuf::from("/srv/data"),
    );
    let pane = state.tabs[0].panes.get_mut(&PaneId(1)).expect("the pane");
    pane.at = remote.clone();
    pane.listing = Listing::empty(remote.clone(), 0);
    state.tabs[0].ssh_sessions.insert(
        SshSession(9),
        SshSessionEntry {
            destination: "box".to_string(),
            state: SshState::Ready,
        },
    );
    state.sidebar.places.insert(
        1,
        bower_core::Place {
            name: "box".to_string(),
            icon: IconId::new("server"),
            at: Location::parse_stored("ssh://box/"),
            kind: PlaceKind::Server,
        },
    );
    state.sidebar.cursor = 1;
    let favorite_before = bower_core::sidebar::favorite_rows(&state.sidebar);
    let (persist, mut root) = recording_root(state, true);
    root.dispatcher
        .registry
        .add(Box::new(TestRemoveServer))
        .unwrap();
    assert!(root.run_command(CommandId("ssh:test-remove-server"), None));
    assert_eq!(persist.server_saves(), vec![Vec::<ServerRow>::new()]);
    assert_eq!(root.state.tabs[0].focused().expect("the pane").at, remote);
    assert_eq!(
        root.state.tabs[0]
            .ssh_sessions
            .get(&SshSession(9))
            .expect("the live session")
            .state,
        SshState::Ready
    );
    assert_eq!(
        bower_core::sidebar::favorite_rows(&root.state.sidebar),
        favorite_before
    );
    assert!(persist.favorite_saves().is_empty());
}

#[test]
fn a_local_navigation_saves_the_frecency_rows() {
    let dir = tempfile::tempdir().unwrap();
    let sub = dir.path().join("sub");
    let sub_text = sub.to_string_lossy().into_owned();
    let (persist, mut root) = recording_root(entered_state(&dir), true);
    assert!(
        persist.frecency_saves().is_empty(),
        "a fresh root saves no frecency row"
    );
    assert!(root.goto_path(&sub_text));
    let saves = persist.frecency_saves();
    assert_eq!(saves.len(), 1, "one navigation saves one row list");
    let visited = saves[0]
        .iter()
        .find(|row| row.path == sub)
        .expect("the visited directory");
    assert_eq!(visited.score, 1.0);
    assert!(visited.last_visit > 0);
    assert!(persist.sessions().is_empty());
}

#[test]
fn the_sidebar_persist_hook_records_the_order_and_collapse_state() {
    let persist = RecordingPersist::default();
    let data = bower_config::SidebarPersist {
        places: vec!["downloads".to_string(), "home".to_string()],
        devices: vec!["disk:/mnt/usb".to_string()],
        collapsed: vec!["remote".to_string()],
    };
    Persist::sidebar(&persist, &data);
    assert_eq!(persist.sidebar_saves(), vec![data]);
    assert!(persist.sessions().is_empty());
    assert!(persist.favorite_saves().is_empty());
    assert!(persist.server_saves().is_empty());
    assert!(persist.frecency_saves().is_empty());
}
