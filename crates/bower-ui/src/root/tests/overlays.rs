use super::*;

/// Open the palette through the state, so a test holds no window.
fn open_palette(root: &mut Root) {
    root.state.palette_open = true;
    root.refresh_overlays();
}

#[test]
fn each_state_flag_derives_its_overlay() {
    let mut root = root();
    assert_eq!(root.overlay, Overlay::None);
    open_palette(&mut root);
    assert_eq!(root.overlay, Overlay::Palette);
    root.state.palette_open = false;
    root.state.tasks_open = true;
    root.refresh_overlays();
    assert_eq!(root.overlay, Overlay::Tasks);
    root.state.tasks_open = false;
    root.refresh_overlays();
    assert_eq!(root.overlay, Overlay::None);
}

#[test]
fn the_overlay_element_exists_only_while_a_panel_is_open() {
    let mut root = root();
    assert!(root.overlay_element().is_none());
    open_palette(&mut root);
    assert!(root.overlay_element().is_some());
}

#[test]
fn each_open_panel_gives_one_element() {
    let mut root = root();
    root.state.tasks_open = true;
    root.refresh_overlays();
    assert_eq!(root.overlay, Overlay::Tasks);
    assert!(root.overlay_element().is_some());
    let id = bower_core::CommandId("file:create-dir");
    assert!(root.run_command(id, None));
    assert_eq!(root.overlay, Overlay::Input);
    assert!(root.overlay_element().is_some());
}

#[test]
fn a_prefix_with_two_children_opens_the_hint_panel_after_the_delay() {
    let mut root = root();
    assert!(root.on_key("w", true, false, false));
    assert_eq!(root.overlay, Overlay::None);
    let start = root.hint_start.expect("the timer starts");
    root.tick_hint(start + std::time::Duration::from_millis(400));
    assert_eq!(root.overlay, Overlay::Hints);
    assert!(root.hint.rows.len() >= 2);
}

#[test]
fn esc_closes_the_hint_panel_and_the_pending_chord() {
    let mut root = root();
    assert!(root.on_key("w", true, false, false));
    let start = root.hint_start.expect("the timer starts");
    root.tick_hint(start + std::time::Duration::from_millis(400));
    assert_eq!(root.overlay, Overlay::Hints);
    assert!(root.on_key("Esc", false, false, false));
    assert_eq!(root.overlay, Overlay::None);
    assert!(root.dispatcher.pending.is_empty());
}

#[test]
fn esc_closes_the_open_palette() {
    let mut root = root();
    open_palette(&mut root);
    assert!(root.on_key("Esc", false, false, false));
    assert!(!root.state.palette_open);
    assert_eq!(root.overlay, Overlay::None);
}

#[test]
fn a_letter_in_the_palette_goes_to_the_query_and_not_to_the_pane() {
    let mut root = root();
    let before = focus_pane(&root.state).map(|pane| pane.cursor);
    open_palette(&mut root);
    assert!(root.on_key("j", false, false, false));
    assert_eq!(root.state.palette_query, "j");
    assert_eq!(focus_pane(&root.state).map(|pane| pane.cursor), before);
}

#[test]
fn enter_runs_the_palette_row_under_the_cursor() {
    let mut root = root();
    open_palette(&mut root);
    root.state.palette_query = "Task list".to_string();
    root.refresh_overlays();
    assert_eq!(root.palette.selected().map(|row| row.id), Some("task:list"));
    assert!(root.on_key("Enter", false, false, false));
    assert!(root.state.tasks_open);
    assert!(!root.state.palette_open);
}

/// Open the context menu at its first row (R-40).
fn open_menu(root: &mut Root) {
    let target = root.keyboard_menu_target();
    root.open_menu(target, (40.0, 60.0));
    root.refresh_overlays();
}

/// The absolute entry index of one command row in the open menu (R-192).
fn menu_entry_index(root: &Root, id: &str) -> usize {
    root.menu_entries()
        .iter()
        .position(|entry| matches!(entry, crate::menu::MenuEntry::Row(row) if row.id == id))
        .unwrap_or_else(|| panic!("the menu holds {id}"))
}

#[test]
fn the_context_menu_opens_from_the_command() {
    let mut root = root();
    let id = bower_core::CommandId("input:context-menu");
    assert!(root.run_command(id, None));
    assert!(root.state.menu_open);
    assert_eq!(root.state.menu_cursor, 0);
    root.refresh_overlays();
    assert_eq!(root.overlay, Overlay::Menu);
    assert!(root.overlay_element().is_some());
}

#[test]
fn the_context_menu_cursor_moves_with_j_and_k() {
    let mut root = root();
    open_menu(&mut root);
    assert!(root.menu_rows().len() > 1);
    assert!(root.on_key("j", false, false, false));
    assert_eq!(root.state.menu_cursor, 1);
    assert!(root.on_key("k", false, false, false));
    assert_eq!(root.state.menu_cursor, 0);
}

#[test]
fn enter_runs_the_context_menu_row_command() {
    let mut root = root();
    open_menu(&mut root);
    let index = menu_entry_index(&root, "file:properties");
    root.state.menu_cursor = index;
    root.refresh_overlays();
    assert!(root.on_key("Enter", false, false, false));
    assert!(root.state.properties_open);
    assert!(!root.state.menu_open);
}

#[test]
fn esc_closes_the_context_menu() {
    let mut root = root();
    open_menu(&mut root);
    assert!(root.on_key("Esc", false, false, false));
    assert!(!root.state.menu_open);
    assert_eq!(root.overlay, Overlay::None);
}

#[test]
fn an_archive_context_hides_a_rejected_menu_row_and_keeps_an_allowed_row() {
    let mut root = root();
    root.palette_context = PaletteContext::archive();
    open_menu(&mut root);
    let ids: Vec<&str> = root.menu_rows().iter().map(|row| row.id).collect();
    assert!(!ids.contains(&"file:trash"));
    assert!(ids.contains(&"file:yank"));
    root.palette_context = PaletteContext::local();
    let local: Vec<&str> = root.menu_rows().iter().map(|row| row.id).collect();
    assert!(local.contains(&"file:trash"));
}

#[test]
fn the_colon_line_runs_a_named_command() {
    let mut root = root();
    open_palette(&mut root);
    for character in ":tab:new".chars() {
        assert!(root.on_key(&character.to_string(), false, false, false));
    }
    assert!(root.on_key("Enter", false, false, false));
    assert_eq!(root.state.tabs.len(), 2);
}

#[test]
fn a_command_that_asks_opens_the_input_row() {
    let mut root = root();
    let id = bower_core::CommandId("file:create-dir");
    assert!(root.run_command(id, None));
    assert!(root.input.is_some());
    assert_eq!(root.overlay, Overlay::Input);
    assert_eq!(
        root.input_origin.map(|id| id.as_str()),
        Some("file:create-dir")
    );
}

#[test]
fn esc_closes_the_input_row() {
    let mut root = root();
    let id = bower_core::CommandId("file:create-dir");
    assert!(root.run_command(id, None));
    assert!(root.on_key("Esc", false, false, false));
    assert!(root.input.is_none());
    assert_eq!(root.overlay, Overlay::None);
}

#[test]
fn the_answered_input_row_creates_the_directory() {
    let dir = tempfile::tempdir().unwrap();
    let mut root = entered_root(&dir);
    root.state.focus = FocusId::Pane(PaneId(1));
    let id = bower_core::CommandId("file:create-dir");
    assert!(root.run_command(id, None));
    for character in "alpha".chars() {
        assert!(root.on_key(&character.to_string(), false, false, false));
    }
    assert!(root.on_key("Enter", false, false, false));
    assert!(root.input.is_none());
    assert!(
        dir.path().join("alpha").is_dir(),
        "the answered row builds the directory"
    );
}

#[test]
fn the_colon_line_passes_its_argument() {
    let dir = tempfile::tempdir().unwrap();
    let mut root = entered_root(&dir);
    root.state.focus = FocusId::Pane(PaneId(1));
    open_palette(&mut root);
    for character in ":file:create-dir beta".chars() {
        assert!(root.on_key(&character.to_string(), false, false, false));
    }
    assert!(root.on_key("Enter", false, false, false));
    assert!(
        dir.path().join("beta").is_dir(),
        "the argument reaches the command"
    );
}

#[test]
fn the_task_panel_takes_esc() {
    let mut root = root();
    root.state.tasks_open = true;
    root.refresh_overlays();
    assert!(root.on_key("Esc", false, false, false));
    assert!(!root.state.tasks_open);
    assert_eq!(root.overlay, Overlay::None);
}

#[test]
fn properties_and_checksum_overlays_draw_and_close_on_esc() {
    let mut root = root();
    root.state.properties = vec![Location::new_local("/tmp/one/alpha.txt")];
    root.state.properties_open = true;
    root.refresh_overlays();
    assert_eq!(root.overlay, Overlay::Properties);
    assert!(root.overlay_element().is_some());
    assert_eq!(root.properties.rows.len(), 1);
    assert!(root.on_key("Esc", false, false, false));
    assert!(!root.state.properties_open);
    assert_eq!(root.overlay, Overlay::None);
    assert!(root.overlay_element().is_none());

    root.state.checksums = vec![bower_core::state::ChecksumRow {
        at: Location::new_local("/tmp/one/alpha.txt"),
        digest: "abcd".to_string(),
    }];
    root.refresh_overlays();
    assert_eq!(root.overlay, Overlay::Checksum);
    assert!(root.overlay_element().is_some());
    assert_eq!(
        root.checksum.lines(),
        vec!["/tmp/one/alpha.txt  abcd".to_string()]
    );
    assert!(root.on_key("Esc", false, false, false));
    assert!(root.state.checksums.is_empty());
    assert_eq!(root.overlay, Overlay::None);
    assert!(root.overlay_element().is_none());
}

use super::favorite_files::favorite_root;
use super::history::history_root;

use crate::gpui_prelude::test::{TestEventExt, TestWindowExt};
use crate::gpui_prelude::{
    AnyWindowHandle, App, AppContext, Bounds, Entity, MouseButton, Pixels, Point, TestAppContext,
    Window, WindowBounds, WindowOptions, point, px,
};

/// Open one live test window over `root`.
pub(super) fn live_window(root: Root, cx: &mut TestAppContext) -> (AnyWindowHandle, Entity<Root>) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        let bounds = Bounds::maximized(None, cx);
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                ..Default::default()
            },
            cx,
            |_, cx| cx.new(|_| root),
        )
        .expect("the test window opens")
    })
}

/// Send one left click at a window position.
pub(super) fn click_at(window: &mut Window, at: Point<Pixels>, cx: &mut App) {
    window.pointer_down(at, MouseButton::Left, cx);
    window.pointer_up(at, MouseButton::Left, cx);
}

#[gpui_kit::test]
fn overlays_palette_row_click_runs_the_row_like_enter(cx: &mut TestAppContext) {
    let mut keyboard = root();
    open_palette(&mut keyboard);
    keyboard.state.palette_query = "Task list".to_string();
    keyboard.refresh_overlays();
    assert!(keyboard.on_key("Enter", false, false, false));
    keyboard.refresh_overlays();

    let mut root = root();
    open_palette(&mut root);
    root.state.palette_query = "Task list".to_string();
    root.refresh_overlays();
    assert_eq!(root.palette.selected().map(|row| row.id), Some("task:list"));
    let (window, view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        window.click(("palette-row", 0usize), cx);
        view.read_with(cx, |root, _| {
            assert!(root.state.tasks_open);
            assert!(!root.state.palette_open);
            assert_eq!(root.overlay, keyboard.overlay);
            assert_eq!(root.state.tasks_open, keyboard.state.tasks_open);
            assert_eq!(root.state.palette_open, keyboard.state.palette_open);
        });
    })
    .unwrap();
}

#[gpui_kit::test]
fn overlays_menu_row_click_runs_the_row_like_enter(cx: &mut TestAppContext) {
    let mut keyboard = root();
    open_menu(&mut keyboard);
    let index = menu_entry_index(&keyboard, "file:properties");
    keyboard.state.menu_cursor = index;
    keyboard.refresh_overlays();
    assert!(keyboard.on_key("Enter", false, false, false));
    keyboard.refresh_overlays();

    let mut root = root();
    open_menu(&mut root);
    let index = menu_entry_index(&root, "file:properties");
    root.state.menu_cursor = index;
    root.refresh_overlays();
    let (window, view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        window.click(("menu-row", index), cx);
        view.read_with(cx, |root, _| {
            assert!(root.state.properties_open);
            assert!(!root.state.menu_open);
            assert_eq!(root.overlay, keyboard.overlay);
            assert_eq!(root.state.properties_open, keyboard.state.properties_open);
        });
    })
    .unwrap();
}

#[gpui_kit::test]
fn overlays_history_row_click_undoes_the_same_row_as_enter(cx: &mut TestAppContext) {
    let keyboard_dir = tempfile::tempdir().unwrap();
    let mut keyboard = history_root(&keyboard_dir);
    assert_eq!(keyboard.history.rows.len(), 2);
    assert!(keyboard.on_key("j", false, false, false));
    assert!(keyboard.on_key("Enter", false, false, false));

    let dir = tempfile::tempdir().unwrap();
    let root = history_root(&dir);
    assert_eq!(root.history.rows.len(), 2);
    let (window, view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        window.click(("history-row", 1usize), cx);
        view.read_with(cx, |root, _| {
            assert_eq!(root.history.cursor, 1);
            let states: Vec<JournalState> = root
                .state
                .undo
                .records
                .iter()
                .map(|record| record.state)
                .collect();
            let expected: Vec<JournalState> = keyboard
                .state
                .undo
                .records
                .iter()
                .map(|record| record.state)
                .collect();
            assert_eq!(states, expected);
            assert_eq!(root.overlay, keyboard.overlay);
            assert!(root.notifier.is_empty(), "each step took effect");
        });
    })
    .unwrap();
}

#[gpui_kit::test]
fn overlays_favorite_file_row_click_matches_enter(cx: &mut TestAppContext) {
    let keyboard_dir = tempfile::tempdir().unwrap();
    let mut keyboard = favorite_root(&keyboard_dir, &["notes.txt", "todo.txt"]);
    keyboard.state.favorite_files_open = true;
    keyboard.refresh_overlays();
    assert!(keyboard.on_key("Down", false, false, false));
    assert!(keyboard.on_key("Enter", false, false, false));
    keyboard.refresh_overlays();

    let dir = tempfile::tempdir().unwrap();
    let mut root = favorite_root(&dir, &["notes.txt", "todo.txt"]);
    root.state.favorite_files_open = true;
    root.refresh_overlays();
    let (window, view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        window.click(("favorite-file-row", 1usize), cx);
        view.read_with(cx, |root, _| {
            assert!(!root.state.favorite_files_open);
            assert_eq!(root.overlay, Overlay::None);
            let pane = focus_pane(&root.state).expect("the tab holds a pane");
            let expected = focus_pane(&keyboard.state).expect("the tab holds a pane");
            assert_eq!(
                pane.at.file_name().map(|name| name.to_os_string()),
                Some("sub".into())
            );
            assert_eq!(
                pane.at.file_name().map(|name| name.to_os_string()),
                expected.at.file_name().map(|name| name.to_os_string())
            );
            assert_eq!(pane.cursor, expected.cursor);
            assert_eq!(root.state.focus, keyboard.state.focus);
        });
    })
    .unwrap();
}

/// One root over `dir` with two finished tasks and the task overlay open.
fn task_overlay_root(dir: &tempfile::TempDir) -> Root {
    let storage = Local::new();
    let at = Location::new_local(dir.path());
    storage.write(&at.join("source.bin"), b"data").unwrap();
    let listing = storage.read_dir(&at).unwrap();
    let state = AppState::new(Tab::new(TabId(1), Pane::new(PaneId(1), listing)));
    let mut root = Root::new(state, Theme::default(), handles());
    for name in ["one.bin", "two.bin"] {
        let plan = bower_core::Plan {
            kind: bower_core::PlanKind::Copy,
            items: vec![bower_core::PlanItem {
                from: at.join("source.bin"),
                to: at.join(name),
                policy: bower_core::ConflictPolicy::Replace,
            }],
            total_bytes: None,
        };
        let id = root.tasks.submit(plan, bower_core::Priority::User);
        root.tasks
            .wait(id, Duration::from_secs(5))
            .expect("the copy task ends");
    }
    root.state.tasks_open = true;
    root.state.task_cursor = 0;
    root.refresh_overlays();
    root
}

#[gpui_kit::test]
fn overlays_task_row_click_selects_the_row(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let root = task_overlay_root(&dir);
    assert_eq!(root.task_panel.rows().len(), 2);
    let (window, view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        window.click(("task-row", 1usize), cx);
        view.read_with(cx, |root, _| {
            assert_eq!(root.state.task_cursor, 1);
            assert_eq!(root.task_panel.cursor, 1);
            assert!(root.state.tasks_open);
            assert_eq!(root.overlay, Overlay::Tasks);
        });
    })
    .unwrap();
}

#[gpui_kit::test]
fn overlays_task_cancel_label_click_cancels_the_row_task(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let at = Location::new_local(dir.path());
    let local = Local::new();
    local.write(&at.join("note.txt"), b"note").unwrap();
    let listing = local.read_dir(&at).unwrap();
    let state_listing = listing.clone();
    let (gated, entered, release) = TestStorage::gated(listing);
    let storage: Arc<dyn Storage> = Arc::new(gated);
    let state = AppState::new(Tab::new(TabId(1), Pane::new(PaneId(1), state_listing)));
    let mut handles = handles();
    handles.storage = storage;
    handles.tasks = TaskEngine::new(1, Arc::clone(&handles.storage));
    let mut root = Root::new(state, Theme::default(), handles);
    let note = at.join("note.txt");
    let plan = bower_core::Plan {
        kind: bower_core::PlanKind::FolderSize,
        items: vec![
            bower_core::PlanItem {
                from: at.clone(),
                to: at.clone(),
                policy: bower_core::ConflictPolicy::Replace,
            },
            bower_core::PlanItem {
                from: note.clone(),
                to: note,
                policy: bower_core::ConflictPolicy::Replace,
            },
        ],
        total_bytes: None,
    };
    let id = root.tasks.submit(plan, bower_core::Priority::User);
    entered
        .recv_timeout(Duration::from_secs(2))
        .expect("the worker waits on the gate");
    root.state.tasks_open = true;
    root.refresh_overlays();
    assert_eq!(root.task_panel.rows().len(), 1);
    assert!(root.task_panel.rows()[0].cancel);
    let (window, view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        window.click(("task-cancel", 0usize), cx);
        release.send(()).expect("the gate opens");
        let view_state = view.read_with(cx, |root, _| root.tasks.wait(id, Duration::from_secs(5)));
        assert_eq!(
            view_state.map(|view| view.state),
            Some(TaskState::Cancelled)
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn overlays_backdrop_click_closes_each_top_overlay(cx: &mut TestAppContext) {
    let mut root = root();
    open_palette(&mut root);
    let (window, view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        let at = point(px(4.0), px(4.0));
        window.render_frame(cx);
        window.render_frame(cx);
        click_at(window, at, cx);
        view.read_with(cx, |root, _| {
            assert!(!root.state.palette_open);
            assert_eq!(root.overlay, Overlay::None);
        });

        view.update(cx, |root, cx| {
            root.state.favorite_files_open = true;
            root.refresh_overlays();
            cx.notify();
        });
        window.render_frame(cx);
        click_at(window, at, cx);
        view.read_with(cx, |root, _| {
            assert!(!root.state.favorite_files_open);
            assert_eq!(root.overlay, Overlay::None);
        });

        view.update(cx, |root, cx| {
            root.state.tasks_open = true;
            root.refresh_overlays();
            cx.notify();
        });
        window.render_frame(cx);
        click_at(window, at, cx);
        view.read_with(cx, |root, _| {
            assert!(!root.state.tasks_open);
            assert_eq!(root.overlay, Overlay::None);
        });

        view.update(cx, |root, cx| {
            root.state.undo_history_open = true;
            root.refresh_overlays();
            cx.notify();
        });
        window.render_frame(cx);
        click_at(window, at, cx);
        view.read_with(cx, |root, _| {
            assert!(!root.state.undo_history_open);
            assert_eq!(root.overlay, Overlay::None);
        });

        view.update(cx, |root, cx| {
            root.state.properties = vec![Location::new_local("/tmp/one/alpha.txt")];
            root.state.properties_open = true;
            root.refresh_overlays();
            cx.notify();
        });
        window.render_frame(cx);
        click_at(window, at, cx);
        view.read_with(cx, |root, _| {
            assert!(!root.state.properties_open);
            assert_eq!(root.overlay, Overlay::None);
        });

        view.update(cx, |root, cx| {
            root.state.checksums = vec![bower_core::state::ChecksumRow {
                at: Location::new_local("/tmp/one/alpha.txt"),
                digest: "abcd".to_string(),
            }];
            root.refresh_overlays();
            cx.notify();
        });
        window.render_frame(cx);
        click_at(window, at, cx);
        view.read_with(cx, |root, _| {
            assert!(root.state.checksums.is_empty());
            assert_eq!(root.overlay, Overlay::None);
        });

        view.update(cx, |root, cx| {
            root.state.palette_open = true;
            root.state.menu_open = true;
            root.state.menu_cursor = 2;
            root.refresh_overlays();
            cx.notify();
        });
        window.render_frame(cx);
        click_at(window, at, cx);
        view.read_with(cx, |root, _| {
            assert!(!root.state.menu_open);
            assert_eq!(root.state.menu_cursor, 0);
            assert!(root.state.palette_open, "only the top overlay closes");
            assert_eq!(root.overlay, Overlay::Palette);
        });
        window.render_frame(cx);
        click_at(window, at, cx);
        view.read_with(cx, |root, _| {
            assert!(!root.state.palette_open);
            assert_eq!(root.overlay, Overlay::None);
        });

        view.update(cx, |root, _| {
            assert!(root.on_key("w", true, false, false));
            let start = root.hint_start.expect("the timer starts");
            root.tick_hint(start + Duration::from_millis(400));
            assert_eq!(root.overlay, Overlay::Hints);
        });
        window.render_frame(cx);
        click_at(window, at, cx);
        view.read_with(cx, |root, _| {
            assert_eq!(root.overlay, Overlay::None);
            assert!(root.dispatcher.pending.is_empty());
        });

        view.update(cx, |root, cx| {
            let id = bower_core::CommandId("file:create-dir");
            assert!(root.run_command(id, None));
            assert_eq!(root.overlay, Overlay::Input);
            cx.notify();
        });
        window.render_frame(cx);
        click_at(window, at, cx);
        view.read_with(cx, |root, _| {
            assert!(root.input.is_none());
            assert_eq!(root.overlay, Overlay::None);
        });
    })
    .unwrap();
}

#[gpui_kit::test]
fn overlays_inside_panel_click_keeps_the_panel_open(cx: &mut TestAppContext) {
    let mut root = root();
    root.state.properties = vec![Location::new_local("/tmp/one/alpha.txt")];
    root.state.properties_open = true;
    root.refresh_overlays();
    let (window, view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        let size = window.viewport_size();
        let center = point(
            px(size.width.as_f32() / 2.0),
            px(size.height.as_f32() / 2.0),
        );
        click_at(window, center, cx);
        view.read_with(cx, |root, _| {
            assert!(root.state.properties_open);
            assert_eq!(root.overlay, Overlay::Properties);
        });

        view.update(cx, |root, cx| {
            root.state.properties_open = false;
            root.state.checksums = vec![bower_core::state::ChecksumRow {
                at: Location::new_local("/tmp/one/alpha.txt"),
                digest: "abcd".to_string(),
            }];
            root.refresh_overlays();
            cx.notify();
        });
        window.render_frame(cx);
        click_at(window, center, cx);
        view.read_with(cx, |root, _| {
            assert!(!root.state.checksums.is_empty());
            assert_eq!(root.overlay, Overlay::Checksum);
        });

        view.update(cx, |root, cx| {
            root.state.checksums.clear();
            root.state.undo_history_open = true;
            root.refresh_overlays();
            cx.notify();
        });
        window.render_frame(cx);
        window.click(("history-row", 0usize), cx);
        view.read_with(cx, |root, _| {
            assert!(root.state.undo_history_open);
            assert_eq!(root.overlay, Overlay::History);
        });
    })
    .unwrap();
}

#[gpui_kit::test]
fn notification_error_text_selects_and_copies(cx: &mut TestAppContext) {
    let root = root();
    root.notifier.push(bower_core::Notice {
        kind: NoticeKind::Error,
        text: "the ssh connection fails: Host key verification failed".to_string(),
        action: None,
    });
    let (window, view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        let bounds = window.find(("notice-row", 0usize)).bounds();
        let from = point(bounds.left() + px(1.0), bounds.center().y);
        let to = point(bounds.right() - px(1.0), bounds.center().y);
        window.drag(from, to, cx);
        let selected = crate::gpui_prelude::base::TextSelection::selected_text(window, cx);
        assert!(
            selected.contains("Host key verification failed"),
            "the error text selects: {selected:?}"
        );
        window.press("ctrl-c", cx);
        let copied = cx
            .read_from_clipboard()
            .and_then(|item| item.text())
            .unwrap_or_default();
        assert!(
            copied.contains("Host key verification failed"),
            "the selected error copies: {copied:?}"
        );
        view.read_with(cx, |root, _| {
            assert_eq!(root.notifier.len(), 1, "a selection keeps the notice");
        });
    })
    .unwrap();
}

#[gpui_kit::test]
fn notification_row_click_dismisses_only_that_notice(cx: &mut TestAppContext) {
    let root = root();
    root.notifier.push(bower_core::Notice {
        kind: NoticeKind::Info,
        text: "first".to_string(),
        action: None,
    });
    root.notifier.push(bower_core::Notice {
        kind: NoticeKind::Error,
        text: "second".to_string(),
        action: Some("Retry".to_string()),
    });
    let (window, view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        window.click(("notice-row", 1usize), cx);
        view.read_with(cx, |root, _| {
            let notices = root.notifier.snapshot();
            assert_eq!(notices.len(), 1);
            assert_eq!(notices[0].text, "first");
            assert_eq!(root.notification_rows(), vec!["info: first".to_string()]);
        });
        window.render_frame(cx);
        assert!(window.try_find(("notice-row", 1usize)).is_none());
        assert!(window.try_find(("notice-row", 0usize)).is_some());
    })
    .unwrap();
}
