use super::*;

/// The preview rules of one shell script, which runs through `sh`
/// (R-100, R-101).
fn shell_preview(script: &str) -> bower_core::PreviewRules {
    bower_core::PreviewRules {
        program: "/bin/sh".to_string(),
        overlay_args: vec![
            "-c".to_string(),
            script.to_string(),
            "bower-preview-stub".to_string(),
        ],
        ..bower_core::PreviewRules::default()
    }
}

/// The text of one small file, through the local storage (R-101).
fn read_text(path: &std::path::Path) -> String {
    let storage = bower_fs::Local::new();
    let at = Location::new_local(path);
    let bytes = storage.read_prefix(&at, 4096).unwrap_or_default();
    String::from_utf8_lossy(&bytes).into_owned()
}

#[test]
fn one_preview_child_starts_and_clears_the_handle_after_the_exit() {
    let dir = tempfile::tempdir().unwrap();
    let marker = dir.path().join("runs");
    let script = format!("printf '%s\\n' \"$1\" >> \"{}\"", marker.display());
    let mut root = preview_root(&dir, shell_preview(&script));
    let id = bower_core::CommandId("preview:open");
    assert!(root.run_command(id, None));
    assert!(
        root.preview_child.is_some(),
        "the first request keeps one child"
    );
    let notices = root.notifier.snapshot();
    assert_eq!(notices.len(), 1);
    assert_eq!(notices[0].kind, NoticeKind::Info);
    assert!(notices[0].text.contains("alpha.txt"));
    // The stub writes its one argument, then exits (R-100, R-101).
    let shown = Location::new_local(dir.path().join("alpha.txt")).to_string();
    assert!(
        wait_until(|| read_text(&marker) == format!("{shown}\n")),
        "the stub writes the one argument"
    );
    assert!(
        wait_until(|| {
            root.sync_preview_child();
            root.preview_child.is_none()
        }),
        "the handle clears after the exit"
    );
    // The next request works after the exit (R-99).
    assert!(root.run_command(id, None));
    assert!(root.preview_child.is_some());
}

#[test]
fn a_second_preview_child_while_one_runs_is_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let marker = dir.path().join("runs");
    let script = format!("printf '%s\\n' \"$1\" >> \"{}\"\nsleep 5", marker.display());
    let mut root = preview_root(&dir, shell_preview(&script));
    let id = bower_core::CommandId("preview:open");
    assert!(root.run_command(id, None));
    assert!(root.preview_child.is_some());
    assert!(
        wait_until(|| read_text(&marker).lines().count() == 1),
        "the first child starts"
    );
    assert!(root.run_command(id, None));
    assert!(
        root.preview_child.is_some(),
        "the first child keeps the slot"
    );
    let notices = root.notifier.snapshot();
    assert_eq!(notices.len(), 2);
    assert_eq!(notices[1].kind, NoticeKind::Error);
    assert_eq!(notices[1].text, "a preview is open");
    // The rejected request starts no process (R-99).
    std::thread::sleep(std::time::Duration::from_millis(100));
    assert_eq!(read_text(&marker).lines().count(), 1);
}

/// One root over a started preview child that writes `start` to the marker
/// file, and the path of that marker.
fn started_preview_root(dir: &tempfile::TempDir) -> (std::path::PathBuf, Root) {
    let marker = dir.path().join("runs");
    let script = format!("printf 'start\\n' >> \"{}\"\nsleep 5", marker.display());
    let mut root = preview_root(dir, shell_preview(&script));
    assert!(root.run_command(bower_core::CommandId("preview:open"), None));
    assert!(root.preview_child.is_some());
    assert!(
        wait_until(|| read_text(&marker) == "start\n"),
        "the child starts"
    );
    (marker, root)
}

#[test]
fn q_kills_the_preview_child_and_clears_the_handle() {
    let dir = tempfile::tempdir().unwrap();
    let (_marker, mut root) = started_preview_root(&dir);
    assert!(root.on_key("q", false, false, false));
    assert!(root.preview_child.is_none(), "q clears the preview handle");
}

#[test]
fn esc_kills_the_preview_child_and_clears_the_handle() {
    let dir = tempfile::tempdir().unwrap();
    let (_marker, mut root) = started_preview_root(&dir);
    assert!(root.on_key("Esc", false, false, false));
    assert!(
        root.preview_child.is_none(),
        "Esc clears the preview handle"
    );
}

#[test]
fn a_missing_preview_child_program_gives_one_error_notice() {
    let dir = tempfile::tempdir().unwrap();
    let rules = bower_core::PreviewRules {
        program: "bower-no-such-preview-program".to_string(),
        ..bower_core::PreviewRules::default()
    };
    let mut root = preview_root(&dir, rules);
    assert!(root.run_command(bower_core::CommandId("preview:open"), None));
    assert!(
        root.preview_child.is_none(),
        "a missing program starts no child"
    );
    let notices = root.notifier.snapshot();
    assert_eq!(notices.len(), 1);
    assert_eq!(notices[0].kind, NoticeKind::Error);
    assert!(notices[0].text.contains("bower-no-such-preview-program"));
}

#[test]
fn archive_preview_temp_is_removed_after_the_child_exits() {
    let dir = tempfile::tempdir().unwrap();
    let storage = bower_fs::Local::new();
    let temp_path = dir.path().join("preview-temp.txt");
    storage
        .write(&Location::new_local(&temp_path), b"the inner file")
        .unwrap();
    let mut root = preview_root(&dir, shell_preview("true"));
    let spec = ProcessSpec {
        program: "/bin/sh".to_string(),
        args: vec!["-c".to_string(), "true".to_string()],
        cwd: dir.path().to_path_buf(),
        mode: SpawnMode::Wait,
        temp_path: Some(temp_path.clone()),
    };
    root.start_request(spec);
    assert!(root.preview_child.is_some(), "the preview child starts");
    assert!(
        wait_until(|| storage.stat(&Location::new_local(&temp_path)).is_err()),
        "the preview exit removes the temp path"
    );
}

#[test]
fn archive_open_temp_stays_until_the_next_start() {
    let dir = tempfile::tempdir().unwrap();
    let storage = bower_fs::Local::new();
    let temp_path = dir.path().join("open-temp.txt");
    storage
        .write(&Location::new_local(&temp_path), b"the inner file")
        .unwrap();
    let mut root = Root::new(state(), Theme::default(), handles());
    let spec = ProcessSpec {
        program: "/bin/sh".to_string(),
        args: vec!["-c".to_string(), "true".to_string()],
        cwd: dir.path().to_path_buf(),
        mode: SpawnMode::Detached,
        temp_path: Some(temp_path.clone()),
    };
    root.start_request(spec);
    assert!(
        storage.stat(&Location::new_local(&temp_path)).is_ok(),
        "a detached open keeps its temp"
    );
}

/// The preview runtime root folder, created when it does not exist yet.
fn runtime_root(storage: &dyn Storage) -> std::io::Result<Location> {
    let root = Location::new_local(bower_core::preview::runtime_root_dir());
    for _ in 0..100 {
        if storage.stat(&root).is_ok() || storage.create_dir(&root).is_ok() {
            return Ok(root);
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    Err(std::io::Error::other(
        "the test creates the preview runtime root",
    ))
}

/// Write one marker in `folder`, with retries when a parallel root start
/// removes the folder first (R-12).
fn write_runtime_marker(
    storage: &dyn Storage,
    folder: &Location,
    name: &str,
) -> std::io::Result<Location> {
    let marker = folder.join(name);
    for _ in 0..100 {
        if storage.stat(folder).is_err() {
            let _ = storage.create_dir(folder);
        }
        if storage.write(&marker, b"open temp").is_ok() {
            return Ok(marker);
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    Err(std::io::Error::other("the test writes the runtime marker"))
}

#[test]
fn root_start_removes_a_dead_pid_preview_folder() -> Result<(), Box<dyn std::error::Error>> {
    let storage = bower_fs::Local::new();
    let root = runtime_root(&storage)?;
    let dead_pid = u32::MAX.to_string();
    let dead = root.join(&dead_pid);
    write_runtime_marker(&storage, &dead, "dead-preview-temp.txt")?;
    let _root = Root::new(state(), Theme::default(), handles());
    assert!(
        storage.stat(&dead).is_err(),
        "the start removes the folder of a dead process"
    );
    Ok(())
}

#[test]
fn root_start_preserves_a_live_pid_preview_folder() -> Result<(), Box<dyn std::error::Error>> {
    let storage = bower_fs::Local::new();
    let root = runtime_root(&storage)?;
    let live_pid = std::os::unix::process::parent_id().to_string();
    let live = root.join(&live_pid);
    let marker = write_runtime_marker(&storage, &live, "live-preview-temp.txt")?;
    let _root = Root::new(state(), Theme::default(), handles());
    assert!(
        storage.stat(&marker).is_ok(),
        "the start keeps the folder of a live process"
    );
    let _ = storage.remove(&live);
    Ok(())
}

#[test]
fn dropping_the_root_removes_the_current_pid_preview_folder()
-> Result<(), Box<dyn std::error::Error>> {
    let storage = bower_fs::Local::new();
    let _root_folder = runtime_root(&storage)?;
    let folder = Location::new_local(bower_core::preview::runtime_dir());
    write_runtime_marker(&storage, &folder, "current-preview-temp.txt")?;
    let root = Root::new(state(), Theme::default(), handles());
    drop(root);
    assert!(
        storage.stat(&folder).is_err(),
        "the drop removes the current process folder"
    );
    Ok(())
}

#[test]
fn a_preview_child_dies_with_the_root() {
    let dir = tempfile::tempdir().unwrap();
    let marker = dir.path().join("runs");
    let release = dir.path().join("release");
    let script = format!(
        "printf 'start\\n' >> \"{marker}\"\nwhile [ ! -e \"{release}\" ]; do sleep 0.02; done\nprintf 'end\\n' >> \"{marker}\"",
        marker = marker.display(),
        release = release.display(),
    );
    let mut root = preview_root(&dir, shell_preview(&script));
    assert!(root.run_command(bower_core::CommandId("preview:open"), None));
    assert!(
        wait_until(|| read_text(&marker) == "start\n"),
        "the child starts"
    );
    drop(root);
    let storage = bower_fs::Local::new();
    storage.create_file(&Location::new_local(&release)).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(200));
    assert_eq!(
        read_text(&marker),
        "start\n",
        "the drop kills the child (AG-13)"
    );
}
