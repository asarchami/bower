use super::overlays::{click_at, live_window};
use super::*;

use bower_core::CommandId;

use crate::accessibility;
use crate::gpui_prelude::test::{TestQueryExt, TestWindowExt};
use crate::gpui_prelude::{AppContext, Role, TestAppContext, point, px};
use crate::pane::PaneRowClick;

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
