//! Command tests.

use super::*;

#[test]
fn the_create_and_opener_commands_hold_their_ids_and_groups() {
    let commands = create_commands();
    let rows = [
        ("file:create-dir", "New directory"),
        ("file:create-file", "New file"),
        ("file:create-symlink", "New symlink"),
        ("file:create-hardlink", "New hard link"),
        ("file:open-with", "Open with"),
    ];
    assert_eq!(commands.len(), rows.len());
    for (command, (id, title)) in commands.iter().zip(rows) {
        assert_eq!(command.id().as_str(), id);
        assert_eq!(command.title(), title);
        assert_eq!(command.group(), Group::File);
        assert!(command.default_keys().is_empty());
    }
    assert_eq!(file_commands().len(), 12);
}

#[test]
fn each_create_command_asks_for_a_name() {
    let dir = tempfile::tempdir().expect("the pane directory");
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    let tasks = TaskEngine::new(1, Arc::clone(&storage));
    let mut state = pane_state(dir.path(), &[]);
    let commands: Vec<Box<dyn Command>> = vec![
        Box::new(FileCreateDir),
        Box::new(FileCreateFile),
        Box::new(FileCreateSymlink),
        Box::new(FileCreateHardlink),
    ];
    let prompts = [
        "New directory name",
        "New file name",
        "New symlink name",
        "New hard link name",
    ];
    for (command, prompt) in commands.iter().zip(prompts) {
        assert_eq!(
            run_command(&**command, &mut state, &storage, &tasks),
            Outcome::NeedsInput(InputSpec::with_initial(prompt, ""))
        );
    }
    assert_eq!(
        run_command(&FileOpenWith, &mut state, &storage, &tasks),
        Outcome::NeedsInput(InputSpec::with_initial("Open with", ""))
    );
    assert!(tasks.snapshot().is_empty());
}

#[test]
fn a_create_file_runs_with_the_answered_name() {
    let dir = tempfile::tempdir().expect("the pane directory");
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    let tasks = TaskEngine::new(1, Arc::clone(&storage));
    let mut state = pane_state(dir.path(), &[]);
    assert_eq!(
        run_answered(
            &FileCreateFile,
            &mut state,
            &tasks,
            "New file name",
            "new.txt"
        ),
        Outcome::Handled
    );
    assert!(dir.path().join("new.txt").is_file());
}

#[test]
fn a_create_appends_one_record_and_undo_removes_the_entry() {
    let dir = tempfile::tempdir().expect("the pane directory");
    let home = tempfile::tempdir().expect("the state home");
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    let tasks = engine_with_journal(&storage, home.path());
    let mut state = pane_state(dir.path(), &[]);
    assert_eq!(
        run_answered_on(
            &FileCreateFile,
            &mut state,
            &storage,
            &tasks,
            "New file name",
            "new.txt"
        ),
        Outcome::Handled
    );
    let at = Location::new_local(dir.path().join("new.txt"));
    assert!(storage.stat(&at).is_ok());
    let records = tasks.journal_records().expect("the journal records");
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].kind, JournalKind::Create);
    assert_eq!(records[0].items.len(), 1);
    assert_eq!(
        crate::undo::location_of(&records[0].items[0].from),
        Some(at.clone())
    );
    assert_eq!(records[0].items[0].to, None);

    assert_eq!(
        run_command(&FileUndo, &mut state, &storage, &tasks),
        Outcome::Handled
    );
    let id = tasks.snapshot()[0].id;
    let view = tasks.wait(id, TIMEOUT).expect("the undo task ends");
    assert_eq!(view.state, TaskState::Done);
    assert!(
        storage.stat(&at).is_err(),
        "the undo removed the created entry"
    );
    let records = tasks.journal_records().expect("the journal records");
    assert_eq!(records[0].state, JournalState::Undone);
}

#[test]
fn apply_create_makes_a_directory_a_file_a_symlink_and_a_hard_link() {
    let dir = tempfile::tempdir().expect("the pane directory");
    let storage = Local::new();
    let at = Location::new_local(dir.path());
    let source = write_file(&storage, dir.path(), "source.txt", 3);

    let made = apply_create(&storage, CreateKind::Dir, &at, "new-dir", None)
        .expect("the directory is made");
    assert!(storage.stat(&made).is_ok());

    let made =
        apply_create(&storage, CreateKind::File, &at, "new.txt", None).expect("the file is made");
    assert!(storage.stat(&made).is_ok());

    let link = apply_create(
        &storage,
        CreateKind::Symlink,
        &at,
        "soft.txt",
        Some(&source),
    )
    .expect("the symlink is made");
    let entry = storage.stat(&link).expect("the symlink exists");
    assert!(entry.link_to.is_some());

    let link = apply_create(
        &storage,
        CreateKind::HardLink,
        &at,
        "hard.txt",
        Some(&source),
    )
    .expect("the hard link is made");
    assert!(storage.stat(&link).is_ok());
    assert_eq!(storage.stat(&source).expect("the source exists").size, 3);
}

#[test]
fn a_link_create_without_a_source_entry_is_rejected() {
    let dir = tempfile::tempdir().expect("the pane directory");
    let storage = Local::new();
    let at = Location::new_local(dir.path());
    for kind in [CreateKind::Symlink, CreateKind::HardLink] {
        let error = apply_create(&storage, kind, &at, "link", None)
            .expect_err("the call rejects a link without a source");
        assert_eq!(error.kind, ErrorKind::Conflict);
    }
}

#[test]
fn the_opener_action_takes_a_mime_rule_over_a_suffix_rule() {
    let rules = bower_config::config::Opener::default().rules;
    let at = Location::new_local("/tmp");
    let file = Entry::file("a.rs");
    assert_eq!(
        opener_action(&rules, &file, &at, None),
        Some(OpenAction::Run("code /tmp/a.rs".to_string()))
    );
    assert_eq!(
        opener_action(&rules, &file, &at, Some("inode/directory")),
        Some(OpenAction::SelfOpen)
    );
    assert_eq!(opener_action(&[], &file, &at, None), None);
}
