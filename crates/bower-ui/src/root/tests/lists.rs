use super::overlays::live_window;
use super::*;

use crate::gpui_prelude::test::TestWindowExt;
use crate::gpui_prelude::{
    AppContext, Bounds, Modifiers, ScrollDelta, TestAppContext, WindowBounds, WindowOptions, point,
    px,
};
use crate::pane::{PaneRowClick, RowInput, row_click_action};

#[test]
fn the_boot_rows_hold_the_three_names_of_the_focused_pane() {
    let state = state();
    assert_eq!(boot_rows(&state), ["alpha.txt", "beta.txt", "gamma.txt"]);
}

#[test]
fn a_marked_entry_sets_its_row_mark_and_label() {
    let mut state = state();
    let at = focus_pane(&state)
        .expect("the tab holds a pane")
        .at
        .join("beta.txt");
    state.marks.insert(at);
    let pane = focus_pane(&state).expect("the tab holds a pane");
    let marked = marked_rows(&state, pane);
    assert!(!marked[0]);
    assert!(marked[1]);
    let rows = RowSource::new(RowInput {
        pane,
        linemode: LineMode::Name,
        marked,
        sizes: HashMap::new(),
        at: pane.at.clone(),
    });
    assert!(rows.is_marked(1));
    let label = crate::accessibility::row_label(&rows.label(1), rows.is_marked(1), false);
    assert!(label.contains(crate::accessibility::ROW_MARKED));
}

#[test]
fn archive_pane_header_names_the_archive_and_the_inner_path() {
    let at = Location::from_parts(
        Scheme::Archive {
            container: PathBuf::from("/tmp/a.zip"),
        },
        PathBuf::from("/inner/sub"),
    );
    let header = pane_header(&at).expect("the archive header");
    assert_eq!(header, "archive:/tmp/a.zip:/inner/sub");
    assert!(header.contains("a.zip"));
    assert!(header.contains("/inner/sub"));
    assert_eq!(pane_header(&Location::new_local("/tmp/one")), None);
}

#[test]
fn the_palette_context_reads_the_scheme_of_the_focused_pane() {
    let mut state = state();
    assert_eq!(palette_context_of(&state), PaletteContext::local());
    let pane = state
        .active_tab_mut()
        .and_then(Tab::focused_mut)
        .expect("the tab holds a pane");
    pane.at = Location {
        scheme: Scheme::Archive {
            container: "/tmp/one.zip".into(),
        },
        path: "/tmp/one.zip/alpha.txt".into(),
    };
    assert_eq!(
        palette_context_of(&state),
        PaletteContext { in_archive: true }
    );
}

#[test]
fn the_split_chord_gives_a_second_pane() {
    let mut root = root();
    assert!(root.on_key("w", true, false, false));
    assert!(root.on_key("p", false, false, false));
    assert!(root.on_key("v", false, false, false));
    assert_eq!(root.state.active_tab().map(|tab| tab.panes.len()), Some(2));
    assert_eq!(
        split_plan(&root.state).map(|(axis, _)| axis),
        Some(Axis::Horizontal)
    );
}

#[test]
fn a_swap_reverses_the_draw_order() {
    let mut state = state();
    let focus = state.active_tab().expect("the tab").focus;
    let new = state
        .active_tab_mut()
        .expect("the tab")
        .split(Axis::Horizontal, 0.5)
        .expect("the first split");
    assert_eq!(draw_order(&state), Some((focus, new)));
    state.active_tab_mut().expect("the tab").swap_panes();
    assert_eq!(draw_order(&state), Some((new, focus)));
}

#[test]
fn a_split_plan_reads_the_axis_and_the_ratio() {
    let mut state = state();
    assert_eq!(split_plan(&state), None);
    let focus = state.active_tab().expect("the tab is there").focus;
    let new = state
        .active_tab_mut()
        .expect("the tab is there")
        .split(Axis::Horizontal, 0.5)
        .expect("the first split");
    assert_eq!(split_plan(&state), Some((Axis::Horizontal, 0.5)));
    let tab = state.active_tab().expect("the tab is there");
    assert_eq!(other_leaf(tab, focus), Some(new));
    assert_eq!(other_leaf(tab, new), Some(focus));
}

#[test]
fn one_tab_gives_one_chip_one_pane_and_the_same_rows() {
    let root = root();
    assert_eq!(root.state.tabs.len(), 1);
    assert_eq!(root.state.active_tab().map(|tab| tab.panes.len()), Some(1));
    assert_eq!(root.tabbar.chips.len(), 1);
    assert_eq!(root.tabbar.chips[0].title, "one");
    assert!(root.sidebar.rows().is_empty());
    assert!(root.list.is_none());
    assert_eq!(
        boot_rows(&root.state),
        ["alpha.txt", "beta.txt", "gamma.txt"]
    );
}

#[test]
fn a_state_without_a_tab_gives_no_rows() {
    let empty = AppState::default();
    assert!(boot_rows(&empty).is_empty());
}

#[test]
fn a_sidebar_click_selects_focuses_and_opens_the_place_on_one_click() {
    let dir = tempfile::tempdir().unwrap();
    let mut root = Root::new(two_places_state(&dir), Theme::default(), handles());
    root.click_sidebar(1);
    let pane = focus_pane(&root.state).expect("the tab holds a pane");
    assert_eq!(pane.at, Location::new_local(dir.path().join("sub")));
    assert_eq!(root.state.focus, FocusId::Pane(PaneId(1)));
    assert!(!root.sidebar.focused);
    assert_eq!(root.state.sidebar.cursor, 1, "the row stays selected");
    assert_eq!(boot_rows(&root.state), ["inner.txt"]);
}

#[test]
fn a_sidebar_right_click_selects_the_row_and_opens_the_menu_without_opening_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut root = Root::new(two_places_state(&dir), Theme::default(), handles());
    let before = focus_pane(&root.state)
        .expect("the tab holds a pane")
        .at
        .clone();
    root.state.menu_cursor = 5;
    root.menu_first = 4;
    root.menu_hover = Some(3);
    root.right_click_sidebar(1, (17.0, 42.0));
    assert_eq!(root.state.focus, FocusId::Sidebar);
    assert_eq!(root.state.sidebar.cursor, 1);
    assert!(root.sidebar.focused);
    assert_eq!(
        focus_pane(&root.state).expect("the tab holds a pane").at,
        before,
        "the right click opens no place"
    );
    assert!(root.state.menu_open);
    assert_eq!(root.menu_target, MenuTarget::SidebarFolder);
    assert_eq!(root.menu_anchor, Some((17.0, 42.0)));
    assert_eq!(root.state.menu_cursor, 0);
    assert_eq!(root.menu_first, 0);
    assert_eq!(root.menu_hover, None);
    assert_eq!(root.overlay, Overlay::Menu);
}

#[test]
fn a_sidebar_click_on_a_file_favorite_opens_its_parent_and_selects_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let storage = bower_fs::Local::new();
    let home = Location::new_local(dir.path());
    let sub = home.join("sub");
    storage.create_dir(&sub).unwrap();
    storage.write(&home.join("alpha.txt"), b"").unwrap();
    storage.write(&home.join("notes.txt"), b"").unwrap();
    let listing = storage.read_dir(&sub).unwrap();
    let mut state = AppState::new(Tab::new(TabId(1), Pane::new(PaneId(1), listing)));
    state.sidebar.places = vec![bower_core::Place {
        name: "Notes".to_string(),
        icon: IconId::new("file"),
        at: home.join("notes.txt"),
        kind: bower_core::PlaceKind::FavoriteFile,
    }];
    let mut root = Root::new(state, Theme::default(), handles());
    root.click_sidebar(0);
    let pane = focus_pane(&root.state).expect("the tab holds a pane");
    assert_eq!(pane.at, home);
    assert_eq!(pane.listing.entries[pane.cursor].name_lossy(), "notes.txt");
    assert_eq!(root.state.focus, FocusId::Pane(PaneId(1)));
    assert!(!root.sidebar.focused);
    assert_eq!(root.state.sidebar.cursor, 0, "the row stays selected");
}

#[test]
fn a_sidebar_click_on_the_more_row_opens_the_favorite_file_overlay() {
    let dir = tempfile::tempdir().unwrap();
    let mut state = two_places_state(&dir);
    let home = dir.path();
    let files: Vec<(String, String)> = (0..6)
        .map(|index| {
            let name = format!("file{index}.txt");
            let path = home.join(&name).to_string_lossy().into_owned();
            (name, path)
        })
        .collect();
    bower_core::sidebar::set_favorite_files(&mut state.sidebar, &files, home);
    let more = state
        .sidebar
        .places
        .iter()
        .position(|place| place.kind == bower_core::PlaceKind::FavoriteFilesMore)
        .expect("the six files give one more row");
    let mut root = Root::new(state, Theme::default(), handles());
    root.state.palette_open = true;
    root.state.tasks_open = true;
    root.state.undo_history_open = true;
    root.state.properties_open = true;
    root.state.menu_open = true;
    root.state.favorite_files_cursor = 4;
    root.click_sidebar(more);
    assert_eq!(root.state.focus, FocusId::Sidebar);
    assert!(root.state.favorite_files_open);
    assert_eq!(root.state.favorite_files_cursor, 0);
    assert!(!root.state.palette_open);
    assert!(!root.state.tasks_open);
    assert!(!root.state.undo_history_open);
    assert!(!root.state.properties_open);
    assert!(!root.state.menu_open);
    assert_ne!(root.overlay, Overlay::Palette);
}

/// One root over three tabs with different titles.
fn three_tabs_root() -> Root {
    let mut root = root();
    let first = root.state.tabs[0].clone();
    let mut second = first.clone();
    second.id = bower_shared::TabId(2);
    second.title = "two".to_string();
    let mut third = first.clone();
    third.id = bower_shared::TabId(3);
    third.title = "three".to_string();
    root.state.tabs.push(second);
    root.state.tabs.push(third);
    root
}

#[test]
fn a_tab_left_click_selects_the_tab_once() {
    let mut root = three_tabs_root();
    assert_eq!(root.state.active, 0);
    root.click_tab(2);
    assert_eq!(root.state.active, 2);
    assert_eq!(root.state.tab_select, 2);
    assert_eq!(root.state.tabs.len(), 3);
    assert!(!root.state.menu_open);
    assert!(root.notifier.is_empty());
}

#[test]
fn a_tab_middle_click_closes_only_that_tab() {
    let mut root = three_tabs_root();
    root.middle_click_tab(1);
    let titles: Vec<&str> = root
        .state
        .tabs
        .iter()
        .map(|tab| tab.title.as_str())
        .collect();
    assert_eq!(titles, vec!["one", "three"]);
    assert_eq!(root.state.active, 1);
    assert!(root.notifier.is_empty());
}

#[test]
fn a_middle_click_on_the_last_tab_rejects_the_close_with_one_notice() {
    let mut root = root();
    root.middle_click_tab(0);
    assert_eq!(root.state.tabs.len(), 1);
    let notices = root.notifier.snapshot();
    assert_eq!(notices.len(), 1);
    assert!(notices[0].text.contains("last tab"));
}

#[test]
fn a_tab_right_click_selects_the_chip_and_opens_the_tab_menu_at_the_pointer() {
    let mut root = three_tabs_root();
    root.state.menu_cursor = 5;
    root.menu_first = 4;
    root.menu_hover = Some(3);
    root.right_click_tab(1, (210.0, 14.0));
    assert_eq!(root.state.active, 1);
    assert_eq!(root.state.tabs.len(), 3);
    assert!(root.state.menu_open);
    assert_eq!(root.menu_target, MenuTarget::TabChip(1));
    assert_eq!(root.menu_anchor, Some((210.0, 14.0)));
    assert_eq!(root.state.menu_cursor, 0);
    assert_eq!(root.menu_first, 0);
    assert_eq!(root.menu_hover, None);
    assert_eq!(root.overlay, Overlay::Menu);
}

#[test]
fn an_empty_tab_bar_right_click_opens_the_tab_bar_menu_at_the_pointer() {
    let mut root = three_tabs_root();
    let active = root.state.active;
    root.right_click_tab_bar((420.0, 12.0));
    assert_eq!(root.state.active, active);
    assert_eq!(root.state.tabs.len(), 3);
    assert!(root.state.menu_open);
    assert_eq!(root.menu_target, MenuTarget::TabBar);
    assert_eq!(root.menu_anchor, Some((420.0, 12.0)));
    assert_eq!(root.state.menu_cursor, 0);
    assert_eq!(root.menu_first, 0);
    assert_eq!(root.menu_hover, None);
    assert_eq!(root.overlay, Overlay::Menu);
}

#[test]
fn a_pane_click_sets_the_app_cursor_and_the_focus() {
    let mut root = root();
    root.state.focus = FocusId::Sidebar;
    assert!(root.click_row(2));
    assert_eq!(root.state.focus, FocusId::Pane(PaneId(1)));
    assert_eq!(
        focus_pane(&root.state)
            .expect("the tab holds a pane")
            .cursor,
        2
    );
    assert!(!root.sidebar.focused);
}

/// The row index of one entry name in the focused pane.
fn row_index(root: &Root, name: &str) -> usize {
    focus_pane(&root.state)
        .expect("the tab holds a pane")
        .listing
        .entries
        .iter()
        .position(|entry| entry.name_lossy() == name)
        .unwrap_or_else(|| panic!("the row {name} is present"))
}

/// One root with one row of each context-menu kind.
fn kind_root() -> Root {
    let at = Location::new_local("/tmp/menu");
    let mut folder = Entry::file("folder");
    folder.kind = bower_shared::Kind::Dir;
    let archive = Entry::file("bundle.zip");
    let mut executable = Entry::file("run.sh");
    executable.perms = Some(bower_shared::Perms::new(0o755));
    let plain = Entry::file("plain.txt");
    let listing = Listing {
        at,
        entries: Arc::from(vec![plain, folder, archive, executable]),
        generation: 0,
        readable: true,
        truncated: false,
    };
    let state = AppState::new(Tab::new(TabId(1), Pane::new(PaneId(1), listing)));
    Root::new(state, Theme::default(), handles())
}

/// One root over five plain rows for the wheel tests.
fn wheel_root() -> Root {
    let at = Location::new_local("/tmp/wheel");
    let entries: Vec<Entry> = (0..5)
        .map(|index| Entry::file(format!("f{index}.txt")))
        .collect();
    let listing = Listing {
        at,
        entries: Arc::from(entries),
        generation: 0,
        readable: true,
        truncated: false,
    };
    let state = AppState::new(Tab::new(TabId(1), Pane::new(PaneId(1), listing)));
    Root::new(state, Theme::default(), handles())
}

#[test]
fn a_single_pane_click_selects_once_and_does_not_enter() {
    let dir = tempfile::tempdir().unwrap();
    let mut root = entered_root(&dir);
    let parent = Location::new_local(dir.path());
    let sub = row_index(&root, "sub");
    let top = row_index(&root, "top.txt");
    root.state
        .active_tab_mut()
        .and_then(Tab::focused_mut)
        .expect("the tab holds a pane")
        .cursor = top;
    // The row hook takes no action for a plain single click.
    let action = row_click_action(1, false, false, false);
    assert_eq!(action, PaneRowClick::Selection);
    assert!(!root.pane_row_click(PaneId(1), sub, action));
    assert_eq!(root.mark_anchor, Some(parent.join("sub")));
    assert!(root.state.marks.is_empty(), "a plain click marks no row");
    assert_eq!(
        focus_pane(&root.state)
            .expect("the tab holds a pane")
            .cursor,
        top
    );
    // The kit selection and sync_list_selection own the single selection.
    assert!(root.click_row(sub));
    assert_eq!(
        focus_pane(&root.state)
            .expect("the tab holds a pane")
            .cursor,
        sub
    );
    assert_eq!(
        focus_pane(&root.state).expect("the tab holds a pane").at,
        parent,
        "a single click never enters"
    );
    assert!(boot_rows(&root.state).iter().any(|row| row == "top.txt"));
}

#[test]
fn a_double_click_enters_the_directory_once() {
    let dir = tempfile::tempdir().unwrap();
    let mut root = entered_root(&dir);
    let sub = row_index(&root, "sub");
    let top = row_index(&root, "top.txt");
    root.state
        .active_tab_mut()
        .and_then(Tab::focused_mut)
        .expect("the tab holds a pane")
        .cursor = top;
    let action = row_click_action(2, false, false, false);
    assert_eq!(action, PaneRowClick::Enter);
    assert!(root.pane_row_click(PaneId(1), sub, action));
    let pane = focus_pane(&root.state).expect("the tab holds a pane");
    assert_eq!(pane.at, Location::new_local(dir.path().join("sub")));
    assert_eq!(boot_rows(&root.state), ["inner.txt"]);
    assert_eq!(pane.back_stack.len(), 1, "one enter records one step");
    assert!(root.notifier.is_empty());
}

#[test]
fn a_ctrl_click_toggles_the_mark_and_keeps_the_other_marks() {
    let mut root = root();
    let at = focus_pane(&root.state)
        .expect("the tab holds a pane")
        .at
        .clone();
    root.state.marks.insert(at.join("gamma.txt"));
    let action = row_click_action(1, true, false, false);
    assert_eq!(action, PaneRowClick::ToggleMark);
    assert!(root.pane_row_click(PaneId(1), 1, action));
    let pane = focus_pane(&root.state).expect("the tab holds a pane");
    assert_eq!(pane.cursor, 1);
    assert_eq!(root.state.focus, FocusId::Pane(PaneId(1)));
    assert!(root.state.marks.contains(&at.join("beta.txt")));
    assert!(root.state.marks.contains(&at.join("gamma.txt")));
    assert_eq!(root.mark_anchor, Some(at.join("beta.txt")));

    assert!(root.pane_row_click(PaneId(1), 1, action));
    assert!(!root.state.marks.contains(&at.join("beta.txt")));
    assert!(root.state.marks.contains(&at.join("gamma.txt")));
    assert_eq!(root.mark_anchor, Some(at.join("gamma.txt")));

    // A Ctrl press past START_PX leaves the click path for W4 (R-185).
    let moved = row_click_action(1, true, false, true);
    assert_eq!(moved, PaneRowClick::Selection);
    assert!(root.pane_row_click(PaneId(1), 0, moved));
    assert!(!root.state.marks.contains(&at.join("alpha.txt")));
    assert!(
        root.state.marks.is_empty(),
        "the plain selection clears the existing mark (R-200)"
    );
    assert_eq!(root.mark_anchor, Some(at.join("alpha.txt")));
}

#[test]
fn a_plain_click_then_a_shift_click_marks_the_inclusive_range() {
    let mut root = wheel_root();
    let at = focus_pane(&root.state)
        .expect("the tab holds a pane")
        .at
        .clone();
    let plain = row_click_action(1, false, false, false);
    assert_eq!(plain, PaneRowClick::Selection);
    assert!(!root.pane_row_click(PaneId(1), 1, plain));
    assert_eq!(root.mark_anchor, Some(at.join("f1.txt")));
    assert!(root.state.marks.is_empty(), "a plain click marks no row");

    let shift = row_click_action(1, false, true, false);
    assert_eq!(shift, PaneRowClick::RangeMark);
    assert!(root.pane_row_click(PaneId(1), 3, shift));
    assert!(root.stale);
    assert_eq!(
        focus_pane(&root.state)
            .expect("the tab holds a pane")
            .cursor,
        3
    );
    assert_eq!(root.state.focus, FocusId::Pane(PaneId(1)));
    for name in ["f1.txt", "f2.txt", "f3.txt"] {
        assert!(
            root.state.marks.contains(&at.join(name)),
            "the range holds {name}"
        );
    }
    assert!(!root.state.marks.contains(&at.join("f0.txt")));
    assert!(!root.state.marks.contains(&at.join("f4.txt")));
    assert_eq!(
        root.mark_anchor,
        Some(at.join("f1.txt")),
        "the plain click anchor stays"
    );
}

#[test]
fn a_first_ctrl_click_then_a_shift_click_marks_the_inclusive_range() {
    let mut root = wheel_root();
    let at = focus_pane(&root.state)
        .expect("the tab holds a pane")
        .at
        .clone();
    let ctrl = row_click_action(1, true, false, false);
    assert_eq!(ctrl, PaneRowClick::ToggleMark);
    assert!(root.pane_row_click(PaneId(1), 2, ctrl));
    assert_eq!(root.mark_anchor, Some(at.join("f2.txt")));

    let shift = row_click_action(1, false, true, false);
    assert!(root.pane_row_click(PaneId(1), 0, shift));
    for name in ["f0.txt", "f1.txt", "f2.txt"] {
        assert!(
            root.state.marks.contains(&at.join(name)),
            "the range holds {name}"
        );
    }
    assert!(!root.state.marks.contains(&at.join("f3.txt")));
    assert!(!root.state.marks.contains(&at.join("f4.txt")));
    assert_eq!(root.mark_anchor, Some(at.join("f2.txt")));
    assert_eq!(
        focus_pane(&root.state)
            .expect("the tab holds a pane")
            .cursor,
        0
    );
}

#[test]
fn repeated_shift_clicks_keep_the_anchor_and_mark_the_range() {
    let mut root = wheel_root();
    let at = focus_pane(&root.state)
        .expect("the tab holds a pane")
        .at
        .clone();
    let plain = row_click_action(1, false, false, false);
    assert!(!root.pane_row_click(PaneId(1), 1, plain));
    let shift = row_click_action(1, false, true, false);
    assert!(root.pane_row_click(PaneId(1), 3, shift));
    assert!(root.pane_row_click(PaneId(1), 4, shift));
    for name in ["f1.txt", "f2.txt", "f3.txt", "f4.txt"] {
        assert!(
            root.state.marks.contains(&at.join(name)),
            "the range holds {name}"
        );
    }
    assert!(!root.state.marks.contains(&at.join("f0.txt")));
    assert_eq!(
        root.mark_anchor,
        Some(at.join("f1.txt")),
        "the repeated Shift clicks keep the anchor"
    );
    assert_eq!(
        focus_pane(&root.state)
            .expect("the tab holds a pane")
            .cursor,
        4
    );
}

#[test]
fn a_ctrl_click_unmarks_a_marked_row_and_keeps_the_other_marks() {
    let mut root = root();
    let at = focus_pane(&root.state)
        .expect("the tab holds a pane")
        .at
        .clone();
    let ctrl = row_click_action(1, true, false, false);
    assert!(root.pane_row_click(PaneId(1), 0, ctrl));
    assert!(root.pane_row_click(PaneId(1), 2, ctrl));
    assert_eq!(root.mark_anchor, Some(at.join("alpha.txt")));

    assert!(root.pane_row_click(PaneId(1), 0, ctrl));
    assert!(!root.state.marks.contains(&at.join("alpha.txt")));
    assert!(root.state.marks.contains(&at.join("gamma.txt")));
    assert_eq!(root.state.marks.len(), 1);
    assert_eq!(
        root.mark_anchor,
        Some(at.join("gamma.txt")),
        "the anchor moves to the first remaining mark"
    );
}

#[test]
fn a_ctrl_click_marks_an_unmarked_row_and_sets_a_missing_anchor() {
    let mut root = root();
    let at = focus_pane(&root.state)
        .expect("the tab holds a pane")
        .at
        .clone();
    let ctrl = row_click_action(1, true, false, false);
    assert!(root.pane_row_click(PaneId(1), 1, ctrl));
    assert!(root.state.marks.contains(&at.join("beta.txt")));
    assert_eq!(root.mark_anchor, Some(at.join("beta.txt")));

    assert!(root.pane_row_click(PaneId(1), 2, ctrl));
    assert_eq!(
        root.mark_anchor,
        Some(at.join("beta.txt")),
        "a present anchor stays"
    );

    root.mark_anchor = Some(Location::new_local("/tmp/other").join("x.txt"));
    assert!(root.pane_row_click(PaneId(1), 0, ctrl));
    assert_eq!(root.mark_anchor, Some(at.join("alpha.txt")));
    assert_eq!(root.state.marks.len(), 3);
}

#[test]
fn a_plain_click_on_an_unmarked_row_clears_every_mark() {
    let mut root = wheel_root();
    let at = focus_pane(&root.state)
        .expect("the tab holds a pane")
        .at
        .clone();
    root.state.marks.insert(at.join("f1.txt"));
    root.state.marks.insert(at.join("f3.txt"));
    root.mark_anchor = Some(at.join("f1.txt"));
    root.stale = false;
    let plain = row_click_action(1, false, false, false);
    assert_eq!(plain, PaneRowClick::Selection);
    assert!(root.pane_row_click(PaneId(1), 2, plain));
    assert!(
        root.state.marks.is_empty(),
        "the plain click clears all marks"
    );
    assert_eq!(root.mark_anchor, Some(at.join("f2.txt")));
    assert!(root.stale, "the cleared marks mark the views stale");
}

#[test]
fn a_plain_click_on_a_marked_row_keeps_the_mark_set() {
    let mut root = wheel_root();
    let at = focus_pane(&root.state)
        .expect("the tab holds a pane")
        .at
        .clone();
    root.state.marks.insert(at.join("f1.txt"));
    root.state.marks.insert(at.join("f3.txt"));
    root.mark_anchor = Some(at.join("f1.txt"));
    root.stale = false;
    let plain = row_click_action(1, false, false, false);
    assert_eq!(plain, PaneRowClick::Selection);
    assert!(!root.pane_row_click(PaneId(1), 3, plain));
    assert_eq!(root.state.marks.len(), 2);
    assert!(root.state.marks.contains(&at.join("f1.txt")));
    assert!(root.state.marks.contains(&at.join("f3.txt")));
    assert_eq!(
        root.mark_anchor,
        Some(at.join("f3.txt")),
        "the anchor moves to the clicked marked row"
    );
    assert!(!root.stale, "a kept mark set needs no rebuild");
}

#[test]
fn a_shift_click_range_marks_the_directory_rows_too() {
    let mut root = kind_root();
    let at = focus_pane(&root.state)
        .expect("the tab holds a pane")
        .at
        .clone();
    let folder = row_index(&root, "folder");
    assert_eq!(
        focus_pane(&root.state)
            .expect("the tab holds a pane")
            .listing
            .entries[folder]
            .kind,
        bower_shared::Kind::Dir
    );
    let plain = row_click_action(1, false, false, false);
    assert!(!root.pane_row_click(PaneId(1), 0, plain));
    let shift = row_click_action(1, false, true, false);
    assert!(root.pane_row_click(PaneId(1), 2, shift));
    assert!(root.state.marks.contains(&at.join("plain.txt")));
    assert!(root.state.marks.contains(&at.join("folder")));
    assert!(root.state.marks.contains(&at.join("bundle.zip")));
    assert!(!root.state.marks.contains(&at.join("run.sh")));
}

#[test]
fn a_shift_press_past_start_stays_on_the_drag_click_path() {
    let action = row_click_action(1, false, true, true);
    assert_eq!(action, PaneRowClick::Selection);
    let mut root = wheel_root();
    assert!(!root.pane_row_click(PaneId(1), 2, action));
    assert!(root.state.marks.is_empty(), "the drag path marks no row");
}

#[test]
fn a_pane_right_click_opens_the_target_menu_for_each_entry_kind() {
    let mut root = kind_root();
    for (name, target) in [
        ("plain.txt", MenuTarget::PaneFile),
        ("folder", MenuTarget::PaneFolder),
        ("bundle.zip", MenuTarget::PaneArchive),
        ("run.sh", MenuTarget::PaneExecutable),
    ] {
        let index = row_index(&root, name);
        root.state.focus = FocusId::Sidebar;
        assert!(root.right_click_pane_row(PaneId(1), index, (10.0, 20.0)));
        assert_eq!(root.menu_target, target, "the menu target of {name}");
        assert_eq!(root.menu_anchor, Some((10.0, 20.0)));
        assert!(root.state.menu_open);
        assert_eq!(root.state.focus, FocusId::Pane(PaneId(1)));
        assert_eq!(
            focus_pane(&root.state)
                .expect("the tab holds a pane")
                .cursor,
            index,
            "the unmarked row takes the cursor"
        );
        assert_eq!(root.overlay, Overlay::Menu);
    }
}

#[test]
fn a_marked_pane_row_keeps_its_marks_and_cursor_on_right_click() {
    let mut root = kind_root();
    let at = focus_pane(&root.state)
        .expect("the tab holds a pane")
        .at
        .clone();
    let archive = row_index(&root, "bundle.zip");
    let plain = row_index(&root, "plain.txt");
    root.state.marks.insert(at.join("bundle.zip"));
    root.state
        .active_tab_mut()
        .and_then(Tab::focused_mut)
        .expect("the tab holds a pane")
        .cursor = plain;
    assert!(root.right_click_pane_row(PaneId(1), archive, (30.0, 40.0)));
    assert_eq!(root.menu_target, MenuTarget::PaneArchive);
    assert_eq!(root.menu_anchor, Some((30.0, 40.0)));
    assert!(root.state.menu_open);
    assert_eq!(root.state.marks.len(), 1);
    assert!(root.state.marks.contains(&at.join("bundle.zip")));
    assert_eq!(
        focus_pane(&root.state)
            .expect("the tab holds a pane")
            .cursor,
        plain,
        "a marked row keeps the cursor"
    );
}

#[test]
fn a_right_click_on_empty_pane_opens_the_background_menu_without_moving_the_cursor() {
    let mut root = root();
    root.state
        .active_tab_mut()
        .and_then(Tab::focused_mut)
        .expect("the tab holds a pane")
        .cursor = 1;
    assert!(root.right_click_pane_empty(PaneId(1), (33.0, 44.0)));
    assert!(root.state.menu_open);
    assert_eq!(root.menu_target, MenuTarget::PaneEmpty);
    assert_eq!(root.menu_anchor, Some((33.0, 44.0)));
    assert_eq!(root.overlay, Overlay::Menu);
    assert_eq!(
        focus_pane(&root.state)
            .expect("the tab holds a pane")
            .cursor,
        1,
        "the background right click keeps the cursor"
    );
}

#[test]
fn the_wheel_moves_the_cursor_and_clamps_at_both_ends() {
    let mut root = wheel_root();
    root.state
        .active_tab_mut()
        .and_then(Tab::focused_mut)
        .expect("the tab holds a pane")
        .cursor = 2;
    assert!(root.scroll_pane(PaneId(1), ScrollDelta::Lines(point(0.0, -1.0))));
    assert_eq!(
        focus_pane(&root.state)
            .expect("the tab holds a pane")
            .cursor,
        3,
        "a wheel line down moves the cursor down one row"
    );
    assert!(root.scroll_pane(PaneId(1), ScrollDelta::Lines(point(0.0, 1.0))));
    assert_eq!(
        focus_pane(&root.state)
            .expect("the tab holds a pane")
            .cursor,
        2
    );
    assert!(root.scroll_pane(PaneId(1), ScrollDelta::Pixels(point(px(0.0), px(-88.0)))));
    assert_eq!(
        focus_pane(&root.state)
            .expect("the tab holds a pane")
            .cursor,
        4,
        "a pixel delta divides by the theme row height"
    );
    assert!(!root.scroll_pane(PaneId(1), ScrollDelta::Lines(point(0.0, -5.0))));
    assert_eq!(
        focus_pane(&root.state)
            .expect("the tab holds a pane")
            .cursor,
        4,
        "the cursor clamps at the last row"
    );
    assert!(root.scroll_pane(PaneId(1), ScrollDelta::Pixels(point(px(0.0), px(1000.0)))));
    assert_eq!(
        focus_pane(&root.state)
            .expect("the tab holds a pane")
            .cursor,
        0,
        "the cursor clamps at the first row"
    );
    assert!(!root.scroll_pane(PaneId(1), ScrollDelta::Lines(point(0.0, 5.0))));
    assert_eq!(
        focus_pane(&root.state)
            .expect("the tab holds a pane")
            .cursor,
        0
    );
}

#[gpui_kit::test]
fn a_live_pane_click_runs_one_action_and_double_click_enters(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let state = entered_state(&dir);
    let sub = state
        .active_tab()
        .and_then(Tab::focused)
        .and_then(|pane| {
            pane.listing
                .entries
                .iter()
                .position(|entry| entry.name_lossy() == "sub")
        })
        .expect("the sub directory row");
    let top = state
        .active_tab()
        .and_then(Tab::focused)
        .and_then(|pane| {
            pane.listing
                .entries
                .iter()
                .position(|entry| entry.name_lossy() == "top.txt")
        })
        .expect("the file row");
    let mut root = Root::new(state, Theme::default(), handles());
    root.state
        .active_tab_mut()
        .and_then(Tab::focused_mut)
        .expect("the tab holds a pane")
        .cursor = top;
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
        window.click(("row", sub), cx);
        let (cursor, at) = view.read_with(cx, |root, _| {
            let pane = focus_pane(&root.state).expect("the tab holds a pane");
            (pane.cursor, pane.at.clone())
        });
        assert_eq!(cursor, sub, "one click selects the row");
        assert_eq!(
            at,
            Location::new_local(dir.path()),
            "one click never enters"
        );
        assert!(
            view.read_with(cx, |root, _| root.notifier.is_empty()),
            "one click starts no command"
        );
        window.double_click(("row", sub), cx);
        let at = view.read_with(cx, |root, _| {
            focus_pane(&root.state)
                .expect("the tab holds a pane")
                .at
                .clone()
        });
        assert_eq!(at, Location::new_local(dir.path().join("sub")));
        assert!(view.read_with(cx, |root, _| {
            root.notifier.is_empty() && root.state.open_request.is_none()
        }));
        assert!(!view.read_with(cx, |root, app| {
            root.list
                .as_ref()
                .is_some_and(|list| list.read(app).right_clicked_index().is_some())
        }));
    })
    .unwrap();
}

#[gpui_kit::test]
fn a_live_pane_right_click_clears_the_kit_right_clicked_index(cx: &mut TestAppContext) {
    let root = kind_root();
    let plain = row_index(&root, "plain.txt");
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
        window.right_click(("row", plain), cx);
        let (target, right_clicked, cursor) = view.read_with(cx, |root, cx| {
            let right_clicked = root
                .list
                .as_ref()
                .and_then(|list| list.read(cx).right_clicked_index());
            let cursor = focus_pane(&root.state)
                .expect("the tab holds a pane")
                .cursor;
            (root.menu_target, right_clicked, cursor)
        });
        assert_eq!(target, MenuTarget::PaneFile);
        assert_eq!(right_clicked, None);
        assert_eq!(cursor, plain);
    })
    .unwrap();
}

#[gpui_kit::test]
fn a_live_ctrl_click_toggles_the_mark_of_the_row(cx: &mut TestAppContext) {
    let root = root();
    let at = focus_pane(&root.state)
        .expect("the tab holds a pane")
        .at
        .clone();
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
        window.click_with_modifiers(("row", 1usize), Modifiers::control(), cx);
        let (cursor, marked, anchor) = view.read_with(cx, |root, _| {
            let cursor = focus_pane(&root.state)
                .expect("the tab holds a pane")
                .cursor;
            (
                cursor,
                root.state.marks.contains(&at.join("beta.txt")),
                root.mark_anchor.clone(),
            )
        });
        assert_eq!(cursor, 1);
        assert!(marked);
        assert_eq!(anchor, Some(at.join("beta.txt")));
        window.click_with_modifiers(("row", 1usize), Modifiers::control(), cx);
        let (marked, anchor) = view.read_with(cx, |root, _| {
            (
                root.state.marks.contains(&at.join("beta.txt")),
                root.mark_anchor.clone(),
            )
        });
        assert!(!marked);
        assert!(anchor.is_none(), "the removed anchor leaves no mark");
    })
    .unwrap();
}

#[gpui_kit::test]
fn a_live_plain_click_and_shift_click_mark_the_inclusive_range(cx: &mut TestAppContext) {
    let root = root();
    let at = focus_pane(&root.state)
        .expect("the tab holds a pane")
        .at
        .clone();
    let (window, view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        window.click(("row", 0usize), cx);
        let (anchor, marks) = view.read_with(cx, |root, _| {
            (root.mark_anchor.clone(), root.state.marks.len())
        });
        assert_eq!(anchor, Some(at.join("alpha.txt")));
        assert_eq!(marks, 0, "a plain click marks no row");

        window.click_with_modifiers(("row", 2usize), Modifiers::shift(), cx);
        let (cursor, marked, anchor, clean) = view.read_with(cx, |root, _| {
            let cursor = focus_pane(&root.state)
                .expect("the tab holds a pane")
                .cursor;
            let marked: Vec<&str> = ["alpha.txt", "beta.txt", "gamma.txt"]
                .iter()
                .copied()
                .filter(|name| root.state.marks.contains(&at.join(*name)))
                .collect();
            let clean = root.notifier.is_empty() && root.state.open_request.is_none();
            (cursor, marked, root.mark_anchor.clone(), clean)
        });
        assert_eq!(cursor, 2);
        assert_eq!(marked, vec!["alpha.txt", "beta.txt", "gamma.txt"]);
        assert_eq!(anchor, Some(at.join("alpha.txt")), "the anchor stays");
        assert!(clean, "the shift click runs one action and enters no row");
    })
    .unwrap();
}

#[gpui_kit::test]
fn a_live_plain_click_clears_the_visible_marks(cx: &mut TestAppContext) {
    let mut root = root();
    let at = focus_pane(&root.state)
        .expect("the tab holds a pane")
        .at
        .clone();
    root.state.marks.insert(at.join("alpha.txt"));
    root.state.marks.insert(at.join("gamma.txt"));
    root.mark_anchor = Some(at.join("alpha.txt"));
    let (window, view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        let drawn = view.read_with(cx, |root, cx| {
            let list = root.list.as_ref().expect("the pane list");
            let delegate = list.read(cx).delegate();
            (delegate.source.is_marked(0), delegate.source.is_marked(2))
        });
        assert_eq!(drawn, (true, true), "the live list draws both marks");

        window.click(("row", 1usize), cx);
        let (marks, anchor, drawn) = view.read_with(cx, |root, cx| {
            let list = root.list.as_ref().expect("the pane list");
            let delegate = list.read(cx).delegate();
            let drawn: Vec<bool> = (0..3)
                .map(|index| delegate.source.is_marked(index))
                .collect();
            (root.state.marks.len(), root.mark_anchor.clone(), drawn)
        });
        assert_eq!(marks, 0, "the plain click clears the state marks");
        assert_eq!(anchor, Some(at.join("beta.txt")));
        assert_eq!(
            drawn,
            vec![false, false, false],
            "the rebuilt rows show no mark"
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn a_live_ctrl_click_and_shift_click_mark_the_inclusive_range(cx: &mut TestAppContext) {
    let root = root();
    let at = focus_pane(&root.state)
        .expect("the tab holds a pane")
        .at
        .clone();
    let (window, view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        window.click_with_modifiers(("row", 1usize), Modifiers::control(), cx);
        let (marked, anchor) = view.read_with(cx, |root, _| {
            let marked: Vec<&str> = ["alpha.txt", "beta.txt", "gamma.txt"]
                .iter()
                .copied()
                .filter(|name| root.state.marks.contains(&at.join(*name)))
                .collect();
            (marked, root.mark_anchor.clone())
        });
        assert_eq!(marked, vec!["beta.txt"]);
        assert_eq!(anchor, Some(at.join("beta.txt")));

        window.click_with_modifiers(("row", 0usize), Modifiers::shift(), cx);
        let (cursor, marked, anchor, clean) = view.read_with(cx, |root, _| {
            let cursor = focus_pane(&root.state)
                .expect("the tab holds a pane")
                .cursor;
            let marked: Vec<&str> = ["alpha.txt", "beta.txt", "gamma.txt"]
                .iter()
                .copied()
                .filter(|name| root.state.marks.contains(&at.join(*name)))
                .collect();
            let clean = root.notifier.is_empty() && root.state.open_request.is_none();
            (cursor, marked, root.mark_anchor.clone(), clean)
        });
        assert_eq!(cursor, 0);
        assert_eq!(marked, vec!["alpha.txt", "beta.txt"]);
        assert_eq!(anchor, Some(at.join("beta.txt")), "the anchor stays");
        assert!(clean, "the shift click runs one action and enters no row");
    })
    .unwrap();
}

#[gpui_kit::test]
fn a_live_repeated_shift_click_keeps_the_anchor(cx: &mut TestAppContext) {
    let root = wheel_root();
    let at = focus_pane(&root.state)
        .expect("the tab holds a pane")
        .at
        .clone();
    let (window, view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        window.click(("row", 1usize), cx);
        window.click_with_modifiers(("row", 3usize), Modifiers::shift(), cx);
        let (marked, anchor) = view.read_with(cx, |root, _| {
            let marked: Vec<&str> = ["f0.txt", "f1.txt", "f2.txt", "f3.txt", "f4.txt"]
                .iter()
                .copied()
                .filter(|name| root.state.marks.contains(&at.join(*name)))
                .collect();
            (marked, root.mark_anchor.clone())
        });
        assert_eq!(marked, vec!["f1.txt", "f2.txt", "f3.txt"]);
        assert_eq!(anchor, Some(at.join("f1.txt")));

        window.click_with_modifiers(("row", 4usize), Modifiers::shift(), cx);
        let (cursor, marked, anchor, clean) = view.read_with(cx, |root, _| {
            let cursor = focus_pane(&root.state)
                .expect("the tab holds a pane")
                .cursor;
            let marked: Vec<&str> = ["f0.txt", "f1.txt", "f2.txt", "f3.txt", "f4.txt"]
                .iter()
                .copied()
                .filter(|name| root.state.marks.contains(&at.join(*name)))
                .collect();
            let clean = root.notifier.is_empty() && root.state.open_request.is_none();
            (cursor, marked, root.mark_anchor.clone(), clean)
        });
        assert_eq!(cursor, 4);
        assert_eq!(marked, vec!["f1.txt", "f2.txt", "f3.txt", "f4.txt"]);
        assert_eq!(anchor, Some(at.join("f1.txt")), "the anchor stays");
        assert!(clean, "the shift clicks run one action each");
    })
    .unwrap();
}

#[gpui_kit::test]
fn a_live_ctrl_click_adds_and_unmarks_rows_and_keeps_the_other_marks(cx: &mut TestAppContext) {
    let root = root();
    let at = focus_pane(&root.state)
        .expect("the tab holds a pane")
        .at
        .clone();
    let (window, view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        window.click_with_modifiers(("row", 0usize), Modifiers::control(), cx);
        window.click_with_modifiers(("row", 2usize), Modifiers::control(), cx);
        let (marked, anchor) = view.read_with(cx, |root, _| {
            let marked: Vec<&str> = ["alpha.txt", "beta.txt", "gamma.txt"]
                .iter()
                .copied()
                .filter(|name| root.state.marks.contains(&at.join(*name)))
                .collect();
            (marked, root.mark_anchor.clone())
        });
        assert_eq!(marked, vec!["alpha.txt", "gamma.txt"]);
        assert_eq!(anchor, Some(at.join("alpha.txt")));

        window.click_with_modifiers(("row", 0usize), Modifiers::control(), cx);
        let (cursor, marked, anchor, clean) = view.read_with(cx, |root, _| {
            let cursor = focus_pane(&root.state)
                .expect("the tab holds a pane")
                .cursor;
            let marked: Vec<&str> = ["alpha.txt", "beta.txt", "gamma.txt"]
                .iter()
                .copied()
                .filter(|name| root.state.marks.contains(&at.join(*name)))
                .collect();
            let clean = root.notifier.is_empty() && root.state.open_request.is_none();
            (cursor, marked, root.mark_anchor.clone(), clean)
        });
        assert_eq!(cursor, 0);
        assert_eq!(marked, vec!["gamma.txt"]);
        assert_eq!(anchor, Some(at.join("gamma.txt")));
        assert!(clean, "the Ctrl click runs one action");

        window.click_with_modifiers(("row", 1usize), Modifiers::control(), cx);
        let (cursor, marked, anchor, clean) = view.read_with(cx, |root, _| {
            let cursor = focus_pane(&root.state)
                .expect("the tab holds a pane")
                .cursor;
            let marked: Vec<&str> = ["alpha.txt", "beta.txt", "gamma.txt"]
                .iter()
                .copied()
                .filter(|name| root.state.marks.contains(&at.join(*name)))
                .collect();
            let clean = root.notifier.is_empty() && root.state.open_request.is_none();
            (cursor, marked, root.mark_anchor.clone(), clean)
        });
        assert_eq!(cursor, 1);
        assert_eq!(marked, vec!["beta.txt", "gamma.txt"]);
        assert_eq!(anchor, Some(at.join("gamma.txt")));
        assert!(clean, "the Ctrl click adds one mark");
    })
    .unwrap();
}

#[gpui_kit::test]
fn a_live_shift_click_range_includes_a_directory_row(cx: &mut TestAppContext) {
    let root = kind_root();
    let at = focus_pane(&root.state)
        .expect("the tab holds a pane")
        .at
        .clone();
    let plain = row_index(&root, "plain.txt");
    let folder = row_index(&root, "folder");
    let archive = row_index(&root, "bundle.zip");
    assert_eq!(
        focus_pane(&root.state)
            .expect("the tab holds a pane")
            .listing
            .entries[folder]
            .kind,
        bower_shared::Kind::Dir
    );
    let (window, view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        window.click(("row", plain), cx);
        window.click_with_modifiers(("row", archive), Modifiers::shift(), cx);
        let (cursor, marked, clean) = view.read_with(cx, |root, _| {
            let cursor = focus_pane(&root.state)
                .expect("the tab holds a pane")
                .cursor;
            let marked: Vec<&str> = ["plain.txt", "folder", "bundle.zip", "run.sh"]
                .iter()
                .copied()
                .filter(|name| root.state.marks.contains(&at.join(*name)))
                .collect();
            let clean = root.notifier.is_empty() && root.state.open_request.is_none();
            (cursor, marked, clean)
        });
        assert_eq!(cursor, archive);
        assert_eq!(marked, vec!["plain.txt", "folder", "bundle.zip"]);
        assert!(clean, "the shift range runs one action and enters no row");
    })
    .unwrap();
}

#[gpui_kit::test]
fn a_live_wheel_moves_the_pane_cursor(cx: &mut TestAppContext) {
    let root = root();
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
        window.scroll(("row", 1usize), ScrollDelta::Lines(point(0.0, -1.0)), cx);
        let cursor = view.read_with(cx, |root, _| {
            focus_pane(&root.state)
                .expect("the tab holds a pane")
                .cursor
        });
        assert_eq!(cursor, 1, "the wheel down moves the cursor one row");
        window.scroll(("row", 1usize), ScrollDelta::Lines(point(0.0, 1.0)), cx);
        let cursor = view.read_with(cx, |root, _| {
            focus_pane(&root.state)
                .expect("the tab holds a pane")
                .cursor
        });
        assert_eq!(cursor, 0, "the wheel up moves the cursor back");
    })
    .unwrap();
}

#[test]
fn one_enter_run_changes_the_rows_of_the_list() {
    let dir = tempfile::tempdir().unwrap();
    let mut root = entered_root(&dir);
    assert!(root.on_key("l", false, false, false));
    assert_eq!(boot_rows(&root.state), ["inner.txt"]);
    // A handled command marks the views stale, so the next frame draws
    // the new rows (D-45).
    assert!(root.needs_rebuild());
}

#[test]
fn a_thousand_cursor_keys_stay_under_a_tenth_of_a_millisecond_each() {
    let dir = tempfile::tempdir().unwrap();
    let entries: Vec<Entry> = (0..100_000)
        .map(|index| Entry::file(format!("file{index:06}.txt")))
        .collect();
    let at = Location::new_local(dir.path());
    let listing = Listing {
        at: at.clone(),
        entries: std::sync::Arc::from(entries),
        generation: 1,
        readable: true,
        truncated: false,
    };
    let pane = Pane::new(PaneId(1), listing);
    let state = AppState::new(Tab::new(TabId(1), pane));
    let mut root = Root::new(state, Theme::default(), handles());
    let start = std::time::Instant::now();
    for _ in 0..1000 {
        assert!(root.on_key("j", false, false, false));
    }
    let each = start.elapsed() / 1000;
    assert!(
        each < std::time::Duration::from_micros(100),
        "one key took {each:?}, and the list holds 100000 rows"
    );
}

#[test]
fn a_parent_run_after_an_enter_returns_to_the_outer_rows() {
    let dir = tempfile::tempdir().unwrap();
    let mut root = entered_root(&dir);
    assert!(root.on_key("l", false, false, false));
    assert_eq!(boot_rows(&root.state), ["inner.txt"]);
    assert!(root.on_key("h", false, false, false));
    assert!(
        boot_rows(&root.state).iter().any(|row| row == "sub"),
        "the parent rows come back"
    );
}

#[test]
fn the_y_key_fills_the_register_and_sets_the_flag() {
    let dir = tempfile::tempdir().unwrap();
    let mut root = preview_root(&dir, bower_core::PreviewRules::default());
    assert!(root.on_key("y", false, false, false), "y is handled");
    assert_eq!(root.state.register.items.len(), 1);
    assert!(!root.state.register.cut);
    let pane = focus_pane(&root.state).unwrap();
    assert_eq!(clip_rows(&root.state, pane)[0], Some(ClipFlag::Copy));
}

#[test]
fn esc_clears_the_register_and_its_clip_tag() {
    let dir = tempfile::tempdir().unwrap();
    let mut root = preview_root(&dir, bower_core::PreviewRules::default());
    assert!(root.run_command(bower_core::CommandId("file:yank"), None));
    assert!(!root.state.register.is_empty());
    assert!(root.on_key("Esc", false, false, false));
    assert!(root.state.register.is_empty(), "Esc clears the register");
    let pane = focus_pane(&root.state).unwrap();
    assert!(
        clip_rows(&root.state, pane)
            .iter()
            .all(|flag| flag.is_none())
    );
}

#[test]
fn the_clip_flag_survives_a_directory_change() {
    let dir = tempfile::tempdir().unwrap();
    let mut root = preview_root(&dir, bower_core::PreviewRules::default());
    root.storage
        .create_dir(&Location::new_local(dir.path().join("inner")))
        .unwrap();
    root.state = bower_core::AppState::new(bower_core::Tab::new(
        bower_shared::TabId(1),
        bower_core::Pane::new(
            bower_shared::PaneId(1),
            root.storage
                .read_dir(&Location::new_local(dir.path()))
                .unwrap(),
        ),
    ));
    assert!(root.run_command(bower_core::CommandId("file:yank"), None));
    let saved = root.state.register.items.clone();
    let other = Location::new_local(dir.path().join("inner"));
    let listing = root.storage.read_dir(&other).unwrap();
    if let Some(pane) = root
        .state
        .active_tab_mut()
        .and_then(|tab| tab.panes.get_mut(&bower_shared::PaneId(1)))
    {
        pane.move_to(other.clone(), listing);
    }
    assert_eq!(
        root.state.register.items, saved,
        "a directory change keeps the register"
    );
    let listing = root
        .storage
        .read_dir(&Location::new_local(dir.path()))
        .unwrap();
    if let Some(pane) = root
        .state
        .active_tab_mut()
        .and_then(|tab| tab.panes.get_mut(&bower_shared::PaneId(1)))
    {
        pane.move_to(Location::new_local(dir.path()), listing);
    }
    let pane = focus_pane(&root.state).unwrap();
    assert!(clip_rows(&root.state, pane).contains(&Some(ClipFlag::Copy)));
}

#[test]
fn a_yank_sets_the_clip_flag_on_the_cursor_row() {
    let dir = tempfile::tempdir().unwrap();
    let mut root = preview_root(&dir, bower_core::PreviewRules::default());
    assert!(root.run_command(bower_core::CommandId("file:yank"), None));
    let pane = focus_pane(&root.state).unwrap();
    let flags = clip_rows(&root.state, pane);
    assert_eq!(flags[0], Some(ClipFlag::Copy), "the cursor row is flagged");
}

#[test]
fn esc_with_no_overlay_clears_the_mark_set() {
    let dir = tempfile::tempdir().unwrap();
    let mut root = preview_root(&dir, bower_core::PreviewRules::default());
    let at = focus_pane(&root.state).unwrap().at.join("alpha.txt");
    root.mark_anchor = Some(at.clone());
    root.state.marks.insert(at);
    assert!(root.on_key("Esc", false, false, false));
    assert!(root.state.marks.is_empty(), "Esc clears the marks");
    assert!(root.mark_anchor.is_none(), "Esc clears the mark anchor");
}

#[test]
fn a_register_item_sets_its_row_clip_flag() {
    let mut state = state();
    let at = focus_pane(&state).unwrap().at.join("alpha.txt");
    state.register.set_yank(vec![at]);
    let pane = focus_pane(&state).unwrap();
    let flags = clip_rows(&state, pane);
    assert_eq!(flags[0], Some(ClipFlag::Copy));
    assert_eq!(flags[1], None);
    state
        .register
        .set_cut(vec![focus_pane(&state).unwrap().at.join("beta.txt")]);
    let pane = focus_pane(&state).unwrap();
    let flags = clip_rows(&state, pane);
    assert_eq!(flags[1], Some(ClipFlag::Cut));
}

#[gpui_kit::test]
fn a_long_favorite_file_name_stays_inside_the_sidebar(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let long = format!("{}.txt", "long-file-favorite-name-".repeat(8));
    let mut state = two_places_state(&dir);
    let path = dir.path().join("sub").join(&long);
    Local::new()
        .write(&Location::new_local(&path), b"")
        .expect("the favorite file writes");
    bower_core::sidebar::set_favorite_files(
        &mut state.sidebar,
        &[(long.clone(), path.to_string_lossy().into_owned())],
        dir.path(),
    );
    let index = state
        .sidebar
        .places
        .iter()
        .position(|place| place.name == long)
        .expect("the sidebar holds the file favorite");
    let root = Root::new(state, Theme::default(), handles());
    let (window, _view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        let name = window.find(("sidebar-name", index)).bounds();
        let sidebar_right = window.viewport_size().width.as_f32() * 0.18;
        assert!(
            name.origin.x + name.size.width <= px(sidebar_right),
            "the favorite file name right {} stays inside the sidebar right {}",
            name.origin.x + name.size.width,
            sidebar_right
        );
    })
    .unwrap();
}
