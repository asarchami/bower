//! Command tests.

use super::*;

#[test]
fn the_file_commands_hold_their_ids_and_groups() {
    let commands = file_commands();
    let rows = [
        ("file:yank", "Yank"),
        ("file:cut", "Cut"),
        ("file:paste", "Paste"),
        ("clipboard:clear", "Clear the clipboard"),
        ("file:duplicate", "Duplicate"),
        ("file:trash", "Move to trash"),
        ("file:rename", "Rename"),
        ("paste:copy", "Copy to the other pane"),
        ("paste:move", "Move to the other pane"),
        ("file:undo", "Undo"),
        ("file:redo", "Redo"),
        ("undo:history", "Undo history"),
    ];
    assert_eq!(commands.len(), rows.len());
    for (command, (id, title)) in commands.iter().zip(rows) {
        assert_eq!(command.id().as_str(), id);
        assert_eq!(command.title(), title);
        assert_eq!(command.group(), Group::File);
        assert!(!command.default_keys().is_empty());
    }
}

#[test]
fn a_yank_fills_the_register_from_the_cursor_entry() {
    let dir = tempfile::tempdir().expect("the pane directory");
    let mut run = TestRun::new(pane_state(dir.path(), &["a.txt", "b.txt"]));
    let clipboard = StubClipboard::default();
    let source = Location::new_local(dir.path().join("a.txt"));

    let (outcome, _) = run.with_clipboard(&clipboard, |cx, clip| fill_register(cx, false, clip));
    assert_eq!(outcome, Outcome::Handled);
    assert_eq!(run.state.register.items, vec![source.clone()]);
    assert!(!run.state.register.cut);
    assert_eq!(clipboard.written(), vec![uri_list(&[source])]);
}

#[test]
fn a_two_mark_yank_and_paste_build_two_items_and_keep_the_marks() {
    let sources = tempfile::tempdir().expect("the source directory");
    let target = tempfile::tempdir().expect("the target directory");
    let record = Arc::new(RecordStorage::new());
    let storage: Arc<dyn Storage> = record.clone();
    let (state, first, second) = marked_state(sources.path(), target.path(), &storage);
    let mut run = TestRun::with_storage(state, storage);
    let (clipboard, outcome) = yank_two(&mut run, false);
    assert_eq!(outcome, Outcome::Handled);
    assert_eq!(
        run.state.register.items,
        vec![first.clone(), second.clone()]
    );
    assert_eq!(clipboard.written(), vec![uri_list(&[first, second])]);

    let (outcome, _) = run.with_clipboard(&clipboard, |cx, clip| paste(cx, clip));
    assert_eq!(outcome, Outcome::Handled);
    let views = run.tasks.snapshot();
    assert_eq!(views.len(), 1);
    assert_eq!(views[0].kind, PlanKind::Copy);
    let view = run
        .tasks
        .wait(views[0].id, TIMEOUT)
        .expect("the copy task ends");
    assert_eq!(view.state, TaskState::Done);
    assert_eq!(view.total, Some(8));
    assert!(
        run.storage
            .stat(&Location::new_local(target.path().join("a.txt")))
            .is_ok()
    );
    assert!(
        run.storage
            .stat(&Location::new_local(target.path().join("b.txt")))
            .is_ok()
    );
    let copies = record.copies();
    assert_eq!(copies.len(), 2);
    assert_eq!(
        copies[0].1,
        Location::new_local(target.path().join("a.txt"))
    );
    assert_eq!(run.state.marks.len(), 2);
    assert_eq!(run.state.register.items.len(), 2);
}

#[test]
fn a_two_mark_trash_builds_two_items_and_removes_the_marks() {
    let sources = tempfile::tempdir().expect("the source directory");
    let target = tempfile::tempdir().expect("the target directory");
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    let mut state = pane_state(target.path(), &["a.txt", "b.txt"]);
    state
        .marks
        .insert(write_file(&*storage, sources.path(), "a.txt", 3));
    state
        .marks
        .insert(write_file(&*storage, sources.path(), "b.txt", 5));
    let mut run = TestRun::with_storage(state, storage);
    assert_eq!(
        run.with_answer(&FileTrash, "Move 2 items to the trash? [y/N]", "yes"),
        Outcome::Handled
    );
    assert!(run.state.marks.is_empty());
    let id = run.tasks.snapshot()[0].id;
    let view = run.tasks.wait(id, TIMEOUT).expect("the trash task ends");
    assert_eq!(view.total, Some(8));
}

#[test]
fn a_rename_asks_for_a_new_name_and_moves_the_entry() {
    let dir = tempfile::tempdir().expect("the directory");
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    let file = write_file(&*storage, dir.path(), "old.txt", 3);
    let state = pane_state(dir.path(), &["old.txt"]);
    let mut run = TestRun::with_storage(state, storage);
    let prompt = "Rename old.txt to:";
    assert_eq!(
        run.run(&FileRename),
        Outcome::NeedsInput(InputSpec::with_initial(prompt, "old.txt"))
    );
    assert_eq!(
        run.with_answer(&FileRename, prompt, "new.txt"),
        Outcome::Handled
    );
    let views = run.tasks.snapshot();
    assert_eq!(views.len(), 1);
    let view = run
        .tasks
        .wait(views[0].id, TIMEOUT)
        .expect("the rename ends");
    assert_eq!(view.state, TaskState::Done);
    let moved = Location::new_local(dir.path().join("new.txt"));
    assert!(run.storage.stat(&moved).is_ok(), "the new name exists");
    assert!(run.storage.stat(&file).is_err(), "the old name left");
    assert_eq!(
        run.with_answer(&FileRename, prompt, "bad/name"),
        Outcome::Rejected("the new name must be one path part".to_string())
    );
}

#[test]
fn a_multi_rename_asks_once_and_numbers_the_names() {
    let dir = tempfile::tempdir().expect("the directory");
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    let first = write_file(&*storage, dir.path(), "a.txt", 1);
    let second = write_file(&*storage, dir.path(), "b.txt", 2);
    let mut state = pane_state(dir.path(), &["a.txt", "b.txt"]);
    state.marks.insert(first.clone());
    state.marks.insert(second.clone());
    let mut run = TestRun::with_storage(state, storage);
    let prompt = "Rename 2 items to:";
    assert_eq!(
        run.run(&FileRename),
        Outcome::NeedsInput(InputSpec::with_initial(prompt, "a.txt"))
    );
    assert_eq!(
        run.with_answer(&FileRename, prompt, "note.txt"),
        Outcome::Handled
    );
    let views = run.tasks.snapshot();
    assert_eq!(views.len(), 1);
    let view = run
        .tasks
        .wait(views[0].id, TIMEOUT)
        .expect("the rename ends");
    assert_eq!(view.state, TaskState::Done);
    assert!(
        run.storage
            .stat(&Location::new_local(dir.path().join("note (1).txt")))
            .is_ok()
    );
    assert!(
        run.storage
            .stat(&Location::new_local(dir.path().join("note (2).txt")))
            .is_ok()
    );
    assert!(run.storage.stat(&first).is_err());
    assert!(run.storage.stat(&second).is_err());
}

#[test]
fn a_trash_asks_one_confirm_and_no_cancels() {
    let dir = tempfile::tempdir().expect("the directory");
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    let file = write_file(&*storage, dir.path(), "notes.txt", 4);
    let mut state = pane_state(dir.path(), &["notes.txt"]);
    state.marks.insert(file.clone());
    let mut run = TestRun::with_storage(state, storage);
    let prompt = "Move 1 item to the trash? [y/N]";
    assert_eq!(
        run.run(&FileTrash),
        Outcome::NeedsInput(InputSpec::confirm(prompt, false))
    );
    assert!(
        run.tasks.snapshot().is_empty(),
        "the confirm starts no task"
    );
    assert_eq!(run.with_answer(&FileTrash, prompt, "no"), Outcome::Handled);
    assert!(run.tasks.snapshot().is_empty(), "no cancels the delete");
    assert_eq!(run.with_answer(&FileTrash, prompt, "yes"), Outcome::Handled);
    let views = run.tasks.snapshot();
    assert_eq!(views.len(), 1);
    assert_eq!(views[0].kind, PlanKind::Trash);
}

#[test]
fn a_trash_clears_no_register() {
    let sources = tempfile::tempdir().expect("the source directory");
    let target = tempfile::tempdir().expect("the target directory");
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    let (state, first, second) = marked_state(sources.path(), target.path(), &storage);
    let mut run = TestRun::with_storage(state, storage);
    let (_, outcome) = yank_two(&mut run, false);
    assert_eq!(outcome, Outcome::Handled);

    assert_eq!(
        run.with_answer(&FileTrash, "Move 2 items to the trash? [y/N]", "yes"),
        Outcome::Handled
    );
    assert_eq!(run.state.register.items, vec![first, second]);
    assert!(!run.state.register.cut);
}

#[test]
fn a_cut_paste_builds_a_move_and_clears_the_register_after_done() {
    let sources = tempfile::tempdir().expect("the source directory");
    let target = tempfile::tempdir().expect("the target directory");
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    let mut state = pane_state(target.path(), &["a.txt", "b.txt"]);
    let first = write_file(&*storage, sources.path(), "a.txt", 3);
    state.marks.insert(first.clone());
    let mut run = TestRun::with_storage(state, storage);
    let clipboard = StubClipboard::default();

    let (outcome, _) = run.with_clipboard(&clipboard, |cx, clip| fill_register(cx, true, clip));
    assert_eq!(outcome, Outcome::Handled);
    assert!(run.state.register.cut);

    let (outcome, _) = run.with_clipboard(&clipboard, |cx, clip| paste(cx, clip));
    assert_eq!(outcome, Outcome::Handled);
    let views = run.tasks.snapshot();
    assert_eq!(views.len(), 1);
    assert_eq!(views[0].kind, PlanKind::Move);
    assert_eq!(run.state.paste_task, Some(views[0].id));

    let running = [TaskView {
        id: views[0].id,
        kind: PlanKind::Move,
        done: 0,
        total: None,
        state: TaskState::Running,
    }];
    assert!(!run.state.finish_paste(&running));
    assert_eq!(run.state.register.items, vec![first]);

    let view = run
        .tasks
        .wait(views[0].id, TIMEOUT)
        .expect("the move task ends");
    assert_eq!(view.state, TaskState::Done);
    assert!(run.state.finish_paste(&run.tasks.snapshot()));
    assert!(run.state.register.is_empty());
    assert!(!run.state.register.cut);
    assert_eq!(run.state.paste_task, None);
}

#[test]
fn a_paste_with_an_empty_register_reads_the_system_clipboard() {
    let sources = tempfile::tempdir().expect("the source directory");
    let target = tempfile::tempdir().expect("the target directory");
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    let state = pane_state(target.path(), &[]);
    let source = write_file(&*storage, sources.path(), "a.txt", 3);
    let text = format!(
        "https://example.com/a\n{}",
        uri_list(std::slice::from_ref(&source))
    );
    let clipboard = StubClipboard::with_text(&text);
    let mut run = TestRun::with_storage(state, storage);

    let (outcome, notices) = run.with_clipboard(&clipboard, |cx, clip| paste(cx, clip));
    assert_eq!(outcome, Outcome::Handled);
    assert_eq!(notices.len(), 1);
    assert!(notices[0].text.contains("not local"));
    assert!(run.state.register.is_empty());
    let views = run.tasks.snapshot();
    assert_eq!(views.len(), 1);
    assert_eq!(views[0].kind, PlanKind::Copy);
    let view = run
        .tasks
        .wait(views[0].id, TIMEOUT)
        .expect("the copy task ends");
    assert_eq!(view.state, TaskState::Done);
    assert!(
        run.storage
            .stat(&Location::new_local(target.path().join("a.txt")))
            .is_ok()
    );
}

#[test]
fn a_paste_with_an_empty_register_and_no_program_is_rejected() {
    let dir = tempfile::tempdir().expect("the pane directory");
    let mut run = TestRun::new(pane_state(dir.path(), &[]));
    let clipboard = StubClipboard::default();

    let (outcome, _) = run.with_clipboard(&clipboard, |cx, clip| paste(cx, clip));
    let Outcome::Rejected(reason) = outcome else {
        panic!("the paste gives no rejection");
    };
    assert!(reason.contains("wl-paste"));
    assert!(run.tasks.snapshot().is_empty());
}

#[test]
fn a_duplicate_copies_beside_the_source() {
    let dir = tempfile::tempdir().expect("the pane directory");
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    write_file(&*storage, dir.path(), "notes.txt", 3);
    let mut run = cursor_run(dir.path(), storage, "notes.txt");

    assert_eq!(run.run(&FileDuplicate), Outcome::Handled);
    let id = run.tasks.snapshot()[0].id;
    let view = run.tasks.wait(id, TIMEOUT).expect("the copy task ends");
    assert_eq!(view.state, TaskState::Done);
    assert!(
        run.storage
            .stat(&Location::new_local(dir.path().join("notes (1).txt")))
            .is_ok()
    );
    assert!(
        run.storage
            .stat(&Location::new_local(dir.path().join("notes.txt")))
            .is_ok()
    );
}

#[test]
fn a_duplicate_is_hidden_and_rejected_inside_an_archive() {
    let mut run = TestRun::new(state());
    set_focused_at(&mut run.state, archive_root("/tmp/a.zip"));
    let command = FileDuplicate;
    assert!(!command.archive_ok());
    assert!(!command.available(&crate::command::PaletteContext { in_archive: true }));
    assert_eq!(
        run.run(&command),
        Outcome::rejected("not supported inside an archive")
    );
    assert!(run.tasks.snapshot().is_empty());
}

#[test]
fn a_name_that_the_target_holds_asks_for_the_whole_plan() {
    let dir = tempfile::tempdir().expect("the pane directory");
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    write_file(&*storage, dir.path(), "a.txt", 3);
    let state = pane_state(dir.path(), &["a.txt", "b.txt"]);
    let mut run = TestRun::with_storage(state, storage);
    let clipboard = StubClipboard::default();
    let (outcome, _) = run.with_clipboard(&clipboard, |cx, clip| fill_register(cx, true, clip));
    assert_eq!(outcome, Outcome::Handled);

    let (outcome, _) = run.with_clipboard(&clipboard, |cx, clip| paste(cx, clip));
    assert_eq!(
        outcome,
        Outcome::NeedsInput(InputSpec::with_initial(
            "The target holds an entry with this name",
            "replace"
        ))
    );
    assert!(run.tasks.snapshot().is_empty());
}

#[test]
fn a_copy_paste_done_clears_the_register() {
    let source = tempfile::tempdir().expect("the source directory");
    let target = tempfile::tempdir().expect("the target directory");
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    let mut state = pane_state(target.path(), &[]);
    let from = write_file(&*storage, source.path(), "a.txt", 3);
    state.register.set_yank(vec![from]);
    let mut run = TestRun::with_storage(state, storage);
    let clipboard = StubClipboard::default();
    let (outcome, _) = run.with_clipboard(&clipboard, |cx, clip| paste(cx, clip));
    assert_eq!(outcome, Outcome::Handled);
    let views = run.tasks.snapshot();
    assert_eq!(views.len(), 1);
    let view = run
        .tasks
        .wait(views[0].id, TIMEOUT)
        .expect("the copy task ends");
    assert!(run.state.finish_paste(&[view]));
    assert!(
        run.state.register.is_empty(),
        "a copy paste clears the register"
    );
}

#[test]
fn a_copy_paste_of_a_held_name_keeps_both_files() {
    let source = tempfile::tempdir().expect("the source directory");
    let target = tempfile::tempdir().expect("the target directory");
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    let notes = Location::new_local(source.path().join("notes.txt"));
    storage.write(&notes, b"first").expect("write the source");
    let mut run = local_run(target.path(), storage);
    run.state.register.set_yank(vec![notes.clone()]);
    let clipboard = StubClipboard::default();

    let (outcome, _) = run.with_clipboard(&clipboard, |cx, clip| paste(cx, clip));
    assert_eq!(outcome, Outcome::Handled);
    wait_last_done(&run.tasks);

    run.storage
        .write(&notes, b"second")
        .expect("change the source");
    let (outcome, _) = run.with_clipboard(&clipboard, |cx, clip| paste(cx, clip));
    assert_eq!(outcome, Outcome::Handled);
    wait_last_done(&run.tasks);

    let first = Location::new_local(target.path().join("notes.txt"));
    let second = Location::new_local(target.path().join("notes (1).txt"));
    assert_eq!(
        run.storage.read_prefix(&first, 16).expect("the first file"),
        b"first"
    );
    assert_eq!(
        run.storage.read_prefix(&second, 16).expect("the kept copy"),
        b"second"
    );
}

#[test]
fn a_paste_copy_targets_the_other_pane() {
    let sources = tempfile::tempdir().expect("the source directory");
    let target = tempfile::tempdir().expect("the target directory");
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    let pane = Pane::new(PaneId(1), listing_of(sources.path(), &["a.txt", "b.txt"]));
    let mut tab = Tab::new(TabId(1), pane);
    let other = tab.split(Axis::Horizontal, 0.5).expect("the tab splits");
    place_pane(&mut tab, other, target.path());
    let state = AppState::new(tab);
    write_file(&*storage, sources.path(), "a.txt", 3);
    let mut run = TestRun::with_storage(state, storage);
    assert_eq!(run.run(&PasteCopy), Outcome::Handled);
    let id = run.tasks.snapshot()[0].id;
    let view = run.tasks.wait(id, TIMEOUT).expect("the copy task ends");
    assert_eq!(view.state, TaskState::Done);
    assert!(
        run.storage
            .stat(&Location::new_local(target.path().join("a.txt")))
            .is_ok()
    );
}

#[test]
fn the_paste_keeps_the_mark_set() {
    assert_eq!(marks_after_one_run(false), 2);
    assert_eq!(marks_after_one_run(true), 2);
}

#[test]
fn trash_commands_hold_their_ids_groups_and_chords() {
    let commands = trash_commands();
    let rows = [
        ("trash:browse", "Browse the trash", ",T"),
        ("trash:restore", "Restore from trash", ",u"),
        ("trash:empty", "Empty the trash", ",E"),
    ];
    assert_eq!(commands.len(), rows.len());
    for (command, (id, title, chord)) in commands.iter().zip(rows) {
        assert_eq!(command.id().as_str(), id);
        assert_eq!(command.title(), title);
        assert_eq!(command.group(), Group::File);
        assert_eq!(command.default_keys(), &[chord]);
    }
}

#[test]
fn trash_commands_browse_path_uses_xdg_data_home_then_home() {
    let xdg = std::ffi::OsStr::new("/data");
    let home = std::ffi::OsStr::new("/home/ada");
    let empty = std::ffi::OsStr::new("");
    assert_eq!(
        trash_files_dir_of(Some(xdg), Some(home)),
        Some(Location::new_local("/data/Trash/files"))
    );
    assert_eq!(
        trash_files_dir_of(Some(empty), Some(home)),
        Some(Location::new_local("/home/ada/.local/share/Trash/files"))
    );
    assert_eq!(
        trash_files_dir_of(None, Some(home)),
        Some(Location::new_local("/home/ada/.local/share/Trash/files"))
    );
    assert_eq!(trash_files_dir_of(None, Some(empty)), None);
    assert_eq!(trash_files_dir_of(None, None), None);
}

#[test]
fn trash_commands_browse_rejects_a_missing_folder() {
    let record = Arc::new(RecordStorage::new());
    if let Some(at) = trash_files_dir() {
        record.missing_read_dir(&at);
    }
    let storage: Arc<dyn Storage> = record;
    let mut run = TestRun::with_storage(state(), storage);
    assert_eq!(
        run.run(&TrashBrowse),
        Outcome::rejected("the trash folder does not exist")
    );
    let pane = active_pane(&run.state);
    assert_eq!(pane.at, Location::new_local("/tmp"));
}

#[test]
fn trash_commands_browse_moves_the_pane_to_the_trash() {
    let Some(expected) = trash_files_dir() else {
        return;
    };
    let record = Arc::new(RecordStorage::new());
    record.empty_read_dir(&expected);
    let storage: Arc<dyn Storage> = record;
    let mut run = TestRun::with_storage(state(), storage);
    assert_eq!(run.run(&TrashBrowse), Outcome::Handled);
    let pane = active_pane(&run.state);
    assert_eq!(pane.at, expected);
}

#[test]
fn trash_commands_restore_refuses_an_empty_item_list() {
    let record = Arc::new(RecordStorage::new());
    let storage: Arc<dyn Storage> = record.clone();
    let mut run = TestRun::with_storage(state(), storage);
    assert!(matches!(run.run(&TrashRestore), Outcome::Rejected(_)));
    assert!(record.restores().is_empty());
    assert!(run.tasks.snapshot().is_empty());
}

#[test]
fn trash_commands_restore_yes_calls_storage_and_notes_the_count() {
    let record = Arc::new(RecordStorage::new());
    let storage: Arc<dyn Storage> = record.clone();
    let home = tempfile::tempdir().expect("the state home");
    let mut run = TestRun::with_journal(state(), storage, home.path());
    let first = Location::new_local("/tmp/trash/files/one.txt");
    let second = Location::new_local("/tmp/trash/files/two.txt");
    run.state.marks.insert(first.clone());
    run.state.marks.insert(second.clone());
    assert_eq!(run.run(&TrashRestore), Outcome::Handled);
    let views = run.tasks.snapshot();
    assert_eq!(views.len(), 1);
    assert_eq!(views[0].kind, PlanKind::RestoreTrash);
    let view = run
        .tasks
        .wait(views[0].id, TIMEOUT)
        .expect("the restore task ends");
    assert_eq!(view.state, TaskState::Done);
    assert_eq!(view.done, 2);
    assert_eq!(view.total, Some(2));
    assert_eq!(record.restores(), vec![vec![first, second]]);
    assert!(
        run.tasks
            .journal_records()
            .expect("the journal records")
            .is_empty()
    );
    let notices = run.tasks.take_notices();
    assert_eq!(notices.len(), 1);
    assert_eq!(notices[0].kind, NoticeKind::Info);
    assert!(notices[0].text.contains('2'), "{}", notices[0].text);
    assert!(run.tasks.take_notices().is_empty());
}

#[test]
fn trash_commands_restore_unknown_mark_gives_the_message() {
    let record = Arc::new(RecordStorage::new());
    record.fail_restores("the mark names no trash item");
    let storage: Arc<dyn Storage> = record;
    let dir = tempfile::tempdir().expect("the test directory");
    let state = pane_state(dir.path(), &["one.txt"]);
    let mut run = TestRun::with_storage(state, storage);
    assert_eq!(run.run(&TrashRestore), Outcome::Handled);
    let views = run.tasks.snapshot();
    assert_eq!(views.len(), 1);
    let view = run
        .tasks
        .wait(views[0].id, TIMEOUT)
        .expect("the restore task ends");
    assert_eq!(
        view.state,
        TaskState::Failed("the mark names no trash item".to_string())
    );
    let notices = run.tasks.take_notices();
    assert_eq!(notices.len(), 1);
    assert_eq!(notices[0].kind, NoticeKind::Error);
    assert_eq!(notices[0].text, "the mark names no trash item");
    assert!(run.tasks.take_notices().is_empty());
}

#[test]
fn trash_commands_empty_no_runs_nothing() {
    let record = Arc::new(RecordStorage::new());
    let storage: Arc<dyn Storage> = record.clone();
    let mut run = TestRun::with_storage(state(), storage);
    assert_eq!(
        run.with_answer(&TrashEmpty, "Empty the trash? [y/N]", "no"),
        Outcome::Handled
    );
    assert_eq!(record.empties(), 0);
    assert!(run.tasks.snapshot().is_empty());
    assert!(run.tasks.take_notices().is_empty());
}

#[test]
fn trash_commands_empty_yes_calls_storage_and_notes_the_count() {
    let record = Arc::new(RecordStorage::new());
    let storage: Arc<dyn Storage> = record.clone();
    let home = tempfile::tempdir().expect("the state home");
    let mut run = TestRun::with_journal(state(), storage, home.path());
    assert_eq!(
        run.run(&TrashEmpty),
        Outcome::NeedsInput(InputSpec::confirm("Empty the trash? [y/N]", false))
    );
    assert_eq!(record.empties(), 0);
    assert_eq!(
        run.with_answer(&TrashEmpty, "Empty the trash? [y/N]", "yes"),
        Outcome::Handled
    );
    let views = run.tasks.snapshot();
    assert_eq!(views.len(), 1);
    assert_eq!(views[0].kind, PlanKind::EmptyTrash);
    let view = run
        .tasks
        .wait(views[0].id, TIMEOUT)
        .expect("the empty task ends");
    assert_eq!(view.state, TaskState::Done);
    assert_eq!(view.done, 2);
    assert_eq!(view.total, Some(2));
    assert_eq!(record.empties(), 1);
    assert!(
        run.tasks
            .journal_records()
            .expect("the journal records")
            .is_empty()
    );
    let notices = run.tasks.take_notices();
    assert_eq!(notices.len(), 1);
    assert_eq!(notices[0].kind, NoticeKind::Info);
    assert!(notices[0].text.contains('2'), "{}", notices[0].text);
    assert!(run.tasks.take_notices().is_empty());
}
