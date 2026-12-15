use super::*;

/// Open the undo history through the state, so a test holds no window
/// (R-129).
fn open_history(root: &mut Root) {
    root.state.undo_history_open = true;
    root.refresh_overlays();
}

#[test]
fn the_history_overlay_opens_from_the_flag_and_draws_one_empty_row() {
    let mut root = root();
    assert_eq!(root.overlay, Overlay::None);
    open_history(&mut root);
    assert_eq!(root.overlay, Overlay::History);
    assert!(root.overlay_element().is_some());
    assert!(root.history.rows.is_empty());
    let lines = root.history.lines();
    assert_eq!(lines.len(), 1, "an empty journal draws one row");
    assert_eq!(lines[0].text, crate::undo::EMPTY_ROW);
    assert_eq!(root.history.action(), None);
}

#[test]
fn esc_closes_the_history_overlay() {
    let mut root = root();
    open_history(&mut root);
    assert!(root.on_key("Esc", false, false, false));
    assert!(!root.state.undo_history_open);
    assert_eq!(root.overlay, Overlay::None);
    assert!(root.overlay_element().is_none());
}

/// The journal item of one local path, with its size and its time (D-99).
fn journal_item(storage: &bower_fs::Local, at: &std::path::Path) -> JournalItem {
    use std::os::unix::ffi::OsStrExt;
    let entry = storage
        .stat(&Location::new_local(at))
        .expect("the stat of the entry");
    JournalItem {
        from: WireLocation {
            scheme: SchemeTag::Local,
            container: None,
            path: at.as_os_str().as_bytes().to_vec(),
        },
        to: None,
        backup: None,
        size: entry.size,
        mtime_ns: entry
            .modified
            .and_then(|at| at.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|since| since.as_nanos() as i128)
            .unwrap_or(0),
        inode: 0,
        old: Some(OldMeta {
            mode: 0o644,
            uid: 0,
            gid: 0,
            atime_ns: 0,
            mtime_ns: 0,
        }),
        new: None,
    }
}

/// One root over `state()`, with a journal of two mode records for two
/// new files, and the history overlay open (R-129).
fn history_root(dir: &tempfile::TempDir) -> Root {
    let storage = bower_fs::Local::new();
    let paths = [dir.path().join("one.txt"), dir.path().join("two.txt")];
    for at in &paths {
        storage
            .write(&Location::new_local(at), b"one")
            .expect("one file");
    }
    let mut journal = Journal::load(Some(dir.path().join("state"))).expect("one journal");
    for at in &paths {
        let item = journal_item(&storage, at);
        journal
            .append(NewRecord::done(JournalKind::SetMode, vec![item]))
            .expect("one record");
    }
    let mut handles = handles();
    let tasks = handles.tasks.attach_journal(journal);
    handles.tasks = tasks;
    let mut root = Root::new(state(), Theme::default(), handles);
    assert!(root.run_command(bower_core::CommandId("undo:history"), None));
    root.refresh_overlays();
    root
}

#[test]
fn the_history_cursor_moves_and_enter_undoes_the_done_rows_above_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut root = history_root(&dir);
    assert_eq!(root.overlay, Overlay::History);
    assert_eq!(root.history.rows.len(), 2);
    assert_eq!(root.state.undo.records.len(), 2);
    // The newer record sits first, so `j` moves toward the older one.
    assert_eq!(root.history.cursor, 0);
    assert!(root.on_key("j", false, false, false));
    assert_eq!(root.history.cursor, 1);
    assert!(root.on_key("j", false, false, false));
    assert_eq!(root.history.cursor, 1, "the cursor stops at the last row");
    assert!(root.on_key("k", false, false, false));
    assert_eq!(root.history.cursor, 0);
    assert!(root.on_key("j", false, false, false));
    // Enter sends one step for each done row above the target (R-129).
    assert!(root.on_key("Enter", false, false, false));
    let states: Vec<JournalState> = root
        .state
        .undo
        .records
        .iter()
        .map(|record| record.state)
        .collect();
    assert_eq!(states, [JournalState::Undone, JournalState::Undone]);
    assert!(root.notifier.is_empty(), "each step took effect");
    assert_eq!(root.overlay, Overlay::History, "the panel stays open");
}

#[test]
fn enter_on_an_undone_row_stops_at_the_first_failed_step() {
    let dir = tempfile::tempdir().unwrap();
    let mut root = history_root(&dir);
    // The first undo leaves the newer record undone.
    assert!(root.on_key("Enter", false, false, false));
    assert_eq!(root.state.undo.records[1].state, JournalState::Undone);
    assert!(root.notifier.is_empty());
    assert_eq!(root.history.cursor, 0);
    // A mode record holds no redo value, so the redo refuses (R-129).
    assert!(root.on_key("Enter", false, false, false));
    assert_eq!(
        root.state.undo.records[1].state,
        JournalState::Undone,
        "a refused step changes no record"
    );
    let notices = root.notifier.snapshot();
    assert_eq!(notices.len(), 1);
    assert_eq!(notices[0].kind, NoticeKind::Error);
}

/// The journal item of one done Copy record for the file `at` (R-128).
///
/// The `to` path keeps the fingerprint of the file at `at`.
fn copy_item(storage: &bower_fs::Local, at: &std::path::Path) -> JournalItem {
    use std::os::unix::ffi::OsStrExt;
    let entry = storage
        .stat(&Location::new_local(at))
        .expect("the stat of the entry");
    let wire = |path: &std::path::Path| WireLocation {
        scheme: SchemeTag::Local,
        container: None,
        path: path.as_os_str().as_bytes().to_vec(),
    };
    JournalItem {
        from: wire(&at.with_file_name("source.txt")),
        to: Some(wire(at)),
        backup: None,
        size: entry.size,
        mtime_ns: entry
            .modified
            .and_then(|at| at.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|since| since.as_nanos() as i128)
            .unwrap_or(0),
        inode: 0,
        old: None,
        new: None,
    }
}

/// One root with a journal of two done Copy records and the history
/// overlay open (R-129).
fn copy_history_root(dir: &tempfile::TempDir) -> Root {
    let storage = bower_fs::Local::new();
    let paths = [dir.path().join("one.txt"), dir.path().join("two.txt")];
    for at in &paths {
        storage
            .write(&Location::new_local(at), b"one")
            .expect("one file");
    }
    let mut journal = Journal::load(Some(dir.path().join("state"))).expect("one journal");
    for at in &paths {
        let item = copy_item(&storage, at);
        journal
            .append(NewRecord::done(JournalKind::Copy, vec![item]))
            .expect("one record");
    }
    let mut handles = handles();
    let tasks = handles.tasks.attach_journal(journal);
    handles.tasks = tasks;
    let mut root = Root::new(state(), Theme::default(), handles);
    assert!(root.run_command(bower_core::CommandId("undo:history"), None));
    root.refresh_overlays();
    root
}

#[test]
fn a_history_walk_runs_two_plan_steps_in_order() {
    let dir = tempfile::tempdir().expect("the test directory");
    let mut root = copy_history_root(&dir);
    assert_eq!(root.history.rows.len(), 2);
    assert!(root.on_key("j", false, false, false));
    assert_eq!(root.history.cursor, 1);
    assert!(root.on_key("Enter", false, false, false));
    assert_eq!(root.tasks.snapshot().len(), 1);
    let first = root.tasks.snapshot()[0].id;
    let view = root
        .tasks
        .wait(first, std::time::Duration::from_secs(5))
        .expect("the first task ends");
    assert_eq!(view.state, TaskState::Done);
    assert!(
        !dir.path().join("two.txt").exists(),
        "the newer record undoes first"
    );
    assert!(
        dir.path().join("one.txt").exists(),
        "the older record waits"
    );
    assert_eq!(root.state.undo.records[1].state, JournalState::Undone);
    assert_eq!(root.state.undo.records[0].state, JournalState::Done);
    assert_eq!(
        root.state.pending_undo_walk,
        vec![root.state.undo.records[0].id]
    );

    root.tick_tasks();
    assert_eq!(root.tasks.snapshot().len(), 2);
    let second = root.tasks.snapshot()[1].id;
    let view = root
        .tasks
        .wait(second, std::time::Duration::from_secs(5))
        .expect("the second task ends");
    assert_eq!(view.state, TaskState::Done);
    assert!(
        !dir.path().join("one.txt").exists(),
        "the older record undoes next"
    );
    assert_eq!(root.state.undo.records[0].state, JournalState::Undone);
    assert!(root.state.pending_undo_walk.is_empty());
    assert!(!root.state.pending_undo_redo);
    assert!(root.state.pending_undo_task.is_none());
    assert!(root.notifier.is_empty());
}

#[test]
fn a_history_walk_stops_and_clears_on_the_first_failure() {
    let dir = tempfile::tempdir().expect("the test directory");
    let mut root = copy_history_root(&dir);
    bower_fs::Local::new()
        .write(&Location::new_local(dir.path().join("one.txt")), b"changed")
        .expect("change the older target");
    assert!(root.on_key("j", false, false, false));
    assert!(root.on_key("Enter", false, false, false));
    let first = root.tasks.snapshot()[0].id;
    let view = root
        .tasks
        .wait(first, std::time::Duration::from_secs(5))
        .expect("the first task ends");
    assert_eq!(view.state, TaskState::Done);
    assert!(!dir.path().join("two.txt").exists());

    root.tick_tasks();
    let notices = root.notifier.snapshot();
    assert_eq!(notices.len(), 1);
    assert_eq!(notices[0].kind, NoticeKind::Error);
    assert!(notices[0].text.contains("changed after the operation"));
    assert_eq!(root.state.undo.records[0].state, JournalState::Done);
    assert!(root.state.pending_undo_walk.is_empty());
    assert!(!root.state.pending_undo_redo);
    assert!(root.state.pending_undo_task.is_none());
    assert_eq!(root.tasks.snapshot().len(), 1, "no second task starts");
}
