//! Command tests.

use super::*;
use crate::commands::common::conflict_label;
use crate::plan::ConflictPrompt;
use crate::register::gnome_copied_files;
use bower_fs::storage::TrashItem;
use bower_fs::{BoxReader, Mount, Progress, WatchSink, WatcherHandle};
use bower_shared::CancelToken;

/// Wait for the one copy task and assert that it ends `Done`.
fn wait_copy_done(run: &TestRun) -> TaskView {
    let views = run.tasks.snapshot();
    assert_eq!(views.len(), 1);
    assert_eq!(views[0].kind, PlanKind::Copy);
    let view = run
        .tasks
        .wait(views[0].id, TIMEOUT)
        .expect("the copy task ends");
    assert_eq!(view.state, TaskState::Done);
    view
}

/// True when the local storage holds one path.
fn local_exists(storage: &dyn Storage, path: &std::path::Path) -> bool {
    storage.stat(&Location::new_local(path)).is_ok()
}

/// One trash run with one cached entry of `size` bytes and one delete
/// confirm rule.
fn sized_trash_run(
    dir: &Path,
    name: &str,
    size: u64,
    rule: bower_config::ConfirmDelete,
) -> TestRun {
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    write_file(&*storage, dir, name, 1);
    let mut entry = Entry::file(name);
    entry.size = size;
    let mut listing = Listing::empty(Location::new_local(dir), 1);
    listing.entries = Arc::from(vec![entry]);
    let mut state = AppState::new(Tab::new(TabId(1), Pane::new(PaneId(1), listing)));
    state.config.confirm_delete = rule;
    TestRun::with_storage(state, storage)
}

/// Answer the compress conflict prompt with `skip` and check no task runs.
fn assert_compress_skip(run: &mut TestRun, prompt: &str) {
    assert_eq!(
        run.with_answer(&FileCompress, prompt, "skip"),
        Outcome::Handled
    );
    assert!(run.tasks.snapshot().is_empty());
}

/// Wait for the one plan task of `kind` and assert that it ends `Done`.
fn wait_plan_done(run: &TestRun, kind: PlanKind, label: &str) -> TaskView {
    let views = run.tasks.snapshot();
    assert_eq!(views.len(), 1);
    assert_eq!(views[0].kind, kind);
    let view = run.tasks.wait(views[0].id, TIMEOUT).expect(label);
    assert_eq!(view.state, TaskState::Done);
    view
}

/// Assert that a task adds no journal record and one info notice with `2`.
fn assert_count_notice_without_journal(run: &mut TestRun) {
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
fn the_file_commands_hold_their_ids_and_groups() {
    let commands = file_commands();
    let rows = [
        ("file:yank", "Copy"),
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
        ("file:extract", "Decompress"),
        ("file:compress", "Compress"),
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
    let view = wait_copy_done(&run);
    assert_eq!(view.total, Some(8));
    assert!(local_exists(&*run.storage, &target.path().join("a.txt")));
    assert!(local_exists(&*run.storage, &target.path().join("b.txt")));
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
fn trash_confirm_follows_the_confirm_delete_rule() {
    let dir = tempfile::tempdir().expect("the directory");
    let big = 100 * 1024 * 1024;
    let prompt = "Move 1 item to the trash? [y/N]";

    let mut always = sized_trash_run(
        dir.path(),
        "always.txt",
        1,
        bower_config::ConfirmDelete::Always,
    );
    assert_eq!(
        always.run(&FileTrash),
        Outcome::NeedsInput(InputSpec::confirm(prompt, false))
    );
    assert!(always.tasks.snapshot().is_empty());

    let mut never = sized_trash_run(
        dir.path(),
        "never.txt",
        big,
        bower_config::ConfirmDelete::Never,
    );
    assert_eq!(never.run(&FileTrash), Outcome::Handled);
    let views = never.tasks.snapshot();
    assert_eq!(views.len(), 1);
    assert_eq!(views[0].kind, PlanKind::Trash);
    let view = never
        .tasks
        .wait(views[0].id, TIMEOUT)
        .expect("the trash task ends");
    assert_eq!(view.state, TaskState::Done);

    let mut big_small = sized_trash_run(
        dir.path(),
        "small.txt",
        big - 1,
        bower_config::ConfirmDelete::Big,
    );
    assert_eq!(big_small.run(&FileTrash), Outcome::Handled);
    let views = big_small.tasks.snapshot();
    assert_eq!(views.len(), 1);
    assert_eq!(views[0].kind, PlanKind::Trash);
    let view = big_small
        .tasks
        .wait(views[0].id, TIMEOUT)
        .expect("the trash task ends");
    assert_eq!(view.state, TaskState::Done);

    let mut big_large = sized_trash_run(
        dir.path(),
        "large.txt",
        big,
        bower_config::ConfirmDelete::Big,
    );
    assert_eq!(
        big_large.run(&FileTrash),
        Outcome::NeedsInput(InputSpec::confirm(prompt, false))
    );
    assert!(big_large.tasks.snapshot().is_empty());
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
    wait_copy_done(&run);
    assert!(
        run.storage
            .stat(&Location::new_local(target.path().join("a.txt")))
            .is_ok()
    );
}

#[test]
fn a_cut_writes_the_gnome_copied_files_mime_text() {
    let dir = tempfile::tempdir().expect("the pane directory");
    let mut run = TestRun::new(pane_state(dir.path(), &["a.txt", "b.txt"]));
    let clipboard = StubClipboard::default();
    let source = Location::new_local(dir.path().join("a.txt"));

    let (outcome, _) = run.with_clipboard(&clipboard, |cx, clip| fill_register(cx, true, clip));
    assert_eq!(outcome, Outcome::Handled);
    assert_eq!(
        clipboard.written(),
        vec![gnome_copied_files(&[source], true)]
    );
}

#[test]
fn a_system_clipboard_cut_paste_builds_a_move() {
    let sources = tempfile::tempdir().expect("the source directory");
    let target = tempfile::tempdir().expect("the target directory");
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    let state = pane_state(target.path(), &[]);
    let source = write_file(&*storage, sources.path(), "a.txt", 3);
    let clipboard = StubClipboard::with_files(vec![source], true);
    let mut run = TestRun::with_storage(state, storage);

    let (outcome, notices) = run.with_clipboard(&clipboard, |cx, clip| paste(cx, clip));
    assert_eq!(outcome, Outcome::Handled);
    assert!(notices.is_empty());
    assert!(run.state.register.is_empty());
    let views = run.tasks.snapshot();
    assert_eq!(views.len(), 1);
    assert_eq!(views[0].kind, PlanKind::Move);
    let view = run
        .tasks
        .wait(views[0].id, TIMEOUT)
        .expect("the move task ends");
    assert_eq!(view.state, TaskState::Done);
    assert!(local_exists(&*run.storage, &target.path().join("a.txt")));
    assert!(!local_exists(&*run.storage, &sources.path().join("a.txt")));
}

#[test]
fn a_system_clipboard_empty_file_paste_rejects_with_no_local_file()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let mut run = TestRun::new(pane_state(dir.path(), &[]));
    let clipboard = StubClipboard::with_files(Vec::new(), false);

    let (outcome, _) = run.with_clipboard(&clipboard, |cx, clip| paste(cx, clip));
    assert!(matches!(outcome, Outcome::Rejected(_)));
    let Outcome::Rejected(reason) = outcome else {
        return Ok(());
    };
    assert!(reason.contains("the system clipboard holds no local file"));
    assert!(run.tasks.snapshot().is_empty());
    Ok(())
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
    assert!(!command.available(&crate::command::PaletteContext::archive()));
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
    let source = Location::new_local(dir.path().join("a.txt"));
    let entry = run.storage.stat(&source).expect("the target entry");
    let expected = ConflictPrompt {
        source: source.clone(),
        target: source,
        source_size: Some(entry.size),
        source_mtime: entry.modified,
        target_size: Some(entry.size),
        target_mtime: entry.modified,
        remaining: 1,
    };
    assert_eq!(outcome, Outcome::Conflict(expected));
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
    assert_count_notice_without_journal(&mut run);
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
    assert_count_notice_without_journal(&mut run);
}

/// Write one archive of `entries` in `dir` and give its location.
fn write_archive(
    storage: &dyn Storage,
    dir: &Path,
    archive_name: &str,
    entries: &[(&str, &[u8])],
) -> Location {
    let mut sources = Vec::new();
    for (name, bytes) in entries {
        let at = Location::new_local(dir.join(name));
        storage.write(&at, bytes).expect("write the archive entry");
        sources.push(at);
    }
    let archive = Location::new_local(dir.join(archive_name));
    bower_fs::archive::compress(&archive, &sources).expect("make the archive fixture");
    for (name, _) in entries {
        storage
            .remove(&Location::new_local(dir.join(name)))
            .expect("remove the archive entry");
    }
    archive
}

#[test]
fn the_new_titles_and_archive_commands_are_ready_in_the_full_registry() {
    let commands: Vec<Box<dyn Command>> = vec![
        Box::new(PaneEnter),
        Box::new(FileYank),
        Box::new(FileExtract),
        Box::new(FileCompress),
    ];
    let rows = [
        ("pane:enter", "Open", &["Enter"][..]),
        ("file:yank", "Copy", &["y"][..]),
        ("file:extract", "Decompress", &["Ctrl+e"][..]),
        ("file:compress", "Compress", &["Ctrl+Shift+e"][..]),
    ];
    let registry = crate::full_registry();
    for (command, (id, title, keys)) in commands.iter().zip(rows) {
        assert_eq!(command.id().as_str(), id);
        assert_eq!(command.title(), title);
        assert_eq!(command.default_keys(), keys);
        let registered = registry
            .get(CommandId(id))
            .unwrap_or_else(|| panic!("the registry holds {id}"));
        assert!(registered.is_ready(), "{id}");
        assert_eq!(registered.title(), title, "{id}");
        assert_eq!(registered.default_keys(), keys, "{id}");
    }
}

#[test]
fn extract_and_compress_are_hidden_and_rejected_inside_an_archive() {
    let commands: Vec<Box<dyn Command>> = vec![Box::new(FileExtract), Box::new(FileCompress)];
    for command in commands {
        let id = command.id();
        let mut run = TestRun::new(state());
        set_focused_at(&mut run.state, archive_root("/tmp/a.zip"));
        assert!(!command.archive_ok(), "{id}");
        assert!(
            !command.available(&crate::command::PaletteContext::archive()),
            "{id}"
        );
        assert_eq!(
            run.run(command.as_ref()),
            Outcome::rejected("not supported inside an archive"),
            "{id}"
        );
        assert!(run.tasks.snapshot().is_empty(), "{id}");
    }
}

#[test]
fn extract_builds_one_plan_for_the_cursor_archive() {
    let dir = tempfile::tempdir().expect("the test directory");
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    write_archive(
        &*storage,
        dir.path(),
        "one.zip",
        &[("one.txt", b"alpha"), ("two.txt", b"beta")],
    );
    let mut run = cursor_run(dir.path(), storage, "one.zip");
    assert_eq!(run.run(&FileExtract), Outcome::Handled);
    let views = run.tasks.snapshot();
    assert_eq!(views.len(), 1);
    assert_eq!(views[0].kind, PlanKind::Extract);
    let view = run
        .tasks
        .wait(views[0].id, TIMEOUT)
        .expect("the extract task ends");
    assert_eq!(view.state, TaskState::Done);
    let target = Location::new_local(dir.path().join("one"));
    assert_eq!(
        run.storage
            .read_prefix(&target.join("one.txt"), 64)
            .expect("the first entry"),
        b"alpha"
    );
    assert_eq!(
        run.storage
            .read_prefix(&target.join("two.txt"), 64)
            .expect("the second entry"),
        b"beta"
    );
}

#[test]
fn extract_beside_false_extracts_into_the_parent_directory() {
    let dir = tempfile::tempdir().expect("the test directory");
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    write_archive(&*storage, dir.path(), "one.zip", &[("one.txt", b"alpha")]);
    let mut run = cursor_run(dir.path(), storage, "one.zip");
    run.state.config.extract_beside = false;
    assert_eq!(run.run(&FileExtract), Outcome::Handled);
    let views = run.tasks.snapshot();
    assert_eq!(views.len(), 1);
    assert_eq!(views[0].kind, PlanKind::Extract);
    let view = run
        .tasks
        .wait(views[0].id, TIMEOUT)
        .expect("the extract task ends");
    assert_eq!(view.state, TaskState::Done);
    let extracted = Location::new_local(dir.path().join("one.txt"));
    assert_eq!(
        run.storage
            .read_prefix(&extracted, 64)
            .expect("the extracted entry"),
        b"alpha"
    );
    assert!(
        run.storage
            .stat(&Location::new_local(dir.path().join("one")))
            .is_err()
    );
}

#[test]
fn extract_builds_one_plan_for_the_marked_archives_beside_each() {
    let first_dir = tempfile::tempdir().expect("the first directory");
    let second_dir = tempfile::tempdir().expect("the second directory");
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    let first = write_archive(
        &*storage,
        first_dir.path(),
        "one.zip",
        &[("one.txt", b"alpha")],
    );
    let second = write_archive(
        &*storage,
        second_dir.path(),
        "two.tar",
        &[("two.txt", b"beta")],
    );
    let mut state = pane_state(second_dir.path(), &["two.tar"]);
    state.marks.insert(first);
    state.marks.insert(second);
    let mut run = TestRun::with_storage(state, storage);
    assert_eq!(run.run(&FileExtract), Outcome::Handled);
    let views = run.tasks.snapshot();
    assert_eq!(views.len(), 1);
    assert_eq!(views[0].kind, PlanKind::Extract);
    let view = run
        .tasks
        .wait(views[0].id, TIMEOUT)
        .expect("the extract task ends");
    assert_eq!(view.state, TaskState::Done);
    assert_eq!(view.done, 2);
    assert_eq!(
        run.storage
            .read_prefix(
                &Location::new_local(first_dir.path().join("one").join("one.txt")),
                64,
            )
            .expect("the first extracted entry"),
        b"alpha"
    );
    assert_eq!(
        run.storage
            .read_prefix(
                &Location::new_local(second_dir.path().join("two").join("two.txt")),
                64,
            )
            .expect("the second extracted entry"),
        b"beta"
    );
}

#[test]
fn extract_rejects_an_empty_list_and_non_archive_sources() {
    let empty_dir = tempfile::tempdir().expect("the empty directory");
    let mut empty_run = TestRun::new(pane_state(empty_dir.path(), &[]));
    assert_eq!(
        empty_run.run(&FileExtract),
        Outcome::rejected("the pane holds no entry to act on")
    );
    assert!(empty_run.tasks.snapshot().is_empty());

    let dir = tempfile::tempdir().expect("the test directory");
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    write_file(&*storage, dir.path(), "notes.txt", 3);
    let mut file_run = cursor_run(dir.path(), Arc::clone(&storage), "notes.txt");
    assert_eq!(
        file_run.run(&FileExtract),
        Outcome::rejected("the entry is no archive")
    );
    assert!(file_run.tasks.snapshot().is_empty());

    storage
        .create_dir(&Location::new_local(dir.path().join("folder.zip")))
        .expect("make the folder");
    let mut folder_run = cursor_run(dir.path(), storage, "folder.zip");
    assert_eq!(
        folder_run.run(&FileExtract),
        Outcome::rejected("the entry is no archive file")
    );
    assert!(folder_run.tasks.snapshot().is_empty());
}

#[test]
fn compress_asks_for_the_archive_name_and_builds_one_plan() {
    let dir = tempfile::tempdir().expect("the test directory");
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    write_file(&*storage, dir.path(), "a.txt", 3);
    let mut run = cursor_run(dir.path(), storage, "a.txt");
    let prompt = "Archive name";
    assert_eq!(
        run.run(&FileCompress),
        Outcome::NeedsInput(InputSpec::with_initial(prompt, "a.txt.tar.gz"))
    );
    assert!(run.tasks.snapshot().is_empty());
    assert_eq!(
        run.with_answer(&FileCompress, prompt, "a.txt.tar.gz"),
        Outcome::Handled
    );
    let views = run.tasks.snapshot();
    assert_eq!(views.len(), 1);
    assert_eq!(views[0].kind, PlanKind::Compress);
    let view = run
        .tasks
        .wait(views[0].id, TIMEOUT)
        .expect("the compress task ends");
    assert_eq!(view.state, TaskState::Done);
    let archive = Location::new_local(dir.path().join("a.txt.tar.gz"));
    assert_eq!(
        bower_fs::archive::list(&archive).expect("the archive lists"),
        vec!["a.txt".to_string()]
    );
}

#[test]
fn compress_defaults_to_the_single_directory_name() {
    let dir = tempfile::tempdir().expect("the test directory");
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    sub_dir(&*storage, dir.path(), "folder");
    let mut run = cursor_run(dir.path(), storage, "folder");
    assert_eq!(
        run.run(&FileCompress),
        Outcome::NeedsInput(InputSpec::with_initial("Archive name", "folder.tar.gz"))
    );
    assert!(run.tasks.snapshot().is_empty());
}

#[test]
fn compress_defaults_to_the_focused_folder_name_for_several_marks() {
    let root = tempfile::tempdir().expect("the test root");
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    let folder = sub_dir(&*storage, root.path(), "project");
    write_file(&*storage, &folder, "a.txt", 3);
    write_file(&*storage, &folder, "b.txt", 5);
    let mut run = local_run(&folder, storage);
    run.state
        .marks
        .insert(Location::new_local(folder.join("a.txt")));
    run.state
        .marks
        .insert(Location::new_local(folder.join("b.txt")));
    assert_eq!(
        run.run(&FileCompress),
        Outcome::NeedsInput(InputSpec::with_initial("Archive name", "project.tar.gz"))
    );
    assert!(run.tasks.snapshot().is_empty());
}

#[test]
fn compress_falls_back_to_archive_tar_gz_at_the_root_folder() {
    let mut run = TestRun::new(pane_state(Path::new("/"), &[]));
    run.state.marks.insert(Location::new_local("/a.txt"));
    run.state.marks.insert(Location::new_local("/b.txt"));
    assert_eq!(
        run.run(&FileCompress),
        Outcome::NeedsInput(InputSpec::with_initial("Archive name", "archive.tar.gz"))
    );
    assert!(run.tasks.snapshot().is_empty());
}

#[test]
fn compress_rejects_a_bad_archive_name() {
    let dir = tempfile::tempdir().expect("the test directory");
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    write_file(&*storage, dir.path(), "a.txt", 3);
    let mut run = cursor_run(dir.path(), storage, "a.txt");
    let prompt = "Archive name";
    for answer in ["", "  ", ".", "..", "bad/name.zip"] {
        assert_eq!(
            run.with_answer(&FileCompress, prompt, answer),
            Outcome::rejected("the archive name must be one path part"),
            "{answer:?}"
        );
    }
    assert_eq!(
        run.with_answer(&FileCompress, prompt, "notes.txt"),
        Outcome::rejected("the archive name must use an archive suffix")
    );
    assert!(run.tasks.snapshot().is_empty());
}

#[test]
fn compress_builds_one_plan_for_two_marks_into_one_archive() {
    let dir = tempfile::tempdir().expect("the test directory");
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    write_file(&*storage, dir.path(), "a.txt", 3);
    write_file(&*storage, dir.path(), "b.txt", 5);
    let mut run = local_run(dir.path(), storage);
    run.state
        .marks
        .insert(Location::new_local(dir.path().join("a.txt")));
    run.state
        .marks
        .insert(Location::new_local(dir.path().join("b.txt")));
    assert_eq!(
        run.with_answer(&FileCompress, "Archive name", "bundle.zip"),
        Outcome::Handled
    );
    let views = run.tasks.snapshot();
    assert_eq!(views.len(), 1);
    assert_eq!(views[0].kind, PlanKind::Compress);
    let view = run
        .tasks
        .wait(views[0].id, TIMEOUT)
        .expect("the compress task ends");
    assert_eq!(view.state, TaskState::Done);
    let archive = Location::new_local(dir.path().join("bundle.zip"));
    assert_eq!(
        bower_fs::archive::list(&archive).expect("the archive lists"),
        vec!["a.txt".to_string(), "b.txt".to_string()]
    );
}

#[test]
fn compress_rejects_an_empty_item_list() {
    let dir = tempfile::tempdir().expect("the test directory");
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    let mut run = local_run(dir.path(), storage);
    assert_eq!(
        run.run(&FileCompress),
        Outcome::rejected("the pane holds no entry to act on")
    );
    assert!(run.tasks.snapshot().is_empty());
}

#[test]
fn extract_prompts_on_an_existing_target_and_respects_skip_and_keep_both() {
    let dir = tempfile::tempdir().expect("the test directory");
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    write_archive(&*storage, dir.path(), "one.zip", &[("one.txt", b"alpha")]);
    storage
        .create_dir(&Location::new_local(dir.path().join("one")))
        .expect("make the existing target");
    let source = Location::new_local(dir.path().join("one.zip"));
    let target = Location::new_local(dir.path().join("one"));
    let source_entry = storage.stat(&source).expect("the archive entry");
    let target_entry = storage.stat(&target).expect("the target entry");
    let expected = ConflictPrompt {
        source,
        target,
        source_size: Some(source_entry.size),
        source_mtime: source_entry.modified,
        target_size: Some(target_entry.size),
        target_mtime: target_entry.modified,
        remaining: 1,
    };
    let prompt = conflict_label(&expected);

    let mut run = cursor_run(dir.path(), Arc::clone(&storage), "one.zip");
    assert_eq!(run.run(&FileExtract), Outcome::Conflict(expected.clone()));
    assert!(run.tasks.snapshot().is_empty());
    assert_eq!(
        run.with_answer(&FileExtract, &prompt, "skip"),
        Outcome::Handled
    );
    assert!(run.tasks.snapshot().is_empty());
    assert!(
        storage
            .stat(&Location::new_local(dir.path().join("one")))
            .is_ok()
    );

    let mut keep = cursor_run(dir.path(), Arc::clone(&storage), "one.zip");
    assert_eq!(keep.run(&FileExtract), Outcome::Conflict(expected));
    assert_eq!(
        keep.with_answer(&FileExtract, &prompt, "keep both"),
        Outcome::Handled
    );
    wait_plan_done(&keep, PlanKind::Extract, "the extract task ends");
    let kept = Location::new_local(dir.path().join("one (1)").join("one.txt"));
    assert_eq!(
        keep.storage.read_prefix(&kept, 64).expect("the kept entry"),
        b"alpha"
    );
    assert!(
        storage
            .stat(&Location::new_local(dir.path().join("one")))
            .is_ok()
    );
}

#[test]
fn extract_without_an_existing_target_submits_without_a_conflict_prompt() {
    let dir = tempfile::tempdir().expect("the test directory");
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    write_archive(&*storage, dir.path(), "one.zip", &[("one.txt", b"alpha")]);
    let mut run = cursor_run(dir.path(), storage, "one.zip");
    assert_eq!(run.run(&FileExtract), Outcome::Handled);
    assert_eq!(run.tasks.snapshot().len(), 1);
}

#[test]
fn compress_prompts_on_an_existing_archive_and_respects_skip_and_keep_both() {
    let dir = tempfile::tempdir().expect("the test directory");
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    write_file(&*storage, dir.path(), "a.txt", 3);
    write_file(&*storage, dir.path(), "a.txt.tar.gz", 5);
    let source = Location::new_local(dir.path().join("a.txt"));
    let archive = Location::new_local(dir.path().join("a.txt.tar.gz"));
    let source_entry = storage.stat(&source).expect("the source entry");
    let archive_entry = storage.stat(&archive).expect("the archive entry");
    let expected = ConflictPrompt {
        source,
        target: archive,
        source_size: Some(source_entry.size),
        source_mtime: source_entry.modified,
        target_size: Some(archive_entry.size),
        target_mtime: archive_entry.modified,
        remaining: 1,
    };
    let prompt = conflict_label(&expected);

    let mut run = cursor_run(dir.path(), Arc::clone(&storage), "a.txt");
    assert_eq!(
        run.run(&FileCompress),
        Outcome::NeedsInput(InputSpec::with_initial("Archive name", "a.txt.tar.gz"))
    );
    assert_eq!(
        run.with_answer(&FileCompress, "Archive name", "a.txt.tar.gz"),
        Outcome::Conflict(expected.clone())
    );
    assert!(run.tasks.snapshot().is_empty());
    assert_compress_skip(&mut run, &prompt);

    let mut keep = cursor_run(dir.path(), Arc::clone(&storage), "a.txt");
    assert_eq!(
        keep.with_answer(&FileCompress, "Archive name", "a.txt.tar.gz"),
        Outcome::Conflict(expected)
    );
    assert_eq!(
        keep.with_answer(&FileCompress, &prompt, "keep both"),
        Outcome::Handled
    );
    wait_plan_done(&keep, PlanKind::Compress, "the compress task ends");
    let archive = Location::new_local(dir.path().join("a.txt (1).tar.gz"));
    assert_eq!(
        bower_fs::archive::list(&archive).expect("the archive lists"),
        vec!["a.txt".to_string()]
    );
}

#[test]
fn compress_with_an_absent_target_submits_without_a_conflict_prompt() {
    let dir = tempfile::tempdir().expect("the test directory");
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    write_file(&*storage, dir.path(), "a.txt", 3);
    let mut run = cursor_run(dir.path(), storage, "a.txt");
    assert_eq!(
        run.with_answer(&FileCompress, "Archive name", "fresh.zip"),
        Outcome::Handled
    );
    assert_eq!(run.tasks.snapshot().len(), 1);
}

#[test]
fn compress_custom_conflict_keeps_the_chosen_archive_name() {
    let dir = tempfile::tempdir().expect("the test directory");
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    write_file(&*storage, dir.path(), "a.txt", 3);
    write_file(&*storage, dir.path(), "custom.zip", 5);
    let source = Location::new_local(dir.path().join("a.txt"));
    let archive = Location::new_local(dir.path().join("custom.zip"));
    let source_entry = storage.stat(&source).expect("the source entry");
    let archive_entry = storage.stat(&archive).expect("the archive entry");
    let expected = ConflictPrompt {
        source,
        target: archive,
        source_size: Some(source_entry.size),
        source_mtime: source_entry.modified,
        target_size: Some(archive_entry.size),
        target_mtime: archive_entry.modified,
        remaining: 1,
    };
    let prompt = conflict_label(&expected);
    let mut run = cursor_run(dir.path(), Arc::clone(&storage), "a.txt");
    assert_eq!(
        run.with_answer(&FileCompress, "Archive name", "custom.zip"),
        Outcome::Conflict(expected.clone())
    );
    assert_compress_skip(&mut run, &prompt);

    let mut keep = cursor_run(dir.path(), Arc::clone(&storage), "a.txt");
    assert_eq!(
        keep.with_answer(&FileCompress, "Archive name", "custom.zip"),
        Outcome::Conflict(expected)
    );
    assert_eq!(
        keep.with_answer(&FileCompress, &prompt, "keep both"),
        Outcome::Handled
    );
    wait_plan_done(&keep, PlanKind::Compress, "the compress task ends");
    let archive = Location::new_local(dir.path().join("custom (1).zip"));
    assert_eq!(
        bower_fs::archive::list(&archive).expect("the archive lists"),
        vec!["a.txt".to_string()]
    );
}

#[test]
fn split_archive_suffix_keeps_every_archive_format() {
    let cases = [
        ("notes.tar.zst", "notes", ".tar.zst"),
        ("notes.tzst", "notes", ".tzst"),
        ("notes.tar.xz", "notes", ".tar.xz"),
        ("notes.txz", "notes", ".txz"),
        ("notes.tar.bz2", "notes", ".tar.bz2"),
        ("notes.tbz2", "notes", ".tbz2"),
        ("notes.tar.gz", "notes", ".tar.gz"),
        ("notes.tgz", "notes", ".tgz"),
        ("notes.7z", "notes", ".7z"),
        ("notes.zip", "notes", ".zip"),
        ("notes.tar", "notes", ".tar"),
        ("notes", "notes", ""),
    ];
    for (name, stem, suffix) in cases {
        assert_eq!(
            crate::commands::file_cmds::split_archive_suffix(name),
            (stem, suffix),
            "{name}"
        );
    }
}

/// One storage that gives one Trash listing and one Trash item list (R-9).
struct TrashTestStorage {
    inner: Local,
    listing: Listing,
    items: Vec<TrashItem>,
}

impl Storage for TrashTestStorage {
    fn read_dir(&self, _at: &Location) -> bower_shared::Result<Listing> {
        Ok(self.listing.clone())
    }

    fn trash_items(&self) -> bower_shared::Result<Vec<TrashItem>> {
        Ok(self.items.clone())
    }

    fn stat(&self, at: &Location) -> bower_shared::Result<Entry> {
        self.inner.stat(at)
    }

    fn read_prefix(&self, at: &Location, max: u64) -> bower_shared::Result<Vec<u8>> {
        self.inner.read_prefix(at, max)
    }

    fn read(&self, at: &Location, range: std::ops::Range<u64>) -> bower_shared::Result<BoxReader> {
        self.inner.read(at, range)
    }

    fn write(&self, at: &Location, data: &[u8]) -> bower_shared::Result<()> {
        self.inner.write(at, data)
    }

    fn create_dir(&self, at: &Location) -> bower_shared::Result<()> {
        self.inner.create_dir(at)
    }

    fn create_file(&self, at: &Location) -> bower_shared::Result<()> {
        self.inner.create_file(at)
    }

    fn remove(&self, at: &Location) -> bower_shared::Result<()> {
        self.inner.remove(at)
    }

    fn trash(&self, at: &Location) -> bower_shared::Result<()> {
        self.inner.trash(at)
    }

    fn rename(&self, from: &Location, to: &Location) -> bower_shared::Result<()> {
        self.inner.rename(from, to)
    }

    fn copy(
        &self,
        from: &Location,
        to: &Location,
        watch: Progress,
        cancel: &CancelToken,
    ) -> bower_shared::Result<()> {
        self.inner.copy(from, to, watch, cancel)
    }

    fn symlink(&self, target: &Location, at: &Location) -> bower_shared::Result<()> {
        self.inner.symlink(target, at)
    }

    fn hard_link(&self, from: &Location, to: &Location) -> bower_shared::Result<()> {
        self.inner.hard_link(from, to)
    }

    fn free_space(&self, at: &Location) -> bower_shared::Result<Option<u64>> {
        self.inner.free_space(at)
    }

    fn mounts(&self) -> bower_shared::Result<Vec<Mount>> {
        self.inner.mounts()
    }

    fn watch(&self, at: &Location, sink: WatchSink) -> bower_shared::Result<WatcherHandle> {
        self.inner.watch(at, sink)
    }
}

#[test]
fn trash_browse_populates_metadata_and_merges_per_mount_items() {
    let Some(at) = trash_files_dir() else {
        return;
    };
    let deleted = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    let home_path = at.join("from-home.txt");
    let mount_path = Location::new_local("/mnt/usb/.Trash-1000/files/from-usb.txt");
    let original_home = Location::new_local("/home/ada/from-home.txt");
    let original_mount = Location::new_local("/mnt/usb/from-usb.txt");
    let mut listing = Listing::empty(at.clone(), 0);
    listing.entries = Arc::from(vec![Entry::file("from-home.txt")]);
    let items = vec![
        TrashItem {
            path: home_path.clone(),
            original: Some(original_home.clone()),
            deleted_at: Some(deleted),
        },
        TrashItem {
            path: mount_path.clone(),
            original: Some(original_mount.clone()),
            deleted_at: Some(deleted),
        },
    ];
    let storage: Arc<dyn Storage> = Arc::new(TrashTestStorage {
        inner: Local::new(),
        listing,
        items,
    });
    let mut run = TestRun::with_storage(state(), storage);
    assert_eq!(run.run(&TrashBrowse), Outcome::Handled);
    assert_eq!(
        run.state.trash_meta.get(&home_path),
        Some(&(Some(original_home), Some(deleted)))
    );
    assert_eq!(
        run.state.trash_meta.get(&mount_path),
        Some(&(Some(original_mount), Some(deleted)))
    );
    let pane = active_pane(&run.state);
    let paths: Vec<Location> = pane
        .listing
        .entries
        .iter()
        .map(|entry| pane.at.join(&entry.name))
        .collect();
    assert_eq!(paths.len(), 2, "one entry for each Trash item");
    assert!(paths.contains(&home_path));
    assert!(paths.contains(&mount_path));
}
