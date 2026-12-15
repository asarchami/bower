//! Command tests.

use super::*;

#[test]
fn metadata_25_mark_properties_view() {
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    let tasks = TaskEngine::new(1, Arc::clone(&storage));
    let mut state = state();
    for index in 0..25 {
        state
            .marks
            .insert(Location::new_local(format!("/tmp/item-{index:02}.txt")));
    }
    assert_eq!(
        run_command(&FileProperties, &mut state, &storage, &tasks),
        Outcome::Handled
    );
    assert!(state.properties_open);
    assert_eq!(state.properties.len(), 20);
    assert_eq!(state.properties_rest, 5);
    assert_eq!(
        state.properties.first(),
        Some(&Location::new_local("/tmp/item-00.txt"))
    );
}

#[test]
fn metadata_checksum_plan_from_two_marks() {
    let dir = tempfile::tempdir().expect("the test directory");
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    let tasks = TaskEngine::new(1, Arc::clone(&storage));
    let first = write_file(&*storage, dir.path(), "a.txt", 0);
    storage.write(&first, b"abc").expect("write the first file");
    let second = write_file(&*storage, dir.path(), "b.txt", 0);
    let mut state = local_state(dir.path(), &storage);
    state.marks.insert(second.clone());
    state.marks.insert(first.clone());
    assert_eq!(
        run_command(&FileChecksum, &mut state, &storage, &tasks),
        Outcome::Handled
    );
    let views = tasks.snapshot();
    assert_eq!(views.len(), 1);
    assert_eq!(views[0].kind, PlanKind::Checksum);
    assert_eq!(state.checksums.len(), 2);
    let view = tasks
        .wait(views[0].id, TIMEOUT)
        .expect("the checksum task ends");
    assert_eq!(view.state, TaskState::Done);
    state.sync_task_results(&tasks);
    assert_eq!(state.checksums[0].at, first);
    assert_eq!(state.checksums[0].digest, ABC_DIGEST);
    assert_eq!(state.checksums[1].at, second);
    assert_eq!(state.checksums[1].digest, EMPTY_DIGEST);
}

#[test]
fn metadata_folder_size_plan() {
    let dir = tempfile::tempdir().expect("the test directory");
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    let tasks = TaskEngine::new(1, Arc::clone(&storage));
    let target = Location::new_local(dir.path().join("tree"));
    storage.create_dir(&target).expect("make the tree");
    storage
        .write(&target.join("a.bin"), &[1u8; 4])
        .expect("write the first file");
    let nested = target.join("sub");
    storage.create_dir(&nested).expect("make the subtree");
    storage
        .write(&nested.join("b.bin"), &[2u8; 6])
        .expect("write the second file");
    let mut state = local_state(dir.path(), &storage);
    state.marks.insert(target.clone());
    assert_eq!(
        run_command(&FileFolderSize, &mut state, &storage, &tasks),
        Outcome::Handled
    );
    let views = tasks.snapshot();
    assert_eq!(views.len(), 1);
    assert_eq!(views[0].kind, PlanKind::FolderSize);
    let view = tasks
        .wait(views[0].id, TIMEOUT)
        .expect("the size task ends");
    assert_eq!(view.state, TaskState::Done);
    state.sync_task_results(&tasks);
    assert_eq!(state.dir_sizes.get(&target), Some(&10));
}

#[test]
fn metadata_symlink_directory_target_enters() {
    let dir = tempfile::tempdir().expect("the test directory");
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    let tasks = TaskEngine::new(1, Arc::clone(&storage));
    let real = Location::new_local(dir.path().join("real"));
    storage.create_dir(&real).expect("make the real folder");
    let link = Location::new_local(dir.path().join("link"));
    storage.symlink(&real, &link).expect("make the link");
    let mut state = local_state(dir.path(), &storage);
    put_cursor_on(&mut state, "link");
    assert_eq!(
        run_command(&PaneFollowLink, &mut state, &storage, &tasks),
        Outcome::Handled
    );
    let pane = state
        .active_tab()
        .expect("the tab")
        .focused()
        .expect("the pane");
    assert_eq!(pane.at, real);
}

#[test]
fn metadata_symlink_file_target_opens_the_parent_with_the_cursor() {
    let dir = tempfile::tempdir().expect("the test directory");
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    let tasks = TaskEngine::new(1, Arc::clone(&storage));
    let real = write_file(&*storage, dir.path(), "real.txt", 3);
    let sub = Location::new_local(dir.path().join("sub"));
    storage.create_dir(&sub).expect("make the sub folder");
    let link = sub.join("link.txt");
    storage.symlink(&real, &link).expect("make the link");
    let mut state = local_state(&sub.path, &storage);
    put_cursor_on(&mut state, "link.txt");
    assert_eq!(
        run_command(&PaneFollowLink, &mut state, &storage, &tasks),
        Outcome::Handled
    );
    let pane = state
        .active_tab()
        .expect("the tab")
        .focused()
        .expect("the pane");
    assert_eq!(pane.at, Location::new_local(dir.path()));
    assert_eq!(
        pane.current().map(|entry| entry.name_lossy().into_owned()),
        Some("real.txt".to_string())
    );
}

#[test]
fn metadata_symlink_broken_link_is_rejected() {
    let dir = tempfile::tempdir().expect("the test directory");
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    let tasks = TaskEngine::new(1, Arc::clone(&storage));
    let missing = Location::new_local(dir.path().join("missing.txt"));
    let link = Location::new_local(dir.path().join("broken"));
    storage.symlink(&missing, &link).expect("make the link");
    let mut state = local_state(dir.path(), &storage);
    put_cursor_on(&mut state, "broken");
    let outcome = run_command(&PaneFollowLink, &mut state, &storage, &tasks);
    let Outcome::Rejected(reason) = outcome else {
        panic!("the broken link gives no rejection");
    };
    assert!(reason.contains("target"), "{reason}");
    let pane = state
        .active_tab()
        .expect("the tab")
        .focused()
        .expect("the pane");
    assert_eq!(pane.at, Location::new_local(dir.path()));
}

#[test]
fn metadata_execute_refusal_without_execute_bit() {
    let dir = tempfile::tempdir().expect("the test directory");
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    let tasks = TaskEngine::new(1, Arc::clone(&storage));
    let at = write_file(&*storage, dir.path(), "script.sh", 3);
    storage.set_perms(&at, 0o644).expect("the file mode");
    let mut state = local_state(dir.path(), &storage);
    put_cursor_on(&mut state, "script.sh");
    let outcome = run_command(&FileExecute, &mut state, &storage, &tasks);
    let Outcome::Rejected(reason) = outcome else {
        panic!("the execute gives no rejection");
    };
    assert!(reason.contains("execute bit"), "{reason}");
    assert!(state.open_request.is_none());
    assert!(tasks.snapshot().is_empty());
}

#[test]
fn metadata_execute_asks_for_a_confirm_then_sets_the_request() {
    let dir = tempfile::tempdir().expect("the test directory");
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    let tasks = TaskEngine::new(1, Arc::clone(&storage));
    let at = write_file(&*storage, dir.path(), "script.sh", 3);
    storage.set_perms(&at, 0o755).expect("the file mode");
    let mut state = local_state(dir.path(), &storage);
    put_cursor_on(&mut state, "script.sh");
    assert_eq!(
        run_command(&FileExecute, &mut state, &storage, &tasks),
        Outcome::NeedsInput(InputSpec::confirm("Execute this file? [Y/n]", true))
    );
    assert!(state.open_request.is_none());
    assert_eq!(
        run_answered_on(
            &FileExecute,
            &mut state,
            &storage,
            &tasks,
            "Execute this file? [Y/n]",
            "yes"
        ),
        Outcome::Handled
    );
    let request = state.open_request.as_ref().expect("the execute request");
    assert_eq!(request.program, at.path.to_string_lossy());
}

#[test]
fn metadata_copy_path_and_uri_write_lines() {
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    let tasks = TaskEngine::new(1, Arc::clone(&storage));
    let mut state = state();
    state.marks.insert(Location::new_local("/tmp/a file.txt"));
    state.marks.insert(Location::new_local("/tmp/b.txt"));
    let clipboard = StubClipboard::default();
    let (outcome, _) = run_clipboard(
        |cx, clip| copy_paths(cx, clip),
        &mut state,
        &storage,
        &tasks,
        &clipboard,
    );
    assert_eq!(outcome, Outcome::Handled);
    assert_eq!(
        clipboard.written(),
        vec!["'/tmp/a file.txt'\n/tmp/b.txt\n".to_string()]
    );
    let clipboard = StubClipboard::default();
    let (outcome, _) = run_clipboard(
        |cx, clip| copy_names(cx, clip),
        &mut state,
        &storage,
        &tasks,
        &clipboard,
    );
    assert_eq!(outcome, Outcome::Handled);
    assert_eq!(clipboard.written(), vec!["a file.txt\nb.txt\n".to_string()]);
}

#[test]
fn metadata_commands_hold_chords_and_palette_rows() {
    let commands = metadata_commands();
    assert_eq!(commands.len(), 13);
    let rows = crate::rows();
    for command in &commands {
        let id = command.id().as_str();
        let row = rows
            .iter()
            .find(|row| row.id == id)
            .unwrap_or_else(|| panic!("the catalog holds no row for {id}"));
        assert_eq!(row.title, command.title(), "{id}");
        assert_eq!(row.group, command.group(), "{id}");
        assert_eq!(row.chords, command.default_keys(), "{id}");
        assert!(!command.default_keys().is_empty(), "{id}");
        assert!(command.in_palette(), "{id}");
        assert!(
            command.available(&crate::command::PaletteContext::local()),
            "{id}"
        );
    }
}
