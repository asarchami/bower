use super::*;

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

#[test]
fn root_mode_flag_sets_on_a_successful_probe() {
    let dir = tempfile::tempdir().unwrap();
    let script = fake_pkexec(dir.path(), "exit 0");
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
    let dir = tempfile::tempdir().unwrap();
    let script = fake_pkexec(dir.path(), "exit 1");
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
