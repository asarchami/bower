use super::overlays::{click_at, live_window};
use super::*;

use bower_core::{CommandId, compile_query};
use bower_shared::SshSession;

use crate::accessibility;
use crate::gpui_prelude::test::{TestQueryExt, TestWindowExt};
use crate::gpui_prelude::{AppContext, Role, ScrollDelta, TestAppContext, point, px};
use crate::pane::PaneRowClick;
use crate::root::search::SearchOpenTarget;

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

/// The cursor row of the focused pane.
fn pane_cursor(root: &Root) -> usize {
    focus_pane(&root.state).expect("the pane").cursor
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
fn typing_a_current_query_previews_the_first_match_and_restores_on_empty() {
    let mut root = root();
    let marked = Location::new_local("/tmp/one/beta.txt");
    root.state.marks.insert(marked.clone());
    focus_pane_mut(&mut root.state).expect("the pane").cursor = 1;
    open_current(&mut root);
    settle(&mut root);
    assert_eq!(pane_cursor(&root), 1, "an empty query moves no cursor");
    assert!(root.push_search_query("a"));
    settle(&mut root);
    assert_eq!(rows(&root), vec![0, 1, 2]);
    assert_eq!(pane_cursor(&root), 0, "a query moves to its first match");
    assert_eq!(root.state.marks.sorted(), vec![marked.clone()]);
    assert!(root.clear_search_query());
    assert_eq!(pane_cursor(&root), 1, "an empty edit restores the cursor");
    settle(&mut root);
    assert_eq!(pane_cursor(&root), 1, "an empty reply moves no cursor");
    assert!(root.push_search_query("g"));
    settle(&mut root);
    assert_eq!(rows(&root), vec![2]);
    assert_eq!(
        pane_cursor(&root),
        2,
        "the cursor follows the new first match"
    );
    assert_eq!(root.state.marks.sorted(), vec![marked]);
}

#[test]
fn closing_after_a_preview_restores_the_cursor_and_keeps_marks() {
    let mut root = root();
    let marked = Location::new_local("/tmp/one/beta.txt");
    root.state.marks.insert(marked.clone());
    focus_pane_mut(&mut root.state).expect("the pane").cursor = 1;
    open_current(&mut root);
    settle(&mut root);
    assert!(root.push_search_query("g"));
    settle(&mut root);
    assert_eq!(pane_cursor(&root), 2);
    root.close_search();
    assert!(root.search.is_none());
    assert_eq!(pane_cursor(&root), 1);
    assert_eq!(root.state.marks.sorted(), vec![marked]);
}

#[test]
fn esc_after_a_preview_restores_the_cursor() {
    let mut root = root();
    focus_pane_mut(&mut root.state).expect("the pane").cursor = 1;
    open_current(&mut root);
    settle(&mut root);
    assert!(root.push_search_query("a"));
    settle(&mut root);
    assert_eq!(pane_cursor(&root), 0);
    assert!(root.on_key("Esc", false, false, false));
    assert!(root.search.is_none());
    assert_eq!(pane_cursor(&root), 1);
}

#[test]
fn a_no_match_query_keeps_the_cursor_and_the_dialog() {
    let mut root = root();
    focus_pane_mut(&mut root.state).expect("the pane").cursor = 1;
    open_current(&mut root);
    settle(&mut root);
    assert!(root.push_search_query("zzzz"));
    settle(&mut root);
    assert_eq!(rows(&root), Vec::<usize>::new());
    assert_eq!(pane_cursor(&root), 1, "a no-match query keeps the cursor");
    assert!(root.search_dialog_open());
    assert!(root.clear_search_query());
    settle(&mut root);
    assert!(root.push_search_query("a"));
    settle(&mut root);
    assert_eq!(pane_cursor(&root), 0);
    assert!(root.push_search_query("q"));
    settle(&mut root);
    assert_eq!(rows(&root), Vec::<usize>::new());
    assert_eq!(
        pane_cursor(&root),
        0,
        "a later no-match query keeps the last position"
    );
    assert!(root.search_dialog_open());
}

#[test]
fn a_confirmed_current_search_keeps_the_highlight_until_the_session_ends() {
    let mut root = root();
    focus_pane_mut(&mut root.state).expect("the pane").cursor = 1;
    open_current(&mut root);
    settle(&mut root);
    let pane = focus_pane(&root.state).expect("the pane").clone();
    assert_eq!(root.pane_search_highlight(&pane), None);
    assert!(root.push_search_query("g"));
    assert_eq!(
        root.pane_search_highlight(&pane),
        Some(compile_query("g")),
        "the highlight uses the edited query"
    );
    settle(&mut root);
    assert_eq!(pane_cursor(&root), 2);
    assert_eq!(root.pane_search_highlight(&pane), Some(compile_query("g")));
    assert!(root.confirm_current());
    assert!(root.search_session_active());
    assert_eq!(pane_cursor(&root), 2);
    assert_eq!(
        root.pane_search_highlight(&pane),
        Some(compile_query("g")),
        "the session keeps the highlight"
    );
    assert!(root.end_search_session());
    assert!(root.search.is_none());
    assert_eq!(root.pane_search_highlight(&pane), None);
    assert_eq!(pane_cursor(&root), 2, "the confirmed match stays selected");
}

#[test]
fn select_all_after_a_preview_keeps_the_first_match_and_ends_the_highlight() {
    let mut root = root();
    focus_pane_mut(&mut root.state).expect("the pane").cursor = 0;
    open_current(&mut root);
    settle(&mut root);
    assert!(root.push_search_query("g"));
    settle(&mut root);
    assert_eq!(pane_cursor(&root), 2);
    assert!(root.select_all_current());
    assert!(root.search.is_none());
    assert_eq!(pane_cursor(&root), 2);
    let pane = focus_pane(&root.state).expect("the pane");
    assert_eq!(root.pane_search_highlight(pane), None);
    assert_eq!(
        root.state.marks.sorted(),
        vec![Location::new_local("/tmp/one/gamma.txt")]
    );
}

#[test]
fn pane_search_highlight_needs_the_matching_pane_and_snapshot() {
    let mut root = root();
    open_current(&mut root);
    settle(&mut root);
    let pane = focus_pane(&root.state).expect("the pane").clone();
    assert_eq!(root.pane_search_highlight(&pane), None);
    assert!(root.push_search_query("b"));
    assert_eq!(root.pane_search_highlight(&pane), Some(compile_query("b")));
    settle(&mut root);
    let mut other = pane.clone();
    other.id = PaneId(2);
    assert_eq!(root.pane_search_highlight(&other), None);
    {
        let current = focus_pane_mut(&mut root.state).expect("the pane");
        current.listing.entries = Arc::from(vec![Entry::file("delta.txt")]);
    }
    let changed = focus_pane(&root.state).expect("the pane").clone();
    assert_eq!(
        root.pane_search_highlight(&changed),
        None,
        "the snapshot no longer matches the pane"
    );
    root.tick_search();
    assert_eq!(
        root.pane_search_highlight(&changed),
        Some(compile_query("b")),
        "a refreshed snapshot restores the highlight"
    );
    root.close_search();
    assert_eq!(root.pane_search_highlight(&changed), None);
}

#[gpui_kit::test]
fn search_backdrop_click_after_a_preview_restores_the_cursor(cx: &mut TestAppContext) {
    let mut root = root();
    let marked = Location::new_local("/tmp/one/beta.txt");
    root.state.marks.insert(marked.clone());
    focus_pane_mut(&mut root.state).expect("the pane").cursor = 1;
    open_current(&mut root);
    settle(&mut root);
    assert!(root.push_search_query("g"));
    settle(&mut root);
    assert_eq!(pane_cursor(&root), 2);
    let (window, view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        click_at(window, point(px(4.0), px(4.0)), cx);
        view.read_with(cx, |root, _| {
            assert!(root.search.is_none());
            assert_eq!(pane_cursor(root), 1);
            assert_eq!(root.state.marks.sorted(), vec![marked]);
        });
    })
    .unwrap();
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

#[test]
fn the_dialog_derives_the_current_search_overlay_and_clears_on_close() {
    let mut root = root();
    assert_eq!(root.overlay, Overlay::None);
    open_current(&mut root);
    assert_eq!(root.overlay, Overlay::CurrentSearch);
    assert_eq!(root.derive_overlay(), Overlay::CurrentSearch);
    assert!(root.overlay_element().is_some());
    settle(&mut root);
    assert_eq!(root.overlay, Overlay::CurrentSearch);
    root.close_search();
    assert_eq!(root.overlay, Overlay::None);
    assert_eq!(root.derive_overlay(), Overlay::None);
    assert!(root.overlay_element().is_none());
}

#[test]
fn a_recursive_search_does_not_derive_the_current_dialog_overlay() {
    let mut root = root();
    assert!(root.run_command(CommandId("find:recursive"), None));
    assert_ne!(root.overlay, Overlay::CurrentSearch);
}

#[test]
fn the_search_labels_name_the_field_and_both_buttons() {
    assert_eq!(accessibility::SEARCH_FIELD, "Search");
    assert_eq!(accessibility::SEARCH_OK, "OK");
    assert_eq!(accessibility::SEARCH_SELECT_ALL, "Select all");
}

#[gpui_kit::test]
fn the_current_search_dialog_exposes_screen_reader_labels(cx: &mut TestAppContext) {
    let mut root = root();
    open_current(&mut root);
    settle(&mut root);
    let (window, _view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        let field = window.find_by_label(accessibility::SEARCH_FIELD);
        assert_eq!(field.role(), Some(Role::TextInput));
        let ok = window.find_by_label(accessibility::SEARCH_OK);
        assert_eq!(ok.role(), Some(Role::Button));
        let select_all = window.find_by_label(accessibility::SEARCH_SELECT_ALL);
        assert_eq!(select_all.role(), Some(Role::Button));
    })
    .unwrap();
}

#[gpui_kit::test]
fn search_button_hover_sets_the_state_and_the_hover_tint(cx: &mut TestAppContext) {
    let mut root = root();
    open_current(&mut root);
    settle(&mut root);
    let (window, view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        window.hover("search-ok", cx);
        view.read_with(cx, |root, _| {
            assert_eq!(
                root.search.as_ref().and_then(|ui| ui.hover),
                Some(SearchHover::Ok)
            );
            assert_eq!(
                root.search_button_background(SearchHover::Ok),
                Some(crate::colour::token(&root.theme, "row", "hover_bg"))
            );
            assert_eq!(root.search_button_background(SearchHover::SelectAll), None);
        });
        window.hover("search-select-all", cx);
        view.read_with(cx, |root, _| {
            assert_eq!(
                root.search.as_ref().and_then(|ui| ui.hover),
                Some(SearchHover::SelectAll)
            );
            assert_eq!(root.search_button_background(SearchHover::Ok), None);
            assert_eq!(
                root.search_button_background(SearchHover::SelectAll),
                Some(crate::colour::token(&root.theme, "row", "hover_bg"))
            );
        });
        window.hover("search-field", cx);
        view.read_with(cx, |root, _| {
            assert_eq!(root.search.as_ref().and_then(|ui| ui.hover), None);
            assert_eq!(root.search_button_background(SearchHover::Ok), None);
            assert_eq!(root.search_button_background(SearchHover::SelectAll), None);
        });
    })
    .unwrap();
}

#[gpui_kit::test]
fn search_ok_button_click_confirms_like_the_action(cx: &mut TestAppContext) {
    let mut keyboard = root();
    open_current(&mut keyboard);
    settle(&mut keyboard);
    let kept = Location::new_local("/tmp/one/gamma.txt");
    keyboard.state.marks.insert(kept.clone());
    assert!(keyboard.confirm_current());

    let mut root = root();
    root.state.marks.insert(kept);
    open_current(&mut root);
    settle(&mut root);
    let (window, view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        window.click("search-ok", cx);
        view.read_with(cx, |root, _| {
            assert!(root.search_session_active());
            assert!(!root.search_dialog_open());
            assert_eq!(root.overlay, Overlay::None);
            assert_eq!(root.state.marks.sorted(), keyboard.state.marks.sorted());
            assert_eq!(
                focus_pane(&root.state).map(|pane| pane.cursor),
                focus_pane(&keyboard.state).map(|pane| pane.cursor)
            );
            assert_eq!(
                root.search
                    .as_ref()
                    .and_then(|ui| ui.session.as_ref())
                    .map(|session| (session.pane, session.position, session.matches.clone())),
                keyboard
                    .search
                    .as_ref()
                    .and_then(|ui| ui.session.as_ref())
                    .map(|session| (session.pane, session.position, session.matches.clone()))
            );
        });
    })
    .unwrap();
}

#[gpui_kit::test]
fn search_select_all_button_click_marks_all_matches_and_closes(cx: &mut TestAppContext) {
    let mut root = root();
    root.state
        .marks
        .insert(Location::new_local("/tmp/other/old.txt"));
    open_current(&mut root);
    settle(&mut root);
    let (window, view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        window.click("search-select-all", cx);
        view.read_with(cx, |root, _| {
            assert!(root.search.is_none());
            assert!(!root.search_dialog_open());
            assert!(!root.search_session_active());
            assert_eq!(root.overlay, Overlay::None);
            assert_eq!(
                root.state.marks.sorted(),
                vec![
                    Location::new_local("/tmp/one/alpha.txt"),
                    Location::new_local("/tmp/one/beta.txt"),
                    Location::new_local("/tmp/one/gamma.txt"),
                ]
            );
            assert_eq!(
                root.mark_anchor,
                Some(Location::new_local("/tmp/one/alpha.txt"))
            );
            assert_eq!(focus_pane(&root.state).expect("the pane").cursor, 0);
        });
    })
    .unwrap();
}

#[gpui_kit::test]
fn search_panel_click_keeps_the_dialog_open(cx: &mut TestAppContext) {
    let mut root = root();
    let at = focus_pane(&root.state).expect("the pane").at.clone();
    let before = focus_pane(&root.state).expect("the pane").cursor;
    open_current(&mut root);
    settle(&mut root);
    let (window, view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        window.click_at("search-panel", point(px(2.0), px(2.0)), cx);
        view.read_with(cx, |root, _| {
            assert!(root.search_dialog_open());
            assert_eq!(root.overlay, Overlay::CurrentSearch);
            let pane = focus_pane(&root.state).expect("the pane");
            assert_eq!(pane.at, at);
            assert_eq!(pane.cursor, before);
            assert!(root.state.marks.is_empty());
        });
    })
    .unwrap();
}

#[gpui_kit::test]
fn search_backdrop_click_closes_search_and_keeps_pane_state(cx: &mut TestAppContext) {
    let mut root = root();
    let marked = Location::new_local("/tmp/one/beta.txt");
    root.state.marks.insert(marked.clone());
    focus_pane_mut(&mut root.state).expect("the pane").cursor = 2;
    let at = focus_pane(&root.state).expect("the pane").at.clone();
    open_current(&mut root);
    settle(&mut root);
    let (window, view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        click_at(window, point(px(4.0), px(4.0)), cx);
        view.read_with(cx, |root, _| {
            assert!(root.search.is_none());
            assert!(!root.search_dialog_open());
            assert_eq!(root.overlay, Overlay::None);
            let pane = focus_pane(&root.state).expect("the pane");
            assert_eq!(pane.at, at);
            assert_eq!(pane.cursor, 2);
            assert_eq!(root.state.marks.sorted(), vec![marked]);
        });
    })
    .unwrap();
}

#[gpui_kit::test]
fn search_backdrop_click_does_not_reach_the_pane_row_behind(cx: &mut TestAppContext) {
    let mut root = root();
    open_current(&mut root);
    settle(&mut root);
    assert_eq!(focus_pane(&root.state).expect("the pane").cursor, 0);
    let (window, view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        let panel = window.find("search-panel").bounds();
        let row = window.find(("row", 1usize)).bounds().center();
        assert!(
            row.y >= panel.origin.y + panel.size.height,
            "the row sits below the dialog"
        );
        click_at(window, row, cx);
        view.read_with(cx, |root, _| {
            assert!(root.search.is_none());
            assert_eq!(root.overlay, Overlay::None);
            let pane = focus_pane(&root.state).expect("the pane");
            assert_eq!(pane.cursor, 0, "the click does not reach the row behind");
            assert!(root.state.marks.is_empty());
            assert_eq!(root.mark_anchor, None);
        });
    })
    .unwrap();
}

#[test]
fn slash_opens_the_current_search_and_esc_closes_without_a_pane_change() {
    let mut root = root();
    let marked = Location::new_local("/tmp/one/beta.txt");
    root.state.marks.insert(marked.clone());
    let at = focus_pane(&root.state).expect("the pane").at.clone();
    focus_pane_mut(&mut root.state).expect("the pane").cursor = 2;
    assert!(root.on_key("/", false, false, false));
    assert!(root.search_dialog_open());
    assert_eq!(root.overlay, Overlay::CurrentSearch);
    settle(&mut root);
    assert!(root.on_key("Esc", false, false, false));
    assert!(root.search.is_none());
    assert!(!root.search_dialog_open());
    assert_eq!(root.overlay, Overlay::None);
    let pane = focus_pane(&root.state).expect("the pane");
    assert_eq!(pane.at, at);
    assert_eq!(pane.cursor, 2);
    assert_eq!(root.state.marks.sorted(), vec![marked]);
}

#[test]
fn typing_space_and_backspace_edit_the_current_query() {
    let mut root = root();
    assert!(root.on_key("/", false, false, false));
    settle(&mut root);
    for key in ["b", "e", "t", "a"] {
        assert!(root.on_key(key, false, false, false));
    }
    assert_eq!(root.search.as_ref().expect("the UI").query, "beta");
    settle(&mut root);
    assert_eq!(rows(&root), vec![1]);
    assert!(root.on_key("Space", false, false, false));
    assert_eq!(root.search.as_ref().expect("the UI").query, "beta ");
    assert!(root.on_key(" ", false, false, false));
    assert_eq!(root.search.as_ref().expect("the UI").query, "beta  ");
    assert!(root.on_key("Backspace", false, false, false));
    assert!(root.on_key("Backspace", false, false, false));
    assert_eq!(root.search.as_ref().expect("the UI").query, "beta");
    settle(&mut root);
    assert_eq!(rows(&root), vec![1], "the filter runs after the edit");
    assert!(root.on_key("Backspace", false, false, false));
    assert_eq!(root.search.as_ref().expect("the UI").query, "bet");
}

#[test]
fn the_dialog_consumes_every_key_and_drops_modifier_chords() {
    let mut root = root();
    open_current(&mut root);
    settle(&mut root);
    for key in ["Up", "Down", "Tab", "Delete", "F5"] {
        assert!(root.on_key(key, false, false, false), "{key} is consumed");
    }
    assert_eq!(root.search.as_ref().expect("the UI").query, "");
    assert_eq!(focus_pane(&root.state).expect("the pane").cursor, 0);
    assert!(root.on_key("x", true, false, false));
    assert!(root.on_key("a", false, false, true));
    assert_eq!(root.search.as_ref().expect("the UI").query, "");
    assert!(root.state.register.is_empty());
    assert!(root.search_dialog_open());
}

#[test]
fn enter_key_keeps_the_marks_and_moves_the_cursor_to_the_first_match() {
    let mut root = root();
    let kept = Location::new_local("/tmp/one/gamma.txt");
    root.state.marks.insert(kept.clone());
    focus_pane_mut(&mut root.state).expect("the pane").cursor = 2;
    open_current(&mut root);
    settle(&mut root);
    assert!(root.push_search_query("beta"));
    settle(&mut root);
    assert!(root.on_key("Enter", false, false, false));
    assert!(!root.search_dialog_open());
    assert!(root.search_session_active());
    assert_eq!(focus_pane(&root.state).expect("the pane").cursor, 1);
    assert_eq!(root.state.marks.sorted(), vec![kept]);
}

#[test]
fn ctrl_enter_selects_all_matches_and_closes_without_a_session() {
    let mut root = root();
    root.state
        .marks
        .insert(Location::new_local("/tmp/other/old.txt"));
    open_current(&mut root);
    settle(&mut root);
    assert!(root.on_key("Enter", true, false, false));
    assert!(root.search.is_none());
    assert!(!root.search_dialog_open());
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
fn session_keys_traverse_with_wrap_and_previous_is_not_paste() {
    let mut root = root();
    open_current(&mut root);
    settle(&mut root);
    assert!(root.on_key("Enter", false, false, false));
    assert_eq!(focus_pane(&root.state).expect("the pane").cursor, 0);
    assert!(root.search_session_active());
    assert!(root.on_key("n", false, false, false));
    assert_eq!(focus_pane(&root.state).expect("the pane").cursor, 1);
    assert!(root.on_key("n", false, false, false));
    assert_eq!(focus_pane(&root.state).expect("the pane").cursor, 2);
    assert!(root.on_key("n", false, false, false));
    assert_eq!(
        focus_pane(&root.state).expect("the pane").cursor,
        0,
        "n wraps to the first match"
    );
    assert!(root.on_key("p", false, false, false));
    assert_eq!(
        focus_pane(&root.state).expect("the pane").cursor,
        2,
        "p moves to the previous match"
    );
    assert_eq!(root.state.paste_task, None);
    assert!(root.search_session_active());
    assert!(root.on_key("p", false, false, false));
    assert_eq!(focus_pane(&root.state).expect("the pane").cursor, 1);
    assert!(root.on_key("p", false, false, false));
    assert_eq!(focus_pane(&root.state).expect("the pane").cursor, 0);
    assert!(root.on_key("p", false, false, false));
    assert_eq!(
        focus_pane(&root.state).expect("the pane").cursor,
        2,
        "p wraps to the last match"
    );
}

#[test]
fn another_key_ends_the_session_and_p_runs_paste_afterwards() {
    let dir = tempfile::tempdir().unwrap();
    let mut root = entered_root(&dir);
    let source = Location::new_local(dir.path().join("top.txt"));
    root.state.register.set_yank(vec![source]);
    open_current(&mut root);
    settle(&mut root);
    assert!(root.on_key("Enter", false, false, false));
    assert!(root.search_session_active());
    assert_eq!(focus_pane(&root.state).expect("the pane").cursor, 0);
    assert!(root.on_key("j", false, false, false));
    assert!(!root.search_session_active());
    assert!(root.search.is_none());
    assert_eq!(
        focus_pane(&root.state).expect("the pane").cursor,
        1,
        "j continues as cursor:down after the session ends"
    );
    assert!(root.on_key("p", false, false, false));
    assert!(root.search.is_none());
    let id = root
        .state
        .paste_task
        .expect("p runs file:paste after the traversal ends");
    root.tasks
        .wait(id, Duration::from_secs(2))
        .expect("the paste task ends");
}

#[test]
fn click_row_ends_the_session_and_moves_the_cursor() {
    let mut root = root();
    open_current(&mut root);
    settle(&mut root);
    assert!(root.on_key("Enter", false, false, false));
    assert!(root.search_session_active());
    assert!(root.click_row(2));
    assert!(!root.search_session_active());
    assert!(root.search.is_none());
    assert_eq!(focus_pane(&root.state).expect("the pane").cursor, 2);
}

#[test]
fn pane_row_click_ends_the_session_and_sets_the_mark_anchor() {
    let mut root = root();
    root.state
        .marks
        .insert(Location::new_local("/tmp/other/old.txt"));
    open_current(&mut root);
    settle(&mut root);
    assert!(root.on_key("Enter", false, false, false));
    assert!(root.search_session_active());
    assert!(root.pane_row_click(PaneId(1), 1, PaneRowClick::Selection));
    assert!(!root.search_session_active());
    assert!(root.search.is_none());
    assert_eq!(
        root.mark_anchor,
        Some(Location::new_local("/tmp/one/beta.txt"))
    );
    assert!(root.state.marks.is_empty());
}

#[test]
fn a_focus_change_to_the_other_pane_ends_the_session() {
    let mut root = root();
    let other = root
        .state
        .active_tab_mut()
        .expect("the tab")
        .split(Axis::Horizontal, 0.5)
        .expect("the split");
    open_current(&mut root);
    settle(&mut root);
    assert!(root.on_key("Enter", false, false, false));
    assert!(root.search_session_active());
    root.state.active_tab_mut().expect("the tab").focus = other;
    root.tick_search();
    assert!(!root.search_session_active());
    assert!(root.search.is_none());
}

#[test]
fn a_tab_switch_ends_the_session() {
    let mut root = root();
    let at = focus_pane(&root.state).expect("the pane").at.clone();
    root.state.tabs.push(Tab::new(
        TabId(2),
        Pane::new(PaneId(2), Listing::empty(at, 0)),
    ));
    open_current(&mut root);
    settle(&mut root);
    assert!(root.on_key("Enter", false, false, false));
    assert!(root.search_session_active());
    root.state.active = 1;
    root.tick_search();
    assert!(!root.search_session_active());
    assert!(root.search.is_none());
}

#[test]
fn search_consumes_esc_before_the_preview_child() {
    let dir = tempfile::tempdir().unwrap();
    let rules = bower_core::PreviewRules {
        program: "/bin/sh".to_string(),
        overlay_args: vec![
            "-c".to_string(),
            "sleep 5".to_string(),
            "bower-preview-stub".to_string(),
        ],
        ..bower_core::PreviewRules::default()
    };
    let mut root = preview_root(&dir, rules);
    assert!(root.run_command(CommandId("preview:open"), None));
    assert!(root.preview_child.is_some());
    open_current(&mut root);
    settle(&mut root);
    assert!(root.on_key("q", false, false, false));
    assert_eq!(root.search.as_ref().expect("the UI").query, "q");
    assert!(root.preview_child.is_some(), "the dialog takes q as text");
    assert!(root.on_key("Esc", false, false, false));
    assert!(root.search.is_none());
    assert!(
        root.preview_child.is_some(),
        "the dialog takes Esc before the preview child"
    );
    assert!(root.on_key("Esc", false, false, false));
    assert!(
        root.preview_child.is_none(),
        "the next Esc closes the preview"
    );
}

/// Build one app state over the loaded listing of `dir`.
fn state_at(dir: &tempfile::TempDir) -> AppState {
    let storage = Local::new();
    let at = Location::new_local(dir.path());
    let listing = storage.read_dir(&at).expect("the temp root reads");
    AppState::new(Tab::new(TabId(1), Pane::new(PaneId(1), listing)))
}

/// Build one root over `dir` with the `Walk` engine and adjusted handles.
fn root_at(dir: &tempfile::TempDir, tune: impl FnOnce(&mut WindowHandles)) -> Root {
    let state = state_at(dir);
    let mut window_handles = handles();
    window_handles.search_engine = bower_fs::Engine::Walk;
    window_handles.search_prewarm = false;
    tune(&mut window_handles);
    Root::new(state, Theme::default(), window_handles)
}

/// Open the recursive modal through the command hook.
fn open_recursive(root: &mut Root) {
    assert!(root.run_command(CommandId("find:recursive"), None));
}

/// The open recursive state.
fn recursive(root: &Root) -> &RecursiveSearch {
    root.search
        .as_ref()
        .and_then(|ui| ui.recursive.as_ref())
        .expect("the recursive search is open")
}

/// The sorted result names of the open recursive modal.
fn recursive_names(root: &Root) -> Vec<String> {
    let mut names: Vec<String> = recursive(root)
        .list
        .rows
        .iter()
        .map(|row| row.name.clone())
        .collect();
    names.sort();
    names
}

/// Wait until the recursive rows match `expected` for the current generation.
fn wait_recursive_rows(root: &mut Root, expected: &[&str]) {
    let expected: Vec<String> = expected.iter().map(|name| name.to_string()).collect();
    assert!(
        wait_until(|| {
            root.tick_search();
            let Some(ui) = root.search.as_ref() else {
                return false;
            };
            let Some(recursive) = ui.recursive.as_ref() else {
                return false;
            };
            recursive.applied_generation == ui.generation && recursive_names(root) == expected
        }),
        "the recursive rows match {expected:?}"
    );
}

/// Wait until the recursive scan ends and the rows match `expected`.
fn wait_recursive_rows_done(root: &mut Root, expected: &[&str]) {
    let expected: Vec<String> = expected.iter().map(|name| name.to_string()).collect();
    assert!(
        wait_until(|| {
            root.tick_search();
            let Some(ui) = root.search.as_ref() else {
                return false;
            };
            let Some(recursive) = ui.recursive.as_ref() else {
                return false;
            };
            recursive.scan_done
                && recursive.list.done
                && recursive.applied_generation == ui.generation
                && recursive_names(root) == expected
        }),
        "the recursive scan ends with {expected:?}"
    );
}

/// Wait until the warm scan in the slot ends.
fn wait_warm_done(root: &mut Root) {
    assert!(
        wait_until(|| {
            root.tick_search();
            root.prewarm.as_ref().is_some_and(|warm| warm.done)
        }),
        "the warm scan ends"
    );
}

/// Write one file in a test directory.
fn write_file(dir: &tempfile::TempDir, path: &str) {
    let storage = Local::new();
    let base = Location::new_local(dir.path());
    if let Some(parent) = Path::new(path).parent() {
        let mut current = base.clone();
        for component in parent.components() {
            current = current.join(component);
            let _ = storage.create_dir(&current);
        }
    }
    storage
        .write(&base.join(path), b"x")
        .expect("the test file writes");
}

#[test]
fn recursive_open_empty_query_shows_no_rows_and_starts_no_scan() {
    let dir = tempfile::tempdir().expect("the test tree starts");
    write_file(&dir, "alpha.txt");
    write_file(&dir, "beta.txt");
    let mut root = root_at(&dir, |_| {});
    open_recursive(&mut root);
    assert!(root.recursive_search_open());
    assert_ne!(root.overlay, Overlay::CurrentSearch);
    let record = recursive(&root);
    assert!(record.list.rows.is_empty());
    assert!(record.workers.is_none());
    assert!(!record.scan_done);
    assert_eq!(record.list.cursor, 0);
    assert_eq!(record.list.first, 0);
    assert!(!root.search_walking());
    assert!(root.prewarm.is_none());
    assert!(root.prewarm_due.is_none());
    assert!(root.notifier.is_empty());
}

#[test]
fn recursive_query_scan_includes_hidden_skips_links_and_respects_depth() {
    let dir = tempfile::tempdir().expect("the test tree starts");
    write_file(&dir, "alpha.txt");
    write_file(&dir, ".hidden.txt");
    write_file(&dir, "sub/beta.txt");
    write_file(&dir, "deep/deeper/gamma.txt");
    let storage = Local::new();
    let base = Location::new_local(dir.path());
    storage
        .symlink(&base.join("alpha.txt"), &base.join("link.txt"))
        .expect("the file link starts");
    storage
        .symlink(&base.join("sub"), &base.join("link_dir"))
        .expect("the dir link starts");
    let mut root = root_at(&dir, |window| {
        window.search_max_depth = 2;
    });
    open_recursive(&mut root);
    assert!(root.push_recursive_query("*"));
    wait_recursive_rows_done(&mut root, &[".hidden.txt", "alpha.txt", "beta.txt"]);
    assert_eq!(
        recursive_names(&root),
        vec![".hidden.txt", "alpha.txt", "beta.txt"]
    );

    assert!(root.clear_recursive_query());
    assert!(
        recursive(&root).list.rows.is_empty(),
        "a query edit clears rows"
    );
    wait_recursive_rows(&mut root, &[]);
    assert!(root.push_recursive_query("bta"));
    wait_recursive_rows(&mut root, &["beta.txt"]);
    assert!(root.clear_recursive_query());
    wait_recursive_rows(&mut root, &[]);

    assert!(root.push_recursive_query("*.txt"));
    wait_recursive_rows(&mut root, &[".hidden.txt", "alpha.txt", "beta.txt"]);
    assert!(root.clear_recursive_query());
    wait_recursive_rows(&mut root, &[]);
    assert!(root.push_recursive_query("alpha"));
    wait_recursive_rows(&mut root, &["alpha.txt"]);
    assert!(root.pop_recursive_query());
    wait_recursive_rows(&mut root, &["alpha.txt"]);
    assert!(root.clear_recursive_query());
    wait_recursive_rows(&mut root, &[]);
    assert!(!root.pop_recursive_query());
}

#[test]
fn recursive_selection_wraps_and_query_edit_resets_the_cursor() {
    let dir = tempfile::tempdir().expect("the test tree starts");
    write_file(&dir, "alpha.txt");
    write_file(&dir, "beta.txt");
    write_file(&dir, "gamma.txt");
    let mut root = root_at(&dir, |_| {});
    open_recursive(&mut root);
    assert!(root.push_recursive_query("*"));
    wait_recursive_rows_done(&mut root, &["alpha.txt", "beta.txt", "gamma.txt"]);
    assert_eq!(recursive(&root).list.cursor, 0);
    assert_eq!(recursive(&root).list.first, 0);
    assert!(root.recursive_previous());
    assert_eq!(recursive(&root).list.cursor, 2);
    assert!(root.recursive_next());
    assert_eq!(recursive(&root).list.cursor, 0);
    assert!(root.recursive_next());
    assert_eq!(recursive(&root).list.cursor, 1);
    assert!(root.recursive_next());
    assert_eq!(recursive(&root).list.cursor, 2);
    assert!(root.clear_recursive_query());
    assert_eq!(
        recursive(&root).list.cursor,
        0,
        "a query edit resets the cursor"
    );
    wait_recursive_rows(&mut root, &[]);
    assert!(root.push_recursive_query("beta"));
    wait_recursive_rows(&mut root, &["beta.txt"]);
    assert_eq!(recursive(&root).list.cursor, 0);
}

#[test]
fn recursive_results_highlight_the_query_and_follow_the_first_match() {
    let dir = tempfile::tempdir().expect("the test tree starts");
    write_file(&dir, "alpha.txt");
    write_file(&dir, "beta.txt");
    write_file(&dir, "gamma.txt");
    let mut root = root_at(&dir, |_| {});
    open_recursive(&mut root);
    assert!(root.push_recursive_query("al"));
    wait_recursive_rows(&mut root, &["alpha.txt"]);
    let selected = recursive(&root)
        .list
        .selected()
        .expect("the query shows rows");
    assert_eq!(selected.name, "alpha.txt");
    assert_eq!(
        crate::pane::name_segments(&selected.name, &compile_query("al")),
        vec![("al".to_string(), true), ("pha.txt".to_string(), false)]
    );
    assert!(root.clear_recursive_query());
    wait_recursive_rows(&mut root, &[]);
    assert!(root.push_recursive_query("gm"));
    wait_recursive_rows(&mut root, &["gamma.txt"]);
    let selected = recursive(&root)
        .list
        .selected()
        .expect("the query shows rows");
    assert_eq!(selected.name, "gamma.txt");
    assert_eq!(
        crate::pane::name_segments(&selected.name, &compile_query("gm")),
        vec![
            ("g".to_string(), true),
            ("a".to_string(), false),
            ("m".to_string(), true),
            ("ma.txt".to_string(), false)
        ]
    );
    assert!(root.clear_recursive_query());
    wait_recursive_rows(&mut root, &[]);
    assert!(root.push_recursive_query("be"));
    wait_recursive_rows(&mut root, &["beta.txt"]);
    let selected = recursive(&root)
        .list
        .selected()
        .expect("the query shows rows");
    assert_eq!(selected.name, "beta.txt");
    assert_eq!(
        crate::pane::name_segments(&selected.name, &compile_query("be")),
        vec![("be".to_string(), true), ("ta.txt".to_string(), false)]
    );
}

#[test]
fn recursive_accept_rows_drops_stale_generations_and_keeps_the_cursor_on_append() {
    let dir = tempfile::tempdir().expect("the test tree starts");
    write_file(&dir, "alpha.txt");
    write_file(&dir, "beta.txt");
    write_file(&dir, "gamma.txt");
    let mut root = root_at(&dir, |_| {});
    open_recursive(&mut root);
    assert!(root.push_recursive_query("*"));
    wait_recursive_rows_done(&mut root, &["alpha.txt", "beta.txt", "gamma.txt"]);
    let generation = root.search.as_ref().expect("the UI").generation;
    let before = recursive_names(&root);
    {
        let record = root
            .search
            .as_mut()
            .and_then(|ui| ui.recursive.as_mut())
            .expect("the recursive state");
        assert!(!record.accept_rows(
            generation,
            generation.wrapping_sub(1),
            vec![Location::new_local("/tmp/nope/stale.txt")],
            false
        ));
        assert_eq!(record.applied_generation, generation);
        record.list.cursor = 1;
        record.list.first = 0;
        assert!(record.accept_rows(
            generation,
            generation,
            vec![Location::new_local("/tmp/nope/appended.txt")],
            false
        ));
        assert_eq!(record.list.cursor, 1, "an append keeps the cursor");
        assert_eq!(record.list.rows.len(), before.len() + 1);
        assert!(record.accept_rows(
            generation,
            generation,
            vec![Location::new_local("/tmp/nope/only.txt")],
            true
        ));
        assert_eq!(record.list.cursor, 0, "a replace selects row 0");
        assert_eq!(record.list.first, 0);
    }
    assert_eq!(recursive_names(&root), vec!["only.txt"]);
}

#[test]
fn recursive_open_moves_the_captured_pane_with_history_and_selects_the_file() {
    let dir = tempfile::tempdir().expect("the test tree starts");
    write_file(&dir, "nested/target.txt");
    let root_at_dir = Location::new_local(dir.path());
    let nested = root_at_dir.join("nested");
    let mut root = root_at(&dir, |_| {});
    open_recursive(&mut root);
    assert!(root.push_recursive_query("target"));
    wait_recursive_rows(&mut root, &["target.txt"]);
    assert!(root.open_recursive_selected());
    assert!(
        recursive(&root).opening.is_some(),
        "the parent read runs on a worker"
    );
    assert!(
        wait_until(|| {
            root.tick_search();
            root.search.is_none()
        }),
        "the parent read ends and closes the modal"
    );
    assert!(root.prewarm.is_none());
    assert!(root.notifier.is_empty());
    let pane = focus_pane(&root.state).expect("the pane");
    assert_eq!(pane.at, nested);
    assert_eq!(
        pane.current().map(|entry| entry.name_lossy().into_owned()),
        Some("target.txt".to_string())
    );
    assert_eq!(pane.history.back.last(), Some(&root_at_dir));
    let mut copy = pane.clone();
    assert_eq!(copy.step_back(), Some(root_at_dir));
}

#[test]
fn recursive_open_missing_file_shows_a_notice_and_keeps_the_modal() {
    let dir = tempfile::tempdir().expect("the test tree starts");
    write_file(&dir, "nested/target.txt");
    let root_at_dir = Location::new_local(dir.path());
    let mut root = root_at(&dir, |_| {});
    open_recursive(&mut root);
    assert!(root.push_recursive_query("target"));
    wait_recursive_rows(&mut root, &["target.txt"]);
    Local::new()
        .remove(&Location::new_local(dir.path().join("nested/target.txt")))
        .expect("the file removes");
    assert!(root.open_recursive_selected());
    assert!(
        wait_until(|| {
            root.tick_search();
            root.search
                .as_ref()
                .and_then(|ui| ui.recursive.as_ref())
                .is_some_and(|recursive| recursive.opening.is_none())
                && !root.notifier.is_empty()
        }),
        "the missing file shows one notice"
    );
    assert!(root.recursive_search_open());
    assert_eq!(recursive(&root).list.rows.len(), 1);
    assert_eq!(focus_pane(&root.state).expect("the pane").at, root_at_dir);
    let notices = root.notifier.snapshot();
    assert_eq!(notices.len(), 1);
    assert_eq!(notices[0].kind, NoticeKind::Error);
    assert!(notices[0].text.contains("file"));
}

#[test]
fn recursive_open_parent_error_shows_a_notice_and_keeps_the_modal() {
    let dir = tempfile::tempdir().expect("the test tree starts");
    write_file(&dir, "nested/target.txt");
    let root_at_dir = Location::new_local(dir.path());
    let mut root = root_at(&dir, |_| {});
    open_recursive(&mut root);
    assert!(root.push_recursive_query("target"));
    wait_recursive_rows(&mut root, &["target.txt"]);
    Local::new()
        .remove(&Location::new_local(dir.path().join("nested")))
        .expect("the folder removes");
    assert!(root.open_recursive_selected());
    assert!(
        wait_until(|| {
            root.tick_search();
            root.search
                .as_ref()
                .and_then(|ui| ui.recursive.as_ref())
                .is_some_and(|recursive| recursive.opening.is_none())
                && !root.notifier.is_empty()
        }),
        "the failed parent read shows one notice"
    );
    assert!(root.recursive_search_open());
    assert_eq!(focus_pane(&root.state).expect("the pane").at, root_at_dir);
    let notices = root.notifier.snapshot();
    assert_eq!(notices.len(), 1);
    assert_eq!(notices[0].kind, NoticeKind::Error);
    assert!(notices[0].text.contains("folder"));
}

/// Build one root with a gated storage for the parent listing read.
fn gated_root(
    dir: &tempfile::TempDir,
    listing: Listing,
) -> (Root, mpsc::Receiver<()>, mpsc::Sender<()>) {
    let (storage, entered, release) = TestStorage::gated(listing);
    let storage: Arc<dyn Storage> = Arc::new(storage);
    let mut window_handles = handles();
    window_handles.search_engine = bower_fs::Engine::Walk;
    window_handles.search_prewarm = false;
    window_handles.storage = Arc::clone(&storage);
    window_handles.tasks = TaskEngine::new(1, storage);
    let root = Root::new(state_at(dir), Theme::default(), window_handles);
    (root, entered, release)
}

#[test]
fn recursive_open_ignores_a_second_request_and_applies_the_worker_reply() {
    let dir = tempfile::tempdir().expect("the test tree starts");
    write_file(&dir, "nested/target.txt");
    let root_at_dir = Location::new_local(dir.path());
    let parent = root_at_dir.join("nested");
    let listing = Listing {
        at: parent.clone(),
        entries: Arc::from(vec![Entry::file("target.txt")]),
        generation: 1,
        readable: true,
        truncated: false,
    };
    let (mut root, entered, release) = gated_root(&dir, listing);
    open_recursive(&mut root);
    assert!(root.push_recursive_query("target"));
    wait_recursive_rows(&mut root, &["target.txt"]);
    let started = Instant::now();
    assert!(root.open_recursive_selected());
    assert!(
        started.elapsed() < Duration::from_millis(500),
        "the open action starts a worker without waiting for storage"
    );
    let generation = recursive(&root).opening.expect("the open generation");
    assert!(
        entered.recv_timeout(Duration::from_secs(2)).is_ok(),
        "the parent read starts on the worker"
    );
    assert_eq!(focus_pane(&root.state).expect("the pane").at, root_at_dir);
    assert!(root.recursive_search_open());
    assert!(
        !root.open_recursive_selected(),
        "a second open request is ignored"
    );
    assert_eq!(recursive(&root).opening, Some(generation));
    assert_eq!(root.open_generation, generation);
    release.send(()).expect("the read releases");
    assert!(
        wait_until(|| {
            root.tick_search();
            root.search.is_none()
        }),
        "the reply moves the pane and closes the modal"
    );
    let pane = focus_pane(&root.state).expect("the pane");
    assert_eq!(pane.at, parent);
    assert_eq!(
        pane.current().map(|entry| entry.name_lossy().into_owned()),
        Some("target.txt".to_string())
    );
    assert_eq!(pane.history.back.last(), Some(&root_at_dir));
}

#[test]
fn recursive_close_while_open_read_runs_drops_the_stale_reply() {
    let dir = tempfile::tempdir().expect("the test tree starts");
    write_file(&dir, "nested/target.txt");
    write_file(&dir, "top.txt");
    let root_at_dir = Location::new_local(dir.path());
    let parent = root_at_dir.join("nested");
    let listing = Listing {
        at: parent,
        entries: Arc::from(vec![Entry::file("target.txt")]),
        generation: 1,
        readable: true,
        truncated: false,
    };
    let (mut root, entered, release) = gated_root(&dir, listing);
    let before = focus_pane(&root.state).expect("the pane").cursor;
    open_recursive(&mut root);
    assert!(root.push_recursive_query("target"));
    wait_recursive_rows(&mut root, &["target.txt"]);
    assert!(root.open_recursive_selected());
    assert!(entered.recv_timeout(Duration::from_secs(2)).is_ok());
    let generation = root.open_generation;
    root.close_search();
    assert!(root.search.is_none(), "the close happens before the reply");
    release.send(()).expect("the read releases");
    assert!(
        wait_until(|| {
            root.tick_search();
            root.open_pending.is_none()
        }),
        "the stale reply drains"
    );
    assert!(root.open_generation != generation);
    assert!(root.search.is_none());
    let pane = focus_pane(&root.state).expect("the pane");
    assert_eq!(pane.at, root_at_dir);
    assert_eq!(pane.cursor, before);
}

#[test]
fn prewarm_reuses_a_finished_scan_and_filters_raw_rows() {
    let dir = tempfile::tempdir().expect("the test tree starts");
    write_file(&dir, "alpha.txt");
    write_file(&dir, "beta.txt");
    let mut root = root_at(&dir, |window| {
        window.search_prewarm = true;
    });
    let due = root.prewarm_due.expect("the idle timer arms");
    assert!(root.prewarm.is_none());
    root.tick_search_at(due - Duration::from_millis(1));
    assert!(root.prewarm.is_none(), "the timer waits for its deadline");
    root.tick_search_at(due);
    assert!(root.prewarm.is_some(), "the deadline starts one warm scan");
    wait_warm_done(&mut root);
    write_file(&dir, "late.txt");
    open_recursive(&mut root);
    assert!(root.prewarm.is_none(), "the modal takes the warm worker");
    assert!(recursive(&root).list.rows.is_empty());
    assert!(recursive(&root).list.done);
    assert!(root.push_recursive_query("*"));
    wait_recursive_rows(&mut root, &["alpha.txt", "beta.txt"]);
    assert!(root.clear_recursive_query());
    wait_recursive_rows(&mut root, &[]);
    assert!(root.push_recursive_query("eta"));
    wait_recursive_rows(&mut root, &["beta.txt"]);
    assert!(root.clear_recursive_query());
    wait_recursive_rows(&mut root, &[]);
    assert!(root.push_recursive_query("*.txt"));
    wait_recursive_rows(&mut root, &["alpha.txt", "beta.txt"]);
    assert!(root.clear_recursive_query());
    wait_recursive_rows(&mut root, &[]);
    assert!(root.push_recursive_query("alpha"));
    wait_recursive_rows(&mut root, &["alpha.txt"]);
    root.close_search();
    assert!(
        root.prewarm.as_ref().is_some_and(|warm| warm.done),
        "the modal close keeps the finished scan"
    );
    write_file(&dir, "second.txt");
    open_recursive(&mut root);
    assert!(root.prewarm.is_none());
    assert!(recursive(&root).list.rows.is_empty());
    assert!(root.push_recursive_query("*"));
    wait_recursive_rows(&mut root, &["alpha.txt", "beta.txt"]);
}

#[test]
fn prewarm_activity_resets_the_deadline_and_keeps_an_active_scan() {
    let dir = tempfile::tempdir().expect("the test tree starts");
    write_file(&dir, "alpha.txt");
    let mut root = root_at(&dir, |window| {
        window.search_prewarm = true;
    });
    let due = root.prewarm_due.expect("the idle timer arms");
    assert!(root.on_key("j", false, false, false));
    let after_key = root.prewarm_due.expect("the key keeps the timer");
    assert!(after_key > due, "the key resets the deadline");
    root.tick_search_at(due);
    assert!(root.prewarm.is_none(), "the old deadline starts no scan");
    assert_eq!(root.prewarm_due, Some(after_key));
    root.tick_search_at(after_key);
    assert!(root.prewarm.is_some(), "the new deadline starts the scan");
    assert!(root.on_key("j", false, false, false));
    let _ = root.click_row(0);
    root.tick_search();
    assert!(
        root.prewarm.is_some(),
        "a key or click keeps the active warm scan"
    );
    wait_warm_done(&mut root);
    assert!(root.prewarm.is_some());
}

/// Fire the idle deadline of one prewarm root and assert one active scan.
fn start_active_warm(root: &mut Root) {
    let due = root.prewarm_due.expect("the idle timer arms");
    root.tick_search_at(due);
    assert!(root.prewarm.is_some(), "the deadline starts the warm scan");
}

#[test]
fn prewarm_change_cancels_the_active_scan_and_drops_the_slot() {
    let dir = tempfile::tempdir().expect("the test tree starts");
    write_file(&dir, "alpha.txt");

    let mut listing_root = root_at(&dir, |window| {
        window.search_prewarm = true;
    });
    start_active_warm(&mut listing_root);
    focus_pane_mut(&mut listing_root.state)
        .expect("the pane")
        .listing
        .entries = Arc::from(vec![Entry::file("changed.txt")]);
    listing_root.tick_search();
    assert!(
        listing_root.prewarm.is_none(),
        "a listing change cancels the warm scan"
    );
    assert!(
        listing_root.prewarm_due.is_some(),
        "the change rearms the timer"
    );

    let mut pane_root = root_at(&dir, |window| {
        window.search_prewarm = true;
    });
    start_active_warm(&mut pane_root);
    focus_pane_mut(&mut pane_root.state).expect("the pane").at =
        Location::new_local("/tmp/another");
    pane_root.tick_search();
    assert!(
        pane_root.prewarm.is_none(),
        "a pane change cancels the warm scan"
    );

    let mut tab_root = root_at(&dir, |window| {
        window.search_prewarm = true;
    });
    start_active_warm(&mut tab_root);
    let at = Location::new_local(dir.path());
    tab_root.state.tabs.push(Tab::new(
        TabId(2),
        Pane::new(PaneId(2), Listing::empty(at, 0)),
    ));
    tab_root.state.active = 1;
    tab_root.tick_search();
    assert!(
        tab_root.prewarm.is_none(),
        "a tab change cancels the warm scan"
    );

    let mut overlay_root = root_at(&dir, |window| {
        window.search_prewarm = true;
    });
    start_active_warm(&mut overlay_root);
    let target = overlay_root.keyboard_menu_target();
    overlay_root.open_menu(target, (4.0, 4.0));
    assert!(
        overlay_root.prewarm.is_none(),
        "an overlay open cancels the warm scan"
    );
}

#[test]
fn prewarm_listing_change_before_the_deadline_resets_the_timer() {
    let dir = tempfile::tempdir().expect("the test tree starts");
    write_file(&dir, "alpha.txt");
    let mut root = root_at(&dir, |window| {
        window.search_prewarm = true;
    });
    let due = root.prewarm_due.expect("the idle timer arms");
    focus_pane_mut(&mut root.state)
        .expect("the pane")
        .listing
        .entries = Arc::from(vec![Entry::file("changed.txt")]);
    root.tick_search_at(due);
    assert!(root.prewarm.is_none(), "the change resets the deadline");
    assert_eq!(root.prewarm_due, Some(due + Duration::from_millis(500)));
}

#[test]
fn prewarm_modal_close_cancels_an_active_scan_and_drops_partial_rows() {
    let dir = tempfile::tempdir().expect("the test tree starts");
    write_file(&dir, "alpha.txt");
    let mut root = root_at(&dir, |window| {
        window.search_prewarm = true;
    });
    start_active_warm(&mut root);
    open_recursive(&mut root);
    assert!(root.prewarm.is_none());
    assert!(root.push_recursive_query("*"));
    root.close_search();
    assert!(root.search.is_none());
    assert!(
        root.prewarm.is_none(),
        "an active warm scan is cancelled and dropped on close"
    );
    write_file(&dir, "late.txt");
    open_recursive(&mut root);
    assert!(recursive(&root).workers.is_none());
    assert!(root.push_recursive_query("*"));
    wait_recursive_rows(&mut root, &["alpha.txt", "late.txt"]);
}

#[test]
fn prewarm_disabled_skips_the_timer_and_the_cache() {
    let dir = tempfile::tempdir().expect("the test tree starts");
    write_file(&dir, "alpha.txt");
    let mut root = root_at(&dir, |window| {
        window.search_prewarm = false;
    });
    assert!(root.prewarm_due.is_none());
    assert!(root.prewarm.is_none());
    open_recursive(&mut root);
    assert!(root.push_recursive_query("*"));
    wait_recursive_rows_done(&mut root, &["alpha.txt"]);
    root.close_search();
    assert!(
        root.prewarm.is_none(),
        "no warm cache stays when prewarm is off"
    );
    write_file(&dir, "late.txt");
    open_recursive(&mut root);
    assert!(root.push_recursive_query("*"));
    wait_recursive_rows_done(&mut root, &["alpha.txt", "late.txt"]);
}

#[test]
fn prewarm_skips_ineligible_panes_and_skips_root_unless_enabled() {
    let dir = tempfile::tempdir().expect("the test tree starts");

    let mut archive_state = state_at(&dir);
    focus_pane_mut(&mut archive_state).expect("the pane").at = Location::from_parts(
        Scheme::Archive {
            container: PathBuf::from("/tmp/a.zip"),
        },
        PathBuf::from("/inner"),
    );
    let mut window_handles = handles();
    window_handles.search_prewarm = true;
    window_handles.search_engine = bower_fs::Engine::Walk;
    let archive_root = Root::new(archive_state, Theme::default(), window_handles);
    assert!(archive_root.prewarm_due.is_none());
    assert!(archive_root.prewarm.is_none());

    let mut root_state = state_at(&dir);
    focus_pane_mut(&mut root_state).expect("the pane").root = true;
    let mut window_handles = handles();
    window_handles.search_prewarm = true;
    window_handles.search_engine = bower_fs::Engine::Walk;
    let root_mode_root = Root::new(root_state, Theme::default(), window_handles);
    assert!(root_mode_root.prewarm_due.is_none());
    assert!(root_mode_root.prewarm.is_none());

    let root_location = Location::new_local("/");
    let root_state = AppState::new(Tab::new(
        TabId(1),
        Pane::new(PaneId(1), Listing::empty(root_location.clone(), 0)),
    ));
    let mut window_handles = handles();
    window_handles.search_prewarm = true;
    window_handles.search_prewarm_root = false;
    window_handles.search_engine = bower_fs::Engine::Walk;
    let skip_root = Root::new(root_state, Theme::default(), window_handles);
    assert!(skip_root.prewarm_due.is_none());
    assert!(skip_root.prewarm.is_none());

    let root_state = AppState::new(Tab::new(
        TabId(1),
        Pane::new(PaneId(1), Listing::empty(root_location, 0)),
    ));
    let mut window_handles = handles();
    window_handles.search_prewarm = true;
    window_handles.search_prewarm_root = true;
    window_handles.search_engine = bower_fs::Engine::Walk;
    let allow_root = Root::new(root_state, Theme::default(), window_handles);
    assert!(allow_root.prewarm_due.is_some());
    assert!(allow_root.prewarm.is_none());
}

#[test]
fn recursive_scroll_and_pointer_state_keep_the_selection_and_window() {
    let dir = tempfile::tempdir().expect("the test tree starts");
    let mut names = Vec::new();
    for index in 0..14 {
        let name = format!("file{index:02}.txt");
        write_file(&dir, &name);
        names.push(name);
    }
    names.sort();
    let mut root = root_at(&dir, |_| {});
    open_recursive(&mut root);
    assert!(root.push_recursive_query("*"));
    let expected: Vec<&str> = names.iter().map(String::as_str).collect();
    wait_recursive_rows_done(&mut root, &expected);
    assert_eq!(recursive(&root).list.rows.len(), 14);
    assert_eq!(recursive(&root).list.visible(12).len(), 12);
    assert_eq!(recursive(&root).list.cursor, 0);
    assert_eq!(recursive(&root).list.first, 0);

    assert!(root.scroll_recursive(1));
    assert_eq!(recursive(&root).list.first, 1);
    assert_eq!(
        recursive(&root).list.cursor,
        0,
        "the wheel keeps the selection"
    );
    assert!(root.scroll_recursive_wheel(ScrollDelta::Lines(point(0.0, -1.0))));
    assert_eq!(recursive(&root).list.first, 2);
    assert!(root.scroll_recursive_wheel(ScrollDelta::Lines(point(0.0, 1.0))));
    assert_eq!(recursive(&root).list.first, 1);
    assert!(root.scroll_recursive(-10));
    assert_eq!(recursive(&root).list.first, 0);
    assert!(!root.scroll_recursive(-1));
    assert_eq!(recursive(&root).list.first, 0);

    let selected_name = recursive(&root).list.rows[13].name.clone();
    assert!(root.select_recursive_row(13));
    assert_eq!(recursive(&root).list.cursor, 13);
    assert_eq!(
        recursive(&root).list.first,
        2,
        "selecting the last row follows it into the window"
    );
    assert!(
        recursive(&root)
            .list
            .visible(crate::search::RECURSIVE_WINDOW)
            .iter()
            .any(|row| row.name == selected_name)
    );
    root.hover_recursive_row(13, true);
    assert_eq!(
        root.search.as_ref().and_then(|ui| ui.hover),
        Some(SearchHover::Row(13))
    );
    root.hover_recursive_row(13, false);
    assert_eq!(root.search.as_ref().and_then(|ui| ui.hover), None);
    assert!(root.select_recursive_row(0));
    assert_eq!(recursive(&root).list.cursor, 0);
    assert_eq!(recursive(&root).list.first, 0);
}

#[test]
fn the_recursive_modal_derives_its_overlay_and_closes_to_none() {
    let mut root = root();
    assert_eq!(root.overlay, Overlay::None);
    open_recursive(&mut root);
    assert_eq!(root.overlay, Overlay::RecursiveSearch);
    assert_eq!(root.derive_overlay(), Overlay::RecursiveSearch);
    assert!(root.overlay_element().is_some());
    root.close_search();
    assert_eq!(root.overlay, Overlay::None);
    assert_eq!(root.derive_overlay(), Overlay::None);
    assert!(root.overlay_element().is_none());
}

#[test]
fn the_recursive_labels_name_the_field_and_a_row() {
    assert_eq!(accessibility::RECURSIVE_SEARCH_FIELD, "Recursive search");
    assert_eq!(
        accessibility::recursive_row_label("notes.txt", "/work", true),
        "notes.txt, /work, current"
    );
}

#[gpui_kit::test]
fn the_recursive_modal_exposes_screen_reader_labels(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().expect("the test tree starts");
    write_file(&dir, "alpha.txt");
    write_file(&dir, "beta.txt");
    let mut root = root_at(&dir, |_| {});
    open_recursive(&mut root);
    assert!(root.on_key("*", false, false, false));
    wait_recursive_rows_done(&mut root, &["alpha.txt", "beta.txt"]);
    let label = {
        let row = &recursive(&root).list.rows[0];
        accessibility::recursive_row_label(&row.name, &row.dir, true)
    };
    let (window, _view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        let field = window.find_by_label(accessibility::RECURSIVE_SEARCH_FIELD);
        assert_eq!(field.role(), Some(Role::TextInput));
        let row = window.find_by_label(&label);
        assert_eq!(row.role(), Some(Role::ListItem));
    })
    .unwrap();
}

#[test]
fn recursive_modal_keys_edit_the_query_and_consume_every_key() {
    let dir = tempfile::tempdir().expect("the test tree starts");
    write_file(&dir, "alpha.txt");
    write_file(&dir, "beta.txt");
    let mut root = root_at(&dir, |_| {});
    let cursor = focus_pane(&root.state).expect("the pane").cursor;
    let at = focus_pane(&root.state).expect("the pane").at.clone();
    open_recursive(&mut root);
    for key in ["a", "l", "p", "h", "a"] {
        assert!(root.on_key(key, false, false, false), "{key} is consumed");
    }
    assert_eq!(root.search.as_ref().expect("the UI").query, "alpha");
    wait_recursive_rows(&mut root, &["alpha.txt"]);
    assert!(root.on_key("Space", false, false, false));
    assert_eq!(root.search.as_ref().expect("the UI").query, "alpha ");
    assert!(root.on_key(" ", false, false, false));
    assert_eq!(root.search.as_ref().expect("the UI").query, "alpha  ");
    assert!(root.on_key("Backspace", false, false, false));
    assert!(root.on_key("Backspace", false, false, false));
    assert_eq!(root.search.as_ref().expect("the UI").query, "alpha");
    assert!(root.on_key("j", false, false, false));
    assert_eq!(root.search.as_ref().expect("the UI").query, "alphaj");
    assert_eq!(
        focus_pane(&root.state).expect("the pane").cursor,
        cursor,
        "j edits the query and moves no pane cursor"
    );
    for key in ["Tab", "Delete", "F5", "Left", "Right", "PageUp", "PageDown"] {
        assert!(root.on_key(key, false, false, false), "{key} is consumed");
    }
    assert_eq!(root.search.as_ref().expect("the UI").query, "alphaj");
    assert!(root.on_key("x", true, false, false));
    assert!(root.on_key("a", false, false, true));
    assert_eq!(root.search.as_ref().expect("the UI").query, "alphaj");
    assert!(root.state.register.is_empty());
    assert!(root.state.marks.is_empty());
    assert!(root.state.paste_task.is_none());
    assert!(!root.state.menu_open);
    assert!(root.recursive_search_open());
    assert_eq!(root.overlay, Overlay::RecursiveSearch);
    assert_eq!(focus_pane(&root.state).expect("the pane").at, at);
    assert_eq!(focus_pane(&root.state).expect("the pane").cursor, cursor);
}

#[test]
fn recursive_modal_keys_wrap_selection_and_esc_closes_the_modal() {
    let dir = tempfile::tempdir().expect("the test tree starts");
    write_file(&dir, "alpha.txt");
    write_file(&dir, "beta.txt");
    write_file(&dir, "gamma.txt");
    let mut root = root_at(&dir, |_| {});
    let marked = Location::new_local(dir.path().join("beta.txt"));
    root.state.marks.insert(marked.clone());
    focus_pane_mut(&mut root.state).expect("the pane").cursor = 2;
    let at = focus_pane(&root.state).expect("the pane").at.clone();
    open_recursive(&mut root);
    assert!(root.on_key("*", false, false, false));
    wait_recursive_rows_done(&mut root, &["alpha.txt", "beta.txt", "gamma.txt"]);
    assert_eq!(recursive(&root).list.cursor, 0);
    assert!(root.on_key("Down", false, false, false));
    assert_eq!(recursive(&root).list.cursor, 1);
    assert!(root.on_key("Up", false, false, false));
    assert_eq!(recursive(&root).list.cursor, 0);
    assert!(root.on_key("Up", false, false, false));
    assert_eq!(recursive(&root).list.cursor, 2, "Up wraps to the last row");
    assert!(root.on_key("Down", false, false, false));
    assert_eq!(
        recursive(&root).list.cursor,
        0,
        "Down wraps to the first row"
    );
    assert!(root.on_key("Esc", false, false, false));
    assert!(root.search.is_none());
    assert_eq!(root.overlay, Overlay::None);
    let pane = focus_pane(&root.state).expect("the pane");
    assert_eq!(pane.at, at);
    assert_eq!(pane.cursor, 2);
    assert_eq!(root.state.marks.sorted(), vec![marked]);

    let mut active = root_at(&dir, |_| {});
    open_recursive(&mut active);
    assert!(active.on_key("*", false, false, false));
    assert!(
        recursive(&active).workers.is_some(),
        "the scan runs on a worker"
    );
    assert!(active.on_key("Esc", false, false, false));
    assert!(active.search.is_none(), "Esc cancels the active scan");
    assert!(active.prewarm.is_none());
}

#[test]
fn recursive_modal_enter_opens_selected_row_and_keeps_the_modal() {
    let dir = tempfile::tempdir().expect("the test tree starts");
    write_file(&dir, "nested/target.txt");
    let root_at_dir = Location::new_local(dir.path());
    let parent = root_at_dir.join("nested");
    let listing = Listing {
        at: parent.clone(),
        entries: Arc::from(vec![Entry::file("target.txt")]),
        generation: 1,
        readable: true,
        truncated: false,
    };
    let (mut root, entered, release) = gated_root(&dir, listing);
    open_recursive(&mut root);
    assert!(root.on_key("*", false, false, false));
    wait_recursive_rows(&mut root, &["target.txt"]);
    assert_eq!(recursive(&root).list.cursor, 0);
    assert!(root.on_key("Enter", false, false, false));
    assert!(
        recursive(&root).opening.is_some(),
        "Enter opens the selected row on a worker"
    );
    assert!(
        root.recursive_search_open(),
        "the modal stays open while the read runs"
    );
    assert_eq!(root.overlay, Overlay::RecursiveSearch);
    assert!(
        entered.recv_timeout(Duration::from_secs(2)).is_ok(),
        "the parent read starts on the worker"
    );
    assert_eq!(focus_pane(&root.state).expect("the pane").at, root_at_dir);
    release.send(()).expect("the read releases");
    assert!(
        wait_until(|| {
            root.tick_search();
            root.search.is_none()
        }),
        "the reply moves the pane and closes the modal"
    );
    assert_eq!(root.overlay, Overlay::None);
    let pane = focus_pane(&root.state).expect("the pane");
    assert_eq!(pane.at, parent);
    assert_eq!(
        pane.current().map(|entry| entry.name_lossy().into_owned()),
        Some("target.txt".to_string())
    );
}

#[test]
fn recursive_modal_consumes_esc_and_q_before_the_preview_child() {
    let dir = tempfile::tempdir().unwrap();
    let rules = bower_core::PreviewRules {
        program: "/bin/sh".to_string(),
        overlay_args: vec![
            "-c".to_string(),
            "sleep 5".to_string(),
            "bower-preview-stub".to_string(),
        ],
        ..bower_core::PreviewRules::default()
    };
    let mut root = preview_root(&dir, rules);
    assert!(root.run_command(CommandId("preview:open"), None));
    assert!(root.preview_child.is_some());
    open_recursive(&mut root);
    assert!(root.on_key("q", false, false, false));
    assert_eq!(root.search.as_ref().expect("the UI").query, "q");
    assert!(root.preview_child.is_some(), "the modal takes q as text");
    assert!(root.on_key("Esc", false, false, false));
    assert!(root.search.is_none());
    assert!(
        root.preview_child.is_some(),
        "the modal takes Esc before the preview child"
    );
    assert!(root.on_key("Esc", false, false, false));
    assert!(
        root.preview_child.is_none(),
        "the next Esc closes the preview"
    );
}

#[gpui_kit::test]
fn recursive_row_hover_sets_the_state_and_the_hover_tint(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().expect("the test tree starts");
    write_file(&dir, "alpha.txt");
    write_file(&dir, "beta.txt");
    write_file(&dir, "gamma.txt");
    let mut root = root_at(&dir, |_| {});
    open_recursive(&mut root);
    assert!(root.push_recursive_query("*"));
    wait_recursive_rows_done(&mut root, &["alpha.txt", "beta.txt", "gamma.txt"]);
    let (window, view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        window.hover(("recursive-row", 1usize), cx);
        view.read_with(cx, |root, _| {
            assert_eq!(
                root.search.as_ref().and_then(|ui| ui.hover),
                Some(SearchHover::Row(1))
            );
            assert_eq!(
                root.search_row_background(1),
                Some(crate::colour::token(&root.theme, "row", "hover_bg"))
            );
            assert_eq!(
                root.search_row_background(0),
                Some(crate::colour::token(&root.theme, "row", "cursor_bg"))
            );
            assert_eq!(root.search_row_background(2), None);
        });
        window.hover("recursive-field", cx);
        view.read_with(cx, |root, _| {
            assert_eq!(root.search.as_ref().and_then(|ui| ui.hover), None);
            assert_eq!(root.search_row_background(1), None);
        });
    })
    .unwrap();
}

#[gpui_kit::test]
fn recursive_row_click_selects_and_panel_click_keeps_the_modal(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().expect("the test tree starts");
    write_file(&dir, "alpha.txt");
    write_file(&dir, "beta.txt");
    write_file(&dir, "gamma.txt");
    let mut root = root_at(&dir, |_| {});
    open_recursive(&mut root);
    assert!(root.push_recursive_query("*"));
    wait_recursive_rows_done(&mut root, &["alpha.txt", "beta.txt", "gamma.txt"]);
    let pane_at = focus_pane(&root.state).expect("the pane").at.clone();
    let pane_cursor = focus_pane(&root.state).expect("the pane").cursor;
    let (window, view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        window.click(("recursive-row", 2usize), cx);
        view.read_with(cx, |root, _| {
            assert_eq!(recursive(root).list.cursor, 2, "click selects the row");
            assert!(root.recursive_search_open());
            assert_eq!(root.overlay, Overlay::RecursiveSearch);
            let pane = focus_pane(&root.state).expect("the pane");
            assert_eq!(pane.at, pane_at);
            assert_eq!(pane.cursor, pane_cursor);
        });
        window.click_at("recursive-panel", point(px(2.0), px(2.0)), cx);
        view.read_with(cx, |root, _| {
            assert!(root.recursive_search_open());
            assert_eq!(root.overlay, Overlay::RecursiveSearch);
            assert_eq!(recursive(root).list.cursor, 2);
        });
    })
    .unwrap();
}

#[gpui_kit::test]
fn recursive_wheel_scrolls_the_list_window_without_moving_the_cursor(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().expect("the test tree starts");
    let mut names = Vec::new();
    for index in 0..14 {
        let name = format!("file{index:02}.txt");
        write_file(&dir, &name);
        names.push(name);
    }
    names.sort();
    let mut root = root_at(&dir, |_| {});
    open_recursive(&mut root);
    assert!(root.push_recursive_query("*"));
    let expected: Vec<&str> = names.iter().map(String::as_str).collect();
    wait_recursive_rows_done(&mut root, &expected);
    assert_eq!(recursive(&root).list.first, 0);
    assert_eq!(recursive(&root).list.cursor, 0);
    let (window, view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        window.scroll(
            ("recursive-row", 2usize),
            ScrollDelta::Lines(point(0.0, -1.0)),
            cx,
        );
        view.read_with(cx, |root, _| {
            assert_eq!(
                recursive(root).list.first,
                1,
                "the wheel down moves the visible window"
            );
            assert_eq!(
                recursive(root).list.cursor,
                0,
                "the wheel keeps the selection"
            );
        });
        window.scroll(
            ("recursive-row", 2usize),
            ScrollDelta::Lines(point(0.0, 1.0)),
            cx,
        );
        view.read_with(cx, |root, _| {
            assert_eq!(recursive(root).list.first, 0);
            assert_eq!(recursive(root).list.cursor, 0);
        });
    })
    .unwrap();
}

#[gpui_kit::test]
fn recursive_double_click_opens_the_row_like_enter(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().expect("the test tree starts");
    write_file(&dir, "nested/target.txt");
    let root_at_dir = Location::new_local(dir.path());
    let parent = root_at_dir.join("nested");
    let listing = Listing {
        at: parent.clone(),
        entries: Arc::from(vec![Entry::file("target.txt")]),
        generation: 1,
        readable: true,
        truncated: false,
    };
    let (mut root, entered, release) = gated_root(&dir, listing);
    open_recursive(&mut root);
    assert!(root.push_recursive_query("*"));
    wait_recursive_rows(&mut root, &["target.txt"]);
    let (window, view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        window.double_click(("recursive-row", 0usize), cx);
        view.read_with(cx, |root, _| {
            assert!(
                recursive(root).opening.is_some(),
                "double click opens the row on a worker"
            );
            assert!(
                root.recursive_search_open(),
                "the modal stays open while the read runs"
            );
            assert_eq!(root.overlay, Overlay::RecursiveSearch);
            assert_eq!(focus_pane(&root.state).expect("the pane").at, root_at_dir);
        });
        assert!(
            entered.recv_timeout(Duration::from_secs(2)).is_ok(),
            "the parent read starts on the worker"
        );
        release.send(()).expect("the read releases");
        view.update(cx, |root, _| {
            assert!(
                wait_until(|| {
                    root.tick_search();
                    root.search.is_none()
                }),
                "the reply moves the pane and closes the modal"
            );
        });
        view.read_with(cx, |root, _| {
            assert_eq!(root.overlay, Overlay::None);
            let pane = focus_pane(&root.state).expect("the pane");
            assert_eq!(pane.at, parent);
            assert_eq!(
                pane.current().map(|entry| entry.name_lossy().into_owned()),
                Some("target.txt".to_string())
            );
        });
    })
    .unwrap();
}

#[gpui_kit::test]
fn recursive_backdrop_click_closes_the_modal_and_keeps_the_pane(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().expect("the test tree starts");
    write_file(&dir, "alpha.txt");
    write_file(&dir, "beta.txt");
    write_file(&dir, "gamma.txt");
    let mut root = root_at(&dir, |_| {});
    let marked = Location::new_local(dir.path().join("beta.txt"));
    root.state.marks.insert(marked.clone());
    focus_pane_mut(&mut root.state).expect("the pane").cursor = 2;
    let at = focus_pane(&root.state).expect("the pane").at.clone();
    open_recursive(&mut root);
    assert!(root.push_recursive_query("*"));
    wait_recursive_rows(&mut root, &["alpha.txt", "beta.txt", "gamma.txt"]);
    let (window, view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        click_at(window, point(px(4.0), px(4.0)), cx);
        view.read_with(cx, |root, _| {
            assert!(root.search.is_none());
            assert_eq!(root.overlay, Overlay::None);
            assert!(root.prewarm.is_none());
            let pane = focus_pane(&root.state).expect("the pane");
            assert_eq!(pane.at, at);
            assert_eq!(pane.cursor, 2);
            assert_eq!(root.state.marks.sorted(), vec![marked]);
        });
    })
    .unwrap();
}

#[gpui_kit::test]
fn recursive_backdrop_click_does_not_reach_the_pane_row_behind(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().expect("the test tree starts");
    write_file(&dir, "alpha.txt");
    write_file(&dir, "beta.txt");
    write_file(&dir, "gamma.txt");
    let mut root = root_at(&dir, |_| {});
    assert_eq!(focus_pane(&root.state).expect("the pane").cursor, 0);
    open_recursive(&mut root);
    assert!(root.push_recursive_query("*"));
    wait_recursive_rows_done(&mut root, &["alpha.txt", "beta.txt", "gamma.txt"]);
    let (window, view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        let panel = window.find("recursive-panel").bounds();
        let row = window.find(("row", 1usize)).bounds().center();
        assert!(
            row.y < panel.origin.y,
            "the pane row sits above the centered modal"
        );
        click_at(window, row, cx);
        view.read_with(cx, |root, _| {
            assert!(root.search.is_none());
            assert_eq!(root.overlay, Overlay::None);
            let pane = focus_pane(&root.state).expect("the pane");
            assert_eq!(pane.cursor, 0, "the click does not reach the row behind");
            assert!(root.state.marks.is_empty());
            assert_eq!(root.mark_anchor, None);
        });
    })
    .unwrap();
}

#[gpui_kit::test]
fn recursive_live_keys_keep_drawing_while_a_worker_and_an_open_read_run(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().expect("the test tree starts");
    write_file(&dir, "nested/target.txt");
    write_file(&dir, "top.txt");
    let root_at_dir = Location::new_local(dir.path());
    let parent = root_at_dir.join("nested");
    let listing = Listing {
        at: parent.clone(),
        entries: Arc::from(vec![Entry::file("target.txt")]),
        generation: 1,
        readable: true,
        truncated: false,
    };
    let (mut root, entered, release) = gated_root(&dir, listing);
    open_recursive(&mut root);
    assert!(root.push_recursive_query("target"));
    wait_recursive_rows(&mut root, &["target.txt"]);
    assert!(
        recursive(&root).workers.is_some(),
        "the scan worker is present"
    );
    let (window, view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        window.press("enter", cx);
        view.read_with(cx, |root, _| {
            assert!(
                recursive(root).opening.is_some(),
                "Enter starts the open read on a worker"
            );
            assert!(root.recursive_search_open());
        });
        assert!(
            entered.recv_timeout(Duration::from_secs(2)).is_ok(),
            "the parent read starts on the worker"
        );
        let started = Instant::now();
        window.press("backspace", cx);
        assert!(
            started.elapsed() < Duration::from_secs(1),
            "the key returns while the read waits"
        );
        view.read_with(cx, |root, _| {
            assert_eq!(root.search.as_ref().expect("the UI").query, "targe");
            assert!(
                recursive(root).opening.is_some(),
                "the open read stays pending"
            );
            assert!(root.recursive_search_open());
        });
        window.press("x", cx);
        view.read_with(cx, |root, _| {
            assert_eq!(root.search.as_ref().expect("the UI").query, "targex");
            assert!(recursive(root).opening.is_some());
        });
        window.render_frame(cx);
        window.render_frame(cx);
        let _ = window.find("recursive-field");
        release.send(()).expect("the read releases");
        view.update(cx, |root, _| {
            assert!(
                wait_until(|| {
                    root.tick_search();
                    root.search.is_none()
                }),
                "the reply closes the modal after the edits"
            );
        });
        view.read_with(cx, |root, _| {
            assert_eq!(root.overlay, Overlay::None);
            let pane = focus_pane(&root.state).expect("the pane");
            assert_eq!(pane.at, parent);
            assert_eq!(
                pane.current().map(|entry| entry.name_lossy().into_owned()),
                Some("target.txt".to_string())
            );
        });
    })
    .unwrap();
}

/// One clipboard stub that records the last copied text.
struct RecordingClipboard {
    copied: std::sync::Mutex<Option<String>>,
}

impl bower_core::Clipboard for RecordingClipboard {
    fn copy(&self, text: &str) -> bower_shared::Result<Option<()>> {
        *self
            .copied
            .lock()
            .unwrap_or_else(|error| error.into_inner()) = Some(text.to_string());
        Ok(Some(()))
    }

    fn paste(&self) -> bower_shared::Result<Option<String>> {
        Ok(self
            .copied
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone())
    }
}

/// Write one file with text in a test directory.
fn write_text(dir: &tempfile::TempDir, path: &str, text: &str) {
    let storage = Local::new();
    let base = Location::new_local(dir.path());
    if let Some(parent) = Path::new(path).parent() {
        let mut current = base.clone();
        for component in parent.components() {
            current = current.join(component);
            let _ = storage.create_dir(&current);
        }
    }
    storage
        .write(&base.join(path), text.as_bytes())
        .expect("the test file writes");
}

/// Wait until the content rows show exactly the expected texts, sorted.
fn wait_content_texts(root: &mut Root, expected: &[&str]) {
    let mut expected: Vec<String> = expected.iter().map(|text| text.to_string()).collect();
    expected.sort();
    assert!(
        wait_until(|| {
            root.tick_search();
            let Some(ui) = root.search.as_ref() else {
                return false;
            };
            if ui.mode != SearchMode::Content {
                return false;
            }
            let Some(recursive) = ui.recursive.as_ref() else {
                return false;
            };
            if recursive.applied_generation != ui.generation
                || !recursive.scan_done
                || !recursive.list.done
            {
                return false;
            }
            let mut texts: Vec<String> = recursive
                .list
                .rows
                .iter()
                .filter_map(|row| row.content_text())
                .collect();
            texts.sort();
            texts == expected
        }),
        "the content rows match {expected:?}"
    );
}

/// Wait until the open modal closes after an open reply.
fn wait_modal_closed(root: &mut Root) {
    assert!(
        wait_until(|| {
            root.tick_search();
            root.search.is_none()
        }),
        "the open reply closes the modal"
    );
}

/// The open modal closed and moved the active pane to `parent` with `name`.
fn assert_focused_pane_at(root: &Root, parent: &Location, name: &str) {
    let pane = focus_pane(&root.state).expect("the pane");
    assert_eq!(pane.at, *parent);
    assert_eq!(
        pane.current().map(|entry| entry.name_lossy().into_owned()),
        Some(name.to_string())
    );
}

#[test]
fn find_current_filters_an_ssh_pane_in_memory() {
    let remote = Location::from_parts(
        Scheme::Ssh {
            destination: "box".to_string(),
            session: SshSession(7),
        },
        PathBuf::from("/remote/work"),
    );
    let listing = Listing {
        at: remote.clone(),
        entries: Arc::from(vec![
            Entry::file("alpha.txt"),
            Entry::file("beta.txt"),
            Entry::file("gamma.txt"),
        ]),
        generation: 1,
        readable: true,
        truncated: false,
    };
    let state = AppState::new(Tab::new(TabId(1), Pane::new(PaneId(1), listing)));
    let mut root = Root::new(state, Theme::default(), handles());
    assert!(root.run_command(CommandId("find:current"), None));
    assert!(root.search_dialog_open());
    assert!(root.search.as_ref().expect("the UI").recursive.is_none());
    assert!(root.prewarm.is_none());
    settle(&mut root);
    assert_eq!(rows(&root), vec![0, 1, 2]);
    assert!(root.push_search_query("beta"));
    settle(&mut root);
    assert_eq!(rows(&root), vec![1]);
    assert_eq!(
        pane_cursor(&root),
        1,
        "the remote cursor moves to the match"
    );
    assert!(root.confirm_current());
    assert_eq!(pane_cursor(&root), 1);
    let pane = focus_pane(&root.state).expect("the pane");
    assert_eq!(pane.at, remote);
    assert_eq!(
        pane.current().map(|entry| entry.name_lossy().into_owned()),
        Some("beta.txt".to_string())
    );
    assert!(root.notifier.is_empty());
}

#[test]
fn recursive_open_in_new_tab_and_split_follow_the_shortcuts() {
    let dir = tempfile::tempdir().expect("the test tree starts");
    write_file(&dir, "nested/target.txt");
    let root_at_dir = Location::new_local(dir.path());
    let parent = root_at_dir.join("nested");

    let mut new_tab = root_at(&dir, |_| {});
    open_recursive(&mut new_tab);
    assert!(new_tab.push_recursive_query("target"));
    wait_recursive_rows(&mut new_tab, &["target.txt"]);
    assert!(new_tab.on_key("Enter", true, false, false));
    wait_modal_closed(&mut new_tab);
    assert_eq!(new_tab.state.tabs.len(), 2);
    assert_eq!(new_tab.state.active, 1);
    assert_focused_pane_at(&new_tab, &parent, "target.txt");
    assert_eq!(
        new_tab.state.tabs[0].focused().map(|pane| pane.at.clone()),
        Some(root_at_dir.clone()),
        "the captured pane stays where it was"
    );

    let mut split = root_at(&dir, |_| {});
    open_recursive(&mut split);
    assert!(split.push_recursive_query("target"));
    wait_recursive_rows(&mut split, &["target.txt"]);
    assert!(split.on_key("Enter", false, false, true));
    wait_modal_closed(&mut split);
    assert_eq!(split.state.tabs.len(), 1);
    let tab = split.state.active_tab().expect("the tab");
    assert_eq!(tab.panes.len(), 2);
    assert_ne!(tab.focus, PaneId(1));
    assert_focused_pane_at(&split, &parent, "target.txt");
    assert_eq!(
        tab.panes.get(&PaneId(1)).map(|pane| pane.at.clone()),
        Some(root_at_dir),
        "the captured pane keeps its folder"
    );
}

#[gpui_kit::test]
fn search_footer_buttons_open_a_new_tab_and_split_on_click(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().expect("the test tree starts");
    write_file(&dir, "nested/target.txt");
    let root_at_dir = Location::new_local(dir.path());
    let parent = root_at_dir.join("nested");

    let mut new_tab = root_at(&dir, |_| {});
    open_recursive(&mut new_tab);
    assert!(new_tab.push_recursive_query("target"));
    wait_recursive_rows(&mut new_tab, &["target.txt"]);
    let (window, view) = live_window(new_tab, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        window.hover("search-open-new-tab", cx);
        view.read_with(cx, |root, _| {
            assert_eq!(
                root.search.as_ref().and_then(|ui| ui.hover),
                Some(SearchHover::Open(SearchOpenTarget::NewTab))
            );
        });
        window.click("search-open-new-tab", cx);
        view.update(cx, |root, _| wait_modal_closed(root));
        view.read_with(cx, |root, _| {
            assert_eq!(root.state.tabs.len(), 2);
            assert_focused_pane_at(root, &parent, "target.txt");
        });
    })
    .unwrap();

    let mut split = root_at(&dir, |_| {});
    open_recursive(&mut split);
    assert!(split.push_recursive_query("target"));
    wait_recursive_rows(&mut split, &["target.txt"]);
    let (window, view) = live_window(split, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        window.click("search-open-split", cx);
        view.update(cx, |root, _| wait_modal_closed(root));
        view.read_with(cx, |root, _| {
            let tab = root.state.active_tab().expect("the tab");
            assert_eq!(tab.panes.len(), 2);
            assert_ne!(tab.focus, PaneId(1));
            assert_focused_pane_at(root, &parent, "target.txt");
        });
    })
    .unwrap();
}

#[gpui_kit::test]
fn search_context_menu_rows_navigate_copy_and_hover(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().expect("the test tree starts");
    write_file(&dir, "nested/target.txt");
    let root_at_dir = Location::new_local(dir.path());
    let parent = root_at_dir.join("nested");
    let mut root = root_at(&dir, |_| {});
    let clipboard = Arc::new(RecordingClipboard {
        copied: std::sync::Mutex::new(None),
    });
    root.clipboard = clipboard.clone();
    open_recursive(&mut root);
    assert!(root.push_recursive_query("target"));
    wait_recursive_rows(&mut root, &["target.txt"]);
    let (window, view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        window.right_click(("recursive-row", 0usize), cx);
        view.read_with(cx, |root, _| {
            let menu = root
                .search
                .as_ref()
                .and_then(|ui| ui.menu.as_ref())
                .expect("the result menu");
            let labels: Vec<&str> = menu.actions().iter().map(|action| action.label()).collect();
            assert_eq!(
                labels,
                vec!["Open", "Open in new tab", "Open in split", "Copy path"]
            );
        });
        window.render_frame(cx);
        window.hover(("search-menu-row", 3usize), cx);
        view.read_with(cx, |root, _| {
            let menu = root
                .search
                .as_ref()
                .and_then(|ui| ui.menu.as_ref())
                .expect("the result menu");
            assert_eq!(menu.hover, Some(3));
        });
        window.click(("search-menu-row", 3usize), cx);
        view.read_with(cx, |root, _| {
            assert!(
                root.search
                    .as_ref()
                    .and_then(|ui| ui.menu.as_ref())
                    .is_none()
            );
            assert!(root.recursive_search_open());
        });
        assert_eq!(
            clipboard
                .copied
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .clone(),
            Some(parent.join("target.txt").to_string())
        );
        window.render_frame(cx);
        window.right_click(("recursive-row", 0usize), cx);
        window.render_frame(cx);
        window.click(("search-menu-row", 2usize), cx);
        view.update(cx, |root, _| wait_modal_closed(root));
        view.read_with(cx, |root, _| {
            let tab = root.state.active_tab().expect("the tab");
            assert_eq!(tab.panes.len(), 2);
            assert_focused_pane_at(root, &parent, "target.txt");
        });
    })
    .unwrap();
}

#[test]
fn find_content_renders_match_rows_and_opens_the_matched_file() {
    let dir = tempfile::tempdir().expect("the test tree starts");
    write_text(&dir, "sample.txt", "alpha needle beta\nother\n");
    write_text(&dir, "sub/notes.txt", "needle again\n");
    let root_at_dir = Location::new_local(dir.path());
    let sub = root_at_dir.join("sub");
    let mut root = root_at(&dir, |_| {});
    assert!(root.run_command(CommandId("find:content"), None));
    assert!(root.content_search_open());
    assert!(!root.recursive_search_open());
    assert_eq!(root.overlay, Overlay::RecursiveSearch);
    assert_eq!(
        root.search.as_ref().expect("the UI").mode,
        SearchMode::Content
    );
    assert!(!root.search_walking());
    assert!(root.push_recursive_query("needle"));
    wait_content_texts(
        &mut root,
        &[
            "sample.txt:1  alpha needle beta",
            "sub/notes.txt:1  needle again",
        ],
    );
    let rows = &recursive(&root).list.rows;
    assert_eq!(rows.len(), 2);
    let notes = rows
        .iter()
        .position(|row| row.name == "sub/notes.txt")
        .expect("the nested match row");
    assert_eq!(rows[notes].at, sub.join("notes.txt"));
    assert_eq!(
        rows[notes].content.as_ref().map(|content| content.line),
        Some(1)
    );
    assert!(root.select_recursive_row(notes));
    assert!(root.open_recursive_selected());
    wait_modal_closed(&mut root);
    assert_focused_pane_at(&root, &sub, "notes.txt");
    assert!(root.notifier.is_empty());
}

#[gpui_kit::test]
fn content_mode_toggle_and_rows_render_in_the_modal(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().expect("the test tree starts");
    write_text(&dir, "sample.txt", "alpha needle beta\n");
    let mut root = root_at(&dir, |_| {});
    open_recursive(&mut root);
    let (window, view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        window.click("search-mode-content", cx);
        view.read_with(cx, |root, _| {
            assert_eq!(
                root.search.as_ref().expect("the UI").mode,
                SearchMode::Content
            );
            assert!(root.content_search_open());
        });
        view.update(cx, |root, _| {
            assert!(root.push_recursive_query("needle"));
            wait_content_texts(root, &["sample.txt:1  alpha needle beta"]);
        });
        window.render_frame(cx);
        window.render_frame(cx);
        let label = accessibility::row_label("sample.txt:1  alpha needle beta", false, true);
        let row = window.find_by_label(&label);
        assert_eq!(row.role(), Some(Role::ListItem));
        assert_eq!(window.find("search-mode-content").label(), Some("Content"));
        window.click("search-mode-name", cx);
        view.read_with(cx, |root, _| {
            assert_eq!(
                root.search.as_ref().expect("the UI").mode,
                SearchMode::Recursive
            );
            assert!(root.recursive_search_open());
        });
    })
    .unwrap();
}

#[gpui_kit::test]
fn content_result_ctrl_enter_opens_in_a_new_tab(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().expect("the test tree starts");
    write_text(&dir, "nested/target.txt", "needle here\n");
    let root_at_dir = Location::new_local(dir.path());
    let parent = root_at_dir.join("nested");
    let mut root = root_at(&dir, |_| {});
    assert!(root.run_command(CommandId("find:content"), None));
    assert!(root.push_recursive_query("needle"));
    wait_content_texts(&mut root, &["nested/target.txt:1  needle here"]);
    let (window, view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        window.press("ctrl-enter", cx);
        view.read_with(cx, |root, _| {
            assert!(
                recursive(root).opening.is_some(),
                "Ctrl+Enter opens the content row on a worker"
            );
        });
        view.update(cx, |root, _| wait_modal_closed(root));
        view.read_with(cx, |root, _| {
            assert_eq!(root.state.tabs.len(), 2);
            assert_focused_pane_at(root, &parent, "target.txt");
        });
    })
    .unwrap();
}

#[test]
fn find_content_without_rg_shows_a_notice_and_stays_graceful() {
    let dir = tempfile::tempdir().expect("the test tree starts");
    write_file(&dir, "sample.txt");
    let mut root = root_at(&dir, |_| {});
    super::super::search::set_test_rg_missing(true);
    assert!(root.run_command(CommandId("find:content"), None));
    super::super::search::set_test_rg_missing(false);
    assert!(root.content_search_open());
    assert_eq!(root.overlay, Overlay::RecursiveSearch);
    let notices = root.notifier.snapshot();
    assert_eq!(notices.len(), 1);
    assert_eq!(notices[0].kind, NoticeKind::Error);
    assert!(notices[0].text.contains("rg"));
    assert!(root.push_recursive_query("needle"));
    root.tick_search();
    assert!(recursive(&root).list.rows.is_empty());
    assert!(recursive(&root).scan_done);
    assert_eq!(root.notifier.snapshot().len(), 1);
    assert!(root.content_search_open());
}
