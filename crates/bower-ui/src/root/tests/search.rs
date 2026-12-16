use super::*;

use bower_core::CommandId;

/// Wait until the dialog accepts the reply of the current generation.
fn settle(root: &mut Root) {
    assert!(
        wait_until(|| {
            root.tick_search();
            root.search.as_ref().is_some_and(|ui| {
                ui.current
                    .as_ref()
                    .is_some_and(|current| current.applied_generation == ui.generation)
            })
        }),
        "the filter worker answers the current generation"
    );
}

/// Run `find:current` through the root command hook.
fn open_current(root: &mut Root) {
    assert!(root.run_command(CommandId("find:current"), None));
}

/// The accepted row indexes of the open current dialog.
fn rows(root: &Root) -> Vec<usize> {
    root.search
        .as_ref()
        .and_then(|ui| ui.current.as_ref())
        .map(|current| current.rows.clone())
        .unwrap_or_default()
}

#[test]
fn find_current_clears_other_overlays_and_snapshots_the_listing() {
    let mut root = root();
    root.state.palette_open = true;
    root.state.menu_open = true;
    root.state.tasks_open = true;
    open_current(&mut root);
    assert!(!root.state.palette_open);
    assert!(!root.state.menu_open);
    assert!(!root.state.tasks_open);
    let pane_entries = Arc::clone(&focus_pane(&root.state).expect("the pane").listing.entries);
    let ui = root.search.as_ref().expect("the search UI");
    assert_eq!(ui.mode, SearchMode::Current);
    assert_eq!(ui.pane, PaneId(1));
    assert!(ui.query.is_empty());
    let current = ui.current.as_ref().expect("the current search");
    assert!(Arc::ptr_eq(&current.entries, &pane_entries));
    assert_eq!(current.applied_generation, 0);
    assert!(root.search_dialog_open());
    settle(&mut root);
    assert_eq!(rows(&root), vec![0, 1, 2]);
}

#[test]
fn find_current_opens_in_an_archive_pane() {
    let mut root = root();
    focus_pane_mut(&mut root.state).expect("the pane").at = Location::from_parts(
        Scheme::Archive {
            container: PathBuf::from("/tmp/one.zip"),
        },
        PathBuf::from("/inner"),
    );
    open_current(&mut root);
    assert!(root.search_dialog_open());
    assert!(root.notifier.is_empty());
}

#[test]
fn find_commands_reject_a_missing_pane_with_a_notice() {
    for id in ["find:current", "find:recursive"] {
        let mut root = root();
        root.state.tabs.clear();
        assert!(root.run_command(CommandId(id), None));
        assert!(root.search.is_none());
        let notices = root.notifier.snapshot();
        assert_eq!(notices.len(), 1);
        assert_eq!(notices[0].kind, NoticeKind::Error);
        assert!(notices[0].text.contains("pane"));
    }
}

#[test]
fn find_recursive_rejects_archive_and_root_mode_panes_with_a_notice() {
    let mut archive_root = root();
    focus_pane_mut(&mut archive_root.state)
        .expect("the pane")
        .at = Location::from_parts(
        Scheme::Archive {
            container: PathBuf::from("/tmp/one.zip"),
        },
        PathBuf::from("/"),
    );
    assert!(archive_root.run_command(CommandId("find:recursive"), None));
    assert!(archive_root.search.is_none());
    let notices = archive_root.notifier.snapshot();
    assert_eq!(notices.len(), 1);
    assert_eq!(notices[0].kind, NoticeKind::Error);
    assert!(notices[0].text.contains("archive"));

    let mut root_mode_root = root();
    focus_pane_mut(&mut root_mode_root.state)
        .expect("the pane")
        .root = true;
    assert!(root_mode_root.run_command(CommandId("find:recursive"), None));
    assert!(root_mode_root.search.is_none());
    let notices = root_mode_root.notifier.snapshot();
    assert_eq!(notices.len(), 1);
    assert_eq!(notices[0].kind, NoticeKind::Error);
    assert!(notices[0].text.contains("root mode"));
}

#[test]
fn find_recursive_records_the_modal_without_a_scan() {
    let mut root = root();
    root.state.tasks_open = true;
    assert!(root.run_command(CommandId("find:recursive"), None));
    assert!(!root.state.tasks_open);
    let ui = root.search.as_ref().expect("the recursive search");
    assert_eq!(ui.mode, SearchMode::Recursive);
    assert_eq!(ui.pane, PaneId(1));
    assert!(ui.query.is_empty());
    assert!(ui.current.is_none());
    assert!(ui.session.is_none());
    assert!(!root.search_dialog_open());
    assert!(root.notifier.is_empty());
}

#[test]
fn typed_queries_filter_and_backspace_restores_rows() {
    let mut root = root();
    open_current(&mut root);
    settle(&mut root);
    assert_eq!(rows(&root), vec![0, 1, 2]);
    assert!(root.push_search_query("beta"));
    assert_eq!(rows(&root), Vec::<usize>::new(), "an edit drops old rows");
    settle(&mut root);
    assert_eq!(rows(&root), vec![1]);
    assert!(root.push_search_query("q"));
    settle(&mut root);
    assert_eq!(rows(&root), Vec::<usize>::new());
    assert!(root.pop_search_query());
    settle(&mut root);
    assert_eq!(rows(&root), vec![1]);
    assert!(root.clear_search_query());
    settle(&mut root);
    assert_eq!(rows(&root), vec![0, 1, 2]);
}

#[test]
fn current_query_matches_fuzzy_and_wildcard_names() {
    let mut root = root();
    open_current(&mut root);
    settle(&mut root);
    assert!(root.push_search_query("gm"));
    settle(&mut root);
    assert_eq!(rows(&root), vec![2], "fuzzy matching finds gamma.txt");
    assert!(root.clear_search_query());
    settle(&mut root);
    assert!(root.push_search_query("b*.txt"));
    settle(&mut root);
    assert_eq!(rows(&root), vec![1], "a wildcard matches the whole name");
}

#[test]
fn a_stale_generation_reply_keeps_the_current_rows() {
    let mut root = root();
    open_current(&mut root);
    settle(&mut root);
    let first_generation = root.search.as_ref().expect("the search UI").generation;
    assert!(root.push_search_query("beta"));
    settle(&mut root);
    let accepted_generation = root.search.as_ref().expect("the search UI").generation;
    assert!(accepted_generation > first_generation);
    assert_eq!(rows(&root), vec![1]);
    let ui = root.search.as_mut().expect("the search UI");
    assert!(!ui.accept_current_reply(first_generation, vec![0, 2]));
    let current = ui.current.as_ref().expect("the current search");
    assert_eq!(current.rows, vec![1]);
    assert_eq!(current.applied_generation, accepted_generation);
}

#[test]
fn confirm_and_select_all_keep_the_dialog_with_no_match() {
    let mut root = root();
    let before = focus_pane(&root.state).expect("the pane").cursor;
    open_current(&mut root);
    settle(&mut root);
    assert!(root.push_search_query("zzzzzz"));
    settle(&mut root);
    assert_eq!(rows(&root), Vec::<usize>::new());
    assert!(!root.confirm_current());
    assert!(!root.select_all_current());
    assert!(root.search_dialog_open());
    assert!(
        root.search
            .as_ref()
            .is_some_and(|ui| ui.session.is_none() && ui.current.is_some())
    );
    assert_eq!(focus_pane(&root.state).expect("the pane").cursor, before);
    assert!(root.state.marks.is_empty());
    assert_eq!(root.mark_anchor, None);
}

#[test]
fn confirm_waits_for_the_current_generation() {
    let mut root = root();
    open_current(&mut root);
    settle(&mut root);
    assert!(root.push_search_query("beta"));
    assert!(!root.confirm_current());
    assert!(!root.select_all_current());
    assert!(root.search_dialog_open());
    assert_eq!(focus_pane(&root.state).expect("the pane").cursor, 0);
    settle(&mut root);
    assert!(root.confirm_current());
    assert_eq!(focus_pane(&root.state).expect("the pane").cursor, 1);
}

#[test]
fn confirm_moves_the_cursor_and_starts_a_session_with_the_marks() {
    let mut root = root();
    let kept = Location::new_local("/tmp/one/gamma.txt");
    root.state.marks.insert(kept.clone());
    open_current(&mut root);
    settle(&mut root);
    assert!(root.confirm_current());
    assert!(!root.search_dialog_open());
    assert!(root.search_session_active());
    assert_eq!(focus_pane(&root.state).expect("the pane").cursor, 0);
    let ui = root.search.as_ref().expect("the search UI");
    assert!(ui.current.is_none(), "the dialog closes on confirm");
    let session = ui.session.as_ref().expect("the session");
    assert_eq!(session.pane, PaneId(1));
    assert_eq!(session.dir, Location::new_local("/tmp/one"));
    assert_eq!(session.matches, vec![0, 1, 2]);
    assert_eq!(session.position, 0);
    assert_eq!(root.state.marks.sorted(), vec![kept]);
}

#[test]
fn session_next_and_previous_wrap_through_the_matches() {
    let mut root = root();
    open_current(&mut root);
    settle(&mut root);
    assert!(root.confirm_current());
    assert_eq!(focus_pane(&root.state).expect("the pane").cursor, 0);
    assert!(root.search_next());
    assert_eq!(focus_pane(&root.state).expect("the pane").cursor, 1);
    assert_eq!(
        root.search
            .as_ref()
            .and_then(|ui| ui.session.as_ref())
            .map(|session| session.position),
        Some(1)
    );
    assert!(root.search_next());
    assert_eq!(focus_pane(&root.state).expect("the pane").cursor, 2);
    assert!(root.search_next());
    assert_eq!(
        focus_pane(&root.state).expect("the pane").cursor,
        0,
        "next wraps to the first match"
    );
    assert!(root.search_previous());
    assert_eq!(
        focus_pane(&root.state).expect("the pane").cursor,
        2,
        "previous wraps to the last match"
    );
    assert_eq!(
        root.search
            .as_ref()
            .and_then(|ui| ui.session.as_ref())
            .map(|session| session.position),
        Some(2)
    );
    assert!(root.search_previous());
    assert_eq!(focus_pane(&root.state).expect("the pane").cursor, 1);
}

#[test]
fn select_all_replaces_marks_sets_the_anchor_and_closes_without_a_session() {
    let mut root = root();
    root.state
        .marks
        .insert(Location::new_local("/tmp/other/old.txt"));
    open_current(&mut root);
    settle(&mut root);
    assert!(root.select_all_current());
    assert!(root.search.is_none());
    assert!(!root.search_session_active());
    assert_eq!(focus_pane(&root.state).expect("the pane").cursor, 0);
    let expected = vec![
        Location::new_local("/tmp/one/alpha.txt"),
        Location::new_local("/tmp/one/beta.txt"),
        Location::new_local("/tmp/one/gamma.txt"),
    ];
    assert_eq!(root.state.marks.sorted(), expected);
    assert_eq!(root.mark_anchor, Some(expected[0].clone()));
}

#[test]
fn select_all_with_a_query_marks_only_the_matches() {
    let mut root = root();
    open_current(&mut root);
    settle(&mut root);
    assert!(root.push_search_query("beta"));
    settle(&mut root);
    assert!(root.select_all_current());
    assert_eq!(focus_pane(&root.state).expect("the pane").cursor, 1);
    assert_eq!(
        root.state.marks.sorted(),
        vec![Location::new_local("/tmp/one/beta.txt")]
    );
    assert_eq!(
        root.mark_anchor,
        Some(Location::new_local("/tmp/one/beta.txt"))
    );
}

#[test]
fn a_listing_reload_refreshes_the_current_snapshot() {
    let mut root = root();
    open_current(&mut root);
    settle(&mut root);
    assert_eq!(rows(&root), vec![0, 1, 2]);
    let generation = root.search.as_ref().expect("the search UI").generation;
    let new_entries = {
        let pane = focus_pane_mut(&mut root.state).expect("the pane");
        pane.listing.entries = Arc::from(vec![Entry::file("delta.txt"), Entry::file("beta.txt")]);
        Arc::clone(&pane.listing.entries)
    };
    root.tick_search();
    let ui = root.search.as_ref().expect("the search UI");
    assert!(ui.generation > generation);
    let current = ui.current.as_ref().expect("the current search");
    assert!(Arc::ptr_eq(&current.entries, &new_entries));
    settle(&mut root);
    assert_eq!(rows(&root), vec![0, 1]);
    assert!(root.push_search_query("beta"));
    settle(&mut root);
    assert_eq!(rows(&root), vec![1]);
}

#[test]
fn a_listing_change_ends_the_session() {
    let mut root = root();
    open_current(&mut root);
    settle(&mut root);
    assert!(root.confirm_current());
    assert!(root.search_session_active());
    focus_pane_mut(&mut root.state)
        .expect("the pane")
        .listing
        .entries = Arc::from(vec![Entry::file("delta.txt")]);
    root.tick_search();
    assert!(root.search.is_none());
    assert!(!root.search_session_active());
}

#[test]
fn a_missing_pane_closes_the_dialog() {
    let mut root = root();
    open_current(&mut root);
    settle(&mut root);
    root.state.tabs.clear();
    root.tick_search();
    assert!(root.search.is_none());
    assert!(!root.search_dialog_open());
}

#[test]
fn a_missing_pane_ends_the_session() {
    let mut root = root();
    open_current(&mut root);
    settle(&mut root);
    assert!(root.confirm_current());
    root.state.tabs.clear();
    root.tick_search();
    assert!(root.search.is_none());
    assert!(!root.search_session_active());
}

#[test]
fn end_search_session_clears_the_session() {
    let mut root = root();
    open_current(&mut root);
    settle(&mut root);
    assert!(root.confirm_current());
    assert!(root.end_search_session());
    assert!(root.search.is_none());
    assert!(!root.end_search_session());
}

#[test]
fn closing_the_dialog_keeps_the_cursor_and_marks() {
    let mut root = root();
    let marked = Location::new_local("/tmp/one/beta.txt");
    root.state.marks.insert(marked.clone());
    focus_pane_mut(&mut root.state).expect("the pane").cursor = 2;
    open_current(&mut root);
    settle(&mut root);
    root.close_search();
    assert!(root.search.is_none());
    assert_eq!(focus_pane(&root.state).expect("the pane").cursor, 2);
    assert_eq!(root.state.marks.sorted(), vec![marked]);
}
