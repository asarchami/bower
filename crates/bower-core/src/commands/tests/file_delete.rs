//! Permanent remote delete and mixed-mark tests.

use std::sync::Arc;

use bower_fs::{Local, Storage};
use bower_shared::{Listing, Location, PaneId, Scheme, SshSession, TabId};

use super::*;
use crate::plan::PlanKind;
use crate::ssh::{SshSessionEntry, SshState};
use crate::state::{AppState, PlaceKind};

fn remote_state(dir: &Path, destination: &str, session: SshSession, names: &[&str]) -> AppState {
    let at = Location::from_parts(
        Scheme::Ssh {
            destination: destination.to_string(),
            session,
        },
        dir.to_path_buf(),
    );
    let mut listing = Listing::empty(at.clone(), 1);
    listing.entries = Arc::from(
        names
            .iter()
            .map(|name| bower_shared::Entry::file(*name))
            .collect::<Vec<_>>(),
    );
    let pane = Pane::new(PaneId(1), listing);
    let mut state = AppState::new(Tab::new(TabId(1), pane));
    state.tabs[0].ssh_sessions.insert(
        session,
        SshSessionEntry {
            destination: destination.to_string(),
            state: SshState::Ready,
        },
    );
    state.focus = FocusId::Pane(PaneId(1));
    state
}

fn remote_file(dir: &Path, destination: &str, session: SshSession, name: &str) -> Location {
    let at = Location::from_parts(
        Scheme::Ssh {
            destination: destination.to_string(),
            session,
        },
        dir.to_path_buf(),
    );
    at.join(name)
}

/// Set the cached byte size of one listed remote entry.
fn set_cached_size(state: &mut AppState, name: &str, size: u64) {
    let pane = state
        .active_tab_mut()
        .expect("the active tab")
        .focused_mut()
        .expect("the focused pane");
    let entries: Vec<bower_shared::Entry> = pane
        .listing
        .entries
        .iter()
        .cloned()
        .map(|mut entry| {
            if entry.name_lossy() == name {
                entry.size = size;
            }
            entry
        })
        .collect();
    pane.listing.entries = Arc::from(entries.clone());
    pane.full = Arc::from(entries);
}

/// One remote delete run with one cached entry and one confirm rule.
fn sized_remote_run(
    dir: &Path,
    name: &str,
    size: u64,
    rule: bower_config::ConfirmDelete,
) -> (TestRun, Location) {
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    let file = remote_file(dir, "box", SshSession(2), name);
    storage.write(&file, b"x").expect("write the remote file");
    let mut state = remote_state(dir, "box", SshSession(2), &[name]);
    state.config.confirm_delete = rule;
    set_cached_size(&mut state, name, size);
    let run = TestRun::with_storage(state, storage);
    (run, file)
}

#[test]
fn file_delete_confirm_names_the_count_host_and_no_undo() {
    let dir = tempfile::tempdir().expect("the remote folder");
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    let first = remote_file(dir.path(), "ada@box", SshSession(2), "one.txt");
    let second = remote_file(dir.path(), "ada@box", SshSession(2), "two.txt");
    storage.write(&first, b"1").expect("write the first");
    storage.write(&second, b"2").expect("write the second");
    let mut state = remote_state(
        dir.path(),
        "ada@box",
        SshSession(2),
        &["one.txt", "two.txt"],
    );
    state.marks.insert(first.clone());
    state.marks.insert(second.clone());
    let mut run = TestRun::with_storage(state, storage);
    let prompt = "Permanently delete 2 items on ada@box? Undo is not available.";
    assert_eq!(
        run.run(&FileDelete),
        Outcome::NeedsInput(InputSpec::confirm(prompt, false))
    );
    assert_eq!(run.with_answer(&FileDelete, prompt, "no"), Outcome::Handled);
    assert!(run.tasks.snapshot().is_empty());
    assert!(run.storage.stat(&first).is_ok());
    assert_eq!(
        run.with_answer(&FileDelete, prompt, "yes"),
        Outcome::Handled
    );
    let views = run.tasks.snapshot();
    assert_eq!(views.len(), 1);
    assert_eq!(views[0].kind, PlanKind::Delete);
    let view = run
        .tasks
        .wait(views[0].id, TIMEOUT)
        .expect("the delete task ends");
    assert_eq!(view.state, TaskState::Done);
    assert!(run.storage.stat(&first).is_err());
    assert!(run.storage.stat(&second).is_err());
    assert!(run.state.marks.is_empty());
}

#[test]
fn file_delete_confirm_follows_the_confirm_delete_rule() {
    let dir = tempfile::tempdir().expect("the remote folder");
    let big = 100 * 1024 * 1024;
    let prompt = "Permanently delete 1 item on box? Undo is not available.";

    let (mut always, _) = sized_remote_run(
        dir.path(),
        "always.txt",
        1,
        bower_config::ConfirmDelete::Always,
    );
    assert_eq!(
        always.run(&FileDelete),
        Outcome::NeedsInput(InputSpec::confirm(prompt, false))
    );
    assert!(always.tasks.snapshot().is_empty());

    let (mut never, never_file) = sized_remote_run(
        dir.path(),
        "never.txt",
        big,
        bower_config::ConfirmDelete::Never,
    );
    assert_eq!(never.run(&FileDelete), Outcome::Handled);
    let views = never.tasks.snapshot();
    assert_eq!(views.len(), 1);
    assert_eq!(views[0].kind, PlanKind::Delete);
    let view = never
        .tasks
        .wait(views[0].id, TIMEOUT)
        .expect("the delete task ends");
    assert_eq!(view.state, TaskState::Done);
    assert!(never.storage.stat(&never_file).is_err());

    let (mut big_small, big_small_file) = sized_remote_run(
        dir.path(),
        "small.txt",
        big - 1,
        bower_config::ConfirmDelete::Big,
    );
    assert_eq!(big_small.run(&FileDelete), Outcome::Handled);
    let views = big_small.tasks.snapshot();
    assert_eq!(views.len(), 1);
    assert_eq!(views[0].kind, PlanKind::Delete);
    let view = big_small
        .tasks
        .wait(views[0].id, TIMEOUT)
        .expect("the delete task ends");
    assert_eq!(view.state, TaskState::Done);
    assert!(big_small.storage.stat(&big_small_file).is_err());

    let (mut big_large, _) = sized_remote_run(
        dir.path(),
        "large.txt",
        big,
        bower_config::ConfirmDelete::Big,
    );
    assert_eq!(
        big_large.run(&FileDelete),
        Outcome::NeedsInput(InputSpec::confirm(prompt, false))
    );
    assert!(big_large.tasks.snapshot().is_empty());
}

#[test]
fn file_delete_rejects_a_mixed_scheme_mark_set() {
    let dir = tempfile::tempdir().expect("the remote folder");
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    let remote = remote_file(dir.path(), "box", SshSession(2), "remote.txt");
    let local = Location::new_local(dir.path().join("local.txt"));
    storage.write(&remote, b"r").expect("write the remote");
    storage.write(&local, b"l").expect("write the local");
    let mut state = remote_state(
        dir.path(),
        "box",
        SshSession(2),
        &["remote.txt", "local.txt"],
    );
    state.marks.insert(remote.clone());
    state.marks.insert(local.clone());
    let mut run = TestRun::with_storage(state, storage);
    let outcome = run.run(&FileDelete);
    assert!(
        matches!(outcome, Outcome::Rejected(ref reason) if reason.contains("mixed")),
        "{outcome:?}"
    );
    assert!(run.tasks.snapshot().is_empty());
    assert!(run.storage.stat(&remote).is_ok());
    assert!(run.storage.stat(&local).is_ok());
    assert_eq!(run.state.marks.len(), 2);
}

#[test]
fn file_delete_rejects_a_local_entry() {
    let dir = tempfile::tempdir().expect("the local folder");
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    write_file(&*storage, dir.path(), "local.txt", 1);
    let mut run = TestRun::with_storage(pane_state(dir.path(), &["local.txt"]), storage);
    assert!(matches!(run.run(&FileDelete), Outcome::Rejected(_)));
    assert!(run.tasks.snapshot().is_empty());
}

#[test]
fn file_delete_availability_is_remote_only() {
    let command = FileDelete;
    assert!(!command.available(&crate::command::PaletteContext::local()));
    assert!(!command.available(&crate::command::PaletteContext::archive()));
    assert!(command.available(&crate::command::PaletteContext::ssh()));
    assert!(!command.archive_ok());
    let row = crate::rows()
        .iter()
        .find(|row| row.id == "file:delete")
        .expect("the table holds the delete row");
    assert!(row.chords.is_empty());
}

#[test]
fn file_delete_trash_refuses_a_remote_entry_and_names_delete() {
    let dir = tempfile::tempdir().expect("the remote folder");
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    let remote = remote_file(dir.path(), "box", SshSession(2), "remote.txt");
    storage.write(&remote, b"r").expect("write the remote");
    let mut run = TestRun::with_storage(
        remote_state(dir.path(), "box", SshSession(2), &["remote.txt"]),
        storage,
    );
    let outcome = run.run(&FileTrash);
    assert!(
        matches!(outcome, Outcome::Rejected(ref reason) if reason.contains("file:delete")),
        "{outcome:?}"
    );
    assert!(run.tasks.snapshot().is_empty());
    assert!(run.storage.stat(&remote).is_ok());
}

#[test]
fn file_delete_trash_refuses_a_mixed_scheme_mark_set() {
    let dir = tempfile::tempdir().expect("the folder");
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    let remote = remote_file(dir.path(), "box", SshSession(2), "remote.txt");
    let local = Location::new_local(dir.path().join("local.txt"));
    storage.write(&remote, b"r").expect("write the remote");
    storage.write(&local, b"l").expect("write the local");
    let mut state = remote_state(
        dir.path(),
        "box",
        SshSession(2),
        &["remote.txt", "local.txt"],
    );
    state.marks.insert(remote.clone());
    state.marks.insert(local.clone());
    let mut run = TestRun::with_storage(state, storage);
    let outcome = run.run(&FileTrash);
    assert!(
        matches!(outcome, Outcome::Rejected(ref reason) if reason.contains("mixed")),
        "{outcome:?}"
    );
    assert!(run.tasks.snapshot().is_empty());
    assert!(run.storage.stat(&remote).is_ok());
    assert!(run.storage.stat(&local).is_ok());
}

#[test]
fn file_delete_hides_the_remote_inapplicable_rows() {
    let registry = crate::full_registry();
    let ssh = crate::command::PaletteContext::ssh();
    for id in [
        "file:trash",
        "file:compress",
        "file:extract",
        "file:open-with",
        "app:terminal",
        "app:shell",
        "find:recursive",
        "preview:open",
        "pane:elevate",
        "device:mount",
    ] {
        let command = registry
            .get(crate::CommandId(id))
            .unwrap_or_else(|| panic!("the registry holds {id}"));
        assert!(!command.available(&ssh), "{id}");
    }
    let find = registry
        .get(crate::CommandId("find:current"))
        .expect("find:current");
    assert!(find.available(&ssh));
    let trash_row = crate::rows()
        .iter()
        .find(|row| row.id == "file:trash")
        .expect("the table holds the trash row");
    assert_eq!(trash_row.chords, &["d", "D"]);
    let _ = PlaceKind::Fixed;
}
