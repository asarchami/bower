use super::overlays::live_window;
use super::*;

use crate::colour::token;
use crate::drag_ui::{DragMods, SPRING_LOAD_DELAY};
use crate::gpui_prelude::test::{TestEventExt, TestWindowExt};
use crate::gpui_prelude::{
    App, AppContext, Bounds, ExternalDragPayload, ExternalPaths, FileDragPaths, FileDropEvent,
    InputEvent, Modifiers, MouseButton, Pixels, Point, TestAppContext, Window, WindowBounds,
    WindowOptions, point, px,
};
use crate::pane::{DropLook, PaneDrag};
use bower_core::{CmdCtx, Command, CommandId, Group, Outcome, PlaceKind, Registry, TaskView};

fn no_mods() -> DragMods {
    DragMods {
        shift: false,
        ctrl: false,
    }
}

fn mods(shift: bool, ctrl: bool) -> DragMods {
    DragMods { shift, ctrl }
}

fn row_index(root: &Root, pane: PaneId, name: &str) -> usize {
    root.state
        .active_tab()
        .and_then(|tab| tab.panes.get(&pane))
        .and_then(|pane| {
            pane.listing
                .entries
                .iter()
                .position(|entry| entry.name_lossy() == name)
        })
        .unwrap_or_else(|| panic!("the row {name} is present"))
}

fn pane_at(root: &Root, pane: PaneId) -> Location {
    root.state
        .active_tab()
        .and_then(|tab| tab.panes.get(&pane))
        .map(|pane| pane.at.clone())
        .expect("the pane is present")
}

fn wait_first_task(root: &Root) -> TaskView {
    let view = root.tasks.snapshot().into_iter().next().expect("one task");
    root.tasks
        .wait(view.id, Duration::from_secs(2))
        .expect("the task ends")
}

fn single_file_root(dir: &tempfile::TempDir) -> Root {
    let storage = Local::new();
    let at = Location::new_local(dir.path());
    storage.write(&at.join("a.txt"), b"a").unwrap();
    let listing = storage.read_dir(&at).unwrap();
    let state = AppState::new(Tab::new(TabId(1), Pane::new(PaneId(1), listing)));
    Root::new(state, Theme::default(), handles())
}

fn two_pane_root(src: &tempfile::TempDir, dst: &tempfile::TempDir) -> Root {
    let storage = Local::new();
    let src_at = Location::new_local(src.path());
    let dst_at = Location::new_local(dst.path());
    storage.write(&src_at.join("a.txt"), b"a").unwrap();
    let src_listing = storage.read_dir(&src_at).unwrap();
    let dst_listing = storage.read_dir(&dst_at).unwrap();
    let mut tab = Tab::new(TabId(1), Pane::new(PaneId(1), src_listing));
    let side = tab.split(Axis::Horizontal, 0.5).unwrap();
    if let Some(pane) = tab.panes.get_mut(&side) {
        *pane = Pane::new(side, dst_listing);
    }
    let state = AppState::new(tab);
    Root::new(state, Theme::default(), handles())
}

fn sidebar_root(src: &tempfile::TempDir, place: &Location) -> Root {
    let storage = Local::new();
    let src_at = Location::new_local(src.path());
    storage.write(&src_at.join("a.txt"), b"a").unwrap();
    let listing = storage.read_dir(&src_at).unwrap();
    let mut state = AppState::new(Tab::new(TabId(1), Pane::new(PaneId(1), listing)));
    state.sidebar.places = vec![bower_core::Place {
        name: "Target".to_string(),
        icon: IconId::new("dir"),
        at: place.clone(),
        kind: bower_core::PlaceKind::Favorite,
    }];
    Root::new(state, Theme::default(), handles())
}

fn two_tab_root(src: &tempfile::TempDir, dst: &tempfile::TempDir) -> Root {
    let storage = Local::new();
    let src_at = Location::new_local(src.path());
    let dst_at = Location::new_local(dst.path());
    storage.write(&src_at.join("a.txt"), b"a").unwrap();
    let src_listing = storage.read_dir(&src_at).unwrap();
    let dst_listing = storage.read_dir(&dst_at).unwrap();
    let first = Tab::new(TabId(1), Pane::new(PaneId(1), src_listing));
    let second = Tab::new(TabId(2), Pane::new(PaneId(2), dst_listing));
    let mut state = AppState::new(first);
    state.tabs.push(second);
    Root::new(state, Theme::default(), handles())
}

#[test]
fn a_short_move_holds_the_drag_and_a_long_move_starts_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut root = single_file_root(&dir);
    let index = row_index(&root, PaneId(1), "a.txt");
    assert!(root.begin_pane_drag(PaneId(1), index, (10.0, 10.0), no_mods()));
    let start = Instant::now();
    assert!(!root.drag_move((12.0, 12.0), no_mods(), start));
    assert!(!root.drag.as_ref().unwrap().session.started());
    assert!(!root.take_drag_suppress_click());
    assert!(!root.drag_release((12.0, 12.0), no_mods()));
    assert!(root.drag.is_none());
    assert!(root.tasks.snapshot().is_empty());

    assert!(root.begin_pane_drag(PaneId(1), index, (10.0, 10.0), no_mods()));
    assert!(root.drag_move((20.0, 20.0), no_mods(), start));
    assert!(root.drag.as_ref().unwrap().session.started());
    assert!(root.take_drag_suppress_click());
}

#[test]
fn a_started_drag_exposes_a_translucent_ghost_label() {
    let dir = tempfile::tempdir().unwrap();
    let mut root = single_file_root(&dir);
    let index = row_index(&root, PaneId(1), "a.txt");
    assert!(root.begin_pane_drag(PaneId(1), index, (10.0, 10.0), no_mods()));
    assert_eq!(root.drag_ghost_text(), None);
    let start = Instant::now();
    assert!(root.drag_move((20.0, 20.0), no_mods(), start));
    assert_eq!(root.drag_ghost_text().as_deref(), Some("a.txt"));
}

#[test]
fn a_marked_row_takes_the_mark_set_and_an_unmarked_row_takes_one_row() {
    let dir = tempfile::tempdir().unwrap();
    let storage = Local::new();
    let at = Location::new_local(dir.path());
    storage.write(&at.join("a.txt"), b"a").unwrap();
    storage.write(&at.join("b.txt"), b"b").unwrap();
    storage.write(&at.join("c.txt"), b"c").unwrap();
    let listing = storage.read_dir(&at).unwrap();
    let state = AppState::new(Tab::new(TabId(1), Pane::new(PaneId(1), listing)));
    let mut root = Root::new(state, Theme::default(), handles());
    let a = at.join("a.txt");
    let b = at.join("b.txt");
    root.state.marks.insert(a.clone());
    root.state.marks.insert(b.clone());
    let b_index = row_index(&root, PaneId(1), "b.txt");
    assert!(root.begin_pane_drag(PaneId(1), b_index, (10.0, 10.0), no_mods()));
    assert_eq!(root.drag.as_ref().unwrap().session.entries, vec![a, b]);
    let c_index = row_index(&root, PaneId(1), "c.txt");
    assert!(root.begin_pane_drag(PaneId(1), c_index, (10.0, 10.0), no_mods()));
    assert_eq!(
        root.drag.as_ref().unwrap().session.entries,
        vec![at.join("c.txt")]
    );
}

#[test]
fn a_directory_hover_opens_after_six_hundred_ms_and_nests_with_the_original() {
    let dir = tempfile::tempdir().unwrap();
    let storage = Local::new();
    let base = Location::new_local(dir.path());
    let sub = base.join("sub");
    let deep = sub.join("deep");
    storage.create_dir(&sub).unwrap();
    storage.create_dir(&deep).unwrap();
    storage.write(&base.join("top.txt"), b"top").unwrap();
    storage.write(&sub.join("mid.txt"), b"mid").unwrap();
    storage.write(&deep.join("inner.txt"), b"inner").unwrap();
    let listing = storage.read_dir(&base).unwrap();
    let state = AppState::new(Tab::new(TabId(1), Pane::new(PaneId(1), listing)));
    let mut root = Root::new(state, Theme::default(), handles());
    let top = row_index(&root, PaneId(1), "top.txt");
    let sub_row = row_index(&root, PaneId(1), "sub");
    assert!(root.begin_pane_drag(PaneId(1), top, (10.0, 10.0), no_mods()));
    let start = Instant::now();
    assert!(root.drag_pane_row(PaneId(1), sub_row, (30.0, 30.0), no_mods(), start));
    assert!(!root.tick_drag(start + Duration::from_millis(599)));
    assert_eq!(pane_at(&root, PaneId(1)), base);
    assert!(root.tick_drag(start + SPRING_LOAD_DELAY));
    assert_eq!(pane_at(&root, PaneId(1)), sub);
    assert!(root.drag.as_ref().unwrap().session.started());
    assert_eq!(root.drag.as_ref().unwrap().original, base);

    let next = start + SPRING_LOAD_DELAY + Duration::from_millis(50);
    let deep_row = row_index(&root, PaneId(1), "deep");
    assert!(root.drag_pane_row(PaneId(1), deep_row, (40.0, 40.0), no_mods(), next));
    assert!(!root.tick_drag(next + Duration::from_millis(599)));
    assert_eq!(pane_at(&root, PaneId(1)), sub);
    assert!(root.tick_drag(next + SPRING_LOAD_DELAY));
    assert_eq!(pane_at(&root, PaneId(1)), deep);
    assert_eq!(root.drag.as_ref().unwrap().original, base);
    assert!(root.drag.is_some());
}

#[test]
fn a_move_off_the_directory_clears_the_spring_timer() {
    let dir = tempfile::tempdir().unwrap();
    let storage = Local::new();
    let base = Location::new_local(dir.path());
    let sub = base.join("sub");
    storage.create_dir(&sub).unwrap();
    storage.write(&base.join("top.txt"), b"top").unwrap();
    let listing = storage.read_dir(&base).unwrap();
    let state = AppState::new(Tab::new(TabId(1), Pane::new(PaneId(1), listing)));
    let mut root = Root::new(state, Theme::default(), handles());
    let top = row_index(&root, PaneId(1), "top.txt");
    let sub_row = row_index(&root, PaneId(1), "sub");
    assert!(root.begin_pane_drag(PaneId(1), top, (10.0, 10.0), no_mods()));
    let start = Instant::now();
    assert!(root.drag_pane_row(PaneId(1), sub_row, (30.0, 30.0), no_mods(), start));
    assert!(root.drag.as_ref().unwrap().hover.is_some());
    root.drag_move((0.0, 0.0), no_mods(), start + Duration::from_millis(300));
    assert_eq!(root.drag.as_ref().unwrap().hover, None);
    assert_eq!(root.drag.as_ref().unwrap().hovered_at, None);
    assert!(!root.tick_drag(start + Duration::from_millis(1000)));
    assert_eq!(pane_at(&root, PaneId(1)), base);

    let again = start + Duration::from_millis(1000);
    assert!(root.drag_pane_row(PaneId(1), sub_row, (30.0, 30.0), no_mods(), again));
    assert!(!root.tick_drag(again + Duration::from_millis(599)));
    assert!(root.tick_drag(again + SPRING_LOAD_DELAY));
    assert_eq!(pane_at(&root, PaneId(1)), sub);
}

#[test]
fn esc_cancels_the_drag_and_restores_the_original_directory_through_storage() {
    let dir = tempfile::tempdir().unwrap();
    let storage = Local::new();
    let base = Location::new_local(dir.path());
    let sub = base.join("sub");
    let deep = sub.join("deep");
    storage.create_dir(&sub).unwrap();
    storage.create_dir(&deep).unwrap();
    storage.write(&base.join("top.txt"), b"top").unwrap();
    storage.write(&deep.join("inner.txt"), b"inner").unwrap();
    let listing = storage.read_dir(&base).unwrap();
    let state = AppState::new(Tab::new(TabId(1), Pane::new(PaneId(1), listing)));
    let mut root = Root::new(state, Theme::default(), handles());
    let top = row_index(&root, PaneId(1), "top.txt");
    let sub_row = row_index(&root, PaneId(1), "sub");
    assert!(root.begin_pane_drag(PaneId(1), top, (10.0, 10.0), no_mods()));
    let start = Instant::now();
    assert!(root.drag_pane_row(PaneId(1), sub_row, (30.0, 30.0), no_mods(), start));
    assert!(root.tick_drag(start + SPRING_LOAD_DELAY));
    assert_eq!(pane_at(&root, PaneId(1)), sub);
    assert!(root.drag.is_some());
    assert!(root.on_key("Esc", false, false, false));
    assert!(root.drag.is_none());
    assert_eq!(root.drag_look(), None);
    assert_eq!(pane_at(&root, PaneId(1)), base);
    assert!(root.tasks.snapshot().is_empty());
    assert!(root.notifier.is_empty());
    assert!(boot_rows(&root.state).iter().any(|row| row == "sub"));
}

#[test]
fn esc_with_no_drag_keeps_the_clear_marks_key_path() {
    let dir = tempfile::tempdir().unwrap();
    let mut root = single_file_root(&dir);
    let at = Location::new_local(dir.path()).join("a.txt");
    root.state.marks.insert(at);
    assert!(root.on_key("Esc", false, false, false));
    assert!(root.drag.is_none());
    assert!(root.state.marks.is_empty());
}

#[test]
fn a_release_in_a_spring_loaded_directory_keeps_the_pane_there_and_drops() {
    let src = tempfile::tempdir().unwrap();
    let dst = tempfile::tempdir().unwrap();
    let storage = Local::new();
    let dst_at = Location::new_local(dst.path());
    let sub = dst_at.join("sub");
    storage.create_dir(&sub).unwrap();
    let mut root = two_pane_root(&src, &dst);
    let a = row_index(&root, PaneId(1), "a.txt");
    let sub_row = row_index(&root, PaneId(2), "sub");
    assert!(root.begin_pane_drag(PaneId(1), a, (10.0, 10.0), no_mods()));
    let start = Instant::now();
    assert!(root.drag_pane_row(PaneId(2), sub_row, (30.0, 30.0), no_mods(), start));
    assert_eq!(
        root.pane_row_highlight(),
        Some((PaneId(2), sub_row, DropLook::Accept))
    );
    assert!(root.tick_drag(start + SPRING_LOAD_DELAY));
    assert_eq!(pane_at(&root, PaneId(2)), sub);
    assert!(root.drag_release((30.0, 30.0), no_mods()));
    assert_eq!(pane_at(&root, PaneId(2)), sub, "the pane stays there");
    assert_eq!(root.tasks.snapshot()[0].kind, bower_core::PlanKind::Copy);
    let view = wait_first_task(&root);
    assert_eq!(view.state, TaskState::Done);
    assert!(root.storage.stat(&sub.join("a.txt")).is_ok());
}

#[test]
fn shift_drop_gives_a_move_plan_and_moves_the_file() {
    let src = tempfile::tempdir().unwrap();
    let dst = tempfile::tempdir().unwrap();
    let mut root = two_pane_root(&src, &dst);
    let a = row_index(&root, PaneId(1), "a.txt");
    let src_at = Location::new_local(src.path());
    let dst_at = Location::new_local(dst.path());
    let shift = mods(true, false);
    assert!(root.begin_pane_drag(PaneId(1), a, (10.0, 10.0), shift));
    let start = Instant::now();
    assert!(root.drag_pane_body(PaneId(2), (30.0, 30.0), shift, start));
    assert_eq!(root.drag_look(), Some(DropLook::Accept));
    assert_eq!(
        root.drag_colour(DropLook::Accept),
        token(&root.theme, "row", "marked_bg")
    );
    assert_eq!(
        root.pane_body_colour(PaneId(2)),
        Some(root.drag_colour(DropLook::Accept))
    );
    assert!(root.drag_release((30.0, 30.0), shift));
    assert_eq!(root.tasks.snapshot()[0].kind, bower_core::PlanKind::Move);
    assert_eq!(wait_first_task(&root).state, TaskState::Done);
    assert!(root.storage.stat(&src_at.join("a.txt")).is_err());
    assert!(root.storage.stat(&dst_at.join("a.txt")).is_ok());
}

#[test]
fn ctrl_wins_over_shift_and_gives_a_copy_plan() {
    let src = tempfile::tempdir().unwrap();
    let dst = tempfile::tempdir().unwrap();
    let mut root = two_pane_root(&src, &dst);
    let a = row_index(&root, PaneId(1), "a.txt");
    let src_at = Location::new_local(src.path());
    let dst_at = Location::new_local(dst.path());
    let both = mods(true, true);
    assert!(root.begin_pane_drag(PaneId(1), a, (10.0, 10.0), both));
    let start = Instant::now();
    assert!(root.drag_pane_body(PaneId(2), (30.0, 30.0), both, start));
    assert_eq!(
        root.drag.as_ref().unwrap().session.action,
        bower_core::DragAction::Copy
    );
    assert!(!root.drag_answer.as_ref().unwrap().duplicate);
    assert!(root.drag_release((30.0, 30.0), both));
    assert_eq!(root.tasks.snapshot()[0].kind, bower_core::PlanKind::Copy);
    assert_eq!(wait_first_task(&root).state, TaskState::Done);
    assert!(root.storage.stat(&src_at.join("a.txt")).is_ok());
    assert!(root.storage.stat(&dst_at.join("a.txt")).is_ok());
}

#[test]
fn ctrl_drop_on_the_source_directory_makes_a_keep_both_duplicate() {
    let dir = tempfile::tempdir().unwrap();
    let mut root = single_file_root(&dir);
    let at = Location::new_local(dir.path());
    let a = row_index(&root, PaneId(1), "a.txt");
    let ctrl = mods(false, true);
    assert!(root.begin_pane_drag(PaneId(1), a, (10.0, 10.0), ctrl));
    let start = Instant::now();
    assert!(root.drag_pane_body(PaneId(1), (30.0, 30.0), ctrl, start));
    assert_eq!(root.drag_look(), Some(DropLook::Duplicate));
    assert_eq!(
        root.drag_colour(DropLook::Duplicate),
        token(&root.theme, "palette", "accent")
    );
    assert!(root.drag_answer.as_ref().unwrap().duplicate);
    assert!(root.drag_release((30.0, 30.0), ctrl));
    assert_eq!(root.tasks.snapshot()[0].kind, bower_core::PlanKind::Copy);
    assert_eq!(wait_first_task(&root).state, TaskState::Done);
    assert!(root.storage.stat(&at.join("a.txt")).is_ok());
    assert!(root.storage.stat(&at.join("a (1).txt")).is_ok());
    assert!(root.state.marks.is_empty());
}

#[test]
fn a_plain_drop_on_the_source_directory_rejects_with_no_plan() {
    let dir = tempfile::tempdir().unwrap();
    let mut root = single_file_root(&dir);
    let at = Location::new_local(dir.path());
    let a = row_index(&root, PaneId(1), "a.txt");
    assert!(root.begin_pane_drag(PaneId(1), a, (10.0, 10.0), no_mods()));
    let start = Instant::now();
    assert!(root.drag_pane_body(PaneId(1), (30.0, 30.0), no_mods(), start));
    assert_eq!(root.drag_look(), Some(DropLook::Reject));
    assert_eq!(
        root.drag_colour(DropLook::Reject),
        token(&root.theme, "palette", "rejected")
    );
    assert!(!root.drag_release((30.0, 30.0), no_mods()));
    assert!(root.tasks.snapshot().is_empty());
    assert!(root.storage.stat(&at.join("a.txt")).is_ok());
    assert!(root.storage.stat(&at.join("a (1).txt")).is_err());
}

#[test]
fn a_sidebar_place_takes_a_drop_with_its_highlight() {
    let src = tempfile::tempdir().unwrap();
    let dst = tempfile::tempdir().unwrap();
    let storage = Local::new();
    let sub = Location::new_local(dst.path()).join("sub");
    storage.create_dir(&sub).unwrap();
    let mut root = sidebar_root(&src, &sub);
    let a = row_index(&root, PaneId(1), "a.txt");
    assert!(root.begin_pane_drag(PaneId(1), a, (10.0, 10.0), no_mods()));
    let start = Instant::now();
    assert!(root.drag_sidebar_row(0, (30.0, 30.0), no_mods(), start));
    assert_eq!(root.drag_look(), Some(DropLook::Accept));
    assert_eq!(root.sidebar.highlight, Some(0));
    assert_eq!(
        root.sidebar_drop_mark(),
        Some((0, root.drag_colour(DropLook::Accept)))
    );
    assert!(root.drag_release((30.0, 30.0), no_mods()));
    assert_eq!(root.tasks.snapshot()[0].kind, bower_core::PlanKind::Copy);
    assert_eq!(wait_first_task(&root).state, TaskState::Done);
    assert!(root.storage.stat(&sub.join("a.txt")).is_ok());
}

#[test]
fn a_sidebar_folder_hover_spring_loads_and_a_release_stays_there() {
    let src = tempfile::tempdir().unwrap();
    let dst = tempfile::tempdir().unwrap();
    let storage = Local::new();
    let sub = Location::new_local(dst.path()).join("sub");
    storage.create_dir(&sub).unwrap();
    let mut root = sidebar_root(&src, &sub);
    let a = row_index(&root, PaneId(1), "a.txt");
    let src_at = Location::new_local(src.path());
    assert!(root.begin_pane_drag(PaneId(1), a, (10.0, 10.0), no_mods()));
    let start = Instant::now();
    assert!(root.drag_sidebar_row(0, (30.0, 30.0), no_mods(), start));
    assert!(!root.tick_drag(start + Duration::from_millis(599)));
    assert_eq!(pane_at(&root, PaneId(1)), src_at);
    assert!(root.tick_drag(start + SPRING_LOAD_DELAY));
    assert_eq!(pane_at(&root, PaneId(1)), sub);
    assert_eq!(root.drag.as_ref().unwrap().original, src_at);
    assert!(root.drag.is_some());
    assert!(root.drag_release((30.0, 30.0), no_mods()));
    assert_eq!(pane_at(&root, PaneId(1)), sub, "the pane stays there");
    assert_eq!(root.tasks.snapshot()[0].kind, bower_core::PlanKind::Copy);
    assert_eq!(wait_first_task(&root).state, TaskState::Done);
    assert!(root.storage.stat(&sub.join("a.txt")).is_ok());
}

#[test]
fn a_favorites_heading_takes_a_file_drop_and_adds_a_file_favorite() {
    let src = tempfile::tempdir().unwrap();
    let dst = tempfile::tempdir().unwrap();
    let storage = Local::new();
    let src_at = Location::new_local(src.path());
    let dst_at = Location::new_local(dst.path());
    storage.write(&src_at.join("a.txt"), b"a").unwrap();
    let listing = storage.read_dir(&src_at).unwrap();
    let mut state = AppState::new(Tab::new(TabId(1), Pane::new(PaneId(1), listing)));
    state.sidebar.places = vec![bower_core::Place {
        name: "Target".to_string(),
        icon: IconId::new("dir"),
        at: dst_at,
        kind: bower_core::PlaceKind::Favorite,
    }];
    let mut root = Root::new(state, Theme::default(), handles());
    let a = row_index(&root, PaneId(1), "a.txt");
    assert!(root.begin_pane_drag(PaneId(1), a, (10.0, 10.0), no_mods()));
    let start = Instant::now();
    assert!(root.drag_sidebar_heading(0, (30.0, 30.0), no_mods(), start));
    assert_eq!(root.drag_look(), Some(DropLook::Accept));
    assert_eq!(root.sidebar.heading_highlight, Some(0));
    assert_eq!(root.sidebar_drop_mark(), None);
    assert_eq!(
        root.sidebar_heading_drop_mark(),
        Some((0, root.drag_colour(DropLook::Accept)))
    );
    assert!(root.drag_release((30.0, 30.0), no_mods()));
    assert_eq!(
        bower_core::sidebar::favorite_file_rows(&root.state.sidebar),
        vec![("a.txt".to_string(), src_at.join("a.txt").to_string())]
    );
    assert_eq!(
        bower_core::sidebar::favorite_rows(&root.state.sidebar),
        vec![(
            "Target".to_string(),
            Location::new_local(dst.path()).to_string()
        )]
    );
    assert!(root.tasks.snapshot().is_empty());
}

#[test]
fn a_favorites_heading_adds_a_directory_before_file_favorites() {
    let src = tempfile::tempdir().unwrap();
    let storage = Local::new();
    let src_at = Location::new_local(src.path());
    storage.create_dir(&src_at.join("sub")).unwrap();
    let listing = storage.read_dir(&src_at).unwrap();
    let mut state = AppState::new(Tab::new(TabId(1), Pane::new(PaneId(1), listing)));
    state.sidebar.places = vec![bower_core::Place {
        name: "Work".to_string(),
        icon: IconId::new("dir"),
        at: Location::new_local("/work"),
        kind: bower_core::PlaceKind::Favorite,
    }];
    bower_core::sidebar::set_favorite_files(
        &mut state.sidebar,
        &[("notes.txt".to_string(), "/notes.txt".to_string())],
        std::path::Path::new("/home/ada"),
    );
    let mut root = Root::new(state, Theme::default(), handles());
    let sub = row_index(&root, PaneId(1), "sub");
    assert!(root.begin_pane_drag(PaneId(1), sub, (10.0, 10.0), no_mods()));
    let start = Instant::now();
    assert!(root.drag_sidebar_heading(0, (30.0, 30.0), no_mods(), start));
    assert!(root.drag_release((30.0, 30.0), no_mods()));
    assert_eq!(
        bower_core::sidebar::favorite_rows(&root.state.sidebar),
        vec![
            ("Work".to_string(), "/work".to_string()),
            ("sub".to_string(), src_at.join("sub").to_string()),
        ]
    );
    let kinds: Vec<bower_core::PlaceKind> = root
        .state
        .sidebar
        .places
        .iter()
        .map(|place| place.kind)
        .collect();
    let favorite = kinds
        .iter()
        .rposition(|kind| *kind == bower_core::PlaceKind::Favorite)
        .expect("the folder favorites exist");
    let file = kinds
        .iter()
        .position(|kind| *kind == bower_core::PlaceKind::FavoriteFile)
        .expect("the file favorite exists");
    assert!(
        favorite < file,
        "the dropped folder sits before file favorites"
    );
}

#[test]
fn a_drop_on_the_empty_favorites_heading_adds_a_file_favorite() {
    let src = tempfile::tempdir().unwrap();
    let mut root = single_file_root(&src);
    let a = row_index(&root, PaneId(1), "a.txt");
    assert!(root.begin_pane_drag(PaneId(1), a, (10.0, 10.0), no_mods()));
    let start = Instant::now();
    assert!(root.drag_sidebar_heading(0, (30.0, 30.0), no_mods(), start));
    assert_eq!(root.drag_look(), Some(DropLook::Accept));
    assert!(root.drag_release((30.0, 30.0), no_mods()));
    let rows = bower_core::sidebar::favorite_file_rows(&root.state.sidebar);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].0, "a.txt");
}

#[test]
fn a_file_favorite_row_and_more_row_take_favorite_drops() {
    let src = tempfile::tempdir().unwrap();
    let storage = Local::new();
    let src_at = Location::new_local(src.path());
    storage.write(&src_at.join("a.txt"), b"a").unwrap();
    storage.write(&src_at.join("b.txt"), b"b").unwrap();
    let listing = storage.read_dir(&src_at).unwrap();
    let mut state = AppState::new(Tab::new(TabId(1), Pane::new(PaneId(1), listing)));
    let files: Vec<(String, String)> = (0..6)
        .map(|index| (format!("f{index}.txt"), format!("/home/ada/f{index}.txt")))
        .collect();
    bower_core::sidebar::set_favorite_files(
        &mut state.sidebar,
        &files,
        std::path::Path::new("/home/ada"),
    );
    let more = state
        .sidebar
        .places
        .iter()
        .position(|place| place.kind == bower_core::PlaceKind::FavoriteFilesMore)
        .expect("the more row exists");
    let mut root = Root::new(state, Theme::default(), handles());
    let a = row_index(&root, PaneId(1), "a.txt");
    assert!(root.begin_pane_drag(PaneId(1), a, (10.0, 10.0), no_mods()));
    let start = Instant::now();
    assert!(root.drag_sidebar_row(0, (30.0, 30.0), no_mods(), start));
    assert_eq!(root.drag_look(), Some(DropLook::Accept));
    assert!(root.drag_release((30.0, 30.0), no_mods()));
    let b = row_index(&root, PaneId(1), "b.txt");
    assert!(root.begin_pane_drag(PaneId(1), b, (10.0, 10.0), no_mods()));
    let start = Instant::now();
    assert!(root.drag_sidebar_row(more, (30.0, 30.0), no_mods(), start));
    assert_eq!(root.drag_look(), Some(DropLook::Accept));
    assert!(root.drag_release((30.0, 30.0), no_mods()));
    assert!(
        root.tasks.snapshot().is_empty(),
        "a favorite drop submits no file task"
    );
    let rows = bower_core::sidebar::favorite_file_rows(&root.state.sidebar);
    let names: Vec<&str> = rows.iter().map(|(name, _)| name.as_str()).collect();
    assert!(names.contains(&"a.txt"));
    assert!(names.contains(&"b.txt"));
    assert_eq!(names.len(), 8);
    let folders = bower_core::sidebar::favorite_rows(&root.state.sidebar);
    assert!(folders.is_empty());
}

#[test]
fn a_duplicate_favorite_drop_adds_nothing() {
    let src = tempfile::tempdir().unwrap();
    let storage = Local::new();
    let src_at = Location::new_local(src.path());
    storage.write(&src_at.join("a.txt"), b"a").unwrap();
    let listing = storage.read_dir(&src_at).unwrap();
    let mut state = AppState::new(Tab::new(TabId(1), Pane::new(PaneId(1), listing)));
    let path = src_at.join("a.txt").to_string();
    bower_core::sidebar::set_favorite_files(
        &mut state.sidebar,
        &[("a.txt".to_string(), path)],
        std::path::Path::new("/home/ada"),
    );
    let mut root = Root::new(state, Theme::default(), handles());
    let a = row_index(&root, PaneId(1), "a.txt");
    assert!(root.begin_pane_drag(PaneId(1), a, (10.0, 10.0), no_mods()));
    let start = Instant::now();
    assert!(root.drag_sidebar_row(0, (30.0, 30.0), no_mods(), start));
    assert!(!root.drag_release((30.0, 30.0), no_mods()));
    assert_eq!(
        bower_core::sidebar::favorite_file_rows(&root.state.sidebar).len(),
        1
    );
    let notices = root.notifier.snapshot();
    assert_eq!(notices.len(), 1);
    assert!(notices[0].text.contains("already a favorite"));
}

#[test]
fn a_tab_chip_takes_the_drop_and_activates_the_tab_first() {
    let src = tempfile::tempdir().unwrap();
    let dst = tempfile::tempdir().unwrap();
    let dst_at = Location::new_local(dst.path());
    let mut root = two_tab_root(&src, &dst);
    let a = row_index(&root, PaneId(1), "a.txt");
    assert_eq!(root.state.active, 0);
    assert!(root.begin_pane_drag(PaneId(1), a, (10.0, 10.0), no_mods()));
    let start = Instant::now();
    assert!(root.drag_tab_chip(1, (30.0, 30.0), no_mods(), start));
    assert_eq!(root.drag_look(), Some(DropLook::Accept));
    assert_eq!(
        root.tab_chip_drop_mark(),
        Some((1, root.drag_colour(DropLook::Accept)))
    );
    assert!(root.drag_release((30.0, 30.0), no_mods()));
    assert_eq!(root.state.active, 1, "the tab activates before the drop");
    assert_eq!(root.tasks.snapshot()[0].kind, bower_core::PlanKind::Copy);
    assert_eq!(wait_first_task(&root).state, TaskState::Done);
    assert!(root.storage.stat(&dst_at.join("a.txt")).is_ok());
}

#[gpui_kit::test]
fn a_live_pane_drag_drops_on_the_other_pane_body(cx: &mut TestAppContext) {
    let src = tempfile::tempdir().unwrap();
    let dst = tempfile::tempdir().unwrap();
    let dst_at = Location::new_local(dst.path());
    let root = two_pane_root(&src, &dst);
    let a = row_index(&root, PaneId(1), "a.txt");
    let (window, view) = cx.update(|cx| {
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
    });
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        let row = window.find(("row", a)).bounds().center();
        let width = window.viewport_size().width.as_f32();
        let target = point(px(width * 0.8), row.y);
        window.drag(row, target, cx);
        let (drag, kind) = view.read_with(cx, |root, _| {
            let kind = root
                .tasks
                .snapshot()
                .into_iter()
                .next()
                .map(|view| view.kind);
            (root.drag.is_some(), kind)
        });
        assert!(!drag, "the release ends the drag");
        assert_eq!(kind, Some(bower_core::PlanKind::Copy));
        let id = view.read_with(cx, |root, _| root.tasks.snapshot()[0].id);
        let done = view.read_with(cx, |root, _| {
            root.tasks
                .wait(id, Duration::from_secs(2))
                .expect("the drag task ends")
                .state
        });
        assert_eq!(done, TaskState::Done);
        assert!(bower_fs::Local::new().stat(&dst_at.join("a.txt")).is_ok());
    })
    .unwrap();
}

macro_rules! expect_ok {
    ($result:expr) => {
        match $result {
            Ok(item) => item,
            Err(cause) => {
                assert!(false, "unexpected error: {cause:?}");
                return;
            }
        }
    };
}

macro_rules! dropped_source {
    () => {{
        let source = expect_ok!(tempfile::tempdir());
        let dropped = source.path().join("dropped.txt");
        expect_ok!(Local::new().write(&Location::new_local(&dropped), b"drop"));
        (source, dropped)
    }};
}

struct ExternalDrop {
    at: Point<Pixels>,
    paths: Vec<std::path::PathBuf>,
}

fn external_paths(paths: Vec<std::path::PathBuf>) -> ExternalPaths {
    ExternalPaths(paths.into_iter().collect())
}

fn dispatch_external_drop(window: &mut Window, drop: ExternalDrop, cx: &mut App) {
    window.dispatch_event(
        FileDropEvent::Entered {
            position: drop.at,
            paths: external_paths(drop.paths),
        }
        .to_platform_input(),
        cx,
    );
    window.render_frame(cx);
    window.dispatch_event(
        FileDropEvent::Submit { position: drop.at }.to_platform_input(),
        cx,
    );
    window.render_frame(cx);
}

fn nonlocal_root(at: Location) -> Root {
    let listing = Listing {
        at: at.clone(),
        entries: Arc::from(vec![Entry::file("a.txt")]),
        generation: 0,
        readable: true,
        truncated: false,
    };
    let state = AppState::new(Tab::new(TabId(1), Pane::new(PaneId(1), listing)));
    Root::new(state, Theme::default(), handles())
}

fn pane_center(window: &Window) -> Point<Pixels> {
    let size = window.viewport_size();
    point(
        px(size.width.as_f32() * 0.6),
        px(size.height.as_f32() * 0.5),
    )
}

fn dispatch_on_pane_center(window: &mut Window, path: std::path::PathBuf, cx: &mut App) {
    window.render_frame(cx);
    let at = pane_center(window);
    dispatch_external_drop(
        window,
        ExternalDrop {
            at,
            paths: vec![path],
        },
        cx,
    );
}

fn drop_on_tab_chip(window: &mut Window, paths: Vec<std::path::PathBuf>, cx: &mut App) {
    window.render_frame(cx);
    let chip = window.find(("tab-chip", 0usize)).bounds().center();
    dispatch_external_drop(window, ExternalDrop { at: chip, paths }, cx);
}

#[gpui_kit::test]
fn external_drag_in_on_a_local_pane_copies_the_dropped_file(cx: &mut TestAppContext) {
    let target = expect_ok!(tempfile::tempdir());
    let root = single_file_root(&target);
    let (_source, dropped) = dropped_source!();
    let (window, view) = live_window(root, cx);
    expect_ok!(cx.update_window(window, |_, window, cx| {
        dispatch_on_pane_center(window, dropped, cx);
        let task = view.read_with(cx, |root, _| {
            let tasks = root.tasks.snapshot();
            assert_eq!(tasks.len(), 1);
            assert_eq!(tasks[0].kind, bower_core::PlanKind::Copy);
            tasks[0].id
        });
        let done = view.read_with(cx, |root, _| {
            match root.tasks.wait(task, Duration::from_secs(2)) {
                Some(view) => view.state,
                None => TaskState::Failed("the wait fails".to_string()),
            }
        });
        assert_eq!(done, TaskState::Done);
        assert!(target.path().join("dropped.txt").is_file());
    }));
}

fn assert_external_drag_in_rejected(cx: &mut TestAppContext, at: Location, fragment: &str) {
    let root = nonlocal_root(at);
    let (_source, dropped) = dropped_source!();
    let (window, view) = live_window(root, cx);
    expect_ok!(cx.update_window(window, |_, window, cx| {
        dispatch_on_pane_center(window, dropped, cx);
        view.read_with(cx, |root, _| {
            assert!(root.tasks.snapshot().is_empty());
            let notices = root.notifier.snapshot();
            assert_eq!(notices.len(), 1);
            assert!(
                notices[0].text.contains(fragment),
                "unexpected notice: {}",
                notices[0].text
            );
        });
    }));
}

#[gpui_kit::test]
fn external_drag_in_on_an_archive_pane_is_rejected_with_a_notice(cx: &mut TestAppContext) {
    let archive = Location::from_parts(
        Scheme::Archive {
            container: std::path::PathBuf::from("/tmp/a.zip"),
        },
        std::path::PathBuf::from("/inner"),
    );
    assert_external_drag_in_rejected(cx, archive, "archive");
}

#[gpui_kit::test]
fn external_drag_in_on_an_ssh_pane_is_rejected_with_a_notice(cx: &mut TestAppContext) {
    let ssh = Location::from_parts(
        Scheme::Ssh {
            destination: "host".to_string(),
            session: bower_shared::UNBOUND,
        },
        std::path::PathBuf::from("/remote"),
    );
    assert_external_drag_in_rejected(cx, ssh, "ssh");
}

fn assert_file_parent_tab(root: &Root, dropped_file_dir: &tempfile::TempDir) {
    assert_eq!(root.state.tabs.len(), 3);
    let parent_at = Location::new_local(dropped_file_dir.path());
    let file_pane = root
        .state
        .tabs
        .iter()
        .find_map(|tab| tab.focused().filter(|pane| pane.at == parent_at).cloned());
    let Some(pane) = file_pane else {
        let parent_open = root.state.tabs.iter().any(|tab| {
            tab.focused()
                .is_some_and(|pane| pane.at == Location::new_local(dropped_file_dir.path()))
        });
        assert!(parent_open, "the file parent opens in a new tab");
        return;
    };
    assert_eq!(pane.listing.entries[pane.cursor].name_lossy(), "note.txt");
}

#[gpui_kit::test]
fn external_drag_in_on_the_tab_bar_opens_directories_and_file_parents(cx: &mut TestAppContext) {
    let start = expect_ok!(tempfile::tempdir());
    let root = single_file_root(&start);
    let dropped_dir = expect_ok!(tempfile::tempdir());
    let dir_at = Location::new_local(dropped_dir.path());
    expect_ok!(Local::new().write(&dir_at.join("inside.txt"), b"x"));
    let dropped_file_dir = expect_ok!(tempfile::tempdir());
    let dropped_file = dropped_file_dir.path().join("note.txt");
    expect_ok!(Local::new().write(&Location::new_local(&dropped_file), b"y"));
    let (window, view) = live_window(root, cx);
    expect_ok!(cx.update_window(window, |_, window, cx| {
        drop_on_tab_chip(window, vec![dropped_dir.path().to_path_buf()], cx);
        view.read_with(cx, |root, _| {
            assert_eq!(root.state.tabs.len(), 2);
            let dir_at = Location::new_local(dropped_dir.path());
            assert!(
                root.state
                    .tabs
                    .iter()
                    .any(|tab| tab.focused().is_some_and(|pane| pane.at == dir_at))
            );
        });

        window.render_frame(cx);
        let chip = window.find(("tab-chip", 0usize)).bounds();
        let size = window.viewport_size();
        let bar_at = point(px(size.width.as_f32() * 0.95), chip.center().y);
        dispatch_external_drop(
            window,
            ExternalDrop {
                at: bar_at,
                paths: vec![dropped_file],
            },
            cx,
        );
        view.read_with(cx, |root, _| {
            assert_file_parent_tab(root, &dropped_file_dir)
        });
    }));
}

#[gpui_kit::test]
fn external_drag_in_on_the_tab_bar_rejects_a_missing_path(cx: &mut TestAppContext) {
    let start = expect_ok!(tempfile::tempdir());
    let root = single_file_root(&start);
    let missing = start.path().join("missing.txt");
    let (window, view) = live_window(root, cx);
    expect_ok!(cx.update_window(window, |_, window, cx| {
        drop_on_tab_chip(window, vec![missing], cx);
        view.read_with(cx, |root, _| {
            assert_eq!(root.state.tabs.len(), 1);
            assert!(root.tasks.snapshot().is_empty());
            assert_eq!(root.notifier.snapshot().len(), 1);
        });
    }));
}

#[test]
fn external_drag_out_exports_marked_rows_and_clears_the_drag() {
    let dir = expect_ok!(tempfile::tempdir());
    let mut root = single_file_root(&dir);
    let at = Location::new_local(dir.path());
    expect_ok!(Local::new().write(&at.join("b.txt"), b"b"));
    let a = at.join("a.txt");
    let b = at.join("b.txt");
    root.state.marks.insert(a.clone());
    root.state.marks.insert(b.clone());
    let index = row_index(&root, PaneId(1), "a.txt");
    assert!(root.begin_pane_drag(PaneId(1), index, (10.0, 10.0), no_mods()));
    let drag = PaneDrag {
        pane: PaneId(1),
        at: b.clone(),
        is_dir: false,
    };
    let payload = root.external_drag_payload_for(&drag);
    assert!(payload.is_some(), "a local payload");
    let Some(payload) = payload else {
        return;
    };
    assert_eq!(
        payload,
        ExternalDragPayload::Files(FileDragPaths::new([
            (a.path.clone(), false),
            (b.path.clone(), false),
        ]))
    );
    assert!(root.drag.is_none());
    assert!(!root.drag_suppress_click);
    assert_eq!(
        root.external_drag_payload_for(&drag),
        Some(ExternalDragPayload::Files(FileDragPaths::new([(
            b.path.clone(),
            false
        )])))
    );
}

#[test]
fn external_drag_out_refuses_archive_and_ssh_rows() {
    let archive = Location::from_parts(
        Scheme::Archive {
            container: std::path::PathBuf::from("/tmp/a.zip"),
        },
        std::path::PathBuf::from("/inner"),
    );
    let ssh = Location::from_parts(
        Scheme::Ssh {
            destination: "host".to_string(),
            session: bower_shared::UNBOUND,
        },
        std::path::PathBuf::from("/remote"),
    );
    for at in [archive, ssh] {
        let mut root = nonlocal_root(at.clone());
        assert!(root.begin_pane_drag(PaneId(1), 0, (10.0, 10.0), no_mods()));
        let drag = PaneDrag {
            pane: PaneId(1),
            at: at.join("a.txt"),
            is_dir: false,
        };
        assert_eq!(root.external_drag_payload_for(&drag), None);
        assert!(root.drag.is_some(), "a refused row keeps the internal drag");
    }
}

fn assert_live_drag_out_does_not_clear(root: Root, cx: &mut TestAppContext) {
    let (window, view) = live_window(root, cx);
    expect_ok!(cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        let center = window.find(("row", 0usize)).bounds().center();
        window.pointer_down(center, MouseButton::Left, cx);
        window.pointer_move(
            point(center.x + px(12.0), center.y),
            Some(MouseButton::Left),
            cx,
        );
        window.pointer_move(point(px(-1.0), px(-1.0)), Some(MouseButton::Left), cx);
        view.read_with(cx, |root, _| {
            assert!(
                root.drag.is_some(),
                "a refused drag out keeps the internal drag"
            );
        });
    }));
}

#[gpui_kit::test]
fn a_live_archive_drag_out_is_refused(cx: &mut TestAppContext) {
    let archive = Location::from_parts(
        Scheme::Archive {
            container: std::path::PathBuf::from("/tmp/a.zip"),
        },
        std::path::PathBuf::from("/inner"),
    );
    assert_live_drag_out_does_not_clear(nonlocal_root(archive), cx);
}

#[gpui_kit::test]
fn a_live_ssh_drag_out_is_refused(cx: &mut TestAppContext) {
    let ssh = Location::from_parts(
        Scheme::Ssh {
            destination: "host".to_string(),
            session: bower_shared::UNBOUND,
        },
        std::path::PathBuf::from("/remote"),
    );
    assert_live_drag_out_does_not_clear(nonlocal_root(ssh), cx);
}

#[gpui_kit::test]
fn a_live_local_drag_out_produces_a_payload_and_clears_the_drag(cx: &mut TestAppContext) {
    let dir = expect_ok!(tempfile::tempdir());
    let root = single_file_root(&dir);
    let a = Location::new_local(dir.path()).join("a.txt");
    let index = row_index(&root, PaneId(1), "a.txt");
    let (window, view) = live_window(root, cx);
    expect_ok!(cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        let center = window.find(("row", index)).bounds().center();
        window.pointer_down(center, MouseButton::Left, cx);
        window.pointer_move(
            point(center.x + px(12.0), center.y),
            Some(MouseButton::Left),
            cx,
        );
        view.read_with(cx, |root, _| {
            assert_eq!(
                root.drag.as_ref().map(|drag| drag.session.entries.clone()),
                Some(vec![a.clone()])
            );
        });
        window.pointer_move(point(px(-1.0), px(-1.0)), Some(MouseButton::Left), cx);
        view.read_with(cx, |root, _| {
            assert!(
                root.drag.is_none(),
                "the external drag out clears the internal drag"
            );
            assert!(!root.drag_suppress_click);
        });
    }));
}

#[gpui_kit::test]
fn a_live_favorite_drop_rebuilds_the_sidebar_view_immediately(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let root = single_file_root(&dir);
    let (window, view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        let row = window.find(("row", 0usize)).bounds().center();
        let heading = window.find(("sidebar-heading", 0usize)).bounds().center();
        window.drag(row, heading, cx);
        window.render_frame(cx);
        view.read_with(cx, |root, _| {
            assert!(
                root.sidebar
                    .state
                    .places
                    .iter()
                    .any(|place| place.kind == bower_core::PlaceKind::FavoriteFile
                        && place.name == "a.txt"),
                "the sidebar view shows the dropped favorite"
            );
        });
    })
    .unwrap();
}

/// One favorite save recorded by `SidebarRecordPersist`.
type SidebarFavoriteSave = (Vec<(String, String)>, Vec<(String, String)>);

/// One persistence hook that records the sidebar and favorite saves of the
/// pointer tests.
#[derive(Default)]
struct SidebarRecordPersist {
    sidebar: Mutex<Vec<bower_config::SidebarPersist>>,
    favorites: Mutex<Vec<SidebarFavoriteSave>>,
}

impl SidebarRecordPersist {
    fn sidebar_saves(&self) -> Vec<bower_config::SidebarPersist> {
        lock_value(&self.sidebar).clone()
    }

    fn favorite_saves(&self) -> Vec<SidebarFavoriteSave> {
        lock_value(&self.favorites).clone()
    }
}

impl Persist for SidebarRecordPersist {
    fn session(&self, _state: &AppState) {}

    fn favorites(&self, folders: &[(String, String)], files: &[(String, String)]) {
        lock_value(&self.favorites).push((folders.to_vec(), files.to_vec()));
    }

    fn servers(&self, _rows: &[bower_config::ServerRow]) {}

    fn frecency(&self, _rows: &[bower_core::frecency::FrecencyRow]) {}

    fn sidebar(&self, data: &bower_config::SidebarPersist) {
        lock_value(&self.sidebar).push(data.clone());
    }
}

/// Handles with one recording persistence hook.
fn sidebar_pointer_handles(persist: Arc<SidebarRecordPersist>) -> WindowHandles {
    let mut window_handles = handles();
    window_handles.persist = persist;
    window_handles
}

/// One command that records its id when it runs.
struct RecordDeviceCommand {
    id: CommandId,
    calls: Arc<Mutex<Vec<&'static str>>>,
}

impl Command for RecordDeviceCommand {
    fn id(&self) -> CommandId {
        self.id
    }

    fn title(&self) -> &'static str {
        "Record"
    }

    fn group(&self) -> Group {
        Group::File
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &[]
    }

    fn run(&self, _cx: &mut CmdCtx) -> Outcome {
        lock_value(&self.calls).push(self.id.as_str());
        Outcome::Handled
    }
}

/// Handles whose device commands record their ids instead of touching UDisks.
fn device_pointer_handles(calls: Arc<Mutex<Vec<&'static str>>>) -> WindowHandles {
    let mut window_handles = handles();
    let mut registry = Registry::new();
    for id in ["device:unmount", "device:eject"] {
        registry
            .add(Box::new(RecordDeviceCommand {
                id: CommandId(id),
                calls: Arc::clone(&calls),
            }))
            .expect("the recording command adds");
    }
    let old = window_handles.dispatcher;
    let bindings = old.bindings;
    window_handles.dispatcher = Dispatcher::new(bindings, registry);
    window_handles
}

/// One sidebar with `Home` and `Work` in `Places`, and the pane at `Work`.
fn sidebar_places_state(dir: &tempfile::TempDir) -> AppState {
    let storage = Local::new();
    let home = Location::new_local(dir.path());
    let work = home.join("sub");
    storage.create_dir(&work).unwrap();
    let listing = storage.read_dir(&work).unwrap();
    let mut state = AppState::new(Tab::new(TabId(1), Pane::new(PaneId(1), listing)));
    state.sidebar.places = vec![
        bower_core::Place {
            name: "Home".to_string(),
            icon: IconId::new("home"),
            at: home,
            kind: PlaceKind::Fixed,
        },
        bower_core::Place {
            name: "Work".to_string(),
            icon: IconId::new("dir"),
            at: work,
            kind: PlaceKind::Favorite,
        },
    ];
    state
}

/// One sidebar with `Home`, `Work`, and one `Devices` row, and the pane at
/// `Work`.
fn sidebar_devices_state(dir: &tempfile::TempDir) -> AppState {
    let mut state = sidebar_places_state(dir);
    let usb = Location::new_local(dir.path()).join("usb");
    Local::new().create_dir(&usb).unwrap();
    state.sidebar.places.push(bower_core::Place {
        name: "USB".to_string(),
        icon: IconId::new("mount"),
        at: usb,
        kind: PlaceKind::Device,
    });
    state
}

#[gpui_kit::test]
fn a_short_sidebar_drag_stays_a_click(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let persist = Arc::new(SidebarRecordPersist::default());
    let root = Root::new(
        sidebar_places_state(&dir),
        Theme::default(),
        sidebar_pointer_handles(Arc::clone(&persist)),
    );
    let (window, view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        let start = window.find(("sidebar-row", 1usize)).bounds().center();
        let small = point(start.x + px(2.0), start.y + px(1.0));
        window.pointer_down(start, MouseButton::Left, cx);
        window.pointer_move(small, Some(MouseButton::Left), cx);
        window.pointer_up(small, MouseButton::Left, cx);
        window.render_frame(cx);
        view.read_with(cx, |root, _| {
            let names: Vec<&str> = root
                .state
                .sidebar
                .places
                .iter()
                .map(|place| place.name.as_str())
                .collect();
            assert_eq!(names, vec!["Home", "Work"]);
            assert_eq!(root.state.sidebar.cursor, 1);
            let pane = focus_pane(&root.state).expect("the tab holds a pane");
            assert_eq!(pane.at, Location::new_local(dir.path()).join("sub"));
            assert!(root.sidebar_reorder.is_none());
            assert!(persist.sidebar_saves().is_empty());
        });
    })
    .unwrap();
}

#[gpui_kit::test]
fn a_long_sidebar_drag_reorders_its_section_and_persists(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let persist = Arc::new(SidebarRecordPersist::default());
    let root = Root::new(
        sidebar_places_state(&dir),
        Theme::default(),
        sidebar_pointer_handles(Arc::clone(&persist)),
    );
    let (window, view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        let work = window.find(("sidebar-row", 1usize)).bounds().center();
        let home = window.find(("sidebar-row", 0usize)).bounds().center();
        window.pointer_down(work, MouseButton::Left, cx);
        window.pointer_move(point(work.x, work.y - px(2.0)), Some(MouseButton::Left), cx);
        window.pointer_move(home, Some(MouseButton::Left), cx);
        view.read_with(cx, |root, _| {
            assert_eq!(root.sidebar.reorder_target, Some(0));
            assert!(
                root.sidebar_reorder
                    .is_some_and(|drag| drag.active && drag.target_index == Some(0)),
                "the active drag points at the hovered row"
            );
        });
        window.pointer_up(home, MouseButton::Left, cx);
        window.render_frame(cx);
        view.read_with(cx, |root, _| {
            let names: Vec<&str> = root
                .state
                .sidebar
                .places
                .iter()
                .map(|place| place.name.as_str())
                .collect();
            assert_eq!(names, vec!["Work", "Home"]);
            assert!(root.sidebar_reorder.is_none());
            assert_eq!(root.sidebar.reorder_target, None);
            assert_eq!(
                root.sidebar_order,
                bower_core::sidebar::persist_snapshot(
                    &root.state.sidebar,
                    &bower_config::SidebarPersist::default()
                )
            );
            let pane = focus_pane(&root.state).expect("the tab holds a pane");
            assert_eq!(
                pane.at,
                Location::new_local(dir.path()).join("sub"),
                "the release does not navigate"
            );
            assert_eq!(persist.sidebar_saves().last(), Some(&root.sidebar_order));
        });
    })
    .unwrap();
}

#[gpui_kit::test]
fn a_cross_section_sidebar_drag_is_a_no_op(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let persist = Arc::new(SidebarRecordPersist::default());
    let root = Root::new(
        sidebar_devices_state(&dir),
        Theme::default(),
        sidebar_pointer_handles(Arc::clone(&persist)),
    );
    let (window, view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        let work = window.find(("sidebar-row", 1usize)).bounds().center();
        let usb = window.find(("sidebar-row", 2usize)).bounds().center();
        window.pointer_down(work, MouseButton::Left, cx);
        window.pointer_move(usb, Some(MouseButton::Left), cx);
        view.read_with(cx, |root, _| {
            assert!(
                root.sidebar_reorder
                    .is_some_and(|drag| drag.active && drag.target_index.is_none()),
                "the cross-section row takes no target"
            );
            assert_eq!(root.sidebar.reorder_target, None);
        });
        window.pointer_up(usb, MouseButton::Left, cx);
        window.render_frame(cx);
        view.read_with(cx, |root, _| {
            let names: Vec<&str> = root
                .state
                .sidebar
                .places
                .iter()
                .map(|place| place.name.as_str())
                .collect();
            assert_eq!(names, vec!["Home", "Work", "USB"]);
            assert!(root.sidebar_reorder.is_none());
            let pane = focus_pane(&root.state).expect("the tab holds a pane");
            assert_eq!(pane.at, Location::new_local(dir.path()).join("sub"));
            assert!(persist.sidebar_saves().is_empty());
        });
    })
    .unwrap();
}

#[gpui_kit::test]
fn esc_cancels_an_active_sidebar_reorder_drag(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let persist = Arc::new(SidebarRecordPersist::default());
    let root = Root::new(
        sidebar_places_state(&dir),
        Theme::default(),
        sidebar_pointer_handles(Arc::clone(&persist)),
    );
    let (window, view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        let work = window.find(("sidebar-row", 1usize)).bounds().center();
        let home = window.find(("sidebar-row", 0usize)).bounds().center();
        window.pointer_down(work, MouseButton::Left, cx);
        window.pointer_move(home, Some(MouseButton::Left), cx);
        view.read_with(cx, |root, _| {
            assert!(root.sidebar_reorder.is_some_and(|drag| drag.active));
        });
        window.press("escape", cx);
        view.read_with(cx, |root, _| {
            assert!(root.sidebar_reorder.is_none());
            assert_eq!(root.sidebar.reorder_target, None);
            let names: Vec<&str> = root
                .state
                .sidebar
                .places
                .iter()
                .map(|place| place.name.as_str())
                .collect();
            assert_eq!(names, vec!["Home", "Work"]);
        });
        window.pointer_up(home, MouseButton::Left, cx);
        window.render_frame(cx);
        view.read_with(cx, |root, _| {
            let names: Vec<&str> = root
                .state
                .sidebar
                .places
                .iter()
                .map(|place| place.name.as_str())
                .collect();
            assert_eq!(names, vec!["Home", "Work"]);
            let pane = focus_pane(&root.state).expect("the tab holds a pane");
            assert_eq!(pane.at, Location::new_local(dir.path()).join("sub"));
            assert!(persist.sidebar_saves().is_empty());
        });
    })
    .unwrap();
}

#[gpui_kit::test]
fn a_pane_folder_dropped_on_the_places_heading_adds_a_favorite(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let storage = Local::new();
    let home = Location::new_local(dir.path());
    let sub = home.join("sub");
    storage.create_dir(&sub).unwrap();
    let listing = storage.read_dir(&home).unwrap();
    let mut state = AppState::new(Tab::new(TabId(1), Pane::new(PaneId(1), listing)));
    state.sidebar.places = vec![bower_core::Place {
        name: "Home".to_string(),
        icon: IconId::new("home"),
        at: home,
        kind: PlaceKind::Fixed,
    }];
    let persist = Arc::new(SidebarRecordPersist::default());
    let root = Root::new(
        state,
        Theme::default(),
        sidebar_pointer_handles(Arc::clone(&persist)),
    );
    let (window, view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        let row = window.find(("row", 0usize)).bounds().center();
        let heading = window.find(("sidebar-heading", 0usize)).bounds().center();
        window.drag(row, heading, cx);
        window.render_frame(cx);
        view.read_with(cx, |root, _| {
            assert_eq!(
                bower_core::sidebar::favorite_rows(&root.state.sidebar),
                vec![("sub".to_string(), sub.to_string())]
            );
            assert!(
                root.sidebar
                    .state
                    .places
                    .iter()
                    .any(|place| { place.name == "sub" && place.kind == PlaceKind::Favorite }),
                "the sidebar view draws the new favorite"
            );
            assert_eq!(
                persist.favorite_saves().last(),
                Some(&(vec![("sub".to_string(), sub.to_string())], Vec::new(),))
            );
            assert!(
                !root
                    .state
                    .sidebar
                    .collapsed_sections
                    .contains(&bower_core::SidebarSection::Places),
                "the drop does not click the heading"
            );
            assert!(persist.sidebar_saves().is_empty());
        });
    })
    .unwrap();
}

#[gpui_kit::test]
fn middle_clicking_a_sidebar_row_opens_it_in_a_new_tab(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let root = Root::new(sidebar_places_state(&dir), Theme::default(), handles());
    let (window, view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        let home = window.find(("sidebar-row", 0usize)).bounds().center();
        let before = view.read_with(cx, |root, _| root.state.tabs.len());
        window.pointer_down(home, MouseButton::Middle, cx);
        window.pointer_up(home, MouseButton::Middle, cx);
        window.render_frame(cx);
        view.read_with(cx, |root, _| {
            assert_eq!(root.state.tabs.len(), before + 1);
            let pane = root
                .state
                .active_tab()
                .and_then(Tab::focused)
                .expect("a pane");
            assert_eq!(pane.at, Location::new_local(dir.path()));
        });
    })
    .unwrap();
}

#[gpui_kit::test]
fn clicking_a_section_heading_collapses_it(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let persist = Arc::new(SidebarRecordPersist::default());
    let root = Root::new(
        sidebar_places_state(&dir),
        Theme::default(),
        sidebar_pointer_handles(Arc::clone(&persist)),
    );
    let (window, view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        window.click(("sidebar-heading", 0usize), cx);
        window.render_frame(cx);
        view.read_with(cx, |root, _| {
            assert!(
                root.state
                    .sidebar
                    .collapsed_sections
                    .contains(&bower_core::SidebarSection::Places)
            );
            assert!(
                root.sidebar
                    .state
                    .collapsed_sections
                    .contains(&bower_core::SidebarSection::Places)
            );
            assert_eq!(root.sidebar_order.collapsed, vec!["places".to_string()]);
            assert_eq!(persist.sidebar_saves().last(), Some(&root.sidebar_order));
        });
    })
    .unwrap();
}

#[gpui_kit::test]
fn clicking_the_device_eject_button_unmounts_and_shift_click_ejects(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let calls = Arc::new(Mutex::new(Vec::new()));
    let root = Root::new(
        sidebar_devices_state(&dir),
        Theme::default(),
        device_pointer_handles(Arc::clone(&calls)),
    );
    let (window, view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        window.click(("sidebar-eject", 2usize), cx);
        window.render_frame(cx);
        view.read_with(cx, |root, _| {
            assert_eq!(*lock_value(&calls), vec!["device:unmount"]);
            assert_eq!(root.state.sidebar.cursor, 2);
            let pane = focus_pane(&root.state).expect("the tab holds a pane");
            assert_eq!(
                pane.at,
                Location::new_local(dir.path()).join("sub"),
                "the eject click does not open the row"
            );
        });
        window.click_with_modifiers(("sidebar-eject", 2usize), Modifiers::shift(), cx);
        window.render_frame(cx);
        view.read_with(cx, |root, _| {
            assert_eq!(*lock_value(&calls), vec!["device:unmount", "device:eject"]);
            let pane = focus_pane(&root.state).expect("the tab holds a pane");
            assert_eq!(pane.at, Location::new_local(dir.path()).join("sub"));
        });
    })
    .unwrap();
}

/// Add one long-named favorite folder row to a sidebar test state.
fn push_long_favorite(state: &mut AppState, dir: &tempfile::TempDir, long: &str) {
    state.sidebar.places.push(bower_core::Place {
        name: long.to_string(),
        icon: IconId::new("dir"),
        at: Location::new_local(dir.path()).join(long),
        kind: PlaceKind::Favorite,
    });
}

#[gpui_kit::test]
fn hovering_a_truncated_sidebar_name_shows_the_floating_tooltip(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let mut state = sidebar_places_state(&dir);
    let long = format!("{}folder-name", "very-long-sidebar-".repeat(4));
    push_long_favorite(&mut state, &dir, &long);
    let root = Root::new(state, Theme::default(), handles());
    let (window, view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        window.hover(("sidebar-row", 2usize), cx);
        view.read_with(cx, |root, _| {
            let tooltip = root.sidebar.hover_tooltip.as_ref();
            assert_eq!(
                tooltip.map(|(index, name, _)| (*index, name.as_str())),
                Some((2, long.as_str()))
            );
        });
        window.render_frame(cx);
        assert!(window.try_find("sidebar-tooltip").is_some());
        window.hover(("sidebar-row", 0usize), cx);
        window.render_frame(cx);
        view.read_with(cx, |root, _| {
            assert!(root.sidebar.hover_tooltip.is_none());
        });
        assert!(window.try_find("sidebar-tooltip").is_none());
    })
    .unwrap();
}

#[test]
fn hover_tooltip_stays_while_the_hovered_row_remains_visible() {
    let dir = tempfile::tempdir().unwrap();
    let mut state = sidebar_places_state(&dir);
    let long = format!("{}folder-name", "very-long-sidebar-".repeat(4));
    push_long_favorite(&mut state, &dir, &long);
    let mut root = Root::new(state, Theme::default(), handles());
    let now = Instant::now();
    assert!(root.update_sidebar_row_hover(2, true, (10.0, 20.0), (800.0, 600.0)));
    root.update_sidebar_hover_tooltip_at(2, (10.0, 20.0), (800.0, 600.0), now);
    let before = root.sidebar.hover_tooltip.clone();
    assert_eq!(
        before
            .as_ref()
            .map(|(index, text, _)| (*index, text.as_str())),
        Some((2, long.as_str()))
    );
    root.sync_sidebar_view(true);
    assert_eq!(root.sidebar.hover_tooltip, before);
    assert_eq!(root.sidebar.hover, Some(2));
}

#[test]
fn a_user_favorite_shows_its_full_path_after_a_hover_delay() {
    let dir = tempfile::tempdir().unwrap();
    let mut state = sidebar_places_state(&dir);
    let file = Location::new_local(dir.path()).join("notes.txt");
    state.sidebar.places.push(bower_core::Place {
        name: "notes.txt".to_string(),
        icon: IconId::new("file"),
        at: file.clone(),
        kind: PlaceKind::FavoriteFile,
    });
    let mut root = Root::new(state, Theme::default(), handles());
    let now = Instant::now();
    root.update_sidebar_row_hover(1, true, (10.0, 20.0), (800.0, 600.0));
    let folder_path = Location::new_local(dir.path()).join("sub");
    assert!(root.sidebar.hover_tooltip.is_none());
    assert!(!root.tick_sidebar_tooltip(now));
    assert!(root.tick_sidebar_tooltip(Instant::now() + Duration::from_secs(2)));
    let folder_text = folder_path.to_string();
    assert_eq!(
        root.sidebar
            .hover_tooltip
            .as_ref()
            .map(|(row, text, _)| (*row, text.as_str())),
        Some((1, folder_text.as_str()))
    );
    root.update_sidebar_row_hover(2, true, (12.0, 22.0), (800.0, 600.0));
    assert!(root.sidebar.hover_tooltip.is_none());
    assert!(root.tick_sidebar_tooltip(Instant::now() + Duration::from_secs(2)));
    let file_text = file.to_string();
    assert_eq!(
        root.sidebar
            .hover_tooltip
            .as_ref()
            .map(|(row, text, _)| (*row, text.as_str())),
        Some((2, file_text.as_str()))
    );
}

#[gpui_kit::test]
fn sidebar_more_row_cannot_start_or_take_a_reorder_drag(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let mut state = sidebar_places_state(&dir);
    let files: Vec<(String, String)> = (0..6)
        .map(|index| {
            (
                format!("file{index}.txt"),
                dir.path()
                    .join(format!("file{index}.txt"))
                    .display()
                    .to_string(),
            )
        })
        .collect();
    bower_core::sidebar::set_favorite_files(&mut state.sidebar, &files, dir.path());
    let more = state
        .sidebar
        .places
        .iter()
        .position(|place| place.kind == PlaceKind::FavoriteFilesMore)
        .expect("the more row exists");
    let before: Vec<String> = state
        .sidebar
        .places
        .iter()
        .map(|place| place.name.clone())
        .collect();
    let root = Root::new(state, Theme::default(), handles());
    let (window, view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        let more_point = window.find(("sidebar-row", more)).bounds().center();
        let first_file = window.find(("sidebar-row", 2usize)).bounds().center();
        window.pointer_down(more_point, MouseButton::Left, cx);
        window.pointer_move(first_file, Some(MouseButton::Left), cx);
        view.read_with(cx, |root, _| {
            assert!(root.sidebar_reorder.is_none(), "the more row arms no drag");
        });
        window.pointer_up(first_file, MouseButton::Left, cx);
        window.render_frame(cx);
        window.pointer_down(first_file, MouseButton::Left, cx);
        window.pointer_move(more_point, Some(MouseButton::Left), cx);
        view.read_with(cx, |root, _| {
            assert_eq!(
                root.sidebar.reorder_target, None,
                "the more row rejects a target"
            );
        });
        window.pointer_up(more_point, MouseButton::Left, cx);
        window.render_frame(cx);
        view.read_with(cx, |root, _| {
            let after: Vec<String> = root
                .state
                .sidebar
                .places
                .iter()
                .map(|place| place.name.clone())
                .collect();
            assert_eq!(after, before);
        });
    })
    .unwrap();
}

/// Draw two frames so a freshly opened test window settles.
fn render_two_frames(window: &mut Window, cx: &mut App) {
    window.render_frame(cx);
    window.render_frame(cx);
}

/// Assert that the view-settings popover is open for pane one.
fn assert_view_settings_open(root: &Root) {
    assert_eq!(root.overlay, Overlay::ViewSettings);
    assert_eq!(
        root.view_settings.as_ref().map(|state| state.pane),
        Some(PaneId(1))
    );
}

#[gpui_kit::test]
fn breadcrumb_toolbar_buttons_hover_click_and_show_tooltips(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let mut root = single_file_root(&dir);
    root.state.focus = FocusId::Pane(PaneId(1));
    let segment_count = root.breadcrumb_segments(PaneId(1)).len();
    let view_settings = format!("breadcrumb-1-{}", segment_count + 3);
    let search = format!("breadcrumb-1-{}", segment_count + 2);
    let split_v = format!("breadcrumb-1-{}", segment_count);
    let (window, view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        window.hover(view_settings.clone(), cx);
        view.read_with(cx, |root, _| {
            assert_eq!(root.breadcrumb_hover, Some((PaneId(1), segment_count + 3)));
            assert!(root.tabbar.add_tooltip().is_none());
        });
        assert!(window.try_find("breadcrumb-tooltip").is_some());
        let button = window.find(view_settings.clone()).bounds();
        window.click(view_settings, cx);
        window.render_frame(cx);
        view.read_with(cx, |root, _| {
            assert_view_settings_open(root);
            let anchor = root
                .view_settings
                .as_ref()
                .expect("the view settings state")
                .anchor;
            assert_ne!(anchor, (0.0, 0.0));
            assert!(
                (anchor.0 - button.left().as_f32()).abs() < 2.0,
                "view settings anchor {anchor:?} sits at the right toolbar button"
            );
            assert!(
                (anchor.1 - button.bottom().as_f32()).abs() < 48.0,
                "view settings anchor {anchor:?} sits near the breadcrumb button"
            );
        });
        window.press("escape", cx);
        window.render_frame(cx);
        view.read_with(cx, |root, _| assert!(root.view_settings.is_none()));

        window.hover(search.clone(), cx);
        view.read_with(cx, |root, _| {
            assert_eq!(root.breadcrumb_hover, Some((PaneId(1), segment_count + 2)));
        });
        assert!(window.try_find("breadcrumb-tooltip").is_some());
        window.click(search, cx);
        window.render_frame(cx);
        view.read_with(cx, |root, _| assert!(root.search.is_some()));
        window.press("escape", cx);
        window.render_frame(cx);
        window.click(split_v, cx);
        window.render_frame(cx);
        view.read_with(cx, |root, _| {
            let panes = root
                .state
                .active_tab()
                .map(|tab| tab.panes.len())
                .unwrap_or(0);
            assert_eq!(panes, 2, "the split toolbar button splits the pane");
        });
    })
    .unwrap();
}

#[gpui_kit::test]
fn breadcrumb_focus_highlight_follows_the_toolbar_cursor(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let mut root = single_file_root(&dir);
    let segment_count = root.breadcrumb_segments(PaneId(1)).len();
    root.state.focus = FocusId::Breadcrumb(PaneId(1));
    if let Some(pane) = root
        .state
        .active_tab_mut()
        .and_then(|tab| tab.panes.get_mut(&PaneId(1)))
    {
        pane.breadcrumb_cursor = segment_count + 3;
    }
    let (window, view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        assert!(
            window
                .try_find(format!("breadcrumb-1-{}", segment_count + 3))
                .is_some()
        );
        window.press("h", cx);
        view.read_with(cx, |root, _| {
            assert_eq!(root.state.focus, FocusId::Breadcrumb(PaneId(1)));
            let cursor = root
                .state
                .active_tab()
                .and_then(|tab| tab.panes.get(&PaneId(1)))
                .map(|pane| pane.breadcrumb_cursor);
            assert_eq!(cursor, Some(segment_count + 2));
        });
    })
    .unwrap();
}

#[gpui_kit::test]
fn tab_bar_add_button_clicks_and_shows_the_new_tab_tooltip(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let root = single_file_root(&dir);
    let (window, view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        render_two_frames(window, cx);
        assert!(window.try_find("tab-add").is_some());
        window.hover("tab-add", cx);
        window.render_frame(cx);
        view.read_with(cx, |root, _| {
            assert!(root.tabbar.add_hover);
            assert_eq!(root.tabbar.add_tooltip(), Some("New tab"));
        });
        assert!(window.try_find("tab-add-tooltip").is_some());
        window.click("tab-add", cx);
        window.render_frame(cx);
        view.read_with(cx, |root, _| {
            assert_eq!(root.state.tabs.len(), 2);
            assert!(!root.tabbar.add_hover);
        });
    })
    .unwrap();
}

#[gpui_kit::test]
fn auto_hide_single_tab_hides_only_a_single_tab_bar(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let mut root = single_file_root(&dir);
    root.state.auto_hide_single_tab = true;
    let (window, _view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        assert!(window.try_find("tab-add").is_none());
        assert!(window.try_find(("tab-chip", 0usize)).is_none());
    })
    .unwrap();

    let dir = tempfile::tempdir().unwrap();
    let dst = tempfile::tempdir().unwrap();
    let mut root = two_tab_root(&dir, &dst);
    root.state.auto_hide_single_tab = true;
    let (window, _view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        assert!(window.try_find("tab-add").is_some());
        assert!(window.try_find(("tab-chip", 0usize)).is_some());
        assert!(window.try_find(("tab-chip", 1usize)).is_some());
    })
    .unwrap();
}

#[gpui_kit::test]
fn details_column_header_click_sorts_reverses_and_right_click_opens_columns(
    cx: &mut TestAppContext,
) {
    let at = Location::new_local("/tmp/details-menu");
    let mut big = Entry::file("big.txt");
    big.size = 200;
    let mut small = Entry::file("small.txt");
    small.size = 10;
    let listing = Listing {
        at,
        entries: Arc::from(vec![big, small]),
        generation: 0,
        readable: true,
        truncated: false,
    };
    let state = AppState::new(Tab::new(TabId(1), Pane::new(PaneId(1), listing)));
    let root = Root::new(state, Theme::default(), handles());
    let (window, view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        assert!(window.try_find(("details-header", 1usize)).is_some());
        window.click(("details-header", 1usize), cx);
        window.render_frame(cx);
        view.read_with(cx, |root, _| {
            let pane = focus_pane(&root.state).expect("the pane");
            assert_eq!(pane.sort, bower_fs::SortKey::Size);
            assert!(!pane.reverse);
            assert_eq!(pane.listing.entries[0].name_lossy(), "small.txt");
        });
        window.click(("details-header", 1usize), cx);
        window.render_frame(cx);
        view.read_with(cx, |root, _| {
            let pane = focus_pane(&root.state).expect("the pane");
            assert_eq!(pane.sort, bower_fs::SortKey::Size);
            assert!(pane.reverse);
            assert_eq!(pane.listing.entries[0].name_lossy(), "big.txt");
        });
        window.right_click(("details-header", 1usize), cx);
        window.render_frame(cx);
        window.render_frame(cx);
        view.read_with(cx, |root, _| assert_view_settings_open(root));
        assert!(window.try_find(("view-settings-row", 3usize)).is_some());
        window.click(("view-settings-row", 3usize), cx);
        window.render_frame(cx);
        view.read_with(cx, |root, _| {
            let pane = focus_pane(&root.state).expect("the pane");
            assert!(
                !pane
                    .details_columns
                    .contains(&bower_config::DetailsColumn::Size)
            );
        });
    })
    .unwrap();
}

#[gpui_kit::test]
fn icons_tiles_click_double_click_and_right_click(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let storage = Local::new();
    let at = Location::new_local(dir.path());
    let sub = at.join("sub");
    storage.create_dir(&sub).unwrap();
    storage.write(&at.join("file.txt"), b"data").unwrap();
    for index in 0..64 {
        storage
            .write(&at.join(format!("extra-{index:02}.txt")), b"x")
            .unwrap();
    }
    let listing = storage.read_dir(&at).unwrap();
    let file_index = listing
        .entries
        .iter()
        .position(|entry| entry.name_lossy() == "file.txt")
        .expect("the file row");
    let sub_index = listing
        .entries
        .iter()
        .position(|entry| entry.name_lossy() == "sub")
        .expect("the directory row");
    let mut pane = Pane::new(PaneId(1), listing);
    pane.view_mode = bower_config::ViewMode::Icons;
    let state = AppState::new(Tab::new(TabId(1), pane));
    let root = Root::new(state, Theme::default(), handles());
    let (window, view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        render_two_frames(window, cx);
        window.render_frame(cx);
        let cols = view.read_with(cx, |root, app| {
            root.list
                .as_ref()
                .map(|list| list.read(app).delegate().grid_columns())
                .unwrap_or(1)
        });
        let target = cols + 1;
        assert!(target > cols, "the target tile sits on a second grid row");
        assert!(window.try_find(("tile", file_index)).is_some());
        assert!(window.try_find(("tile", target)).is_some());
        window.click(("tile", target), cx);
        window.render_frame(cx);
        view.read_with(cx, |root, _| {
            let pane = focus_pane(&root.state).expect("the pane");
            assert_eq!(pane.cursor, target, "a tile click selects its exact entry");
        });
        window.right_click(("tile", sub_index), cx);
        window.render_frame(cx);
        view.read_with(cx, |root, _| {
            assert_eq!(root.menu_target, MenuTarget::PaneFolder);
            assert!(root.state.menu_open);
        });
        window.press("escape", cx);
        window.render_frame(cx);
        window.double_click(("tile", sub_index), cx);
        window.render_frame(cx);
        view.read_with(cx, |root, _| {
            let pane = focus_pane(&root.state).expect("the pane");
            assert_eq!(pane.at, sub);
        });
    })
    .unwrap();
}

#[gpui_kit::test]
fn columns_strip_scrolls_the_active_column_into_view(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let base = Location::new_local(dir.path());
    let listing = Listing {
        at: base.clone(),
        entries: Arc::from(vec![Entry::file("file.txt")]),
        generation: 0,
        readable: true,
        truncated: false,
    };
    let mut pane = Pane::new(PaneId(1), listing.clone());
    pane.view_mode = bower_config::ViewMode::Columns;
    pane.columns_trail = (0..10)
        .map(|index| bower_core::ColumnSlice {
            at: base.join(format!("d{index}")),
            listing: listing.clone(),
            cursor: 0,
        })
        .collect();
    let state = AppState::new(Tab::new(TabId(1), pane));
    let root = Root::new(state, Theme::default(), handles());
    let (window, view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        render_two_frames(window, cx);
        let offset = view.read_with(cx, |root, app| {
            root.list
                .as_ref()
                .map(|list| list.read(app).delegate().columns_scroll.offset().x.as_f32())
                .unwrap_or(0.0)
        });
        assert!(
            offset < 0.0,
            "the active rightmost column scrolls into view, offset {offset}"
        );
        let cell = window.find(("columns-cell", 10usize)).bounds();
        view.read_with(cx, |root, _| {
            let anchor = root.keyboard_menu_anchor();
            assert!(
                (anchor.0 - cell.left().as_f32()).abs() < 1.0,
                "scrolled Columns anchor x {anchor:?} matches cell left {}",
                cell.left().as_f32()
            );
            assert!(
                (anchor.1 - cell.bottom().as_f32()).abs() < 1.0,
                "scrolled Columns anchor y {anchor:?} matches cell bottom {}",
                cell.bottom().as_f32()
            );
        });
    })
    .unwrap();
}

#[gpui_kit::test]
fn scrolled_details_and_icons_menu_anchors_follow_the_selected_item(cx: &mut TestAppContext) {
    let at = Location::new_local("/tmp/scrolled-anchor");
    let entries: Vec<Entry> = (0..300)
        .map(|index| Entry::file(format!("file-{index:03}.txt")))
        .collect();
    let mut listing = Listing::empty(at, 0);
    listing.entries = Arc::from(entries);
    let state = AppState::new(Tab::new(TabId(1), Pane::new(PaneId(1), listing)));
    let root = Root::new(state, Theme::default(), handles());
    let (window, view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        render_two_frames(window, cx);
        for mode in [
            bower_config::ViewMode::Details,
            bower_config::ViewMode::Icons,
        ] {
            view.update(cx, |root, cx| {
                let pane = root
                    .state
                    .active_tab_mut()
                    .and_then(Tab::focused_mut)
                    .expect("the pane");
                pane.view_mode = mode;
                pane.cursor = 250;
                root.rebuild_views(window, cx);
            });
            render_two_frames(window, cx);
            window.render_frame(cx);
            window.render_frame(cx);
            let scrolled = view.read_with(cx, |root, app| {
                root.list
                    .as_ref()
                    .map(|list| list.read(app).scroll_handle().offset().y.as_f32())
                    .unwrap_or(0.0)
            });
            assert!(scrolled < 0.0, "{mode:?} selected item requires scroll");
            let anchor = view.read_with(cx, |root, _| root.keyboard_menu_anchor());
            match mode {
                bower_config::ViewMode::Details => {
                    let row = window.find(("row", 250usize)).bounds();
                    assert!((anchor.0 - row.left().as_f32()).abs() < 1.0);
                    assert!((anchor.1 - row.bottom().as_f32()).abs() < 1.0);
                }
                bower_config::ViewMode::Icons => {
                    let tile = window.find(("tile", 250usize)).bounds();
                    assert!((anchor.0 - tile.left().as_f32()).abs() < 1.0);
                    assert!(
                        (anchor.1 - tile.bottom().as_f32()).abs() < 1.0,
                        "anchor {anchor:?} tile bottom {}",
                        tile.bottom().as_f32()
                    );
                }
                _ => {}
            }
        }
    })
    .unwrap();
}

#[gpui_kit::test]
fn columns_ancestor_click_navigates_the_pane(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let storage = Local::new();
    let at = Location::new_local(dir.path());
    let alpha = at.join("alpha");
    let beta = at.join("beta");
    storage.create_dir(&alpha).unwrap();
    storage.create_dir(&beta).unwrap();
    storage.write(&alpha.join("one.txt"), b"1").unwrap();
    let root_listing = storage.read_dir(&at).unwrap();
    let beta_listing = storage.read_dir(&beta).unwrap();
    let alpha_index = root_listing
        .entries
        .iter()
        .position(|entry| entry.name_lossy() == "alpha")
        .expect("the alpha row");
    let mut pane = Pane::new(PaneId(1), beta_listing);
    pane.view_mode = bower_config::ViewMode::Columns;
    pane.columns_trail = vec![bower_core::ColumnSlice {
        at: at.clone(),
        listing: root_listing,
        cursor: alpha_index,
    }];
    let state = AppState::new(Tab::new(TabId(1), pane));
    let root = Root::new(state, Theme::default(), handles());
    let (window, view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        render_two_frames(window, cx);
        let cell = ("columns-cell", alpha_index * 2);
        assert!(window.try_find(cell).is_some());
        window.click(cell, cx);
        window.render_frame(cx);
        view.read_with(cx, |root, _| {
            let pane = focus_pane(&root.state).expect("the pane");
            assert_eq!(pane.at, alpha);
        });
    })
    .unwrap();
}
