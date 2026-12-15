use super::*;

#[test]
fn a_finished_paste_task_clears_the_cut_register_with_one_notice() {
    let dir = tempfile::tempdir().unwrap();
    let mut root = Root::new(entered_state(&dir), Theme::default(), handles());
    let from = Location::new_local(dir.path().join("top.txt"));
    let to = Location::new_local(dir.path().join("copy.txt"));
    let plan = bower_core::Plan {
        kind: bower_core::PlanKind::Copy,
        items: vec![bower_core::PlanItem {
            from: from.clone(),
            to,
            policy: bower_core::ConflictPolicy::Replace,
        }],
        total_bytes: None,
    };
    let id = root.tasks.submit(plan, bower_core::Priority::User);
    let view = root
        .tasks
        .wait(id, std::time::Duration::from_secs(2))
        .expect("the copy task ends");
    assert_eq!(view.state, bower_core::TaskState::Done);
    root.state.register = bower_core::Register {
        items: vec![from],
        cut: true,
    };
    root.state.paste_task = Some(id);
    root.refresh_overlays();
    assert!(root.state.register.is_empty(), "the cut register clears");
    assert!(!root.state.register.cut);
    assert_eq!(root.state.paste_task, None);
    let notices = root.notifier.snapshot();
    assert_eq!(notices.len(), 1, "the paste shows one notice");
    assert_eq!(notices[0].kind, NoticeKind::Info);
    // A later draw reports nothing, so the notice stays one line.
    root.refresh_overlays();
    assert_eq!(root.notifier.snapshot().len(), 1);
}

#[test]
fn the_task_tick_opens_the_retry_row_and_keeps_an_open_palette() {
    let dir = tempfile::tempdir().unwrap();
    let local = Local::new();
    local
        .write(
            &Location::new_local(dir.path().join("source.bin")),
            b"source",
        )
        .unwrap();
    let base = Arc::new(TestStorage::denying("source.bin"));
    let base_dyn: Arc<dyn Storage> = base.clone();
    let at = Location::new_local(dir.path());
    let listing = base_dyn.read_dir(&at).unwrap();
    let state = AppState::new(Tab::new(TabId(1), Pane::new(PaneId(1), listing)));
    let mut handles = handles();
    handles.storage = base_dyn;
    handles.tasks = TaskEngine::new(1, Arc::clone(&handles.storage));
    let mut root = Root::new(state, Theme::default(), handles);
    let plan = bower_core::Plan {
        kind: bower_core::PlanKind::Copy,
        items: vec![bower_core::PlanItem {
            from: Location::new_local(dir.path().join("source.bin")),
            to: Location::new_local(dir.path().join("target.bin")),
            policy: bower_core::ConflictPolicy::Replace,
        }],
        total_bytes: None,
    };
    let id = root.tasks.submit(plan, bower_core::Priority::User);
    let view = root
        .tasks
        .wait(id, Duration::from_secs(5))
        .expect("the denied task ends");
    assert!(matches!(view.state, TaskState::Failed(_)));
    root.state.palette_open = true;
    root.tick_tasks();
    assert!(root.input.is_none(), "the palette keeps the retry row");
    root.state.palette_open = false;
    root.tick_tasks();
    assert!(root.input.is_some());
    assert_eq!(root.overlay, Overlay::Input);
}

#[test]
fn the_task_tick_refreshes_the_folder_size_status_field() {
    let dir = tempfile::tempdir().unwrap();
    let storage = bower_fs::Local::new();
    let at = Location::new_local(dir.path());
    let sub = at.join("sub");
    storage.create_dir(&sub).unwrap();
    storage.write(&sub.join("a.bin"), &[1u8; 10]).unwrap();
    let listing = storage.read_dir(&at).unwrap();
    let state = AppState::new(Tab::new(TabId(1), Pane::new(PaneId(1), listing)));
    let mut root = Root::new(state, Theme::default(), handles());
    assert_eq!(StatusView::new(root.state.status()).fields.folder_size, "-");
    let plan = bower_core::Plan {
        kind: bower_core::PlanKind::FolderSize,
        items: vec![bower_core::PlanItem {
            from: sub.clone(),
            to: sub,
            policy: bower_core::ConflictPolicy::Replace,
        }],
        total_bytes: None,
    };
    let id = root.tasks.submit(plan, bower_core::Priority::User);
    let view = root
        .tasks
        .wait(id, Duration::from_secs(5))
        .expect("the folder size task ends");
    assert_eq!(view.state, TaskState::Done);
    root.tick_tasks();
    let status = StatusView::new(root.state.status());
    assert_eq!(status.fields.folder_size, "10 B");
}

#[test]
fn a_done_task_reloads_the_pane_listing() {
    let dir = tempfile::tempdir().unwrap();
    let local = Local::new();
    let at = Location::new_local(dir.path());
    let source = at.join("source.bin");
    local.write(&source, b"data").unwrap();
    let next = Listing {
        at: at.clone(),
        entries: Arc::from(vec![Entry::file("after.txt")]),
        generation: 2,
        readable: true,
        truncated: false,
    };
    let mut fake = TestStorage::new();
    fake.read_listing = Some(next);
    let storage: Arc<dyn Storage> = Arc::new(fake);
    let before = Listing {
        at: at.clone(),
        entries: Arc::from(vec![Entry::file("before.txt")]),
        generation: 1,
        readable: true,
        truncated: false,
    };
    let state = AppState::new(Tab::new(TabId(1), Pane::new(PaneId(1), before)));
    let mut handles = handles();
    handles.storage = storage;
    handles.tasks = TaskEngine::new(1, Arc::clone(&handles.storage));
    let mut root = Root::new(state, Theme::default(), handles);
    let plan = bower_core::Plan {
        kind: bower_core::PlanKind::Copy,
        items: vec![bower_core::PlanItem {
            from: source,
            to: at.join("target.bin"),
            policy: bower_core::ConflictPolicy::Replace,
        }],
        total_bytes: None,
    };
    let id = root.tasks.submit(plan, bower_core::Priority::User);
    let view = root
        .tasks
        .wait(id, Duration::from_secs(5))
        .expect("the task ends");
    assert_eq!(view.state, TaskState::Done);
    assert_eq!(boot_rows(&root.state), ["before.txt"]);
    root.tick_tasks();
    assert_eq!(boot_rows(&root.state), ["after.txt"]);
}
