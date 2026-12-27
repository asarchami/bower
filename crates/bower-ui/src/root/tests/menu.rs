use super::overlays::{click_at, live_window};
use super::*;

use bower_core::command::PaletteContext;
use bower_core::{CmdCtx, Command, CommandId, Outcome, Place, PlaceKind, ProcessSpec, Registry};
use bower_shared::{Kind, Perms};

use crate::gpui_prelude::test::{TestEventExt, TestWindowExt};
use crate::gpui_prelude::{
    App, AppContext, Entity, MouseButton, TestAppContext, Window, point, px,
};
use crate::menu::{MenuEntry, MenuTarget};

/// One place row for the sidebar target tests.
fn place(name: &str, icon: &str, path: &str, kind: PlaceKind) -> Place {
    Place {
        name: name.to_string(),
        icon: IconId::new(icon),
        at: Location::new_local(path),
        kind,
    }
}

/// One root over four entries of each pane target kind.
fn kind_menu_root() -> Root {
    let at = Location::new_local("/tmp/menu");
    let mut folder = Entry::file("folder");
    folder.kind = Kind::Dir;
    let archive = Entry::file("bundle.zip");
    let mut executable = Entry::file("run.sh");
    executable.perms = Some(Perms::new(0o755));
    let listing = Listing {
        at,
        entries: Arc::from(vec![Entry::file("plain.txt"), folder, archive, executable]),
        generation: 0,
        readable: true,
        truncated: false,
    };
    let state = AppState::new(Tab::new(TabId(1), Pane::new(PaneId(1), listing)));
    Root::new(state, Theme::default(), handles())
}

/// One root over an empty pane for the `PaneEmpty` keyboard fallback.
fn empty_menu_root() -> Root {
    let at = Location::new_local("/tmp/empty");
    let listing = Listing {
        at,
        entries: Arc::from(Vec::<Entry>::new()),
        generation: 0,
        readable: true,
        truncated: false,
    };
    let state = AppState::new(Tab::new(TabId(1), Pane::new(PaneId(1), listing)));
    Root::new(state, Theme::default(), handles())
}

/// The row index of one entry name in the focused pane.
fn pane_row(root: &Root, name: &str) -> usize {
    root.state
        .active_tab()
        .and_then(|tab| tab.focused())
        .and_then(|pane| {
            pane.listing
                .entries
                .iter()
                .position(|entry| entry.name_lossy() == name)
        })
        .unwrap_or_else(|| panic!("the pane holds the row {name}"))
}

fn row_ids(root: &Root) -> Vec<&'static str> {
    root.menu_rows().into_iter().map(|row| row.id).collect()
}

fn entry_ids(entries: &[MenuEntry]) -> Vec<&'static str> {
    entries
        .iter()
        .map(|entry| match entry {
            MenuEntry::Row(row) => row.id,
            MenuEntry::Separator => "|",
        })
        .collect()
}

fn entry_index(root: &Root, id: &str) -> usize {
    root.menu_entries()
        .iter()
        .position(|entry| matches!(entry, MenuEntry::Row(row) if row.id == id))
        .unwrap_or_else(|| panic!("the menu holds {id}"))
}

/// One command that records `open_request` before the view starts a child.
struct OpenRequestSpy {
    inner: Box<dyn Command>,
    captured: Arc<Mutex<Option<ProcessSpec>>>,
}

impl Command for OpenRequestSpy {
    fn id(&self) -> CommandId {
        self.inner.id()
    }

    fn title(&self) -> &'static str {
        self.inner.title()
    }

    fn group(&self) -> bower_core::Group {
        self.inner.group()
    }

    fn default_keys(&self) -> &'static [&'static str] {
        self.inner.default_keys()
    }

    fn is_ready(&self) -> bool {
        self.inner.is_ready()
    }

    fn in_palette(&self) -> bool {
        self.inner.in_palette()
    }

    fn archive_ok(&self) -> bool {
        self.inner.archive_ok()
    }

    fn ssh_ok(&self) -> bool {
        self.inner.ssh_ok()
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        let outcome = self.inner.run(cx);
        if let Some(spec) = cx.state.open_request.take() {
            *self.captured.lock().expect("the spy lock") = Some(spec);
        }
        outcome
    }
}

/// Handles whose named commands record `open_request` instead of spawning.
fn spy_handles(ids: &[&'static str]) -> (WindowHandles, Arc<Mutex<Option<ProcessSpec>>>) {
    let captured = Arc::new(Mutex::new(None));
    let mut registry = Registry::new();
    let shipped = bower_core::commands::task_commands()
        .into_iter()
        .chain(bower_core::commands::file_commands())
        .chain(bower_core::commands::select_commands())
        .chain(bower_core::commands::tab_commands())
        .chain(bower_core::commands::sidebar_commands())
        .chain(bower_core::commands::view_commands())
        .chain(bower_core::commands::preview_commands())
        .chain(bower_core::preview::archive_commands())
        .chain(bower_core::commands::create_commands())
        .chain(bower_core::commands::metadata_commands())
        .chain(bower_core::commands::trash_commands())
        .chain(bower_core::commands::ssh_commands())
        .chain(bower_core::commands::app_commands())
        .chain(bower_core::commands::root_commands())
        .chain(bower_core::commands::search_commands())
        .chain(bower_core::nav_commands());
    for command in shipped {
        if ids.contains(&command.id().as_str()) {
            let _ = registry.add(Box::new(OpenRequestSpy {
                inner: command,
                captured: Arc::clone(&captured),
            }));
        } else {
            let _ = registry.add(command);
        }
    }
    let keymap = bower_config::Keymap::from_text(
        std::path::Path::new("keymap.toml"),
        bower_config::defaults::KEYMAP_TEXT,
    )
    .expect("the shipped keymap parses");
    let bindings = bower_core::build_keymap(&keymap, &bower_core::full_registry(), "\\")
        .expect("the bindings");
    (
        WindowHandles {
            dispatcher: crate::dispatch::Dispatcher::new(bindings, registry),
            ..handles()
        },
        captured,
    )
}

fn assert_valid_separators(entries: &[MenuEntry], target: MenuTarget) {
    assert!(!entries.is_empty(), "{target:?} menu holds rows");
    let mut previous_separator = true;
    for entry in entries {
        match entry {
            MenuEntry::Separator => {
                assert!(!previous_separator, "{target:?} has adjacent separators");
                previous_separator = true;
            }
            MenuEntry::Row(_) => previous_separator = false,
        }
    }
    assert!(!previous_separator, "{target:?} has a trailing separator");
}

#[test]
fn menu_every_target_uses_live_available_rows_and_valid_separators() {
    let mut root = root();
    let targets = [
        MenuTarget::PaneFile,
        MenuTarget::PaneFolder,
        MenuTarget::PaneArchive,
        MenuTarget::PaneExecutable,
        MenuTarget::PaneEmpty,
        MenuTarget::SidebarFixed,
        MenuTarget::SidebarFolder,
        MenuTarget::SidebarFile,
        MenuTarget::SidebarMore,
        MenuTarget::TabChip(0),
        MenuTarget::TabBar,
    ];
    for target in targets {
        root.open_menu(target, (20.0, 20.0));
        let entries = root.menu_entries();
        assert_valid_separators(&entries, target);
        for entry in &entries {
            let MenuEntry::Row(row) = entry else {
                continue;
            };
            let command = root
                .dispatcher
                .registry
                .get(CommandId(row.id))
                .unwrap_or_else(|| panic!("{target:?} holds a missing command {}", row.id));
            assert!(
                command.available(&root.palette_context),
                "{target:?} shows an unavailable row {}",
                row.id
            );
            assert_eq!(
                row.shortcut,
                root.dispatcher.bindings.shortcut_for(CommandId(row.id)),
                "{target:?} shortcut of {}",
                row.id
            );
        }
    }
}

#[test]
fn menu_pane_targets_follow_the_cursor_kind_archive_and_executable() {
    let mut root = kind_menu_root();
    for (name, target, required, absent) in [
        (
            "plain.txt",
            MenuTarget::PaneFile,
            "file:properties",
            "file:folder-size",
        ),
        (
            "folder",
            MenuTarget::PaneFolder,
            "file:folder-size",
            "file:checksum",
        ),
        (
            "bundle.zip",
            MenuTarget::PaneArchive,
            "archive:browse",
            "file:folder-size",
        ),
        (
            "run.sh",
            MenuTarget::PaneExecutable,
            "file:execute",
            "file:folder-size",
        ),
    ] {
        let index = pane_row(&root, name);
        assert!(root.right_click_pane_row(PaneId(1), index, (10.0, 20.0)));
        assert_eq!(root.menu_target, target, "the target of {name}");
        let ids = row_ids(&root);
        assert!(ids.contains(&required), "{name} shows {required}");
        assert!(!ids.contains(&absent), "{name} hides {absent}");
    }
    let archive_index = pane_row(&root, "bundle.zip");
    assert!(root.right_click_pane_row(PaneId(1), archive_index, (10.0, 20.0)));
    let ids = row_ids(&root);
    assert!(
        ids.contains(&"archive:browse"),
        "an archive shows archive:browse"
    );
    for id in ["file:extract", "file:compress"] {
        assert!(ids.contains(&id), "an archive shows {id}");
    }
    let executable_index = pane_row(&root, "run.sh");
    assert!(root.right_click_pane_row(PaneId(1), executable_index, (10.0, 20.0)));
    assert!(row_ids(&root).contains(&"file:execute"));
}

#[test]
fn menu_sidebar_targets_follow_the_row_kind_and_the_tab_target_uses_the_tab_count() {
    let mut state = state();
    state.sidebar.places = vec![
        place("Home", "home", "/tmp/one", PlaceKind::Fixed),
        place("Work", "dir", "/tmp/one/work", PlaceKind::Favorite),
        place(
            "Notes",
            "file",
            "/tmp/one/notes.txt",
            PlaceKind::FavoriteFile,
        ),
        place("… 1 more", "more", "", PlaceKind::FavoriteFilesMore),
    ];
    let first = state.tabs[0].clone();
    let mut second = first.clone();
    second.id = TabId(2);
    second.title = "two".to_string();
    let mut third = first.clone();
    third.id = TabId(3);
    third.title = "three".to_string();
    state.tabs.push(second);
    state.tabs.push(third);
    let mut root = Root::new(state, Theme::default(), handles());

    root.right_click_sidebar(0, (10.0, 20.0));
    assert_eq!(root.menu_target, MenuTarget::SidebarFixed);
    assert_eq!(
        row_ids(&root),
        vec![
            "sidebar:goto",
            "sidebar:open-in-new-tab",
            "sidebar:favorite-move-up",
            "sidebar:favorite-move-down"
        ]
    );

    let manage = vec![
        "sidebar:goto",
        "sidebar:open-in-new-tab",
        "sidebar:favorite-rename",
        "sidebar:favorite-move-up",
        "sidebar:favorite-move-down",
        "sidebar:favorite-remove",
    ];
    for index in [1usize, 2] {
        root.right_click_sidebar(index, (10.0, 20.0));
        assert_eq!(row_ids(&root), manage, "the favorite rows at index {index}");
    }

    root.right_click_sidebar(3, (10.0, 20.0));
    assert_eq!(root.menu_target, MenuTarget::SidebarMore);
    assert_eq!(row_ids(&root), vec!["sidebar:goto"]);

    root.right_click_tab(1, (30.0, 10.0));
    assert_eq!(root.menu_target, MenuTarget::TabChip(1));
    let ids = row_ids(&root);
    for id in [
        "tab:new",
        "tab:rename",
        "tab:close",
        "tab:close-others",
        "tab:swap",
    ] {
        assert!(ids.contains(&id), "the tab chip menu shows {id}");
    }

    root.right_click_tab_bar((60.0, 10.0));
    assert_eq!(root.menu_target, MenuTarget::TabBar);
    assert_eq!(row_ids(&root), vec!["tab:new"]);

    let mut single = super::root();
    single.right_click_tab(0, (30.0, 10.0));
    assert_eq!(row_ids(&single), vec!["tab:new", "tab:rename"]);
}

#[test]
fn menu_trash_shows_empty_trash_and_a_mount_row_offers_device_rows() {
    let mut state = state();
    state.sidebar.places = vec![
        place("Home", "home", "/tmp/one", PlaceKind::Fixed),
        place("Trash", "trash", "/tmp/trash", PlaceKind::Fixed),
        place("data", "mount", "/mnt/data", PlaceKind::Device),
    ];
    let mut root = Root::new(state, Theme::default(), handles());

    root.right_click_sidebar(0, (10.0, 20.0));
    assert_eq!(
        entry_ids(&root.menu_entries()),
        vec![
            "sidebar:goto",
            "sidebar:open-in-new-tab",
            "|",
            "sidebar:favorite-move-up",
            "sidebar:favorite-move-down"
        ]
    );

    root.right_click_sidebar(1, (10.0, 20.0));
    assert_eq!(root.menu_target, MenuTarget::SidebarFixed);
    assert_eq!(
        entry_ids(&root.menu_entries()),
        vec![
            "sidebar:goto",
            "sidebar:open-in-new-tab",
            "|",
            "sidebar:favorite-move-up",
            "sidebar:favorite-move-down",
            "|",
            "trash:empty"
        ]
    );
    assert!(!row_ids(&root).iter().any(|id| id.starts_with("device:")));

    root.right_click_sidebar(2, (10.0, 20.0));
    assert_eq!(root.menu_target, MenuTarget::SidebarDevice);
    assert_eq!(
        entry_ids(&root.menu_entries()),
        vec![
            "sidebar:goto",
            "sidebar:open-in-new-tab",
            "|",
            "device:unmount",
            "device:eject",
            "|",
            "sidebar:favorite-move-up",
            "sidebar:favorite-move-down"
        ]
    );
}

#[test]
fn menu_pane_rows_hide_open_rows_for_multiple_marks_and_keep_compress() {
    let mut root = kind_menu_root();
    for name in ["plain.txt", "folder", "bundle.zip", "run.sh"] {
        root.state
            .marks
            .insert(Location::new_local("/tmp/menu").join(name));
    }
    for (name, target) in [
        ("plain.txt", MenuTarget::PaneFile),
        ("folder", MenuTarget::PaneFolder),
        ("bundle.zip", MenuTarget::PaneArchive),
        ("run.sh", MenuTarget::PaneExecutable),
    ] {
        let index = pane_row(&root, name);
        assert!(root.right_click_pane_row(PaneId(1), index, (10.0, 20.0)));
        assert_eq!(root.menu_target, target);
        let ids = row_ids(&root);
        for hidden in ["pane:enter", "file:open-with", "preview:open"] {
            assert!(!ids.contains(&hidden), "{name} hides {hidden}");
        }
        assert!(ids.contains(&"file:compress"), "{name} keeps file:compress");
    }
    let archive = pane_row(&root, "bundle.zip");
    assert!(root.right_click_pane_row(PaneId(1), archive, (10.0, 20.0)));
    let ids = row_ids(&root);
    assert!(ids.contains(&"archive:browse"));
    assert!(ids.contains(&"file:extract"));
    let executable = pane_row(&root, "run.sh");
    assert!(root.right_click_pane_row(PaneId(1), executable, (10.0, 20.0)));
    assert!(row_ids(&root).contains(&"file:execute"));

    let mut single = kind_menu_root();
    single
        .state
        .marks
        .insert(Location::new_local("/tmp/menu/plain.txt"));
    let index = pane_row(&single, "plain.txt");
    assert!(single.right_click_pane_row(PaneId(1), index, (10.0, 20.0)));
    let ids = row_ids(&single);
    assert!(ids.contains(&"pane:enter"));
    assert!(ids.contains(&"file:open-with"));
    assert!(ids.contains(&"preview:open"));
}

#[test]
fn menu_archive_context_hides_write_rows_and_keeps_read_rows() {
    let mut root = kind_menu_root();
    let archive = pane_row(&root, "bundle.zip");
    assert!(root.right_click_pane_row(PaneId(1), archive, (10.0, 20.0)));
    root.palette_context = PaletteContext::archive();
    let ids = row_ids(&root);
    assert!(!ids.contains(&"file:trash"));
    assert!(!ids.contains(&"file:rename"));
    assert!(ids.contains(&"file:yank"));
    assert!(ids.contains(&"file:copy-path"));
}

#[test]
fn menu_shortcuts_follow_the_live_bindings() {
    let mut root = root();
    root.open_menu(MenuTarget::PaneFile, (20.0, 20.0));
    let entries = root.menu_entries();
    let mut buttons = 0;
    for entry in &entries {
        let MenuEntry::Row(row) = entry else {
            continue;
        };
        assert_eq!(
            row.shortcut,
            root.dispatcher.bindings.shortcut_for(CommandId(row.id))
        );
        if row.shortcut.is_some() {
            buttons += 1;
        }
    }
    assert!(buttons > 0, "the menu shows live shortcut text");
    let properties = entries
        .iter()
        .find_map(|entry| match entry {
            MenuEntry::Row(row) if row.id == "file:properties" => row.shortcut.clone(),
            _ => None,
        })
        .expect("the properties row has a shortcut");
    assert_eq!(properties, "C-i");
}

#[gpui_kit::test]
fn keyboard_sidebar_menu_forms_a_card_over_the_selected_row(cx: &mut TestAppContext) {
    let mut state = state();
    state.focus = FocusId::Sidebar;
    state.sidebar.places = vec![
        place("Home", "home", "/tmp", PlaceKind::Fixed),
        place("Work", "dir", "/tmp/work", PlaceKind::Favorite),
    ];
    state.sidebar.cursor = 1;
    let root = Root::new(state, Theme::default(), handles());
    let (window, view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        let row = window.find(("sidebar-row", 1usize)).bounds();
        window.press(",", cx);
        window.press(",", cx);
        window.render_frame(cx);
        let card = window.find(("menu-panel", 0usize)).bounds();
        assert!((card.left().as_f32() - row.left().as_f32()).abs() < 1.0);
        assert!((card.top().as_f32() - row.top().as_f32()).abs() < 1.0);
        assert!((card.size.width.as_f32() - row.size.width.as_f32()).abs() < 1.0);
        assert!(window.try_find("menu-header").is_some());
        view.read_with(cx, |root, _| {
            assert!(root.menu_keyboard);
            assert!(root.menu_width.is_some());
            assert!(root.notifier.is_empty());
        });
    })
    .unwrap();
}

#[test]
fn menu_keyboard_open_uses_the_focused_region_target_and_anchor() {
    let mut pane = root();
    assert!(pane.on_key("M", true, false, false));
    assert!(pane.state.menu_open);
    assert_eq!(pane.menu_target, MenuTarget::PaneFile);
    assert_eq!(pane.menu_anchor, Some(pane.keyboard_menu_anchor()));
    assert_eq!(pane.overlay, Overlay::Menu);

    let mut folder = kind_menu_root();
    let index = pane_row(&folder, "folder");
    folder
        .state
        .active_tab_mut()
        .and_then(Tab::focused_mut)
        .expect("the tab holds a pane")
        .cursor = index;
    assert!(folder.on_key("M", true, false, false));
    assert_eq!(folder.menu_target, MenuTarget::PaneFolder);

    let mut empty = empty_menu_root();
    assert!(empty.on_key("M", true, false, false));
    assert_eq!(empty.menu_target, MenuTarget::PaneEmpty);
    assert!(row_ids(&empty).contains(&"file:create-dir"));

    let mut state = state();
    state.focus = FocusId::Sidebar;
    state.sidebar.places = vec![place("Home", "home", "/tmp/one", PlaceKind::Fixed)];
    let mut sidebar = Root::new(state, Theme::default(), handles());
    assert!(sidebar.on_key("M", true, false, false));
    assert_eq!(sidebar.menu_target, MenuTarget::SidebarFixed);
    let sidebar_style = crate::surface::resolve(&sidebar.theme, "sidebar");
    let heading_height = sidebar_style.heading.size
        + sidebar_style.heading.margin_top.as_f32()
        + sidebar_style.heading.padding_top.as_f32()
        + sidebar_style.heading.border_width.as_f32();
    assert_eq!(
        sidebar.menu_anchor,
        Some((24.0, 96.0 + heading_height)),
        "the first sidebar row sits below the Places heading"
    );
    assert!(sidebar.on_key("Esc", false, false, false));
    assert!(!sidebar.state.menu_open);
    assert_eq!(sidebar.menu_anchor, None);
    assert_eq!(sidebar.menu_hover, None);
    assert_eq!(sidebar.state.menu_cursor, 0);
    assert_eq!(sidebar.menu_first, 0);
    assert_eq!(sidebar.state.focus, FocusId::Sidebar);
    assert_eq!(sidebar.overlay, Overlay::None);
}

#[test]
fn menu_keyboard_navigation_skips_separators_and_follows_the_window() {
    let mut root = root();
    root.open_menu(MenuTarget::PaneEmpty, (20.0, 20.0));
    root.refresh_overlays();
    let entries = root.menu_entries();
    let rows: Vec<usize> = entries
        .iter()
        .enumerate()
        .filter_map(|(index, entry)| matches!(entry, MenuEntry::Row(_)).then_some(index))
        .collect();
    assert!(rows.len() > 15);
    assert!(
        entries
            .iter()
            .any(|entry| matches!(entry, MenuEntry::Separator))
    );
    assert_eq!(root.state.menu_cursor, rows[0]);
    let mut last = rows[0];
    for &expected in rows.iter().skip(1).take(14) {
        assert!(root.on_key("j", false, false, false));
        assert_eq!(root.state.menu_cursor, expected);
        assert!(expected > last);
        last = expected;
        let panel = root.menu_panel();
        assert!(panel.window().len() <= crate::menu::MENU_WINDOW_ROWS);
        assert!(panel.cursor >= panel.first);
        assert!(panel.cursor < panel.first + crate::menu::MENU_WINDOW_ROWS);
    }
    assert!(root.menu_first > 0, "the window follows the cursor");
    let before = last;
    assert!(root.on_key("k", false, false, false));
    assert!(root.state.menu_cursor < before);
    let panel = root.menu_panel();
    assert!(matches!(
        panel.rows.get(panel.cursor),
        Some(MenuEntry::Row(_))
    ));
}

#[test]
fn menu_command_opens_its_panel_and_clears_other_overlay_flags() {
    let mut root = root();
    root.open_menu(MenuTarget::PaneFile, (20.0, 20.0));
    let index = entry_index(&root, "file:properties");
    root.state.menu_cursor = index;
    root.state.palette_open = true;
    root.state.tasks_open = true;
    root.state.undo_history_open = true;
    root.state.favorite_files_open = true;
    root.state.checksums = vec![bower_core::state::ChecksumRow {
        at: Location::new_local("/tmp/one/alpha.txt"),
        digest: "abcd".to_string(),
    }];
    assert!(root.on_key("Enter", false, false, false));
    assert!(root.state.properties_open);
    assert!(!root.state.menu_open);
    assert!(!root.state.palette_open);
    assert!(!root.state.tasks_open);
    assert!(!root.state.undo_history_open);
    assert!(!root.state.favorite_files_open);
    assert!(root.state.checksums.is_empty());
    assert_eq!(root.overlay, Overlay::Properties);
}

#[test]
fn menu_input_command_closes_the_menu_before_the_input_row() {
    let mut root = root();
    root.open_menu(MenuTarget::PaneEmpty, (20.0, 20.0));
    let index = entry_index(&root, "file:create-dir");
    root.state.menu_cursor = index;
    root.refresh_overlays();
    assert!(root.on_key("Enter", false, false, false));
    assert!(!root.state.menu_open);
    assert_eq!(root.menu_anchor, None);
    assert!(root.input.is_some());
    assert_eq!(
        root.input_origin.map(|id| id.as_str()),
        Some("file:create-dir")
    );
    assert_eq!(root.overlay, Overlay::Input);
}

#[test]
fn menu_esc_closes_the_menu() {
    let mut root = root();
    root.open_menu(MenuTarget::PaneFile, (20.0, 20.0));
    root.menu_hover = Some(2);
    root.menu_first = 1;
    assert!(root.on_key("Esc", false, false, false));
    assert!(!root.state.menu_open);
    assert_eq!(root.state.menu_cursor, 0);
    assert_eq!(root.menu_anchor, None);
    assert_eq!(root.menu_hover, None);
    assert_eq!(root.menu_first, 0);
    assert_eq!(root.overlay, Overlay::None);
}

#[gpui_kit::test]
fn menu_pointer_hover_moves_the_cursor_and_follows_the_window(cx: &mut TestAppContext) {
    let mut root = root();
    root.open_menu(MenuTarget::PaneEmpty, (40.0, 40.0));
    root.refresh_overlays();
    let (window, view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        window.hover(("menu-row", 2usize), cx);
        view.read_with(cx, |root, _| {
            assert_eq!(root.state.menu_cursor, 2);
            assert_eq!(root.menu_hover, Some(2));
        });
        view.update(cx, |root, cx| {
            root.hover_menu_row(12, true);
            cx.notify();
        });
        window.render_frame(cx);
        window.render_frame(cx);
        view.read_with(cx, |root, _| {
            assert_eq!(root.state.menu_cursor, 12);
            assert_eq!(root.menu_first, 3);
            let panel = root.menu_panel();
            assert_eq!(panel.window().len(), crate::menu::MENU_WINDOW_ROWS);
            assert!(panel.first <= panel.cursor);
            assert!(panel.cursor < panel.first + crate::menu::MENU_WINDOW_ROWS);
        });
        window.hover(("menu-row", 12usize), cx);
        view.read_with(cx, |root, _| {
            assert_eq!(root.state.menu_cursor, 12);
            assert_eq!(root.menu_hover, Some(12));
        });
    })
    .unwrap();
}

#[gpui_kit::test]
fn menu_pointer_click_runs_the_row_and_opens_the_input_row(cx: &mut TestAppContext) {
    let mut root = root();
    root.open_menu(MenuTarget::PaneEmpty, (40.0, 40.0));
    root.refresh_overlays();
    let index = entry_index(&root, "file:create-dir");
    let (window, view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        window.click(("menu-row", index), cx);
        view.read_with(cx, |root, _| {
            assert!(!root.state.menu_open);
            assert!(root.input.is_some());
            assert_eq!(
                root.input_origin.map(|id| id.as_str()),
                Some("file:create-dir")
            );
            assert_eq!(root.overlay, Overlay::Input);
        });
    })
    .unwrap();
}

#[gpui_kit::test]
fn menu_outside_click_closes_the_menu(cx: &mut TestAppContext) {
    let mut root = root();
    root.open_menu(MenuTarget::PaneFile, (40.0, 40.0));
    root.refresh_overlays();
    let (window, view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        click_at(window, point(px(4.0), px(4.0)), cx);
        view.read_with(cx, |root, _| {
            assert!(!root.state.menu_open);
            assert_eq!(root.menu_anchor, None);
            assert_eq!(root.overlay, Overlay::None);
        });
    })
    .unwrap();
}

#[test]
fn menu_anchor_clamps_inside_the_window_with_an_eight_pixel_margin() {
    let window = (800.0, 600.0);
    let menu = (220.0, 200.0);
    assert_eq!(crate::menu::MENU_WINDOW_MARGIN, 8.0);
    assert_eq!(
        crate::menu::clamp_menu_origin((0.0, 0.0), menu, window),
        (8.0, 8.0),
        "top left clamp"
    );
    assert_eq!(
        crate::menu::clamp_menu_origin((-50.0, 300.0), menu, window),
        (8.0, 300.0),
        "left clamp"
    );
    assert_eq!(
        crate::menu::clamp_menu_origin((800.0, 300.0), menu, window),
        (572.0, 300.0),
        "right clamp"
    );
    assert_eq!(
        crate::menu::clamp_menu_origin((300.0, 600.0), menu, window),
        (300.0, 392.0),
        "bottom clamp"
    );
    assert_eq!(
        crate::menu::clamp_menu_origin((1000.0, 1000.0), menu, window),
        (572.0, 392.0),
        "right and bottom clamp"
    );
}

#[gpui_kit::test]
fn menu_window_draws_at_most_ten_rows(cx: &mut TestAppContext) {
    let mut root = root();
    root.open_menu(MenuTarget::PaneEmpty, (40.0, 40.0));
    root.refresh_overlays();
    let (window, view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        assert!(window.try_find(("menu-panel", 0usize)).is_some());
        let entries = view.read_with(cx, |root, _| root.menu_entries().len());
        assert!(entries > crate::menu::MENU_WINDOW_ROWS);
        let drawn = (0..crate::menu::MENU_WINDOW_ROWS + 2)
            .filter(|index| window.try_find(("menu-row", *index)).is_some())
            .count();
        assert!(drawn <= crate::menu::MENU_WINDOW_ROWS);
        assert!(window.try_find(("menu-row", 10usize)).is_none());
    })
    .unwrap();
}

/// Assert that the spy took the open request and no child started.
fn assert_no_child_started(root: &Root) {
    assert!(root.notifier.is_empty(), "the spy starts no child");
    assert!(
        root.state.open_request.is_none(),
        "the spy takes the open request before the view starts it"
    );
}

/// Assert that the open-with chooser is open and offers the custom row.
fn assert_open_with_chooser(root: &Root) {
    assert!(!root.state.menu_open);
    assert_eq!(root.overlay, Overlay::OpenWith);
    assert!(root.open_with.as_ref().is_some_and(|state| state.open));
    assert!(root.state.open_request.is_none());
}

/// Assert that the custom-command input prompt is open and waits for a program.
fn assert_open_with_prompt(root: &Root) {
    assert!(!root.state.menu_open);
    assert_eq!(root.overlay, Overlay::Input);
    assert!(
        root.input
            .as_ref()
            .is_some_and(|spec| spec.prompt == "Custom command")
    );
    assert_eq!(
        root.input_origin.map(|id| id.as_str()),
        Some("file:open-with-custom")
    );
    assert!(root.state.open_request.is_none());
}

/// Submit one open-with program in the input row.
fn submit_open_with(root: &mut Root, text: &str) {
    root.input_text = text.to_string();
    root.input_cursor = root.input_text.chars().count();
    assert!(root.on_key("Enter", false, false, false));
    assert!(root.input.is_none(), "the prompt closes on the answer");
    assert!(root.input_origin.is_none());
    assert_eq!(root.overlay, Overlay::None);
    assert_no_child_started(root);
}

#[gpui_kit::test]
fn pane_double_click_on_a_symlink_to_a_file_requests_open(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let storage = bower_fs::Local::new();
    let at = Location::new_local(dir.path());
    let real = at.join("real.txt");
    let link = at.join("link.txt");
    storage.write(&real, b"data").expect("the real file");
    storage.symlink(&real, &link).expect("the file symlink");
    let listing = storage.read_dir(&at).expect("the directory listing");
    let link_index = listing
        .entries
        .iter()
        .position(|entry| entry.name_lossy() == "link.txt")
        .expect("the symlink row");
    assert_eq!(listing.entries[link_index].kind, Kind::Symlink);
    let state = AppState::new(Tab::new(TabId(1), Pane::new(PaneId(1), listing)));
    let (window_handles, captured) = spy_handles(&["pane:enter"]);
    let root = Root::new(state, Theme::default(), window_handles);
    let (window, view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        window.double_click(("row", link_index), cx);
        view.read_with(cx, |root, _| {
            let pane = focus_pane(&root.state).expect("the tab holds a pane");
            assert_eq!(pane.at, at, "a file symlink stays in the folder");
            assert_eq!(pane.cursor, link_index);
            assert_no_child_started(root);
        });
    })
    .unwrap();
    let spec = captured
        .lock()
        .expect("the spy lock")
        .take()
        .expect("the symlink open request");
    assert_eq!(spec.program, "sh");
    assert_eq!(spec.mode, bower_core::SpawnMode::Detached);
    assert_eq!(spec.cwd.as_path(), dir.path());
    let link_text = link.to_string();
    assert_eq!(
        spec.args.last().map(String::as_str),
        Some(link_text.as_str())
    );
}

#[gpui_kit::test]
fn pane_menu_open_with_pointer_sets_the_request_and_closes_the_prompt(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let storage = bower_fs::Local::new();
    let at = Location::new_local(dir.path());
    storage.write(&at.join("a.txt"), b"data").expect("the file");
    let listing = storage.read_dir(&at).expect("the directory listing");
    let plain = listing
        .entries
        .iter()
        .position(|entry| entry.name_lossy() == "a.txt")
        .expect("the file row");
    let state = AppState::new(Tab::new(TabId(1), Pane::new(PaneId(1), listing)));
    let (window_handles, captured) = spy_handles(&["file:open-with"]);
    let root = Root::new(state, Theme::default(), window_handles);
    let (window, view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        window.right_click(("row", plain), cx);
        window.render_frame(cx);
        window.render_frame(cx);
        let index = view.read_with(cx, |root, _| entry_index(root, "file:open-with"));
        window.click(("menu-row", index), cx);
        window.render_frame(cx);
        view.read_with(cx, |root, _| assert_open_with_chooser(root));
        let custom = view.read_with(cx, |root, _| {
            root.open_with
                .as_ref()
                .expect("the open-with chooser")
                .custom_row()
        });
        window.click(("open-with-row", custom), cx);
        window.render_frame(cx);
        view.read_with(cx, |root, _| assert_open_with_prompt(root));
        view.update(cx, |root, _| submit_open_with(root, "mpv --loop"));
    })
    .unwrap();
    let spec = captured
        .lock()
        .expect("the spy lock")
        .take()
        .expect("the open-with request");
    assert_eq!(spec.program, "sh");
    assert_eq!(spec.mode, bower_core::SpawnMode::Detached);
    assert_eq!(spec.cwd.as_path(), dir.path());
    let path = at.join("a.txt").to_string();
    assert_eq!(
        spec.args,
        vec![
            "-c".to_string(),
            "mpv --loop \"$1\"".to_string(),
            "sh".to_string(),
            path,
        ]
    );
}

/// Press the double-comma context-menu chord.
fn open_keyboard_menu_with_commas(root: &mut Root) {
    assert!(root.on_key(",", false, false, false));
    assert!(root.on_key(",", false, false, false));
}

#[gpui_kit::test]
fn context_menu_opens_with_two_comma_keys_in_a_live_window(cx: &mut TestAppContext) {
    let root = root();
    let (window, view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.press(",", cx);
        window.press(",", cx);
        window.render_frame(cx);
        view.read_with(cx, |root, _| {
            assert!(root.state.menu_open);
            assert_eq!(root.overlay, Overlay::Menu);
            assert!(root.notifier.is_empty());
        });
        assert!(window.try_find(("menu-panel", 0usize)).is_some());
    })
    .unwrap();
}

#[test]
fn context_menu_reopens_after_escape_cancel() {
    let mut root = root();
    open_keyboard_menu_with_commas(&mut root);
    assert!(root.state.menu_open);
    assert!(root.on_key("Esc", false, false, false));
    assert!(!root.state.menu_open);
    assert!(root.notifier.is_empty());
    open_keyboard_menu_with_commas(&mut root);
    assert!(root.state.menu_open);
    assert_eq!(root.overlay, Overlay::Menu);
    assert!(root.notifier.is_empty());
}

#[gpui_kit::test]
fn context_menu_reopens_after_outside_click_cancel(cx: &mut TestAppContext) {
    let mut root = root();
    open_keyboard_menu_with_commas(&mut root);
    let (window, view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        click_at(window, point(px(4.0), px(4.0)), cx);
        view.update(cx, |root, cx| {
            assert!(!root.state.menu_open);
            assert!(root.notifier.is_empty());
            open_keyboard_menu_with_commas(root);
            assert!(root.state.menu_open);
            assert_eq!(root.overlay, Overlay::Menu);
            assert!(root.notifier.is_empty());
            cx.notify();
        });
        window.render_frame(cx);
        window.render_frame(cx);
        assert!(window.try_find(("menu-panel", 0usize)).is_some());
    })
    .unwrap();
}

#[test]
fn context_menu_reopens_after_canceling_a_menu_action() {
    let mut root = empty_menu_root();
    root.open_menu(MenuTarget::PaneEmpty, (20.0, 20.0));
    root.refresh_overlays();
    let index = entry_index(&root, "file:create-dir");
    root.state.menu_cursor = index;
    root.refresh_overlays();
    assert!(root.on_key("Enter", false, false, false));
    assert!(root.input.is_some());
    assert!(root.on_key("Esc", false, false, false));
    assert!(root.input.is_none());
    assert!(root.notifier.is_empty());
    open_keyboard_menu_with_commas(&mut root);
    assert!(root.state.menu_open);
    assert_eq!(root.overlay, Overlay::Menu);
    assert!(root.notifier.is_empty());
}

/// Draw two frames so a freshly opened test window settles.
fn render_two_frames(window: &mut Window, cx: &mut App) {
    window.render_frame(cx);
    window.render_frame(cx);
}

/// Move one menu row into the ten-row window and click it.
fn move_menu_cursor_and_click(
    window: &mut Window,
    view: &Entity<Root>,
    cx: &mut App,
    index: usize,
) {
    view.update(cx, |root, cx| {
        root.state.menu_cursor = index;
        root.menu_first = index.saturating_sub(crate::menu::MENU_WINDOW_ROWS - 1);
        cx.notify();
    });
    window.render_frame(cx);
    window.render_frame(cx);
    assert!(window.try_find(("menu-row", index)).is_some());
    window.click(("menu-row", index), cx);
    window.render_frame(cx);
}

struct MenuClipboard {
    copied: Mutex<Option<String>>,
}

impl bower_core::Clipboard for MenuClipboard {
    fn copy(&self, text: &str) -> bower_shared::Result<Option<()>> {
        match self.copied.lock() {
            Ok(mut copied) => *copied = Some(text.to_string()),
            Err(_) => return Ok(None),
        }
        Ok(Some(()))
    }

    fn paste(&self) -> bower_shared::Result<Option<String>> {
        Ok(self.copied.lock().ok().and_then(|copied| copied.clone()))
    }
}

#[gpui_kit::test]
fn pane_empty_right_click_pointer_opens_the_view_mode_menu(cx: &mut TestAppContext) {
    let root = empty_menu_root();
    let (window, view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        let size = window.viewport_size();
        let at = point(
            px(size.width.as_f32() * 0.6),
            px(size.height.as_f32() * 0.7),
        );
        window.pointer_down(at, MouseButton::Right, cx);
        window.pointer_up(at, MouseButton::Right, cx);
        window.render_frame(cx);
        let index = view.read_with(cx, |root, _| {
            assert_eq!(root.menu_target, MenuTarget::PaneEmpty);
            assert!(root.state.menu_open);
            let ids = row_ids(root);
            for id in ["view:mode-icons", "view:mode-details", "view:mode-columns"] {
                assert!(ids.contains(&id), "the empty-pane menu shows {id}");
            }
            entry_index(root, "view:mode-icons")
        });
        move_menu_cursor_and_click(window, &view, cx, index);
        view.read_with(cx, |root, _| {
            let pane = focus_pane(&root.state).expect("the pane");
            assert_eq!(pane.view_mode, bower_config::ViewMode::Icons);
        });
    })
    .unwrap();
}

#[gpui_kit::test]
fn pane_menu_properties_pointer_opens_dialog_and_copies_a_field(cx: &mut TestAppContext) {
    let mut root = kind_menu_root();
    let clipboard = Arc::new(MenuClipboard {
        copied: Mutex::new(None),
    });
    root.clipboard = clipboard.clone();
    let plain = pane_row(&root, "plain.txt");
    let (window, view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        render_two_frames(window, cx);
        window.right_click(("row", plain), cx);
        window.render_frame(cx);
        let index = view.read_with(cx, |root, _| entry_index(root, "file:properties"));
        move_menu_cursor_and_click(window, &view, cx, index);
        window.render_frame(cx);
        let expected = view.read_with(cx, |root, _| {
            assert_eq!(root.overlay, Overlay::Properties);
            assert!(root.state.properties_open);
            root.properties
                .fields
                .get(2)
                .map(|field| field.value.clone())
                .expect("the location field")
        });
        assert!(window.try_find("properties-close").is_some());
        window.click(("properties-field", 2usize), cx);
        assert_eq!(
            clipboard
                .copied
                .lock()
                .ok()
                .and_then(|copied| copied.clone()),
            Some(expected)
        );
        window.click("properties-close", cx);
        window.render_frame(cx);
        view.read_with(cx, |root, _| {
            assert!(!root.state.properties_open);
            assert_eq!(root.overlay, Overlay::None);
        });
    })
    .unwrap();
}

#[gpui_kit::test]
fn columns_enter_and_l_open_a_file_with_pane_enter(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let storage = bower_fs::Local::new();
    let at = Location::new_local(dir.path());
    storage.write(&at.join("note.txt"), b"hello").unwrap();
    let listing = storage.read_dir(&at).expect("the directory listing");
    let row = listing
        .entries
        .iter()
        .position(|entry| entry.name_lossy() == "note.txt")
        .expect("the file row");
    let mut pane = Pane::new(PaneId(1), listing);
    pane.view_mode = bower_config::ViewMode::Columns;
    pane.cursor = row;
    let state = AppState::new(Tab::new(TabId(1), pane));
    let (window_handles, captured) = spy_handles(&["pane:enter"]);
    let mut root = Root::new(state, Theme::default(), window_handles);
    root.state.focus = FocusId::Pane(PaneId(1));
    root.opener_rules = bower_config::config::Opener::default().rules;
    assert!(root.on_key("Enter", false, false, false));
    let spec = captured
        .lock()
        .expect("the spy lock")
        .take()
        .expect("Enter dispatches pane:enter for a file in Columns view");
    assert!(spec.args.iter().any(|arg| arg.contains("note.txt")));
    assert!(root.on_key("l", false, false, false));
    let spec = captured
        .lock()
        .expect("the spy lock")
        .take()
        .expect("l dispatches pane:enter for a file in Columns view");
    assert!(spec.args.iter().any(|arg| arg.contains("note.txt")));
    assert!(root.on_key("Right", false, false, false));
    assert!(captured.lock().expect("the spy lock").is_some());
    let _ = cx;
}

#[gpui_kit::test]
fn hidden_tab_bar_keeps_the_pane_menu_anchor_on_the_selected_row(cx: &mut TestAppContext) {
    let at = Location::new_local("/tmp/hidden-tab-anchor");
    let listing = Listing {
        at,
        entries: Arc::from(vec![Entry::file("a.txt"), Entry::file("b.txt")]),
        generation: 0,
        readable: true,
        truncated: false,
    };
    let state = AppState::new(Tab::new(TabId(1), Pane::new(PaneId(1), listing)));
    let mut root = Root::new(state, Theme::default(), handles());
    root.state.auto_hide_single_tab = true;
    root.state.focus = FocusId::Pane(PaneId(1));
    let (window, view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        render_two_frames(window, cx);
        let row = window.find(("row", 0usize)).bounds();
        view.read_with(cx, |root, _| {
            let anchor = root.keyboard_menu_anchor();
            assert!(
                (anchor.1 - row.bottom().as_f32()).abs() < 1.0,
                "hidden tab bar anchor {anchor:?} stays at row bottom {}",
                row.bottom().as_f32()
            );
        });
    })
    .unwrap();
}
