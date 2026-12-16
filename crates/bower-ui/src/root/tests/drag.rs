use super::*;

use crate::colour::token;
use crate::drag_ui::{DragMods, SPRING_LOAD_DELAY};
use crate::gpui_prelude::test::TestWindowExt;
use crate::gpui_prelude::{
    AppContext, Bounds, TestAppContext, WindowBounds, WindowOptions, point, px,
};
use crate::pane::DropLook;
use bower_core::TaskView;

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
