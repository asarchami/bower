// The fixture needs the file system. The ban covers the crate source, not this
// test (design section 2).
#![allow(clippy::disallowed_methods)]

use std::path::Path;
use std::sync::Arc;

use bower_core::preview::{archive_root, runtime_dir};
use bower_core::{
    AppState, CmdCtx, Command, CommandId, Notifier, Outcome, Pane, PreviewRules, Tab, TaskEngine,
    full_registry,
};
use bower_fs::{Router, Storage};
use bower_shared::{Location, PaneId, TabId};

/// Write two local files and build `one.zip` from them.
///
/// The archive root holds `big.bin` and `note.txt`.
fn fixture(dir: &Path) -> (Arc<dyn Storage>, Location) {
    let storage: Arc<dyn Storage> = Arc::new(Router::new());
    let note = Location::new_local(dir.join("note.txt"));
    let big = Location::new_local(dir.join("big.bin"));
    storage.write(&note, b"hello").expect("write the note file");
    storage.write(&big, &[7u8; 64]).expect("write the big file");
    let archive = Location::new_local(dir.join("one.zip"));
    bower_fs::compress(&archive, &[note, big]).expect("make the test archive");
    (storage, archive)
}

/// One state with one pane at `at` and the real rows of that place.
fn place_state(at: &Location, storage: &Arc<dyn Storage>) -> AppState {
    let listing = storage.read_dir(at).expect("read the test place");
    AppState::new(Tab::new(TabId(1), Pane::new(PaneId(1), listing)))
}

/// Put the cursor of the focused pane on the row that holds `name`.
fn cursor_on(state: &mut AppState, name: &str) {
    let pane = state
        .active_tab_mut()
        .and_then(Tab::focused_mut)
        .expect("the pane");
    pane.cursor = pane
        .listing
        .entries
        .iter()
        .position(|entry| entry.name_lossy().as_ref() == name)
        .unwrap_or_else(|| panic!("the pane holds no row {name}"));
}

/// The name of the row under the cursor of the focused pane.
fn cursor_name(state: &AppState) -> Option<String> {
    let pane = state.active_tab().and_then(Tab::focused)?;
    Some(pane.current()?.name_lossy().into_owned())
}

/// Run one command over `state` and give the outcome.
fn run(
    command: &dyn Command,
    state: &mut AppState,
    storage: &Arc<dyn Storage>,
    tasks: &TaskEngine,
    rules: &PreviewRules,
) -> Outcome {
    let target = state.focus;
    let notify = Notifier::new();
    let mut cx = CmdCtx {
        state,
        storage,
        tasks,
        notify: &notify,
        target,
        shell_template: "",
        terminal_template: "",
        opener_rules: &[],
        preview: rules,
        answer: None,
    };
    command.run(&mut cx)
}

/// True when the runtime temp folder holds a temp file for `entry`.
fn runtime_temp_exists(entry: &str) -> bool {
    let prefix = format!("{}-", std::process::id());
    let suffix = format!("-{entry}");
    let Ok(rows) = std::fs::read_dir(runtime_dir()) else {
        return false;
    };
    rows.flatten().any(|row| {
        let name = row.file_name().to_string_lossy().into_owned();
        name.starts_with(&prefix) && name.ends_with(&suffix)
    })
}

#[test]
fn archive_browse_moves_the_pane_to_the_archive_root() {
    let dir = tempfile::tempdir().expect("the pane folder");
    let (storage, archive) = fixture(dir.path());
    let tasks = TaskEngine::new(1, Arc::clone(&storage));
    let registry = full_registry();
    let mut state = place_state(&Location::new_local(dir.path()), &storage);
    cursor_on(&mut state, "one.zip");

    let browse = registry
        .get(CommandId("archive:browse"))
        .expect("the registry holds archive:browse");
    assert_eq!(
        run(
            browse,
            &mut state,
            &storage,
            &tasks,
            &PreviewRules::default()
        ),
        Outcome::Handled
    );

    let pane = state.active_tab().and_then(Tab::focused).expect("the pane");
    assert_eq!(pane.at, archive_root(&archive));
    assert_eq!(pane.at.path, Path::new("/"));
    let names: Vec<String> = pane
        .listing
        .entries
        .iter()
        .map(|entry| entry.name_lossy().into_owned())
        .collect();
    assert_eq!(names, vec!["big.bin".to_string(), "note.txt".to_string()]);
    assert!(state.open_request.is_none());
}

#[test]
fn archive_preview_over_the_cap_is_rejected_with_no_temp_file() {
    let dir = tempfile::tempdir().expect("the pane folder");
    let (storage, archive) = fixture(dir.path());
    let tasks = TaskEngine::new(1, Arc::clone(&storage));
    let registry = full_registry();
    let mut state = place_state(&archive_root(&archive), &storage);
    cursor_on(&mut state, "big.bin");

    let rules = PreviewRules {
        archive_max_bytes: 8,
        ..PreviewRules::default()
    };
    let preview = registry
        .get(CommandId("preview:open"))
        .expect("the registry holds preview:open");
    let outcome = run(preview, &mut state, &storage, &tasks, &rules);

    assert!(
        matches!(&outcome, Outcome::Rejected(reason) if reason.contains("preview cap")),
        "{outcome:?}"
    );
    assert!(state.open_request.is_none());
    assert!(
        !runtime_temp_exists("big.bin"),
        "the rejected preview wrote a temp file"
    );
}

#[test]
fn archive_parent_at_the_root_returns_to_the_container_file() {
    let dir = tempfile::tempdir().expect("the pane folder");
    let (storage, archive) = fixture(dir.path());
    let tasks = TaskEngine::new(1, Arc::clone(&storage));
    let registry = full_registry();
    let mut state = place_state(&archive_root(&archive), &storage);

    let parent = registry
        .get(CommandId("pane:parent"))
        .expect("the registry holds pane:parent");
    assert_eq!(
        run(
            parent,
            &mut state,
            &storage,
            &tasks,
            &PreviewRules::default()
        ),
        Outcome::Handled
    );

    let pane = state.active_tab().and_then(Tab::focused).expect("the pane");
    assert_eq!(pane.at, Location::new_local(dir.path()));
    assert_eq!(cursor_name(&state), Some("one.zip".to_string()));
}
