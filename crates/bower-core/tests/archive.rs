// The fixture needs the file system. The ban covers the crate source, not this
// test (design section 2).
#![allow(clippy::disallowed_methods)]

use std::path::Path;
use std::sync::Arc;

use bower_core::preview::test_support::{ArchiveLayout, PreviewRun, archive_fixture};
use bower_core::preview::{archive_root, runtime_dir};
use bower_core::{Command, CommandId, Outcome, PreviewRules, full_registry};
use bower_fs::{Router, Storage};
use bower_shared::Location;

/// One storage and the flat archive that `dir` holds.
fn flat_storage(dir: &Path) -> (Arc<dyn Storage>, Location) {
    let storage: Arc<dyn Storage> = Arc::new(Router::new());
    let archive = archive_fixture(dir, &storage, ArchiveLayout::Flat);
    (storage, archive)
}

/// Run one command over a preview run and give the outcome.
fn run(app: &mut PreviewRun, command: &dyn Command) -> Outcome {
    app.run(command)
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
    let (storage, archive) = flat_storage(dir.path());
    let mut app = PreviewRun::at(&Location::new_local(dir.path()), storage);
    app.cursor_on("one.zip");
    let registry = full_registry();
    let browse = registry
        .get(CommandId("archive:browse"))
        .expect("the registry holds archive:browse");
    assert_eq!(run(&mut app, browse), Outcome::Handled);

    let pane = app.pane();
    assert_eq!(pane.at, archive_root(&archive));
    assert_eq!(pane.at.path, Path::new("/"));
    assert_eq!(
        app.names(),
        vec!["big.bin".to_string(), "note.txt".to_string()]
    );
    assert!(app.state.open_request.is_none());
}

#[test]
fn archive_preview_over_the_cap_is_rejected_with_no_temp_file() {
    let dir = tempfile::tempdir().expect("the pane folder");
    let (storage, archive) = flat_storage(dir.path());
    let rules = PreviewRules {
        archive_max_bytes: 8,
        ..PreviewRules::default()
    };
    let mut app = PreviewRun::at(&archive_root(&archive), storage).with_rules(&rules);
    app.cursor_on("big.bin");

    let registry = full_registry();
    let preview = registry
        .get(CommandId("preview:open"))
        .expect("the registry holds preview:open");
    let outcome = run(&mut app, preview);

    assert!(
        matches!(&outcome, Outcome::Rejected(reason) if reason.contains("preview cap")),
        "{outcome:?}"
    );
    assert!(app.state.open_request.is_none());
    assert!(
        !runtime_temp_exists("big.bin"),
        "the rejected preview wrote a temp file"
    );
}

#[test]
fn archive_parent_at_the_root_returns_to_the_container_file() {
    let dir = tempfile::tempdir().expect("the pane folder");
    let (storage, archive) = flat_storage(dir.path());
    let mut app = PreviewRun::at(&archive_root(&archive), storage);

    let registry = full_registry();
    let parent = registry
        .get(CommandId("pane:parent"))
        .expect("the registry holds pane:parent");
    assert_eq!(run(&mut app, parent), Outcome::Handled);

    assert_eq!(app.pane().at, Location::new_local(dir.path()));
    assert_eq!(app.cursor_name(), Some("one.zip".to_string()));
}
