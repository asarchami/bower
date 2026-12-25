//! Command tests.

use super::*;

/// Assert that one pane changed to `dir` with `name` at the cursor.
fn assert_focus(run: &TestRun, dir: &std::path::Path, name: &str) {
    let pane = active_pane(&run.state);
    assert_eq!(pane.at, Location::new_local(dir));
    assert_eq!(
        pane.current().map(|entry| entry.name_lossy().into_owned()),
        Some(name.to_string())
    );
}

#[test]
fn metadata_25_mark_properties_view() {
    let mut run = TestRun::new(state());
    for index in 0..25 {
        run.state
            .marks
            .insert(Location::new_local(format!("/tmp/item-{index:02}.txt")));
    }
    assert_eq!(run.run(&FileProperties), Outcome::Handled);
    assert!(run.state.properties_open);
    assert_eq!(run.state.properties.len(), 20);
    assert_eq!(run.state.properties_rest, 5);
    assert_eq!(
        run.state.properties.first(),
        Some(&Location::new_local("/tmp/item-00.txt"))
    );
}

#[test]
fn metadata_checksum_plan_from_two_marks() {
    let dir = tempfile::tempdir().expect("the test directory");
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    let first = write_file(&*storage, dir.path(), "a.txt", 0);
    storage.write(&first, b"abc").expect("write the first file");
    let second = write_file(&*storage, dir.path(), "b.txt", 0);
    let mut run = local_run(dir.path(), storage);
    run.state.marks.insert(second.clone());
    run.state.marks.insert(first.clone());
    assert_eq!(run.run(&FileChecksum), Outcome::Handled);
    let views = run.tasks.snapshot();
    assert_eq!(views.len(), 1);
    assert_eq!(views[0].kind, PlanKind::Checksum);
    assert_eq!(run.state.checksums.len(), 2);
    let view = run
        .tasks
        .wait(views[0].id, TIMEOUT)
        .expect("the checksum task ends");
    assert_eq!(view.state, TaskState::Done);
    run.state.sync_task_results(&run.tasks);
    assert_eq!(run.state.checksums[0].at, first);
    assert_eq!(run.state.checksums[0].digest, ABC_DIGEST);
    assert_eq!(run.state.checksums[1].at, second);
    assert_eq!(run.state.checksums[1].digest, EMPTY_DIGEST);
}

#[test]
fn metadata_folder_size_plan() {
    let dir = tempfile::tempdir().expect("the test directory");
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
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
    let mut run = local_run(dir.path(), storage);
    run.state.marks.insert(target.clone());
    assert_eq!(run.run(&FileFolderSize), Outcome::Handled);
    let views = run.tasks.snapshot();
    assert_eq!(views.len(), 1);
    assert_eq!(views[0].kind, PlanKind::FolderSize);
    let view = run
        .tasks
        .wait(views[0].id, TIMEOUT)
        .expect("the size task ends");
    assert_eq!(view.state, TaskState::Done);
    run.state.sync_task_results(&run.tasks);
    assert_eq!(run.state.dir_sizes.get(&target), Some(&10));
}

#[test]
fn metadata_symlink_directory_target_enters() {
    let dir = tempfile::tempdir().expect("the test directory");
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    let real = Location::new_local(dir.path().join("real"));
    storage.create_dir(&real).expect("make the real folder");
    let link = Location::new_local(dir.path().join("link"));
    storage.symlink(&real, &link).expect("make the link");
    let mut run = cursor_run(dir.path(), storage, "link");
    assert_eq!(run.run(&PaneFollowLink), Outcome::Handled);
    let pane = active_pane(&run.state);
    assert_eq!(pane.at, real);
}

#[test]
fn metadata_symlink_file_target_opens_the_parent_with_the_cursor() {
    let dir = tempfile::tempdir().expect("the test directory");
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    let real = write_file(&*storage, dir.path(), "real.txt", 3);
    let sub = Location::new_local(dir.path().join("sub"));
    storage.create_dir(&sub).expect("make the sub folder");
    let link = sub.join("link.txt");
    storage.symlink(&real, &link).expect("make the link");
    let mut run = cursor_run(&sub.path, storage, "link.txt");
    assert_eq!(run.run(&PaneFollowLink), Outcome::Handled);
    assert_focus(&run, dir.path(), "real.txt");
}

#[test]
fn metadata_relative_symlink_directory_target_enters() {
    let dir = tempfile::tempdir().expect("the test directory");
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    let real = Location::new_local(dir.path().join("real"));
    storage.create_dir(&real).expect("make the real folder");
    let link = Location::new_local(dir.path().join("link"));
    let relative = Location::from_parts(Scheme::Local, PathBuf::from("real"));
    storage.symlink(&relative, &link).expect("make the link");
    let mut run = cursor_run(dir.path(), storage, "link");
    assert_eq!(run.run(&PaneFollowLink), Outcome::Handled);
    let pane = active_pane(&run.state);
    assert_eq!(pane.at, real);
}

#[test]
fn metadata_relative_symlink_file_target_opens_the_parent_with_the_cursor() {
    let dir = tempfile::tempdir().expect("the test directory");
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    write_file(&*storage, dir.path(), "real.txt", 3);
    let sub = Location::new_local(dir.path().join("sub"));
    storage.create_dir(&sub).expect("make the sub folder");
    let link = sub.join("link.txt");
    let relative = Location::from_parts(Scheme::Local, PathBuf::from("../real.txt"));
    storage.symlink(&relative, &link).expect("make the link");
    let mut run = cursor_run(&sub.path, storage, "link.txt");
    assert_eq!(run.run(&PaneFollowLink), Outcome::Handled);
    assert_focus(&run, dir.path(), "real.txt");
}

#[test]
fn metadata_symlink_broken_link_is_rejected() {
    let dir = tempfile::tempdir().expect("the test directory");
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    let missing = Location::new_local(dir.path().join("missing.txt"));
    let link = Location::new_local(dir.path().join("broken"));
    storage.symlink(&missing, &link).expect("make the link");
    let mut run = cursor_run(dir.path(), storage, "broken");
    let outcome = run.run(&PaneFollowLink);
    let Outcome::Rejected(reason) = outcome else {
        panic!("the broken link gives no rejection");
    };
    assert!(reason.contains("target"), "{reason}");
    let pane = active_pane(&run.state);
    assert_eq!(pane.at, Location::new_local(dir.path()));
}

#[test]
fn metadata_execute_refusal_without_execute_bit() {
    let dir = tempfile::tempdir().expect("the test directory");
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    let at = write_file(&*storage, dir.path(), "script.sh", 3);
    storage.set_perms(&at, 0o644).expect("the file mode");
    let mut run = cursor_run(dir.path(), storage, "script.sh");
    let outcome = run.run(&FileExecute);
    let Outcome::Rejected(reason) = outcome else {
        panic!("the execute gives no rejection");
    };
    assert!(reason.contains("execute bit"), "{reason}");
    assert!(run.state.open_request.is_none());
    assert!(run.tasks.snapshot().is_empty());
}

#[test]
fn metadata_execute_asks_for_a_confirm_then_sets_the_request() {
    let dir = tempfile::tempdir().expect("the test directory");
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    let at = write_file(&*storage, dir.path(), "script.sh", 3);
    storage.set_perms(&at, 0o755).expect("the file mode");
    let mut run = cursor_run(dir.path(), storage, "script.sh");
    assert_eq!(
        run.run(&FileExecute),
        Outcome::NeedsInput(InputSpec::confirm("Execute this file? [Y/n]", true))
    );
    assert!(run.state.open_request.is_none());
    assert_eq!(
        run.with_answer(&FileExecute, "Execute this file? [Y/n]", "yes"),
        Outcome::Handled
    );
    let request = run
        .state
        .open_request
        .as_ref()
        .expect("the execute request");
    assert_eq!(request.program, at.path.to_string_lossy());
}

#[test]
fn metadata_copy_path_and_uri_write_lines() {
    let mut run = TestRun::new(state());
    run.state
        .marks
        .insert(Location::new_local("/tmp/a file.txt"));
    run.state.marks.insert(Location::new_local("/tmp/b.txt"));
    let clipboard = StubClipboard::default();
    let (outcome, _) = run.with_clipboard(&clipboard, |cx, clip| copy_paths(cx, clip));
    assert_eq!(outcome, Outcome::Handled);
    assert_eq!(
        clipboard.written(),
        vec!["'/tmp/a file.txt'\n/tmp/b.txt\n".to_string()]
    );
    let clipboard = StubClipboard::default();
    let (outcome, _) = run.with_clipboard(&clipboard, |cx, clip| copy_names(cx, clip));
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
