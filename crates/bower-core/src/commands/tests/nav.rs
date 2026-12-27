//! Command tests.

use super::*;
use crate::commands::common::conflict_label;
use crate::plan::ConflictPrompt;

#[test]
fn the_navigation_list_answers_the_ids_and_chords_of_the_table() {
    let commands = crate::nav_commands();
    let rows = crate::rows();
    assert_eq!(commands.len(), 23);
    for command in commands {
        let id = command.id().as_str();
        let row = rows
            .iter()
            .find(|row| row.id == id)
            .unwrap_or_else(|| panic!("the table holds the row {id}"));
        assert_eq!(command.title(), row.title, "{id}");
        assert_eq!(command.group(), row.group, "{id}");
        assert_eq!(command.default_keys(), row.chords, "{id}");
        assert!(!command.default_keys().is_empty(), "{id}");
    }
}

#[test]
fn a_cursor_step_moves_one_row_and_a_page_step_moves_by_page_rows() {
    let (dir, storage) = local_tree();
    for name in ["a", "b", "c", "d", "e"] {
        touch_row(&*storage, &dir.path().join(name));
    }
    let mut run = local_run(dir.path(), storage);
    assert_eq!(run.state.page_rows, 40);

    assert_eq!(run.run(&CursorDown), Outcome::Handled);
    assert_eq!(cursor_of(&run.state), 1);
    assert_eq!(run.run(&CursorUp), Outcome::Handled);
    assert_eq!(cursor_of(&run.state), 0);
    assert_eq!(run.run(&CursorBottom), Outcome::Handled);
    assert_eq!(cursor_of(&run.state), 4);
    assert_eq!(run.run(&CursorDown), Outcome::Handled);
    assert_eq!(cursor_of(&run.state), 4);
    assert_eq!(run.run(&CursorTop), Outcome::Handled);
    assert_eq!(cursor_of(&run.state), 0);

    run.state.page_rows = 2;
    assert_eq!(run.run(&CursorPageDown), Outcome::Handled);
    assert_eq!(cursor_of(&run.state), 2);
    assert_eq!(run.run(&CursorPageDown), Outcome::Handled);
    assert_eq!(cursor_of(&run.state), 4);
    assert_eq!(run.run(&CursorPageUp), Outcome::Handled);
    assert_eq!(cursor_of(&run.state), 2);
    assert_eq!(run.run(&CursorPageUp), Outcome::Handled);
    assert_eq!(cursor_of(&run.state), 0);
}

#[test]
fn entering_a_directory_moves_the_pane_and_records_the_history() {
    let (dir, storage) = local_tree();
    let sub = sub_dir(&*storage, dir.path(), "sub");
    storage
        .write(&Location::new_local(sub.join("inner.txt")), b"")
        .expect("write the inner row");
    let mut run = cursor_run(dir.path(), storage, "sub");
    assert_eq!(run.run(&PaneEnter), Outcome::Handled);
    let pane = pane_of(&run.state);
    assert_eq!(pane.at, Location::new_local(&sub));
    assert_eq!(pane.history.back_len(), 1);
    assert_eq!(rows_of(&run.state), ["inner.txt"]);
}

#[test]
fn a_text_entry_asks_for_an_open_request() {
    let (dir, storage) = local_tree();
    touch_row(&*storage, &dir.path().join("a.txt"));
    let mut run = cursor_run(dir.path(), storage, "a.txt");
    let rules = bower_config::config::Opener::default().rules;
    assert_eq!(run.with_rules(&PaneEnter, &rules), Outcome::Handled);
    let path = Location::new_local(dir.path()).join("a.txt").to_string();
    let text = open_text(&run.state);
    assert!(text.contains("xdg-open"));
    assert!(text.contains(&path));
    assert_eq!(
        run.state.open_request.as_ref().expect("the request").cwd,
        dir.path()
    );
    assert_eq!(pane_of(&run.state).at, Location::new_local(dir.path()));
}

#[test]
fn an_apostrophe_path_is_passed_to_xdg_open_as_one_argument() {
    let dir = tempfile::tempdir().expect("the pane directory");
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    let name = "O'Reilly's book.pdf";
    touch_row(&*storage, &dir.path().join(name));
    let mut run = cursor_run(dir.path(), storage, name);
    let rules = bower_config::config::Opener::default().rules;
    assert_eq!(run.with_rules(&PaneEnter, &rules), Outcome::Handled);
    let path = Location::new_local(dir.path()).join(name).to_string();
    let request = run.state.open_request.as_ref().expect("the open request");
    assert_eq!(request.program, "sh");
    assert_eq!(
        request.args,
        vec![
            "-c".to_string(),
            "xdg-open \"$1\"".to_string(),
            "sh".to_string(),
            path,
        ]
    );
    assert_eq!(pane_of(&run.state).at, Location::new_local(dir.path()));
}

#[test]
fn an_apostrophe_path_is_single_quoted_for_an_opener_rule() {
    let dir = tempfile::tempdir().expect("the pane directory");
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    let name = "O'Reilly's book.pdf";
    touch_row(&*storage, &dir.path().join(name));
    let mut run = cursor_run(dir.path(), storage, name);
    let rules = [OpenerRule {
        mime: None,
        suffix: Some("pdf".to_string()),
        open: "view {path}".to_string(),
    }];
    assert_eq!(run.with_rules(&PaneEnter, &rules), Outcome::Handled);
    let path = Location::new_local(dir.path()).join(name).to_string();
    let quoted = format!("'{}'", path.replace('\'', "'\\''"));
    assert_eq!(open_text(&run.state), format!("-c view {quoted}"));
}

#[test]
fn entering_a_symlink_to_a_file_asks_for_an_open_request() {
    let dir = tempfile::tempdir().expect("the pane directory");
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    let real = write_file(&*storage, dir.path(), "real.txt", 3);
    let link = Location::new_local(dir.path().join("link.txt"));
    storage.symlink(&real, &link).expect("make the link");
    let mut run = cursor_run(dir.path(), storage, "link.txt");
    assert_eq!(run.run(&PaneEnter), Outcome::Handled);
    let request = run.state.open_request.as_ref().expect("the open request");
    let link_text = link.to_string();
    assert_eq!(
        request.args.last().map(String::as_str),
        Some(link_text.as_str())
    );
    assert_eq!(pane_of(&run.state).at, Location::new_local(dir.path()));
}

#[test]
fn entering_a_symlink_to_a_directory_moves_the_pane() {
    let dir = tempfile::tempdir().expect("the pane directory");
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    let real = sub_dir(&*storage, dir.path(), "real");
    storage
        .write(&Location::new_local(real.join("inside.txt")), b"x")
        .expect("write the inner file");
    let link = Location::new_local(dir.path().join("link"));
    storage
        .symlink(&Location::new_local(&real), &link)
        .expect("make the link");
    let mut run = cursor_run(dir.path(), storage, "link");
    assert_eq!(run.run(&PaneEnter), Outcome::Handled);
    assert_eq!(pane_of(&run.state).at, link);
    assert_eq!(rows_of(&run.state), ["inside.txt"]);
}

#[test]
fn entering_a_broken_symlink_is_rejected() {
    let dir = tempfile::tempdir().expect("the pane directory");
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    let missing = Location::new_local(dir.path().join("missing.txt"));
    let link = Location::new_local(dir.path().join("broken"));
    storage.symlink(&missing, &link).expect("make the link");
    let mut run = cursor_run(dir.path(), storage, "broken");
    assert_eq!(
        run.run(&PaneEnter),
        Outcome::rejected("the symlink target is missing or loops")
    );
    assert_eq!(pane_of(&run.state).at, Location::new_local(dir.path()));
    assert!(run.state.open_request.is_none());
}

#[test]
fn entering_a_symlink_loop_is_rejected() {
    let dir = tempfile::tempdir().expect("the pane directory");
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    let first = Location::new_local(dir.path().join("first"));
    let second = Location::new_local(dir.path().join("second"));
    storage
        .symlink(
            &Location::from_parts(Scheme::Local, PathBuf::from("second")),
            &first,
        )
        .expect("make the first link");
    storage
        .symlink(
            &Location::from_parts(Scheme::Local, PathBuf::from("first")),
            &second,
        )
        .expect("make the second link");
    let mut run = cursor_run(dir.path(), storage, "first");
    assert_eq!(
        run.run(&PaneEnter),
        Outcome::rejected("the symlink target is missing or loops")
    );
    assert_eq!(pane_of(&run.state).at, Location::new_local(dir.path()));
}

/// One archive `one.zip` holding `alpha.txt` in the pane directory.
fn archive_fixture(dir: &tempfile::TempDir) -> (Arc<dyn Storage>, Location) {
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    let source = Location::new_local(dir.path().join("alpha.txt"));
    storage
        .write(&source, b"alpha")
        .expect("write the archive source");
    let archive = Location::new_local(dir.path().join("one.zip"));
    bower_fs::archive::compress(&archive, std::slice::from_ref(&source)).expect("make the archive");
    storage.remove(&source).expect("remove the archive source");
    (storage, archive)
}

#[test]
fn entering_an_archive_extracts_to_a_fresh_target() {
    let dir = tempfile::tempdir().expect("the pane directory");
    let (storage, _archive) = archive_fixture(&dir);
    let mut run = cursor_run(dir.path(), storage, "one.zip");
    assert_eq!(run.run(&PaneEnter), Outcome::Handled);
    wait_plan_done_local(&run);
    let target = Location::new_local(dir.path().join("one"));
    assert_eq!(
        run.storage
            .read_prefix(&target.join("alpha.txt"), 64)
            .expect("the extracted entry"),
        b"alpha"
    );
}

#[test]
fn entering_an_archive_with_extract_here_extracts_into_the_parent_dir() {
    let dir = tempfile::tempdir().expect("the pane directory");
    let (storage, _archive) = archive_fixture(&dir);
    let mut run = cursor_run(dir.path(), storage, "one.zip");
    run.state.config.extract_beside = false;
    assert_eq!(run.run(&PaneEnter), Outcome::Handled);
    wait_plan_done_local(&run);
    let extracted = Location::new_local(dir.path().join("alpha.txt"));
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
fn entering_an_archive_prompts_when_the_extract_target_exists() {
    let dir = tempfile::tempdir().expect("the pane directory");
    let (storage, _archive) = archive_fixture(&dir);
    let mut fresh = cursor_run(dir.path(), Arc::clone(&storage), "one.zip");
    assert_eq!(fresh.run(&PaneEnter), Outcome::Handled);
    wait_plan_done_local(&fresh);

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
    let mut ask = cursor_run(dir.path(), Arc::clone(&storage), "one.zip");
    assert_eq!(ask.run(&PaneEnter), Outcome::Conflict(expected));
    assert!(ask.tasks.snapshot().is_empty());
    let mut skip = cursor_run(dir.path(), Arc::clone(&storage), "one.zip");
    assert_eq!(
        skip.with_answer(&PaneEnter, &prompt, "skip"),
        Outcome::Handled
    );
    assert!(skip.tasks.snapshot().is_empty());
    let mut keep = cursor_run(dir.path(), Arc::clone(&storage), "one.zip");
    assert_eq!(
        keep.with_answer(&PaneEnter, &prompt, "keep both"),
        Outcome::Handled
    );
    let views = keep.tasks.snapshot();
    assert_eq!(views.len(), 1);
    assert_eq!(views[0].kind, PlanKind::Extract);
    wait_plan_done_local(&keep);
    let kept = Location::new_local(dir.path().join("one (1)"));
    assert_eq!(
        keep.storage
            .read_prefix(&kept.join("alpha.txt"), 64)
            .expect("the kept archive entry"),
        b"alpha"
    );
}

#[test]
fn entering_an_existing_archive_target_replaces_on_answer() {
    let dir = tempfile::tempdir().expect("the pane directory");
    let (storage, _archive) = archive_fixture(&dir);
    let mut replace = cursor_run(dir.path(), Arc::clone(&storage), "one.zip");
    assert_eq!(replace.run(&PaneEnter), Outcome::Handled);
    wait_plan_done_local(&replace);
    let source = Location::new_local(dir.path().join("one.zip"));
    let target = Location::new_local(dir.path().join("one"));
    let source_entry = replace.storage.stat(&source).expect("the archive entry");
    let target_entry = replace.storage.stat(&target).expect("the target entry");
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
    let mut ask = cursor_run(dir.path(), Arc::clone(&replace.storage), "one.zip");
    assert_eq!(ask.run(&PaneEnter), Outcome::Conflict(expected));
    assert_eq!(
        ask.with_answer(&PaneEnter, &prompt, "replace"),
        Outcome::Handled
    );
    wait_plan_done_local(&ask);
    let target = Location::new_local(dir.path().join("one"));
    assert_eq!(
        ask.storage
            .read_prefix(&target.join("alpha.txt"), 64)
            .expect("the replaced archive entry"),
        b"alpha"
    );
}

/// Wait for the one extract task of a pane test and assert that it is done.
fn wait_plan_done_local(run: &TestRun) {
    let views = run.tasks.snapshot();
    assert_eq!(views.len(), 1);
    assert_eq!(views[0].kind, PlanKind::Extract);
    let view = run.tasks.wait(views[0].id, TIMEOUT).expect("the task ends");
    assert_eq!(view.state, TaskState::Done);
}

#[test]
fn a_self_rule_rejects_a_file_as_a_directory() {
    let dir = tempfile::tempdir().expect("the pane directory");
    let mut run = TestRun::new(pane_state(dir.path(), &["a.txt"]));
    let rules = [OpenerRule {
        mime: None,
        suffix: Some("txt".to_string()),
        open: "self".to_string(),
    }];
    assert_eq!(
        run.with_rules(&PaneEnter, &rules),
        Outcome::rejected("the entry is a directory")
    );
    assert!(run.state.open_request.is_none());
}

#[test]
fn a_mime_rule_opens_a_pdf_with_the_custom_opener() {
    let dir = tempfile::tempdir().expect("the pane directory");
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    write_file(&*storage, dir.path(), "report.pdf", 4);
    let mut run = cursor_run(dir.path(), storage, "report.pdf");
    let rules = [
        OpenerRule {
            mime: Some("application/pdf".to_string()),
            suffix: None,
            open: "pdfview {path}".to_string(),
        },
        OpenerRule {
            mime: None,
            suffix: Some("pdf".to_string()),
            open: "suffixview {path}".to_string(),
        },
    ];
    assert_eq!(run.with_rules(&PaneEnter, &rules), Outcome::Handled);
    let path = Location::new_local(dir.path())
        .join("report.pdf")
        .to_string();
    assert_eq!(open_text(&run.state), format!("-c pdfview {path}"));
}

#[test]
fn an_ssh_entry_does_not_use_the_local_mime_fallback() {
    let dir = tempfile::tempdir().expect("the pane directory");
    let local_at = dir.path().join("remote");
    let local = Location::new_local(&local_at);
    assert!(crate::commands::nav_cmds::mime_fallback_allowed(&local));
    let ssh = Location::from_parts(
        Scheme::Ssh {
            destination: "box".to_string(),
            session: bower_shared::SshSession(1),
        },
        dir.path().to_path_buf(),
    )
    .join("remote");
    assert!(!crate::commands::nav_cmds::mime_fallback_allowed(&ssh));
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    storage
        .write(&local, b"plain text")
        .expect("write the local file");
    let ssh_at = Location::from_parts(
        Scheme::Ssh {
            destination: "box".to_string(),
            session: bower_shared::SshSession(1),
        },
        dir.path().to_path_buf(),
    );
    let mut listing = Listing::empty(ssh_at, 1);
    listing.entries = Arc::from(vec![bower_shared::Entry::file("remote")]);
    let pane = Pane::new(PaneId(1), listing);
    let mut state = AppState::new(Tab::new(TabId(1), pane));
    state.focus = FocusId::Pane(PaneId(1));
    let mut run = TestRun::with_storage(state, storage);
    let rules = [OpenerRule {
        mime: Some("text/plain".to_string()),
        suffix: None,
        open: "mimeview {path}".to_string(),
    }];
    assert_eq!(run.with_rules(&PaneEnter, &rules), Outcome::Handled);
    let text = open_text(&run.state);
    assert!(text.contains("xdg-open"));
    assert!(!text.contains("mimeview"));
}

#[test]
fn a_suffix_rule_builds_the_command_text() {
    let dir = tempfile::tempdir().expect("the pane directory");
    let mut run = TestRun::new(pane_state(dir.path(), &["a.txt"]));
    let rules = [OpenerRule {
        mime: None,
        suffix: Some("txt".to_string()),
        open: "view {path}".to_string(),
    }];
    assert_eq!(run.with_rules(&PaneEnter, &rules), Outcome::Handled);
    let path = Location::new_local(dir.path()).join("a.txt").to_string();
    let text = open_text(&run.state);
    assert!(text.contains("view"));
    assert!(text.contains(&path));
}

#[test]
fn the_parent_command_reads_the_parent_directory() {
    let (dir, storage) = local_tree();
    let sub = sub_dir(&*storage, dir.path(), "sub");
    let root_storage = Arc::clone(&storage);
    let mut run = local_run(&sub, storage);
    assert_eq!(run.run(&PaneParent), Outcome::Handled);
    assert_eq!(pane_of(&run.state).at, Location::new_local(dir.path()));
    assert_eq!(rows_of(&run.state), ["sub"]);

    let root_state = local_state(Path::new("/"), &root_storage);
    let mut root = TestRun::with_storage(root_state, root_storage);
    assert_eq!(
        root.run(&PaneParent),
        Outcome::rejected("the pane is at the root")
    );
}

#[test]
fn a_split_makes_two_panes_and_a_second_split_is_rejected() {
    let (dir, storage) = local_tree();
    touch_row(&*storage, &dir.path().join("a"));
    let mut run = local_run(dir.path(), storage);
    assert_eq!(run.run(&SplitV), Outcome::Handled);
    let tab = run.state.active_tab().expect("the active tab");
    assert_eq!(tab.len(), 2);
    assert!(matches!(
        tab.root,
        Node::Split {
            axis: Axis::Horizontal,
            ..
        }
    ));
    let new = *tab.root.leaves().last().expect("the new leaf");
    assert_eq!(
        tab.panes[&new].listing.entries.len(),
        1,
        "the new pane reads the directory"
    );
    assert_eq!(
        run.run(&SplitH),
        Outcome::rejected("the first release holds two panes (conflict)")
    );
}

#[test]
fn a_split_moves_the_focus_to_the_new_pane() {
    let (dir, storage) = local_tree();
    let mut run = local_run(dir.path(), storage);
    assert_eq!(run.run(&SplitV), Outcome::Handled);
    let tab = run.state.active_tab().expect("the tab");
    assert_eq!(tab.focus, PaneId(2));
    assert_eq!(run.state.focus, FocusId::Pane(PaneId(2)));
}

#[test]
fn a_close_from_the_sidebar_closes_the_focused_pane() {
    let (dir, storage) = local_tree();
    let state = split_state(dir.path(), &storage, Axis::Horizontal);
    let mut run = TestRun::with_storage(state, storage);
    run.state.focus = FocusId::Sidebar;
    assert_eq!(run.run(&PaneClose), Outcome::Handled);
    assert_eq!(run.state.active_tab().expect("the tab").len(), 1);
}

#[test]
fn a_pane_swap_reverses_the_two_leaves() {
    let (dir, storage) = local_tree();
    let state = split_state(dir.path(), &storage, Axis::Horizontal);
    let mut run = TestRun::with_storage(state, storage);
    let before = run.state.active_tab().expect("the tab").root.leaves();
    assert_eq!(before.len(), 2);
    assert_eq!(run.run(&PaneSwap), Outcome::Handled);
    let after = run.state.active_tab().expect("the tab").root.leaves();
    assert_eq!(after, vec![before[1], before[0]]);
    assert_eq!(run.state.active_tab().expect("the tab").focus, before[0]);
}

#[test]
fn a_pane_swap_on_one_pane_is_rejected() {
    let (dir, storage) = local_tree();
    let mut run = local_run(dir.path(), storage);
    assert_eq!(
        run.run(&PaneSwap),
        Outcome::rejected("the tab holds one pane")
    );
}

#[test]
fn a_focus_step_crosses_the_split_and_ctrl_k_focuses_the_breadcrumb() {
    let (dir, storage) = local_tree();
    let mut run = local_run(dir.path(), storage);
    assert_eq!(run.run(&SplitV), Outcome::Handled);
    assert_eq!(run.state.focus, FocusId::Pane(PaneId(2)));
    assert_eq!(run.run(&FocusLeft), Outcome::Handled);
    assert_eq!(run.state.focus, FocusId::Pane(PaneId(1)));
    assert_eq!(run.run(&FocusUp), Outcome::Handled);
    assert_eq!(run.state.focus, FocusId::Breadcrumb(PaneId(1)));
    assert_eq!(run.run(&FocusDown), Outcome::Handled);
    assert_eq!(run.state.focus, FocusId::Pane(PaneId(1)));
    assert_eq!(run.run(&FocusNext), Outcome::Handled);
    assert_eq!(run.state.focus, FocusId::Pane(PaneId(2)));
}

#[test]
fn a_focus_step_walks_the_regions() {
    let (dir, storage) = local_tree();
    let mut run = local_run(dir.path(), storage);
    assert_eq!(run.state.focus, FocusId::Pane(PaneId(1)));

    assert_eq!(run.run(&FocusLeft), Outcome::Handled);
    assert_eq!(run.state.focus, FocusId::Sidebar);
    assert_eq!(run.run(&FocusRight), Outcome::Handled);
    assert_eq!(run.state.focus, FocusId::Pane(PaneId(1)));
}

#[test]
fn a_focus_step_wraps_at_the_ends_of_the_walk() {
    let (dir, storage) = local_tree();
    let mut run = local_run(dir.path(), storage);

    run.state.focus = FocusId::Sidebar;
    assert_eq!(run.run(&FocusLeft), Outcome::Handled);
    assert_eq!(run.state.focus, FocusId::Pane(PaneId(1)));

    run.state.focus = FocusId::Pane(PaneId(1));
    assert_eq!(run.run(&FocusRight), Outcome::Handled);
    assert_eq!(run.state.focus, FocusId::Sidebar);
}

#[test]
fn a_split_tab_wrap_syncs_the_tab_focus_to_the_wrapped_pane() {
    let (dir, storage) = local_tree();
    let state = split_state(dir.path(), &storage, Axis::Horizontal);
    let mut run = TestRun::with_storage(state, storage);
    run.state.focus = FocusId::Sidebar;
    if let Some(tab) = run.state.active_tab_mut() {
        tab.focus = PaneId(1);
    }
    assert_eq!(run.run(&FocusLeft), Outcome::Handled);
    assert_eq!(run.state.focus, FocusId::Pane(PaneId(2)));
    assert_eq!(run.state.active_tab().map(|tab| tab.focus), Some(PaneId(2)));

    run.state.focus = FocusId::Sidebar;
    if let Some(tab) = run.state.active_tab_mut() {
        tab.focus = PaneId(2);
    }
    assert_eq!(run.run(&FocusRight), Outcome::Handled);
    assert_eq!(run.state.focus, FocusId::Pane(PaneId(1)));
    assert_eq!(run.state.active_tab().map(|tab| tab.focus), Some(PaneId(1)));
}

#[test]
fn a_collapsed_sidebar_is_skipped_by_the_wrap() {
    let (dir, storage) = local_tree();
    let state = split_state(dir.path(), &storage, Axis::Horizontal);
    let mut run = TestRun::with_storage(state, storage);
    run.state.sidebar.collapsed = true;
    assert_eq!(
        run.state.focus_order(),
        vec![FocusId::Pane(PaneId(1)), FocusId::Pane(PaneId(2))]
    );

    run.state.focus = FocusId::Pane(PaneId(1));
    assert_eq!(run.run(&FocusRight), Outcome::Handled);
    assert_eq!(run.state.focus, FocusId::Pane(PaneId(2)));
    assert_eq!(run.run(&FocusRight), Outcome::Handled);
    assert_eq!(run.state.focus, FocusId::Pane(PaneId(1)));
    assert_eq!(run.run(&FocusLeft), Outcome::Handled);
    assert_eq!(run.state.focus, FocusId::Pane(PaneId(2)));
}

#[test]
fn a_collapsed_sidebar_leaves_one_pane_wrapping_on_itself() {
    let (dir, storage) = local_tree();
    let mut run = local_run(dir.path(), storage);
    run.state.sidebar.collapsed = true;
    run.state.focus = FocusId::Pane(PaneId(1));
    assert_eq!(run.run(&FocusRight), Outcome::Handled);
    assert_eq!(run.state.focus, FocusId::Pane(PaneId(1)));
    assert_eq!(run.run(&FocusLeft), Outcome::Handled);
    assert_eq!(run.state.focus, FocusId::Pane(PaneId(1)));
}

#[test]
fn a_side_by_side_split_wraps_through_the_sidebar() {
    let (dir, storage) = local_tree();
    let state = split_state(dir.path(), &storage, Axis::Horizontal);
    let mut run = TestRun::with_storage(state, storage);

    assert_eq!(run.run(&FocusLeft), Outcome::Handled);
    assert_eq!(run.state.focus, FocusId::Sidebar);
    assert_eq!(run.run(&FocusLeft), Outcome::Handled);
    assert_eq!(run.state.focus, FocusId::Pane(PaneId(2)));

    run.state.focus = FocusId::Pane(PaneId(2));
    assert_eq!(run.run(&FocusRight), Outcome::Handled);
    assert_eq!(run.state.focus, FocusId::Sidebar);
}

#[test]
fn a_breadcrumb_step_starts_at_its_pane() {
    let (dir, storage) = local_tree();
    let state = split_state(dir.path(), &storage, Axis::Horizontal);
    let mut run = TestRun::with_storage(state, storage);

    run.state.focus = FocusId::Breadcrumb(PaneId(1));
    assert_eq!(run.run(&FocusRight), Outcome::Handled);
    assert_eq!(run.state.focus, FocusId::Pane(PaneId(2)));
    assert_eq!(run.run(&FocusLeft), Outcome::Handled);
    assert_eq!(run.state.focus, FocusId::Pane(PaneId(1)));

    run.state.focus = FocusId::Breadcrumb(PaneId(1));
    assert_eq!(run.run(&FocusLeft), Outcome::Handled);
    assert_eq!(run.state.focus, FocusId::Sidebar);

    run.state.focus = FocusId::Breadcrumb(PaneId(2));
    assert_eq!(run.run(&FocusRight), Outcome::Handled);
    assert_eq!(run.state.focus, FocusId::Sidebar);
}

fn assert_breadcrumb_round_trip(run: &mut TestRun) {
    assert_eq!(run.state.focus, FocusId::Pane(PaneId(1)));
    assert_eq!(run.run(&FocusUp), Outcome::Handled);
    assert_eq!(run.state.focus, FocusId::Breadcrumb(PaneId(1)));
    assert_eq!(run.run(&FocusDown), Outcome::Handled);
    assert_eq!(run.state.focus, FocusId::Pane(PaneId(1)));
}

#[test]
fn ctrl_k_and_ctrl_j_move_between_the_pane_and_its_breadcrumb() {
    let (dir, storage) = local_tree();
    let mut run = local_run(dir.path(), storage);
    assert_breadcrumb_round_trip(&mut run);
}

#[test]
fn ctrl_k_moves_from_the_bottom_pane_to_the_top_pane_first() {
    let (dir, storage) = local_tree();
    let state = split_state(dir.path(), &storage, Axis::Vertical);
    let mut run = TestRun::with_storage(state, storage);

    assert_eq!(run.state.focus, FocusId::Pane(PaneId(1)));
    assert_eq!(run.run(&FocusDown), Outcome::Handled);
    assert_eq!(run.state.focus, FocusId::Pane(PaneId(2)));

    assert_eq!(run.run(&FocusUp), Outcome::Handled);
    assert_breadcrumb_round_trip(&mut run);
}

#[test]
fn a_split_pane_crosses_before_the_regions() {
    let (dir, storage) = local_tree();
    let state = split_state(dir.path(), &storage, Axis::Horizontal);
    let mut run = TestRun::with_storage(state, storage);

    assert_eq!(run.run(&FocusRight), Outcome::Handled);
    assert_eq!(run.state.focus, FocusId::Pane(PaneId(2)));
    assert_eq!(run.run(&FocusLeft), Outcome::Handled);
    assert_eq!(run.state.focus, FocusId::Pane(PaneId(1)));
}

#[test]
fn a_vertical_split_does_not_answer_the_sideways_focus() {
    let (dir, storage) = local_tree();
    let state = split_state(dir.path(), &storage, Axis::Vertical);
    let mut run = TestRun::with_storage(state, storage);

    assert_eq!(run.run(&FocusLeft), Outcome::Handled);
    assert_eq!(run.state.focus, FocusId::Sidebar);
}

#[test]
fn a_close_gives_the_space_back_and_moves_the_app_focus() {
    let (dir, storage) = local_tree();
    let mut run = local_run(dir.path(), storage);
    assert_eq!(
        run.run(&PaneClose),
        Outcome::rejected("the last pane stays open (conflict)")
    );
    assert_eq!(run.run(&SplitV), Outcome::Handled);
    assert_eq!(run.run(&PaneClose), Outcome::Handled);
    let tab = run.state.active_tab().expect("the active tab");
    assert_eq!(tab.len(), 1);
    assert_eq!(tab.focus, PaneId(1));
    assert_eq!(run.state.focus, FocusId::Pane(PaneId(1)));
}

#[test]
fn the_history_commands_step_between_the_places() {
    let (dir, storage) = local_tree();
    let sub = sub_dir(&*storage, dir.path(), "sub");
    let mut run = cursor_run(dir.path(), storage, "sub");
    assert_eq!(run.run(&PaneEnter), Outcome::Handled);
    assert_eq!(run.run(&PaneHistoryBack), Outcome::Handled);
    assert_eq!(pane_of(&run.state).at, Location::new_local(dir.path()));
    assert_eq!(run.run(&PaneHistoryForward), Outcome::Handled);
    assert_eq!(pane_of(&run.state).at, Location::new_local(&sub));
    assert_eq!(run.run(&PaneHistoryBack), Outcome::Handled);
    assert_eq!(pane_of(&run.state).at, Location::new_local(dir.path()));
    assert_eq!(
        run.run(&PaneHistoryBack),
        Outcome::rejected("the history holds no earlier place")
    );
    assert_eq!(run.run(&PaneHistoryForward), Outcome::Handled);
    assert_eq!(pane_of(&run.state).at, Location::new_local(&sub));
    assert_eq!(
        run.run(&PaneHistoryForward),
        Outcome::rejected("the history holds no later place")
    );
}
