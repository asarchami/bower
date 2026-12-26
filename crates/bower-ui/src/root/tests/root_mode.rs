use super::*;
use std::time::SystemTime;

/// Write one executable fake `pkexec` script in `dir`.
fn fake_pkexec(dir: &Path, body: &str) -> PathBuf {
    let path = dir.join("pkexec-fake");
    let storage = Local::new();
    let location = Location::new_local(&path);
    storage
        .write(&location, format!("#!/bin/sh\n{body}\n").as_bytes())
        .expect("the script writes");
    storage
        .set_perms(&location, 0o755)
        .expect("the script is executable");
    path
}

/// One root over a temporary directory with a fake `pkexec` helper that runs
/// `body`. The returned directory keeps the helper script alive.
fn root_with_fake_pkexec(body: &str) -> (tempfile::TempDir, Root) {
    let dir = tempfile::tempdir().unwrap();
    let script = fake_pkexec(dir.path(), body);
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    let at = Location::new_local(dir.path());
    let listing = storage.read_dir(&at).unwrap();
    let state = AppState::new(Tab::new(TabId(1), Pane::new(PaneId(1), listing)));
    let mut root = Root::new(state, Theme::default(), handles());
    let elevated = Arc::new(ElevatedStorage::with_pkexec(
        script,
        PathBuf::from("/bin/bower"),
        Some(Duration::from_secs(5)),
    ));
    root.probe_storage = Arc::clone(&elevated);
    root.elevated = elevated;
    (dir, root)
}

#[test]
fn root_mode_flag_sets_on_a_successful_probe() {
    let (_dir, mut root) = root_with_fake_pkexec("exit 0");
    assert!(root.run_command(bower_core::CommandId("pane:elevate"), None));
    assert!(
        wait_until(|| {
            root.poll_root_mode();
            focus_pane(&root.state).is_some_and(|pane| pane.root)
        }),
        "the zero exit sets the flag"
    );
    assert!(root.notifier.is_empty());
}

#[test]
fn root_mode_flag_stays_false_on_a_failed_probe() {
    let (_dir, mut root) = root_with_fake_pkexec("exit 1");
    assert!(root.run_command(bower_core::CommandId("pane:elevate"), None));
    assert!(wait_until(|| {
        root.poll_root_mode();
        !root.probe_pending
    }));
    assert!(!focus_pane(&root.state).expect("the pane").root);
    let notices = root.notifier.snapshot();
    assert_eq!(notices.len(), 1);
    assert_eq!(notices[0].kind, NoticeKind::Error);
    assert!(notices[0].text.contains("root mode"));
}

#[test]
fn root_mode_drop_elevation_clears_the_flag() {
    let mut root = root();
    focus_pane_mut(&mut root.state).expect("the pane").root = true;
    assert!(root.run_command(bower_core::CommandId("pane:drop-elevation"), None));
    assert!(!focus_pane(&root.state).expect("the pane").root);
}

#[test]
fn root_mode_marker_draws_in_the_pane_header() {
    let at = Location::new_local("/tmp/one");
    assert_eq!(pane_header_text(Some(&at), false), None);
    let header = pane_header_text(Some(&at), true).expect("the root marker");
    assert!(header.contains(ROOT_MARKER));
    assert_eq!(pane_header_text(None, true).as_deref(), Some(ROOT_MARKER));
    let archive = Location::from_parts(
        Scheme::Archive {
            container: PathBuf::from("/tmp/a.zip"),
        },
        PathBuf::from("/inner"),
    );
    let both = pane_header_text(Some(&archive), true).expect("the archive and root header");
    assert!(both.contains(ROOT_MARKER));
    assert!(both.contains("a.zip"));
}

#[test]
fn root_mode_archive_pane_rejects_pane_elevate() {
    let mut state = state();
    focus_pane_mut(&mut state).expect("the pane").at = Location::from_parts(
        Scheme::Archive {
            container: PathBuf::from("/tmp/a.zip"),
        },
        PathBuf::from("/"),
    );
    let mut root = Root::new(state, Theme::default(), handles());
    assert!(root.run_command(bower_core::CommandId("pane:elevate"), None));
    assert!(!focus_pane(&root.state).expect("the pane").root);
    let notices = root.notifier.snapshot();
    assert_eq!(notices.len(), 1);
    assert_eq!(notices[0].kind, NoticeKind::Error);
    assert!(notices[0].text.contains("root mode"));
    assert!(!root.probe_pending);
}

#[test]
fn root_mode_navigation_reads_through_elevated_on_a_worker() {
    let dir = tempfile::tempdir().unwrap();
    let base: Arc<dyn Storage> = Arc::new(Local::new());
    let root_at = Location::new_local(dir.path());
    let sub = root_at.join("sub");
    base.create_dir(&sub).unwrap();
    let listing = base.read_dir(&root_at).unwrap();
    let mut state = AppState::new(Tab::new(TabId(1), Pane::new(PaneId(1), listing)));
    focus_pane_mut(&mut state).expect("the pane").root = true;
    let mut root = Root::new(state, Theme::default(), handles());
    let root_only = Listing {
        at: sub.clone(),
        entries: Arc::from(vec![Entry::file("root-only.txt")]),
        generation: 1,
        readable: true,
        truncated: false,
    };
    let (gated, entered, release) = TestStorage::gated(root_only);
    let gated = Arc::new(gated);
    root.elevated = gated;
    let start = Instant::now();
    assert!(root.run_command(bower_core::CommandId("pane:enter"), None));
    assert!(
        start.elapsed() < Duration::from_millis(500),
        "the key does not wait for the helper"
    );
    assert!(
        entered.recv_timeout(Duration::from_secs(2)).is_ok(),
        "the worker read starts"
    );
    assert_eq!(
        focus_pane(&root.state).expect("the pane").at,
        root_at,
        "the pane waits for the read"
    );
    release.send(()).unwrap();
    assert!(wait_until(|| {
        root.poll_root_mode();
        focus_pane(&root.state).expect("the pane").at == sub
    }));
    assert_eq!(boot_rows(&root.state), ["root-only.txt"]);
}

#[test]
fn root_mode_retry_row_appears_and_retry_runs() {
    let dir = tempfile::tempdir().unwrap();
    let local = Local::new();
    for index in 0..2 {
        local
            .write(
                &Location::new_local(dir.path().join(format!("source-{index}.bin"))),
                b"source",
            )
            .unwrap();
    }
    let base = Arc::new(TestStorage::denying("source-1.bin"));
    let elevated = Arc::new(TestStorage::new());
    let base_dyn: Arc<dyn Storage> = base.clone();
    let elevated_dyn: Arc<dyn Storage> = elevated.clone();
    let at = Location::new_local(dir.path());
    let listing = base_dyn.read_dir(&at).unwrap();
    let state = AppState::new(Tab::new(TabId(1), Pane::new(PaneId(1), listing)));
    let mut handles = handles();
    handles.storage = base_dyn;
    handles.tasks = TaskEngine::new(1, Arc::clone(&handles.storage));
    let mut root = Root::new(state, Theme::default(), handles);
    root.elevated = elevated_dyn;
    let items: Vec<bower_core::PlanItem> = (0..2)
        .map(|index| bower_core::PlanItem {
            from: Location::new_local(dir.path().join(format!("source-{index}.bin"))),
            to: Location::new_local(dir.path().join(format!("target-{index}.bin"))),
            policy: bower_core::ConflictPolicy::Replace,
        })
        .collect();
    let plan = bower_core::Plan {
        kind: bower_core::PlanKind::Copy,
        items,
        total_bytes: None,
    };
    let id = root.tasks.submit(plan, bower_core::Priority::User);
    let view = root
        .tasks
        .wait(id, Duration::from_secs(5))
        .expect("the denied task ends");
    assert!(matches!(view.state, TaskState::Failed(_)));
    assert_eq!(base.copied(), vec!["source-0.bin"]);
    root.poll_root_mode();
    let row = root.input.as_ref().expect("the retry confirm row");
    assert!(row.prompt.contains("Retry"));
    assert_eq!(root.overlay, Overlay::Input);
    root.input_text = "yes".to_string();
    assert_eq!(root.input_key("Enter"), Some(true));
    assert!(
        wait_until(|| elevated.copied().iter().any(|item| item == "source-1.bin")),
        "the retry copies the failed and unstarted items"
    );
    assert_eq!(base.copied(), vec!["source-0.bin"]);
    assert_eq!(elevated.copied(), vec!["source-1.bin"]);
    assert!(root.input.is_none());
    root.refresh_overlays();
    assert!(root.input.is_none(), "the app asks one time");
}

#[test]
fn async_pane_enter_reads_off_thread_and_updates_disk_space() {
    let dir = tempfile::tempdir().unwrap();
    let storage = Local::new();
    let root_at = Location::new_local(dir.path());
    let sub = root_at.join("sub");
    storage.create_dir(&sub).unwrap();
    let listing = storage.read_dir(&root_at).unwrap();
    let state = AppState::new(Tab::new(TabId(1), Pane::new(PaneId(1), listing)));
    let mut window_handles = handles();
    window_handles.async_local_reads = true;
    let mut root = Root::new(state, Theme::default(), window_handles);
    let sub_listing = Listing {
        at: sub.clone(),
        entries: Arc::from(vec![Entry::file("inside.txt")]),
        generation: 1,
        readable: true,
        truncated: false,
    };
    let (entered_tx, entered_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    let space = bower_fs::DiskSpace {
        free: 1024,
        total: 4096,
    };
    let fake = Arc::new(TestStorage::new().with_disk_space(space));
    fake.push_read(ReadStep {
        result: Ok(sub_listing),
        entered: Some(entered_tx),
        release: Some(release_rx),
    });
    root.storage = fake;
    let start = Instant::now();
    assert!(root.run_command(bower_core::CommandId("pane:enter"), None));
    assert!(
        start.elapsed() < Duration::from_millis(500),
        "the key does not wait for the read"
    );
    assert_eq!(
        focus_pane(&root.state).expect("the pane").at,
        root_at,
        "the pane waits for the read"
    );
    assert!(
        entered_rx.recv_timeout(Duration::from_secs(2)).is_ok(),
        "the worker read starts"
    );
    release_tx.send(()).unwrap();
    assert!(wait_until(|| {
        root.poll_root_mode();
        focus_pane(&root.state).expect("the pane").at == sub
    }));
    assert_eq!(root.state.disk_space.get(&PaneId(1)), Some(&space));
    assert_eq!(boot_rows(&root.state), ["inside.txt"]);
}

#[test]
fn async_second_navigation_drops_the_stale_first_reply() {
    let dir = tempfile::tempdir().unwrap();
    let storage = Local::new();
    let root_at = Location::new_local(dir.path());
    let one = root_at.join("one");
    let two = root_at.join("two");
    storage.create_dir(&one).unwrap();
    storage.create_dir(&two).unwrap();
    let listing = storage.read_dir(&root_at).unwrap();
    let state = AppState::new(Tab::new(TabId(1), Pane::new(PaneId(1), listing)));
    let mut window_handles = handles();
    window_handles.async_local_reads = true;
    let mut root = Root::new(state, Theme::default(), window_handles);
    let first_listing = Listing {
        at: one.clone(),
        entries: Arc::from(vec![Entry::file("first.txt")]),
        generation: 1,
        readable: true,
        truncated: false,
    };
    let second_listing = Listing {
        at: two.clone(),
        entries: Arc::from(vec![Entry::file("second.txt")]),
        generation: 1,
        readable: true,
        truncated: false,
    };
    let (entered_tx, entered_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    let fake = Arc::new(TestStorage::new());
    fake.push_read(ReadStep {
        result: Ok(first_listing),
        entered: Some(entered_tx),
        release: Some(release_rx),
    });
    fake.push_read(ReadStep {
        result: Ok(second_listing),
        entered: None,
        release: None,
    });
    root.storage = fake;
    assert!(root.run_command(bower_core::CommandId("pane:enter"), None));
    assert!(
        entered_rx.recv_timeout(Duration::from_secs(2)).is_ok(),
        "the first worker read starts"
    );
    let two_index = focus_pane(&root.state)
        .expect("the pane")
        .listing
        .entries
        .iter()
        .position(|entry| entry.name_lossy() == "two")
        .expect("the listing holds two");
    focus_pane_mut(&mut root.state).expect("the pane").cursor = two_index;
    assert!(root.run_command(bower_core::CommandId("pane:enter"), None));
    assert!(wait_until(|| {
        root.poll_root_mode();
        focus_pane(&root.state).expect("the pane").at == two
    }));
    release_tx.send(()).unwrap();
    assert!(
        wait_until(|| lock_value(&root.read_slot).is_some()),
        "the stale worker writes its reply"
    );
    root.poll_root_mode();
    assert_eq!(
        focus_pane(&root.state).expect("the pane").at,
        two,
        "the second target stays"
    );
    assert_eq!(boot_rows(&root.state), ["second.txt"]);
}

#[test]
fn async_failed_history_back_keeps_the_history() {
    let dir = tempfile::tempdir().unwrap();
    let storage = Local::new();
    let root_at = Location::new_local(dir.path());
    let listing = storage.read_dir(&root_at).unwrap();
    let mut state = AppState::new(Tab::new(TabId(1), Pane::new(PaneId(1), listing)));
    let missing = root_at.join("gone");
    let later = root_at.join("later");
    let pane = focus_pane_mut(&mut state).expect("the pane");
    pane.history.back.push(missing.clone());
    pane.history.forward.push(later.clone());
    let before_back = pane.history.back.clone();
    let before_forward = pane.history.forward.clone();
    let mut window_handles = handles();
    window_handles.async_local_reads = true;
    let mut root = Root::new(state, Theme::default(), window_handles);
    root.storage = Arc::new(TestStorage::new());
    assert!(root.run_command(bower_core::CommandId("pane:history-back"), None));
    assert!(wait_until(|| {
        root.poll_root_mode();
        !root.read_pending
    }));
    let pane = focus_pane(&root.state).expect("the pane");
    assert_eq!(pane.at, root_at, "the pane stays on the failed target");
    assert_eq!(pane.history.back, before_back, "the back stack stays");
    assert_eq!(
        pane.history.forward, before_forward,
        "the forward stack stays"
    );
    assert!(
        root.notifier
            .snapshot()
            .iter()
            .any(|notice| notice.kind == NoticeKind::Error)
    );
}

#[test]
fn elevation_disabled_skips_probe_and_retry_prompt() {
    let (_dir, mut root) = root_with_fake_pkexec("exit 0");
    root.state.config.elevation_enabled = false;
    root.start_elevation_probe();
    assert!(!root.probe_pending);
    root.prompt_retry_row();
    assert!(root.input.is_none());
    assert!(root.run_command(bower_core::CommandId("pane:elevate"), None));
    assert!(
        root.notifier
            .snapshot()
            .iter()
            .any(|notice| notice.text.contains("elevation is disabled"))
    );
}

#[test]
fn async_trash_browse_merges_trash_items_and_populates_metadata() {
    let dir = tempfile::tempdir().unwrap();
    let storage = Local::new();
    let root_at = Location::new_local(dir.path());
    let listing = storage.read_dir(&root_at).unwrap();
    let state = AppState::new(Tab::new(TabId(1), Pane::new(PaneId(1), listing)));
    let mut window_handles = handles();
    window_handles.async_local_reads = true;
    let mut root = Root::new(state, Theme::default(), window_handles);
    let trash_path = Location::new_local("/tmp/fake-trash/files/item.txt");
    let original = Location::new_local("/mnt/usb/item.txt");
    let deleted_at = Some(SystemTime::UNIX_EPOCH + Duration::from_secs(123));
    let fake = TestStorage::new()
        .with_read_listing(Listing::empty(
            Location::new_local("/tmp/fake-trash/files"),
            1,
        ))
        .with_trash_items(vec![bower_fs::storage::TrashItem {
            path: trash_path.clone(),
            original: Some(original.clone()),
            deleted_at,
        }]);
    root.storage = Arc::new(fake);
    assert!(root.run_command(bower_core::CommandId("trash:browse"), None));
    assert!(wait_until(|| {
        root.poll_root_mode();
        !root.read_pending
    }));
    assert_eq!(
        root.state.trash_meta.get(&trash_path),
        Some(&(Some(original), deleted_at))
    );
    let pane = focus_pane(&root.state).expect("the pane");
    assert_eq!(pane.listing.entries.len(), 1);
    assert_eq!(pane.listing.entries[0].modified, deleted_at);
}
