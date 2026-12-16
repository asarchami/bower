use super::*;

use crate::pane::RowInput;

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
    root.state.marks.insert(at);
    assert!(root.on_key("Esc", false, false, false));
    assert!(root.state.marks.is_empty(), "Esc clears the marks");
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
