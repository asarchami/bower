use super::bulk_rename::editor_plan_from_manifest;
use super::*;

use std::sync::Arc;
use std::time::Duration;

use bower_core::{AppState, Axis, CommandId, FocusId, Notifier, Pane, Tab, TaskEngine};
use bower_fs::{Local, Storage};
use bower_shared::{Location, PaneId, TabId};

use crate::gpui_prelude::test::TestWindowExt;
use crate::gpui_prelude::{
    AnyWindowHandle, AppContext, Bounds, Entity, TestAppContext, WindowBounds, WindowOptions,
};

/// One persistence hook that writes nothing.
struct NoopPersist;

impl Persist for NoopPersist {
    fn session(&self, _state: &AppState) {}

    fn favorites(&self, _folders: &[(String, String)], _files: &[(String, String)]) {}

    fn servers(&self, _rows: &[bower_config::ServerRow]) {}

    fn frecency(&self, _rows: &[bower_core::frecency::FrecencyRow]) {}

    fn sidebar(&self, _data: &bower_config::SidebarPersist) {}
}

/// The handles of one test window.
fn handles() -> WindowHandles {
    let keymap = bower_config::Keymap::from_text(
        std::path::Path::new("keymap.toml"),
        bower_config::defaults::KEYMAP_TEXT,
    )
    .unwrap_or_default();
    let registry = bower_core::full_registry();
    let bindings = bower_core::build_keymap(&keymap, &registry, "\\").unwrap_or_default();
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    WindowHandles {
        dispatcher: crate::dispatch::Dispatcher::new(bindings, registry),
        tasks: TaskEngine::new(1, Arc::clone(&storage)),
        notifier: Notifier::new(),
        storage,
        shell_template: String::new(),
        terminal_template: String::new(),
        opener_rules: Vec::new(),
        preview: bower_core::PreviewRules::default(),
        favorite_prompt_dir: false,
        favorite_prompt_file: false,
        hint_delay: 300,
        persist: Arc::new(NoopPersist),
        session_restore: true,
        search_engine: bower_fs::Engine::Auto,
        search_max_depth: 8,
        search_prewarm: true,
        search_prewarm_root: false,
        events: None,
        sidebar_share: 0.18,
        fixed_folders: bower_core::FixedFolders::default(),
        async_local_reads: false,
        frecency_rows: Vec::new(),
        home: std::env::var_os("HOME")
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("/")),
        sidebar_order: bower_config::SidebarPersist::default(),
    }
}

/// Open one live test window over `root`.
fn live_window(root: Root, cx: &mut TestAppContext) -> (AnyWindowHandle, Entity<Root>) {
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

/// Wait for the first task of one root.
fn wait_first_task(root: &Root) -> bower_core::TaskView {
    let view = root.tasks.snapshot().into_iter().next().expect("one task");
    root.tasks
        .wait(view.id, Duration::from_secs(2))
        .expect("the task ends")
}

/// One single-pane root over `dir` with the files already written.
fn file_root(dir: &tempfile::TempDir, names: &[&str]) -> (Local, Root) {
    let storage = Local::new();
    let at = Location::new_local(dir.path());
    for name in names {
        storage.write(&at.join(name), name.as_bytes()).unwrap();
    }
    let listing = storage.read_dir(&at).unwrap();
    let state = AppState::new(Tab::new(TabId(1), Pane::new(PaneId(1), listing)));
    (storage, Root::new(state, Theme::default(), handles()))
}

/// One two-pane root with `src/a.txt` and `dst/a.txt`, focused on the target
/// pane with the source file in a cut register.
fn conflict_root(src: &tempfile::TempDir, dst: &tempfile::TempDir) -> Root {
    let storage = Local::new();
    let src_at = Location::new_local(src.path());
    let dst_at = Location::new_local(dst.path());
    storage
        .write(&src_at.join("a.txt"), b"source-data")
        .unwrap();
    storage.write(&dst_at.join("a.txt"), b"old").unwrap();
    let src_listing = storage.read_dir(&src_at).unwrap();
    let dst_listing = storage.read_dir(&dst_at).unwrap();
    let mut tab = Tab::new(TabId(1), Pane::new(PaneId(1), src_listing));
    let side = tab.split(Axis::Horizontal, 0.5).unwrap();
    if let Some(pane) = tab.panes.get_mut(&side) {
        *pane = Pane::new(side, dst_listing);
    }
    tab.focus = side;
    let mut state = AppState::new(tab);
    state.focus = FocusId::Pane(side);
    state.register.set_cut(vec![src_at.join("a.txt")]);
    Root::new(state, Theme::default(), handles())
}

/// Run the command that asks the conflict question.
fn trigger_conflict(root: &mut Root) {
    assert!(root.run_command(CommandId("file:paste"), None));
    assert_eq!(root.overlay, Overlay::Conflict);
}

/// Mark the files of one root and open the bulk rename modal.
fn open_bulk(root: &mut Root, dir: &tempfile::TempDir, names: &[&str]) {
    let at = Location::new_local(dir.path());
    for name in names {
        root.state.marks.insert(at.join(name));
    }
    root.state.focus = FocusId::Pane(PaneId(1));
    assert!(root.run_command(CommandId("file:bulk-rename"), None));
    assert_eq!(root.overlay, Overlay::BulkRename);
}

#[test]
fn conflict_modal_opens_from_the_command_with_metadata() {
    let src = tempfile::tempdir().unwrap();
    let dst = tempfile::tempdir().unwrap();
    let mut root = conflict_root(&src, &dst);
    trigger_conflict(&mut root);
    let state = root.conflict.as_ref().expect("the conflict modal");
    assert_eq!(
        state.prompt.source,
        Location::new_local(src.path()).join("a.txt")
    );
    assert_eq!(
        state.prompt.target,
        Location::new_local(dst.path()).join("a.txt")
    );
    assert_eq!(state.prompt.source_size, Some(11));
    assert_eq!(state.prompt.target_size, Some(3));
    assert!(state.prompt.source_mtime.is_some());
    assert!(state.prompt.target_mtime.is_some());
    assert_eq!(state.prompt.remaining, 1);
    assert_eq!(state.origin, CommandId("file:paste"));
    assert!(!state.apply_all);
    assert!(root.input.is_none());
}

#[gpui_kit::test]
fn conflict_modal_renders_metadata_hover_and_apply_all_then_replace_clicks(
    cx: &mut TestAppContext,
) {
    let src = tempfile::tempdir().unwrap();
    let dst = tempfile::tempdir().unwrap();
    let mut root = conflict_root(&src, &dst);
    trigger_conflict(&mut root);
    let (window, view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        let source = window.find("conflict-source");
        let source_label = source.label().expect("the source card label");
        assert!(source_label.contains("a.txt"), "{source_label}");
        assert!(source_label.contains("11 B"), "{source_label}");
        let target = window.find("conflict-target");
        let target_label = target.label().expect("the target card label");
        assert!(target_label.contains("a.txt"), "{target_label}");
        assert!(target_label.contains("3 B"), "{target_label}");
        assert_eq!(window.find("conflict-replace").label(), Some("Replace"));
        assert_eq!(window.find("conflict-keep-both").label(), Some("Keep Both"));
        assert_eq!(window.find("conflict-skip").label(), Some("Skip"));
        assert_eq!(window.find("conflict-cancel").label(), Some("Cancel"));
        assert_eq!(
            window.find("conflict-apply-all").label(),
            Some("Apply to all")
        );

        window.hover("conflict-replace", cx);
        view.read_with(cx, |root, _| {
            assert_eq!(
                root.conflict.as_ref().and_then(|state| state.hover),
                Some("conflict-replace")
            );
        });

        window.click("conflict-apply-all", cx);
        view.read_with(cx, |root, _| {
            assert!(root.conflict.as_ref().is_some_and(|state| state.apply_all));
        });
        view.update(cx, |root, _| {
            assert!(root.on_key("a", false, false, false));
            assert!(!root.conflict.as_ref().is_some_and(|state| state.apply_all));
            assert!(root.on_key("a", false, false, false));
            assert!(root.conflict.as_ref().is_some_and(|state| state.apply_all));
        });

        window.click("conflict-replace", cx);
        view.read_with(cx, |root, _| {
            assert!(root.conflict.is_none());
            assert_eq!(root.overlay, Overlay::None);
            assert_eq!(root.tasks.snapshot().len(), 1);
            assert_eq!(root.tasks.snapshot()[0].kind, bower_core::PlanKind::Move);
        });
        view.update(cx, |root, _| {
            let done = wait_first_task(root);
            assert_eq!(done.state, bower_core::TaskState::Done);
            let target = Location::new_local(dst.path()).join("a.txt");
            assert_eq!(
                root.storage.read_prefix(&target, 64).expect("the target"),
                b"source-data"
            );
        });
    })
    .unwrap();
}

#[gpui_kit::test]
fn conflict_modal_keep_both_skip_and_cancel_pointer_choices(cx: &mut TestAppContext) {
    let src = tempfile::tempdir().unwrap();
    let dst = tempfile::tempdir().unwrap();
    let mut root = conflict_root(&src, &dst);
    trigger_conflict(&mut root);
    let (window, view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        window.click("conflict-keep-both", cx);
        view.read_with(cx, |root, _| {
            assert_eq!(root.tasks.snapshot().len(), 1);
            assert_eq!(root.tasks.snapshot()[0].kind, bower_core::PlanKind::Move);
        });
        view.update(cx, |root, _| {
            let done = wait_first_task(root);
            assert_eq!(done.state, bower_core::TaskState::Done);
            let kept = Location::new_local(dst.path()).join("a (1).txt");
            assert_eq!(
                root.storage
                    .read_prefix(&kept, 64)
                    .expect("the kept target"),
                b"source-data"
            );
        });
    })
    .unwrap();

    let src = tempfile::tempdir().unwrap();
    let dst = tempfile::tempdir().unwrap();
    let mut root = conflict_root(&src, &dst);
    trigger_conflict(&mut root);
    let (window, view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        window.click("conflict-skip", cx);
        view.read_with(cx, |root, _| {
            assert!(root.conflict.is_none());
            assert_eq!(root.overlay, Overlay::None);
            assert!(root.tasks.snapshot().is_empty());
            let target = Location::new_local(dst.path()).join("a.txt");
            assert_eq!(root.storage.read_prefix(&target, 64).unwrap(), b"old");
        });
    })
    .unwrap();

    let src = tempfile::tempdir().unwrap();
    let dst = tempfile::tempdir().unwrap();
    let mut root = conflict_root(&src, &dst);
    trigger_conflict(&mut root);
    let (window, view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        window.click("conflict-cancel", cx);
        view.read_with(cx, |root, _| {
            assert!(root.conflict.is_none());
            assert_eq!(root.overlay, Overlay::None);
            assert!(root.tasks.snapshot().is_empty());
        });
    })
    .unwrap();
}

#[test]
fn conflict_modal_key_hotkeys_choose_replace_keep_both_skip_and_cancel() {
    let src = tempfile::tempdir().unwrap();
    let dst = tempfile::tempdir().unwrap();
    let mut root = conflict_root(&src, &dst);
    trigger_conflict(&mut root);
    assert!(root.on_key("r", false, false, false));
    assert!(root.conflict.is_none());
    let done = wait_first_task(&root);
    assert_eq!(done.state, bower_core::TaskState::Done);
    assert_eq!(
        root.storage
            .read_prefix(&Location::new_local(dst.path()).join("a.txt"), 64)
            .unwrap(),
        b"source-data"
    );

    let src = tempfile::tempdir().unwrap();
    let dst = tempfile::tempdir().unwrap();
    let mut root = conflict_root(&src, &dst);
    trigger_conflict(&mut root);
    assert!(root.on_key("k", false, false, false));
    let done = wait_first_task(&root);
    assert_eq!(done.state, bower_core::TaskState::Done);

    let src = tempfile::tempdir().unwrap();
    let dst = tempfile::tempdir().unwrap();
    let mut root = conflict_root(&src, &dst);
    trigger_conflict(&mut root);
    assert!(root.on_key("s", false, false, false));
    assert!(root.conflict.is_none());
    assert!(root.tasks.snapshot().is_empty());

    let src = tempfile::tempdir().unwrap();
    let dst = tempfile::tempdir().unwrap();
    let mut root = conflict_root(&src, &dst);
    trigger_conflict(&mut root);
    assert!(root.on_key("Esc", false, false, false));
    assert!(root.conflict.is_none());
    assert_eq!(root.overlay, Overlay::None);
    assert!(root.tasks.snapshot().is_empty());
}

#[test]
fn drag_conflict_opens_the_visual_modal_and_replace_submits_the_drop() {
    let src = tempfile::tempdir().unwrap();
    let dst = tempfile::tempdir().unwrap();
    let storage = Local::new();
    let src_at = Location::new_local(src.path());
    let dst_at = Location::new_local(dst.path());
    storage
        .write(&src_at.join("a.txt"), b"source-data")
        .unwrap();
    storage.write(&dst_at.join("a.txt"), b"old").unwrap();
    let src_listing = storage.read_dir(&src_at).unwrap();
    let dst_listing = storage.read_dir(&dst_at).unwrap();
    let mut tab = Tab::new(TabId(1), Pane::new(PaneId(1), src_listing));
    let side = tab.split(Axis::Horizontal, 0.5).unwrap();
    if let Some(pane) = tab.panes.get_mut(&side) {
        *pane = Pane::new(side, dst_listing);
    }
    let state = AppState::new(tab);
    let mut root = Root::new(state, Theme::default(), handles());
    let index = 0;
    assert!(root.begin_pane_drag(
        PaneId(1),
        index,
        (10.0, 10.0),
        crate::drag_ui::DragMods::default()
    ));
    let start = std::time::Instant::now();
    assert!(root.drag_pane_body(
        side,
        (30.0, 30.0),
        crate::drag_ui::DragMods::default(),
        start
    ));
    assert!(!root.drag_release((30.0, 30.0), crate::drag_ui::DragMods::default()));
    assert_eq!(root.overlay, Overlay::Conflict);
    let conflict = root.conflict.as_ref().expect("the drag conflict");
    assert_eq!(conflict.origin, CommandId("drag:drop"));
    assert_eq!(conflict.prompt.source_size, Some(11));
    assert_eq!(conflict.prompt.target_size, Some(3));
    assert!(root.on_key("r", false, false, false));
    assert!(root.conflict.is_none());
    let done = wait_first_task(&root);
    assert_eq!(done.state, bower_core::TaskState::Done);
    assert_eq!(
        root.storage.read_prefix(&dst_at.join("a.txt"), 64).unwrap(),
        b"source-data"
    );
}

#[gpui_kit::test]
fn bulk_rename_template_counter_preview_hover_and_apply_click(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (_storage, mut root) = file_root(&dir, &["a.txt", "b.txt"]);
    open_bulk(&mut root, &dir, &["a.txt", "b.txt"]);
    assert_eq!(
        root.bulk_rename
            .as_ref()
            .expect("the bulk state")
            .form
            .rows
            .len(),
        2
    );
    // Tab to the Find field, then Replace, then Template.
    assert!(root.on_key("Tab", false, false, false));
    assert!(root.on_key("Tab", false, false, false));
    assert!(root.on_key("Tab", false, false, false));
    for character in "{n}_{stem}{ext}".chars() {
        assert!(root.on_key(&character.to_string(), false, false, false));
    }
    {
        let state = root.bulk_rename.as_ref().expect("the bulk state");
        let names: Vec<&str> = state.form.rows.iter().map(|row| row.new.as_str()).collect();
        assert_eq!(names, ["1_a.txt", "2_b.txt"]);
        assert_eq!(
            state.form.preview(),
            ["a.txt -> 1_a.txt", "b.txt -> 2_b.txt"]
        );
    }
    let (window, view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        assert_eq!(
            window.find(("bulk-rename-row", 0usize)).label(),
            Some("a.txt -> 1_a.txt")
        );
        assert_eq!(window.find(("bulk-rename-preview", 0usize)).label(), None);
        window.hover("bulk-rename-apply", cx);
        view.read_with(cx, |root, _| {
            assert_eq!(
                root.bulk_rename.as_ref().and_then(|state| state.hover),
                Some(bulk_rename::BulkRenameControl::Apply)
            );
        });
        window.click("bulk-rename-apply", cx);
        view.read_with(cx, |root, _| {
            assert!(root.bulk_rename.is_none());
            assert_eq!(root.overlay, Overlay::None);
            assert_eq!(root.tasks.snapshot().len(), 1);
            assert_eq!(root.tasks.snapshot()[0].kind, bower_core::PlanKind::Move);
        });
        view.update(cx, |root, _| {
            let done = wait_first_task(root);
            assert_eq!(done.state, bower_core::TaskState::Done);
            let at = Location::new_local(dir.path());
            assert_eq!(
                root.storage.read_prefix(&at.join("1_a.txt"), 64).unwrap(),
                b"a.txt"
            );
            assert_eq!(
                root.storage.read_prefix(&at.join("2_b.txt"), 64).unwrap(),
                b"b.txt"
            );
            assert!(root.storage.stat(&at.join("a.txt")).is_err());
            assert!(root.storage.stat(&at.join("b.txt")).is_err());
        });
    })
    .unwrap();
}

#[test]
fn bulk_rename_replace_regex_and_inline_edit_work() {
    let dir = tempfile::tempdir().unwrap();
    let (_storage, mut root) = file_root(&dir, &["a.txt", "b.txt"]);
    open_bulk(&mut root, &dir, &["a.txt", "b.txt"]);
    assert!(root.on_key("Tab", false, false, false));
    for character in ".txt".chars() {
        assert!(root.on_key(&character.to_string(), false, false, false));
    }
    assert!(root.on_key("Tab", false, false, false));
    for character in ".md".chars() {
        assert!(root.on_key(&character.to_string(), false, false, false));
    }
    {
        let state = root.bulk_rename.as_ref().expect("the bulk state");
        let names: Vec<&str> = state.form.rows.iter().map(|row| row.new.as_str()).collect();
        assert_eq!(names, ["a.md", "b.md"]);
    }
    // Toggle regex through the control shortcut and recompute a capture
    // replacement.
    assert!(root.on_key("r", true, false, false));
    assert!(root.bulk_rename.as_ref().is_some_and(|state| state.regex));
    {
        let state = root.bulk_rename.as_mut().expect("the bulk state");
        state.find = "^(.)\\.txt$".to_string();
        state.replace = "item_$1.md".to_string();
        state.mode = bulk_rename::BulkRenameMode::Replace;
        state.recompute();
        let names: Vec<&str> = state.form.rows.iter().map(|row| row.new.as_str()).collect();
        assert_eq!(names, ["item_a.md", "item_b.md"]);
    }
    // Double click the first row to focus its inline name edit.
    root.click_bulk_rename_row(0, true);
    assert_eq!(
        root.bulk_rename
            .as_ref()
            .and_then(|state| state.edit.clone()),
        Some("item_a.md".to_string())
    );
    for character in "x".chars() {
        assert!(root.on_key(&character.to_string(), false, false, false));
    }
    assert!(root.on_key("Enter", false, false, false));
    assert_eq!(
        root.bulk_rename.as_ref().expect("the bulk state").form.rows[0].new,
        "item_a.mdx"
    );
    assert_eq!(
        root.bulk_rename.as_ref().unwrap().form.preview(),
        ["a.txt -> item_a.mdx", "b.txt -> item_b.md"]
    );
}

#[gpui_kit::test]
fn bulk_rename_collision_blocks_apply_and_cancel_closes(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (_storage, mut root) = file_root(&dir, &["a.txt", "b.txt"]);
    open_bulk(&mut root, &dir, &["a.txt", "b.txt"]);
    {
        let state = root.bulk_rename.as_mut().expect("the bulk state");
        state.template = "same.txt".to_string();
        state.mode = bulk_rename::BulkRenameMode::Template;
        state.recompute();
        assert!(state.form.has_collisions());
    }
    let (window, view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        assert_eq!(
            window.find("bulk-rename-collision").label(),
            Some("Name collision")
        );
        window.click("bulk-rename-apply", cx);
        view.read_with(cx, |root, _| {
            assert!(root.bulk_rename.is_some());
            assert!(root.tasks.snapshot().is_empty());
            let notices = root.notifier.snapshot();
            assert!(
                notices
                    .iter()
                    .any(|notice| notice.text.contains("collision"))
            );
        });
        window.click("bulk-rename-cancel", cx);
        view.read_with(cx, |root, _| {
            assert!(root.bulk_rename.is_none());
            assert_eq!(root.overlay, Overlay::None);
            let at = Location::new_local(dir.path());
            assert!(root.storage.stat(&at.join("a.txt")).is_ok());
            assert!(root.storage.stat(&at.join("same.txt")).is_err());
        });
    })
    .unwrap();
}

#[gpui_kit::test]
fn bulk_rename_double_click_and_regex_click(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (_storage, mut root) = file_root(&dir, &["a.txt", "b.txt"]);
    open_bulk(&mut root, &dir, &["a.txt", "b.txt"]);
    let (window, view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        window.click("bulk-rename-regex", cx);
        view.read_with(cx, |root, _| {
            assert!(root.bulk_rename.as_ref().is_some_and(|state| state.regex));
        });
        window.hover("bulk-rename-regex", cx);
        view.read_with(cx, |root, _| {
            assert_eq!(
                root.bulk_rename.as_ref().and_then(|state| state.hover),
                Some(bulk_rename::BulkRenameControl::Regex)
            );
        });
        window.double_click(("bulk-rename-row", 0usize), cx);
        view.read_with(cx, |root, _| {
            assert_eq!(
                root.bulk_rename
                    .as_ref()
                    .and_then(|state| state.edit.clone()),
                Some("a.txt".to_string())
            );
        });
    })
    .unwrap();
}

#[gpui_kit::test]
fn editor_rename_ready_submits_cycle_plan_and_rejects_mismatch(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (storage, root) = file_root(&dir, &["a.txt", "b.txt"]);
    let at = Location::new_local(dir.path());
    let sources = vec![at.join("a.txt"), at.join("b.txt")];
    let plan = editor_plan_from_manifest(&sources, b"b.txt\na.txt\n", |candidate| {
        storage.stat(candidate).is_ok()
    })
    .expect("the swap plan");
    assert_eq!(plan.items.len(), 3);
    let mismatch = editor_plan_from_manifest(&sources, b"a.txt\n", |candidate| {
        storage.stat(candidate).is_ok()
    })
    .expect_err("the line count differs");
    assert!(mismatch.contains("count"), "{mismatch}");

    let (window, view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        view.update(cx, |root, cx| {
            root.handle_external_event(ExternalEvent::EditorRenameReady(Ok(plan)), window, cx);
        });
        view.read_with(cx, |root, _| {
            assert_eq!(root.tasks.snapshot().len(), 1);
            assert_eq!(root.tasks.snapshot()[0].kind, bower_core::PlanKind::Move);
        });
        view.update(cx, |root, _| {
            let done = wait_first_task(root);
            assert_eq!(done.state, bower_core::TaskState::Done);
            assert_eq!(
                root.storage.read_prefix(&at.join("a.txt"), 64).unwrap(),
                b"b.txt"
            );
            assert_eq!(
                root.storage.read_prefix(&at.join("b.txt"), 64).unwrap(),
                b"a.txt"
            );
        });
        let before_tasks = view.read_with(cx, |root, _| root.tasks.snapshot().len());
        view.update(cx, |root, cx| {
            root.handle_external_event(
                ExternalEvent::EditorRenameReady(Err(mismatch.clone())),
                window,
                cx,
            );
            assert_eq!(root.tasks.snapshot().len(), before_tasks);
            let notices = root.notifier.snapshot();
            assert!(notices.iter().any(|notice| notice.text.contains("count")));
        });
    })
    .unwrap();
}

#[test]
fn editor_manifest_location_is_pid_scoped() {
    let path = bulk_rename::editor_manifest_path();
    assert!(path.starts_with(bower_core::preview::runtime_dir()));
    assert!(
        path.file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.contains("editor-rename"))
    );
}

#[test]
fn bulk_rename_rejects_ssh_and_archive_panes() {
    use bower_shared::{Listing, Scheme, SshSession};
    let at_ssh = Location::from_parts(
        Scheme::Ssh {
            destination: "box".to_string(),
            session: SshSession(1),
        },
        PathBuf::from("/remote"),
    );
    let at_archive = Location::from_parts(
        Scheme::Archive {
            container: PathBuf::from("/tmp/one.zip"),
        },
        PathBuf::from("/inside"),
    );
    let local = Location::new_local("/tmp/local.txt");
    for at in [at_ssh, at_archive] {
        let listing = Listing::empty(at.clone(), 1);
        let state = AppState::new(Tab::new(TabId(1), Pane::new(PaneId(1), listing)));
        let mut root = Root::new(state, Theme::default(), handles());
        assert!(!root.open_bulk_rename(), "bulk rename rejects {at:?}");
        assert!(
            root.notifier
                .snapshot()
                .iter()
                .any(|notice| notice.text.contains("local panes"))
        );
        assert!(!root.start_editor_rename(std::slice::from_ref(&local)));
        assert!(
            root.notifier
                .snapshot()
                .iter()
                .any(|notice| notice.text.contains("local panes"))
        );
    }
}
