use super::overlays::live_window;
use super::*;

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use bower_core::FrecencyRow;
use bower_shared::{Location, PaneId};

use crate::colour::token;
use crate::gpui_prelude::test::{TestEventExt, TestWindowExt};
use crate::gpui_prelude::{AppContext, MouseButton, TestAppContext, point, px};
use crate::root::drag::ResizeTarget;

/// One clipboard that records the copied text.
struct CopyClipboard {
    copied: Mutex<Option<String>>,
}

impl bower_core::Clipboard for CopyClipboard {
    fn copy(&self, text: &str) -> bower_shared::Result<Option<()>> {
        *lock_value(&self.copied) = Some(text.to_string());
        Ok(Some(()))
    }

    fn paste(&self) -> bower_shared::Result<Option<String>> {
        Ok(lock_value(&self.copied).clone())
    }
}

/// One persistence hook that records the frecency rows.
#[derive(Default)]
struct FrecencyRecorder {
    rows: Mutex<Vec<Vec<FrecencyRow>>>,
}

impl FrecencyRecorder {
    fn saves(&self) -> Vec<Vec<FrecencyRow>> {
        lock_value(&self.rows).clone()
    }
}

impl Persist for FrecencyRecorder {
    fn session(&self, _state: &AppState) {}

    fn favorites(&self, _folders: &[(String, String)], _files: &[(String, String)]) {}

    fn servers(&self, _rows: &[bower_config::ServerRow]) {}

    fn frecency(&self, rows: &[FrecencyRow]) {
        lock_value(&self.rows).push(rows.to_vec());
    }

    fn sidebar(&self, _data: &bower_config::SidebarPersist) {}
}

/// The current time in seconds from the Unix epoch.
fn epoch_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs())
        .unwrap_or(0)
}

/// One frecency row for a directory path.
fn row(path: &Path, score: f64, last_visit: u64) -> FrecencyRow {
    FrecencyRow {
        path: path.to_path_buf(),
        score,
        last_visit,
    }
}

/// One root over a listing of `at` with the given handles.
fn root_at(storage: &Local, at: &Location, window_handles: WindowHandles) -> Root {
    let listing = storage.read_dir(at).expect("the directory reads");
    let state = AppState::new(Tab::new(TabId(1), Pane::new(PaneId(1), listing)));
    Root::new(state, Theme::default(), window_handles)
}

/// One root over a two-pane horizontal split.
fn split_root(storage: &Local, first_at: &Location, second_at: &Location) -> Root {
    let first_listing = storage
        .read_dir(first_at)
        .expect("the first directory reads");
    let second_listing = storage
        .read_dir(second_at)
        .expect("the second directory reads");
    let mut tab = Tab::new(TabId(1), Pane::new(PaneId(1), first_listing));
    let second = tab
        .split(bower_core::Axis::Horizontal, 0.5)
        .expect("one split");
    if let Some(pane) = tab.panes.get_mut(&second) {
        *pane = Pane::new(second, second_listing);
    }
    let state = AppState::new(tab);
    Root::new(state, Theme::default(), handles())
}

fn approx(left: f32, right: f32) -> bool {
    (left - right).abs() < 0.001
}

#[test]
fn breadcrumb_segments_cover_every_ancestor() {
    let dir = tempfile::tempdir().unwrap();
    let storage = Local::new();
    let base = Location::new_local(dir.path());
    let child = base.join("alpha");
    storage.create_dir(&child).unwrap();
    let root = root_at(&storage, &child, handles());
    let segments = root.breadcrumb_segments(PaneId(1));
    assert_eq!(
        segments.first().map(|segment| segment.label.as_str()),
        Some("/")
    );
    let alpha = segments
        .iter()
        .find(|segment| segment.label == "alpha")
        .expect("the alpha segment");
    assert_eq!(alpha.at, child);
    assert_eq!(
        segments.last().map(|segment| segment.at.clone()),
        Some(child)
    );
}

#[gpui_kit::test]
fn breadcrumb_segment_hover_and_click_navigate(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let storage = Local::new();
    let base = Location::new_local(dir.path());
    let child = base.join("alpha");
    let leaf = child.join("beta");
    storage.create_dir(&child).unwrap();
    storage.create_dir(&leaf).unwrap();
    let root = root_at(&storage, &leaf, handles());
    let index = root
        .breadcrumb_segments(PaneId(1))
        .iter()
        .position(|segment| segment.label == "alpha")
        .expect("the alpha segment");
    let segment_id = format!("breadcrumb-1-{index}");
    let (window, view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        window.hover(segment_id.clone(), cx);
        view.read_with(cx, |root, _| {
            assert_eq!(root.breadcrumb_hover, Some((PaneId(1), index)));
        });
        window.click(segment_id, cx);
        view.read_with(cx, |root, _| {
            let pane = focus_pane(&root.state).expect("the pane");
            assert_eq!(pane.at, child);
        });
    })
    .unwrap();
}

#[gpui_kit::test]
fn breadcrumb_right_click_menu_copies_and_opens_a_new_tab(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let storage = Local::new();
    let base = Location::new_local(dir.path());
    let child = base.join("alpha");
    let leaf = child.join("beta");
    storage.create_dir(&child).unwrap();
    storage.create_dir(&leaf).unwrap();
    let mut root = root_at(&storage, &leaf, handles());
    let clipboard = Arc::new(CopyClipboard {
        copied: Mutex::new(None),
    });
    root.clipboard = clipboard.clone();
    let index = root
        .breadcrumb_segments(PaneId(1))
        .iter()
        .position(|segment| segment.label == "alpha")
        .expect("the alpha segment");
    let segment_id = format!("breadcrumb-1-{index}");
    let (window, view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        window.right_click(segment_id.clone(), cx);
        view.read_with(cx, |root, _| {
            let menu = root.nav_menu.as_ref().expect("the navigation menu");
            let labels: Vec<&str> = menu.actions().iter().map(|action| action.label()).collect();
            assert_eq!(labels, vec!["Copy path", "Open in new tab"]);
        });
        window.hover(("nav-menu-row", 0usize), cx);
        view.read_with(cx, |root, _| {
            let menu = root.nav_menu.as_ref().expect("the navigation menu");
            assert_eq!(menu.hover, Some(0));
        });
        window.click(("nav-menu-row", 0usize), cx);
        view.read_with(cx, |root, _| {
            assert!(root.nav_menu.is_none());
        });
        assert_eq!(
            lock_value(&clipboard.copied).clone(),
            Some(child.to_string())
        );
        window.right_click(segment_id, cx);
        window.click(("nav-menu-row", 1usize), cx);
        view.read_with(cx, |root, _| {
            assert_eq!(root.state.tabs.len(), 2);
            let pane = root
                .state
                .active_tab()
                .and_then(Tab::focused)
                .expect("the new tab");
            assert_eq!(pane.at, child);
        });
    })
    .unwrap();
}

#[gpui_kit::test]
fn breadcrumb_empty_click_and_double_click_open_the_path_bar(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let storage = Local::new();
    let base = Location::new_local(dir.path());
    let child = base.join("alpha");
    storage.create_dir(&child).unwrap();
    let mut root = root_at(&storage, &child, handles());
    root.state.focus = FocusId::Pane(PaneId(1));
    let last = root.breadcrumb_segments(PaneId(1)).len().saturating_sub(1);
    let (window, view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        window.click("breadcrumb-empty-1", cx);
        view.read_with(cx, |root, _| {
            assert!(root.path_bar.active);
            assert_eq!(root.path_bar.pane, Some(PaneId(1)));
        });
        window.press("escape", cx);
        view.read_with(cx, |root, _| assert!(!root.path_bar.active));
        window.render_frame(cx);
        window.render_frame(cx);
        let current_id = format!("breadcrumb-1-{last}");
        window.double_click(current_id, cx);
        view.read_with(cx, |root, _| {
            assert!(root.path_bar.active);
            assert_eq!(root.path_bar.pane, Some(PaneId(1)));
        });
    })
    .unwrap();
}

#[gpui_kit::test]
fn breadcrumb_enter_expands_tilde_and_tab_completes_the_path(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let storage = Local::new();
    let base = Location::new_local(dir.path());
    storage.write(&base.join("root.txt"), b"").unwrap();
    let home = dir.path().join("home");
    let docs = home.join("docs");
    storage.create_dir(&Location::new_local(&home)).unwrap();
    storage.create_dir(&Location::new_local(&docs)).unwrap();
    let mut window_handles = handles();
    window_handles.home = home.clone();
    let root = root_at(&storage, &base, window_handles);
    cx.update(crate::root::install_key_bindings);
    let (window, view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        for _ in 0..2 {
            window.render_frame(cx);
        }
        window.press("ctrl-k", cx);
        window.press("enter", cx);
        view.read_with(cx, |root, _| {
            assert!(root.path_bar.active);
            assert_eq!(root.path_bar.pane, Some(PaneId(1)));
        });
        window.input("~/d", cx);
        view.read_with(cx, |root, _| {
            assert_eq!(root.path_bar.text, "~/d");
        });
        window.press("tab", cx);
        let start = Instant::now();
        let completed = loop {
            window.render_frame(cx);
            let done = view.update(cx, |root, _| {
                root.poll_path_completion();
                root.path_bar.text == "~/docs" && !root.path_bar.completion_pending
            });
            if done {
                break true;
            }
            if start.elapsed() > Duration::from_secs(2) {
                break false;
            }
            std::thread::sleep(Duration::from_millis(10));
        };
        assert!(completed, "the completion worker answers");
        window.press("enter", cx);
        view.read_with(cx, |root, _| {
            assert!(!root.path_bar.active);
            let pane = focus_pane(&root.state).expect("the pane");
            assert_eq!(pane.at, Location::new_local(&docs));
        });
    })
    .unwrap();
}

#[gpui_kit::test]
fn breadcrumb_relative_path_navigates(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let storage = Local::new();
    let base = Location::new_local(dir.path());
    let child = base.join("alpha");
    storage.create_dir(&child).unwrap();
    let mut root = root_at(&storage, &base, handles());
    root.state.focus = FocusId::Pane(PaneId(1));
    let (window, view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        window.press("ctrl-k", cx);
        window.press("enter", cx);
        window.input("alpha", cx);
        window.press("enter", cx);
        view.read_with(cx, |root, _| {
            let pane = focus_pane(&root.state).expect("the pane");
            assert_eq!(pane.at, child);
        });
    })
    .unwrap();
}

fn open_breadcrumb_path_bar(dir: &tempfile::TempDir) -> (Local, Location, Root) {
    let storage = Local::new();
    let base = Location::new_local(dir.path());
    let mut root = root_at(&storage, &base, handles());
    root.state.focus = FocusId::Pane(PaneId(1));
    assert!(root.on_key("k", true, false, false));
    assert_eq!(root.state.focus, FocusId::Breadcrumb(PaneId(1)));
    assert!(root.on_key("Enter", false, false, false));
    assert!(root.path_bar.active);
    (storage, base, root)
}

#[test]
fn breadcrumb_reports_a_missing_path_and_keeps_the_bar() {
    let dir = tempfile::tempdir().unwrap();
    let (_storage, base, mut root) = open_breadcrumb_path_bar(&dir);
    for ch in "missing".chars() {
        assert!(root.on_key(&ch.to_string(), false, false, false));
    }
    assert!(root.on_key("Enter", false, false, false));
    assert!(root.path_bar.active);
    let notices = root.notifier.snapshot();
    assert_eq!(notices.len(), 1);
    assert_eq!(notices[0].kind, NoticeKind::Error);
    assert_eq!(focus_pane(&root.state).expect("the pane").at, base);
}

#[test]
fn ctrl_j_from_an_edited_breadcrumb_cancels_the_path_bar() {
    let dir = tempfile::tempdir().unwrap();
    let (_storage, _base, mut root) = open_breadcrumb_path_bar(&dir);
    assert!(root.on_key("j", true, false, false));
    assert_eq!(root.state.focus, FocusId::Pane(PaneId(1)));
    assert!(!root.path_bar.active, "Ctrl+j cancels path editing");
    assert!(root.on_key(".", false, false, false));
    assert!(!root.path_bar.active);
    assert!(
        root.state
            .active_tab()
            .and_then(Tab::focused)
            .unwrap()
            .show_hidden
    );
}

#[test]
fn frecency_overlay_opens_from_the_palette_filters_and_jumps() {
    let dir = tempfile::tempdir().unwrap();
    let storage = Local::new();
    let base = Location::new_local(dir.path());
    let one = base.join("one");
    let two = base.join("two");
    storage.create_dir(&one).unwrap();
    storage.create_dir(&two).unwrap();
    let recorder = Arc::new(FrecencyRecorder::default());
    let mut window_handles = handles();
    window_handles.persist = recorder.clone();
    let now = epoch_now();
    window_handles.frecency_rows = vec![
        row(&two.path, 3.0, now - 3600),
        row(&one.path, 2.0, now - 7200),
    ];
    let mut root = root_at(&storage, &base, window_handles);
    root.state.focus = FocusId::Pane(PaneId(1));
    root.state.palette_open = true;
    root.state.palette_query = ":nav:frecency".to_string();
    root.refresh_overlays();
    assert!(root.on_key("Enter", false, false, false));
    assert_eq!(root.overlay, Overlay::Frecency);
    assert_eq!(root.frecency.rows.len(), 2);
    for ch in "two".chars() {
        assert!(root.on_key(&ch.to_string(), false, false, false));
    }
    assert_eq!(root.frecency.rows.len(), 1);
    assert_eq!(root.frecency.rows[0].path, two.path);
    assert!(root.on_key("Enter", false, false, false));
    assert_eq!(root.overlay, Overlay::None);
    assert_eq!(focus_pane(&root.state).expect("the pane").at, two);
    let saves = recorder.saves();
    assert_eq!(saves.len(), 1, "the jump saves one frecency list");
    let saved = saves[0]
        .iter()
        .find(|row| row.path == two.path)
        .expect("the visited path");
    assert!(saved.score > 3.0);
    assert!(saved.last_visit >= now - 3600);
}

#[gpui_kit::test]
fn frecency_overlay_row_click_and_context_menu_work(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let storage = Local::new();
    let base = Location::new_local(dir.path());
    let one = base.join("one");
    let two = base.join("two");
    storage.create_dir(&one).unwrap();
    storage.create_dir(&two).unwrap();
    let recorder = Arc::new(FrecencyRecorder::default());
    let mut window_handles = handles();
    window_handles.persist = recorder.clone();
    let now = epoch_now();
    window_handles.frecency_rows =
        vec![row(&two.path, 5.0, now - 10), row(&one.path, 4.0, now - 20)];
    let mut root = root_at(&storage, &base, window_handles);
    root.state.focus = FocusId::Pane(PaneId(1));
    root.open_frecency();
    let clipboard = Arc::new(CopyClipboard {
        copied: Mutex::new(None),
    });
    root.clipboard = clipboard.clone();
    let (window, view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        window.hover(("frecency-row", 0usize), cx);
        view.read_with(cx, |root, _| assert_eq!(root.frecency.hover, Some(0)));
        window.right_click(("frecency-row", 1usize), cx);
        view.read_with(cx, |root, _| {
            let menu = root.nav_menu.as_ref().expect("the row menu");
            let labels: Vec<&str> = menu.actions().iter().map(|action| action.label()).collect();
            assert_eq!(labels, vec!["Open", "Open in new tab", "Copy path"]);
        });
        window.hover(("nav-menu-row", 2usize), cx);
        view.read_with(cx, |root, _| {
            let menu = root.nav_menu.as_ref().expect("the row menu");
            assert_eq!(menu.hover, Some(2));
        });
        window.click(("nav-menu-row", 2usize), cx);
        view.read_with(cx, |root, _| assert!(root.nav_menu.is_none()));
        assert_eq!(lock_value(&clipboard.copied).clone(), Some(one.to_string()));
        window.click(("frecency-row", 0usize), cx);
        view.read_with(cx, |root, _| {
            assert_eq!(root.overlay, Overlay::None);
            let pane = focus_pane(&root.state).expect("the pane");
            assert_eq!(pane.at, two);
        });
        assert_eq!(recorder.saves().len(), 1);
    })
    .unwrap();
}

#[gpui_kit::test]
fn sidebar_gutter_drags_clamps_and_double_click_resets(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let storage = Local::new();
    let base = Location::new_local(dir.path());
    storage.write(&base.join("a.txt"), b"").unwrap();
    let mut window_handles = handles();
    window_handles.sidebar_share = 0.18;
    let root = root_at(&storage, &base, window_handles);
    let (window, view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        window.hover("sidebar-gutter", cx);
        view.read_with(cx, |root, _| {
            assert!(root.sidebar_gutter_hover);
            assert_eq!(
                root.resize_gutter_colour(ResizeTarget::Sidebar),
                token(&root.theme, "palette", "accent")
            );
        });
        let width = window.viewport_size().width.as_f32();
        let gutter = window.find("sidebar-gutter").bounds().center();
        window.pointer_down(gutter, MouseButton::Left, cx);
        window.pointer_move(
            point(px(width - 20.0), gutter.y),
            Some(MouseButton::Left),
            cx,
        );
        window.pointer_up(point(px(width - 20.0), gutter.y), MouseButton::Left, cx);
        view.read_with(cx, |root, _| {
            assert!(
                approx(root.sidebar_share, 0.45),
                "got {}",
                root.sidebar_share
            );
        });
        window.render_frame(cx);
        window.render_frame(cx);
        let gutter = window.find("sidebar-gutter").bounds().center();
        window.pointer_down(gutter, MouseButton::Left, cx);
        window.pointer_move(point(px(5.0), gutter.y), Some(MouseButton::Left), cx);
        window.pointer_up(point(px(5.0), gutter.y), MouseButton::Left, cx);
        view.read_with(cx, |root, _| {
            assert!(
                approx(root.sidebar_share, 0.10),
                "got {}",
                root.sidebar_share
            );
        });
        window.render_frame(cx);
        window.render_frame(cx);
        window.double_click("sidebar-gutter", cx);
        view.read_with(cx, |root, _| {
            assert!(
                approx(root.sidebar_share, 0.18),
                "got {}",
                root.sidebar_share
            );
        });
    })
    .unwrap();
}

#[gpui_kit::test]
fn split_gutter_drags_clamps_and_double_click_resets(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let storage = Local::new();
    let first = Location::new_local(dir.path()).join("one");
    let second = Location::new_local(dir.path()).join("two");
    storage.create_dir(&first).unwrap();
    storage.create_dir(&second).unwrap();
    let root = split_root(&storage, &first, &second);
    let (window, view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        window.hover("split-gutter", cx);
        view.read_with(cx, |root, _| {
            assert!(root.split_gutter_hover);
            assert_eq!(
                root.resize_gutter_colour(ResizeTarget::Split(bower_core::Axis::Horizontal)),
                token(&root.theme, "palette", "accent")
            );
        });
        let width = window.viewport_size().width.as_f32();
        let gutter = window.find("split-gutter").bounds().center();
        window.pointer_down(gutter, MouseButton::Left, cx);
        window.pointer_move(
            point(px(width - 20.0), gutter.y),
            Some(MouseButton::Left),
            cx,
        );
        window.pointer_up(point(px(width - 20.0), gutter.y), MouseButton::Left, cx);
        view.read_with(cx, |root, _| {
            let ratio = split_plan(&root.state).expect("the split").1;
            assert!(approx(ratio, 0.85), "got {ratio}");
        });
        window.render_frame(cx);
        window.render_frame(cx);
        let gutter = window.find("split-gutter").bounds().center();
        window.pointer_down(gutter, MouseButton::Left, cx);
        window.pointer_move(point(px(5.0), gutter.y), Some(MouseButton::Left), cx);
        window.pointer_up(point(px(5.0), gutter.y), MouseButton::Left, cx);
        view.read_with(cx, |root, _| {
            let ratio = split_plan(&root.state).expect("the split").1;
            assert!(approx(ratio, 0.15), "got {ratio}");
        });
        window.render_frame(cx);
        window.render_frame(cx);
        window.double_click("split-gutter", cx);
        view.read_with(cx, |root, _| {
            let ratio = split_plan(&root.state).expect("the split").1;
            assert!(approx(ratio, 0.5), "got {ratio}");
        });
    })
    .unwrap();
}

#[test]
fn resize_gutters_clamp_on_both_split_axes() {
    let dir = tempfile::tempdir().unwrap();
    let storage = Local::new();
    let first = Location::new_local(dir.path()).join("one");
    let second = Location::new_local(dir.path()).join("two");
    storage.create_dir(&first).unwrap();
    storage.create_dir(&second).unwrap();
    let root = split_root(&storage, &first, &second);
    let mut root = root;
    assert!(root.begin_resize(
        ResizeTarget::Split(bower_core::Axis::Horizontal),
        (500.0, 300.0),
        (1000.0, 600.0)
    ));
    assert!(root.resize_move((2000.0, 300.0)));
    assert!(approx(split_plan(&root.state).unwrap().1, 0.85));
    assert!(root.resize_move((-2000.0, 300.0)));
    assert!(approx(split_plan(&root.state).unwrap().1, 0.15));
    assert!(root.resize_release());

    let dir2 = tempfile::tempdir().unwrap();
    let storage2 = Local::new();
    let first2 = Location::new_local(dir2.path()).join("one");
    let second2 = Location::new_local(dir2.path()).join("two");
    storage2.create_dir(&first2).unwrap();
    storage2.create_dir(&second2).unwrap();
    let first_listing = storage2.read_dir(&first2).unwrap();
    let second_listing = storage2.read_dir(&second2).unwrap();
    let mut tab = Tab::new(TabId(1), Pane::new(PaneId(1), first_listing));
    let second_id = tab.split(bower_core::Axis::Vertical, 0.5).unwrap();
    if let Some(pane) = tab.panes.get_mut(&second_id) {
        *pane = Pane::new(second_id, second_listing);
    }
    let mut root = Root::new(AppState::new(tab), Theme::default(), handles());
    assert!(root.begin_resize(
        ResizeTarget::Split(bower_core::Axis::Vertical),
        (400.0, 300.0),
        (800.0, 600.0)
    ));
    assert!(root.resize_move((400.0, 1200.0)));
    assert!(approx(split_plan(&root.state).unwrap().1, 0.85));
    assert!(root.resize_move((400.0, -1200.0)));
    assert!(approx(split_plan(&root.state).unwrap().1, 0.15));
}

#[test]
fn frecency_rows_load_from_the_handle_at_boot() {
    let dir = tempfile::tempdir().unwrap();
    let storage = Local::new();
    let base = Location::new_local(dir.path());
    let one = base.join("one");
    storage.create_dir(&one).unwrap();
    let now = epoch_now();
    let mut window_handles = handles();
    window_handles.frecency_rows = vec![row(&one.path, 7.0, now)];
    let mut root = root_at(&storage, &base, window_handles);
    assert_eq!(root.frecency.store.len(), 1);
    root.open_frecency();
    assert_eq!(root.frecency.rows.len(), 1);
    assert_eq!(root.frecency.rows[0].path, one.path);
}
