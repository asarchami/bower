//! Command tests.

use super::*;

#[test]
fn an_undo_of_a_trash_record_restores_the_items() {
    let dir = tempfile::tempdir().expect("the pane directory");
    let home = tempfile::tempdir().expect("the state home");
    let record = Arc::new(RecordStorage::new());
    let storage: Arc<dyn Storage> = record.clone();
    let tasks = engine_with_journal(&storage, home.path());
    let at = Location::new_local(dir.path().join("gone.txt"));
    tasks
        .with_journal(|journal| {
            journal.append(NewRecord::done(
                JournalKind::Trash,
                vec![wire_item(&at, None, 0, 0)],
            ))
        })
        .expect("the engine holds a journal")
        .expect("the record");
    let mut state = empty_state(dir.path());

    assert_eq!(
        run_command(&FileUndo, &mut state, &storage, &tasks),
        Outcome::Handled
    );
    // The restore runs on a task, so the test waits for its end (R-128).
    let views = tasks.snapshot();
    assert_eq!(views.len(), 1);
    let view = tasks.wait(views[0].id, TIMEOUT).expect("the restore ends");
    assert_eq!(view.state, TaskState::Done);
    assert_eq!(record.restores(), vec![vec![at]]);
    let records = tasks.journal_records().expect("the journal records");
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].state, JournalState::Undone);
    assert_eq!(state.undo.redos, vec![records[0].id]);
}

#[test]
fn a_redo_after_an_undo_applies_the_operation_again() {
    let dir = tempfile::tempdir().expect("the pane directory");
    let home = tempfile::tempdir().expect("the state home");
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    let tasks = engine_with_journal(&storage, home.path());
    let from = write_file(&*storage, dir.path(), "a.txt", 4);
    let to = write_file(&*storage, dir.path(), "b.txt", 4);
    let (size, at) = fingerprint(&*storage, &to);
    tasks
        .with_journal(|journal| {
            journal.append(NewRecord::done(
                JournalKind::Move,
                vec![wire_item(&from, Some(&to), size, at)],
            ))
        })
        .expect("the engine holds a journal")
        .expect("the record");
    let mut state = empty_state(dir.path());

    assert_eq!(
        run_command(&FileUndo, &mut state, &storage, &tasks),
        Outcome::Handled
    );
    let first = tasks.snapshot()[0].id;
    let view = tasks.wait(first, TIMEOUT).expect("the undo task ends");
    assert_eq!(view.state, TaskState::Done);
    assert!(
        storage.stat(&from).is_ok(),
        "the undo moved the target back"
    );
    let records = tasks.journal_records().expect("the journal records");
    assert_eq!(records[0].state, JournalState::Undone);

    assert_eq!(
        run_command(&FileRedo, &mut state, &storage, &tasks),
        Outcome::Handled
    );
    let views = tasks.snapshot();
    assert_eq!(views.len(), 2);
    assert_eq!(views[1].kind, PlanKind::Move);
    let view = tasks
        .wait(views[1].id, TIMEOUT)
        .expect("the redo task ends");
    assert_eq!(view.state, TaskState::Done);
    assert!(storage.stat(&to).is_ok(), "the redo moved the target again");
    let records = tasks.journal_records().expect("the journal records");
    assert_eq!(records[0].state, JournalState::Done);
    assert!(state.undo.redos.is_empty());
}

#[test]
fn an_elevated_undo_uses_the_elevated_storage_and_a_normal_undo_uses_the_base() {
    let (base_removes, elevated_removes) = run_elevated_create_undo(true);
    assert!(base_removes.is_empty(), "the base storage runs no item");
    assert_eq!(
        elevated_removes.len(),
        1,
        "the elevated storage runs the plan"
    );

    let (base_removes, elevated_removes) = run_elevated_create_undo(false);
    assert_eq!(base_removes.len(), 1, "the base storage runs the plan");
    assert!(
        elevated_removes.is_empty(),
        "the elevated storage runs no item"
    );
}

#[test]
fn a_partial_task_records_the_items_that_completed() {
    let dir = tempfile::tempdir().expect("the pane directory");
    let home = tempfile::tempdir().expect("the state home");
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    let tasks = engine_with_journal(&storage, home.path());
    let mut items = Vec::new();
    for index in 0..2 {
        let from = write_file(&*storage, dir.path(), &format!("source-{index}.bin"), 3);
        items.push(PlanItem {
            from,
            to: Location::new_local(dir.path().join(format!("target-{index}.bin"))),
            policy: ConflictPolicy::Replace,
        });
    }
    items.push(PlanItem {
        from: Location::new_local(dir.path().join("missing.bin")),
        to: Location::new_local(dir.path().join("target-2.bin")),
        policy: ConflictPolicy::Replace,
    });
    let id = tasks.submit(
        Plan {
            kind: PlanKind::Copy,
            items,
            total_bytes: None,
        },
        Priority::User,
    );
    let view = tasks.wait(id, TIMEOUT).expect("the copy task ends");
    assert!(matches!(view.state, TaskState::Failed(_)));

    let records = tasks.journal_records().expect("the journal records");
    assert_eq!(records.len(), 1);
    assert!(records[0].partial);
    assert_eq!(records[0].kind, JournalKind::Copy);
    assert_eq!(records[0].items.len(), 2);

    let mut state = empty_state(dir.path());
    assert_eq!(
        run_command(&FileUndo, &mut state, &storage, &tasks),
        Outcome::Handled
    );
    let views = tasks.snapshot();
    assert_eq!(views.len(), 2);
    assert_eq!(views[1].kind, PlanKind::Delete);
}

#[test]
fn the_history_command_opens_and_closes_the_overlay() {
    let dir = tempfile::tempdir().expect("the pane directory");
    let home = tempfile::tempdir().expect("the state home");
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    let tasks = engine_with_journal(&storage, home.path());
    let mut state = empty_state(dir.path());

    assert_eq!(
        run_command(&UndoHistory, &mut state, &storage, &tasks),
        Outcome::Handled
    );
    assert!(state.undo_history_open);
    assert_eq!(
        run_command(&UndoHistory, &mut state, &storage, &tasks),
        Outcome::Handled
    );
    assert!(!state.undo_history_open);
}

#[test]
fn a_new_operation_clears_the_redo_stack() {
    let dir = tempfile::tempdir().expect("the pane directory");
    let home = tempfile::tempdir().expect("the state home");
    let record = Arc::new(RecordStorage::new());
    let storage: Arc<dyn Storage> = record.clone();
    let tasks = engine_with_journal(&storage, home.path());
    let at = Location::new_local(dir.path().join("gone.txt"));
    let id = tasks
        .with_journal(|journal| {
            journal.append(NewRecord::done(
                JournalKind::Trash,
                vec![wire_item(&at, None, 0, 0)],
            ))
        })
        .expect("the engine holds a journal")
        .expect("the record");
    let mut state = empty_state(dir.path());

    assert_eq!(
        run_command(&FileUndo, &mut state, &storage, &tasks),
        Outcome::Handled
    );
    assert_eq!(state.undo.redos, vec![id]);

    tasks
        .with_journal(|journal| {
            journal.append(NewRecord::done(
                JournalKind::Copy,
                vec![wire_item(&at, Some(&at), 0, 0)],
            ))
        })
        .expect("the engine holds a journal")
        .expect("the second record");
    assert_eq!(
        state.undo.redos,
        vec![id],
        "the view waits for the next run"
    );

    assert_eq!(
        run_command(&UndoHistory, &mut state, &storage, &tasks),
        Outcome::Handled
    );
    assert!(state.undo.redos.is_empty());
    assert_eq!(state.undo.records.len(), 2);
}
