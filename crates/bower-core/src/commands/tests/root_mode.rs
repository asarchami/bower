//! Command tests.

use super::*;

#[test]
fn root_mode_elevate_rejects_when_elevation_is_disabled() {
    let mut run = TestRun::new(state());
    run.state.config.elevation_enabled = false;
    assert_eq!(
        run.run(&PaneElevate),
        Outcome::rejected("elevation is disabled in config.toml")
    );
    assert!(!pane_of(&run.state).root);
    assert!(run.tasks.snapshot().is_empty());
}

#[test]
fn root_mode_metadata_rejects_when_elevation_is_disabled() {
    let storage: Arc<dyn Storage> = Arc::new(DeniedStorage::new());
    let mut run = TestRun::with_storage(root_mode_state(&["a.txt"]), storage);
    run.state.config.elevation_enabled = false;
    assert_eq!(
        run.with_answer(&FileChmod, "Mode", "755"),
        Outcome::rejected("elevation is disabled in config.toml")
    );
    assert!(run.tasks.snapshot().is_empty());
}

#[test]
fn root_mode_undo_rejects_an_elevated_record_when_elevation_is_disabled() {
    let dir = tempfile::tempdir().expect("the pane directory");
    let home = tempfile::tempdir().expect("the state home");
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    let at = write_file(&*storage, dir.path(), "a.txt", 3);
    let mut run = TestRun::with_journal(empty_state(dir.path()), storage, home.path());
    run.tasks
        .with_journal(|journal| {
            journal.append(NewRecord {
                kind: JournalKind::Trash,
                state: JournalState::Done,
                elevated: true,
                partial: false,
                items: vec![wire_item(&at, None, 3, 0)],
            })
        })
        .expect("the engine holds a journal")
        .expect("the record");
    run.state.config.elevation_enabled = false;
    assert_eq!(
        run.run(&FileUndo),
        Outcome::rejected("elevation is disabled in config.toml")
    );
    assert!(run.tasks.snapshot().is_empty());
}

#[test]
fn root_mode_elevate_rejects_an_archive_pane() {
    let mut run = TestRun::new(state());
    set_focused_at(&mut run.state, archive_root("/tmp/a.zip"));
    let outcome = run.run(&PaneElevate);
    assert!(matches!(outcome, Outcome::Rejected(ref reason) if reason.contains("root mode")));
}

#[test]
fn root_mode_elevate_rejects_a_remote_pane() {
    let mut run = TestRun::new(state());
    set_focused_at(
        &mut run.state,
        Location::from_parts(
            Scheme::Ssh {
                destination: "host".to_string(),
                session: bower_shared::UNBOUND,
            },
            PathBuf::from("/srv"),
        ),
    );
    let outcome = run.run(&PaneElevate);
    assert!(matches!(outcome, Outcome::Rejected(ref reason) if reason.contains("root mode")));
}

#[test]
fn root_mode_refuses_a_shell_terminal_and_execute() {
    let storage: Arc<dyn Storage> = Arc::new(DeniedStorage::new());
    let mut run = TestRun::with_storage(root_mode_state(&["a.bin"]), storage);
    let commands: [&dyn Command; 3] = [&AppShell, &AppTerminal, &FileExecute];
    for command in commands {
        let outcome = run.run(command);
        assert!(
            matches!(outcome, Outcome::Rejected(ref reason) if reason.contains("root mode")),
            "{}",
            command.id()
        );
        assert!(run.state.open_request.is_none());
    }
}

#[test]
fn root_mode_refuses_a_checksum_of_an_unreadable_entry() {
    let storage: Arc<dyn Storage> = Arc::new(DeniedStorage::new());
    let mut run = TestRun::with_storage(root_mode_state(&["secret.txt"]), storage);
    let outcome = run.run(&FileChecksum);
    assert!(matches!(outcome, Outcome::Rejected(ref reason) if reason.contains("root mode")));
    assert!(run.state.checksums.is_empty());
    assert!(run.tasks.snapshot().is_empty());
}

#[test]
fn root_mode_refuses_a_folder_size_of_an_unreadable_entry() {
    let storage: Arc<dyn Storage> = Arc::new(DeniedStorage::new());
    let mut run = TestRun::with_storage(root_mode_state(&["secret"]), storage);
    let outcome = run.run(&FileFolderSize);
    assert!(matches!(outcome, Outcome::Rejected(ref reason) if reason.contains("root mode")));
    assert!(run.state.dir_sizes.is_empty());
    assert!(run.tasks.snapshot().is_empty());
}
