//! Command tests.

use super::*;

#[test]
fn root_mode_elevate_rejects_an_archive_pane() {
    let mut state = state();
    state
        .active_tab_mut()
        .expect("the active tab")
        .focused_mut()
        .expect("the focused pane")
        .at = Location::from_parts(
        Scheme::Archive {
            container: PathBuf::from("/tmp/a.zip"),
        },
        PathBuf::from("/"),
    );
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    let tasks = TaskEngine::new(1, Arc::clone(&storage));
    let outcome = run_command(&PaneElevate, &mut state, &storage, &tasks);
    assert!(matches!(outcome, Outcome::Rejected(ref reason) if reason.contains("root mode")));
}

#[test]
fn root_mode_elevate_rejects_a_remote_pane() {
    let mut state = state();
    state
        .active_tab_mut()
        .expect("the active tab")
        .focused_mut()
        .expect("the focused pane")
        .at = Location::from_parts(
        Scheme::Ssh {
            alias: "host".to_string(),
        },
        PathBuf::from("/srv"),
    );
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    let tasks = TaskEngine::new(1, Arc::clone(&storage));
    let outcome = run_command(&PaneElevate, &mut state, &storage, &tasks);
    assert!(matches!(outcome, Outcome::Rejected(ref reason) if reason.contains("root mode")));
}

#[test]
fn root_mode_refuses_a_shell_terminal_and_execute() {
    let mut state = root_mode_state(&["a.bin"]);
    let storage: Arc<dyn Storage> = Arc::new(DeniedStorage::new());
    let tasks = TaskEngine::new(1, Arc::clone(&storage));
    let commands: [&dyn Command; 3] = [&AppShell, &AppTerminal, &FileExecute];
    for command in commands {
        let outcome = run_command(command, &mut state, &storage, &tasks);
        assert!(
            matches!(outcome, Outcome::Rejected(ref reason) if reason.contains("root mode")),
            "{}",
            command.id()
        );
        assert!(state.open_request.is_none());
    }
}

#[test]
fn root_mode_refuses_a_checksum_of_an_unreadable_entry() {
    let mut state = root_mode_state(&["secret.txt"]);
    let storage: Arc<dyn Storage> = Arc::new(DeniedStorage::new());
    let tasks = TaskEngine::new(1, Arc::clone(&storage));
    let outcome = run_command(&FileChecksum, &mut state, &storage, &tasks);
    assert!(matches!(outcome, Outcome::Rejected(ref reason) if reason.contains("root mode")));
    assert!(state.checksums.is_empty());
    assert!(tasks.snapshot().is_empty());
}

#[test]
fn root_mode_refuses_a_folder_size_of_an_unreadable_entry() {
    let mut state = root_mode_state(&["secret"]);
    let storage: Arc<dyn Storage> = Arc::new(DeniedStorage::new());
    let tasks = TaskEngine::new(1, Arc::clone(&storage));
    let outcome = run_command(&FileFolderSize, &mut state, &storage, &tasks);
    assert!(matches!(outcome, Outcome::Rejected(ref reason) if reason.contains("root mode")));
    assert!(state.dir_sizes.is_empty());
    assert!(tasks.snapshot().is_empty());
}
