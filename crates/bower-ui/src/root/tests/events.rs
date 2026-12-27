use super::overlays::live_window;
use super::*;

use bower_config::ServerRow;
use bower_core::frecency::FrecencyRow;
use bower_core::{
    CmdCtx, Command, CommandId, FocusId as CoreFocusId, Group, Outcome, Registry, SshSessionEntry,
    SshState,
};
use bower_fs::{Local, Storage};
use bower_shared::SshSession;

use crate::gpui_prelude::test::TestWindowExt;
use crate::gpui_prelude::{AppContext, TestAppContext};

/// Run one fallible test expression or fail the test without a panic call.
macro_rules! checked {
    ($expr:expr) => {
        match $expr {
            Ok(value) => value,
            Err(error) => {
                assert!(false, "unexpected error: {error:?}");
                return;
            }
        }
    };
}

/// One root over a real directory, so a received path does not match the
/// initial tab.
fn root_elsewhere(dir: &tempfile::TempDir) -> Result<Root, bower_shared::BowerError> {
    let storage = bower_fs::Local::new();
    let at = Location::new_local(dir.path());
    let listing = storage.read_dir(&at)?;
    let state = AppState::new(Tab::new(TabId(1), Pane::new(PaneId(1), listing)));
    Ok(Root::new(state, Theme::default(), handles()))
}

/// One target directory with a file and its location.
fn properties_target() -> Result<(tempfile::TempDir, PathBuf, Location), Box<dyn std::error::Error>>
{
    let target = tempfile::tempdir()?;
    let storage = bower_fs::Local::new();
    let target_at = Location::new_local(target.path());
    storage.write(&target_at.join("notes.txt"), b"hello")?;
    let file = target.path().join("notes.txt");
    Ok((target, file, target_at))
}

/// Assert one active tab shows `target_at` and give its pane.
fn active_pane_is(root: &Root, target_at: &Location) -> bool {
    root.state
        .active_tab()
        .and_then(Tab::focused)
        .is_some_and(|pane| pane.at == *target_at)
}

#[gpui_kit::test]
fn events_open_paths_opens_a_directory_and_focuses_a_file_cursor(cx: &mut TestAppContext) {
    let start = checked!(tempfile::tempdir());
    let target = checked!(tempfile::tempdir());
    let storage = bower_fs::Local::new();
    let target_at = Location::new_local(target.path());
    checked!(storage.write(&target_at.join("notes.txt"), b"hello"));
    checked!(storage.create_dir(&target_at.join("sub")));
    let root = checked!(root_elsewhere(&start));
    let (window, view) = live_window(root, cx);
    checked!(cx.update_window(window, |_, window, cx| {
        view.update(cx, |root, cx| {
            root.handle_external_event(
                ExternalEvent::OpenPaths(vec![target.path().to_path_buf()]),
                window,
                cx,
            );
        });
        view.read_with(cx, |root, _| {
            assert_eq!(root.state.tabs.len(), 2);
            assert_eq!(root.state.active, 1);
            assert!(active_pane_is(root, &target_at));
            let pane = root.state.active_tab().and_then(Tab::focused);
            assert_eq!(pane.map(|pane| pane.cursor), Some(0));
        });
        view.update(cx, |root, cx| {
            root.handle_external_event(
                ExternalEvent::OpenPaths(vec![target.path().join("notes.txt")]),
                window,
                cx,
            );
        });
        view.read_with(cx, |root, _| {
            assert_eq!(root.state.tabs.len(), 2, "the single path focuses its tab");
            let pane = root.state.active_tab().and_then(Tab::focused);
            let index = pane.and_then(|pane| {
                pane.listing
                    .entries
                    .iter()
                    .position(|entry| entry.name_lossy() == "notes.txt")
            });
            assert!(index.is_some());
            assert_eq!(
                pane.map(|pane| pane.cursor),
                index,
                "the cursor lands on the received file"
            );
            assert!(active_pane_is(root, &target_at));
        });
    }));
}

#[gpui_kit::test]
fn events_open_paths_inherits_pane_defaults(cx: &mut TestAppContext) {
    let start = checked!(tempfile::tempdir());
    let target = checked!(tempfile::tempdir());
    let storage = bower_fs::Local::new();
    let target_at = Location::new_local(target.path());
    checked!(storage.write(&target_at.join("notes.txt"), b"hello"));
    let mut root = checked!(root_elsewhere(&start));
    root.state.config.pane_defaults = bower_core::PaneDefaults {
        show_hidden: true,
        sort: bower_fs::SortKey::Size,
        reverse: true,
        details_columns: vec![
            bower_config::DetailsColumn::Size,
            bower_config::DetailsColumn::Modified,
        ],
        ..bower_core::PaneDefaults::default()
    };
    let (window, view) = live_window(root, cx);
    checked!(cx.update_window(window, |_, window, cx| {
        view.update(cx, |root, cx| {
            root.handle_external_event(
                ExternalEvent::OpenPaths(vec![target.path().to_path_buf()]),
                window,
                cx,
            );
        });
        view.read_with(cx, |root, _| {
            let pane = root.state.active_tab().and_then(Tab::focused);
            assert!(pane.is_some_and(|pane| pane.show_hidden));
            assert_eq!(pane.map(|pane| pane.sort), Some(bower_fs::SortKey::Size));
            assert!(pane.is_some_and(|pane| pane.reverse));
        });
    }));
}

#[gpui_kit::test]
fn events_show_properties_loads_an_unvisited_parent(cx: &mut TestAppContext) {
    let start = checked!(tempfile::tempdir());
    let (_target, file, target_at) = checked!(properties_target());
    let file_at = Location::new_local(&file);
    let root = checked!(root_elsewhere(&start));
    let (window, view) = live_window(root, cx);
    checked!(cx.update_window(window, |_, window, cx| {
        view.update(cx, |root, cx| {
            root.handle_external_event(ExternalEvent::ShowProperties(vec![file]), window, cx);
        });
        view.read_with(cx, |root, _| {
            assert!(root.state.properties_open);
            assert_eq!(root.state.properties, vec![file_at]);
            assert_eq!(root.state.tabs.len(), 2, "the parent tab opens first");
            assert!(active_pane_is(root, &target_at));
            assert_eq!(root.properties.rows.len(), 1);
            assert_eq!(root.properties.rows[0].kind, "file");
            assert_eq!(root.properties.rows[0].size, "5 B");
            assert_ne!(root.properties.rows[0].mode, "-");
        });
    }));
}

#[gpui_kit::test]
fn events_show_properties_clears_an_open_palette(cx: &mut TestAppContext) {
    let start = checked!(tempfile::tempdir());
    let (_target, file, _target_at) = checked!(properties_target());
    let root = checked!(root_elsewhere(&start));
    let (window, view) = live_window(root, cx);
    checked!(cx.update_window(window, |_, window, cx| {
        view.update(cx, |root, cx| {
            root.state.palette_open = true;
            root.overlay = Overlay::Palette;
            root.handle_external_event(ExternalEvent::ShowProperties(vec![file]), window, cx);
        });
        view.read_with(cx, |root, _| {
            assert!(!root.state.palette_open);
            assert!(root.state.properties_open);
            assert_eq!(root.overlay, Overlay::Properties);
        });
    }));
}

#[gpui_kit::test]
fn events_activate_raises_the_window_without_a_state_change(cx: &mut TestAppContext) {
    let start = checked!(tempfile::tempdir());
    let root = checked!(root_elsewhere(&start));
    let (handle, view) = live_window(root, cx);
    checked!(cx.update_window(handle, |_, window, cx| {
        let before = view.read_with(cx, |root, _| {
            (root.state.tabs.len(), root.state.active, root.overlay)
        });
        view.update(cx, |root, cx| {
            root.handle_external_event(ExternalEvent::Activate, window, cx);
        });
        view.read_with(cx, |root, _| {
            let after = (root.state.tabs.len(), root.state.active, root.overlay);
            assert_eq!(before, after);
        });
    }));
}

/// One valid loaded config with every live reload surface changed.
fn custom_loaded() -> bower_config::Loaded {
    let config_text = "[general]\nshow_hidden = true\nsort = \"size\"\nreverse = true\nlinemode = \"size\"\nratio = [0.30, 0.70]\nconfirm_delete = \"never\"\nhint_delay = 450\n\n[elevation]\nenabled = false\ntimeout_seconds = 7\n\n[operations]\nundo_limit = 12\nundo_max_age_days = 5\n\n[archive]\nextract_beside = false\n\n[search]\nrecursive_engine = \"rg\"\nmax_depth = 4\nprewarm = false\nprewarm_root = true\n\n[terminal]\ncommand = \"foot\"\n\n[shell]\ncommand = \"$SHELL\"\n";
    let config = bower_config::Config::from_text(Path::new("/tmp/config.toml"), config_text)
        .expect("the test config parses");
    let keymap_text = bower_config::defaults::KEYMAP_TEXT.replacen(
        "\"j\"        = \"cursor:down\"",
        "\"j\"        = \"cursor:up\"",
        1,
    );
    let keymap = bower_config::Keymap::from_text(Path::new("/tmp/keymap.toml"), &keymap_text)
        .expect("the test keymap parses");
    let theme = Theme::from_text(
        Path::new("/tmp/theme.toml"),
        "[palette]\nbg = \"#112233\"\n",
    )
    .expect("the test theme parses");
    bower_config::Loaded {
        config,
        keymap,
        theme,
    }
}

#[gpui_kit::test]
fn events_config_reloaded_updates_the_live_state(cx: &mut TestAppContext) {
    let start = checked!(tempfile::tempdir());
    let mut root = checked!(root_elsewhere(&start));
    root.hover_token_set = true;
    let loaded = custom_loaded();
    let expected_theme = loaded.theme.clone();
    let expected_config = bower_core::RuntimeConfig::from_config(&loaded.config);
    let (window, view) = live_window(root, cx);
    checked!(cx.update_window(window, |_, window, cx| {
        view.update(cx, |root, cx| {
            root.handle_external_event(ExternalEvent::ConfigReloaded(Box::new(loaded)), window, cx);
        });
        view.read_with(cx, |root, _| {
            assert_eq!(root.theme, expected_theme);
            assert!(!root.hover_token_set, "the hover tokens re-apply");
            assert!((root.sidebar_share - 0.30).abs() < 1e-6);
            assert_eq!(root.state.linemode, LineMode::Size);
            assert_eq!(root.state.config, expected_config);
            assert_eq!(root.hint_delay, 450);
            assert_eq!(root.terminal_template, "foot");
            assert_eq!(root.shell_template, "$SHELL");
            assert_eq!(root.search_engine, bower_fs::Engine::Rg);
            assert_eq!(root.search_max_depth, 4);
            assert!(!root.search_prewarm);
            assert!(root.search_prewarm_root);
            let sequence = bower_core::parse_sequence("j").expect("one chord");
            assert_eq!(
                root.dispatcher
                    .bindings
                    .lookup(bower_core::Section::Mgr, &sequence),
                Some(bower_core::CommandId("cursor:up"))
            );
        });
    }));
}

#[gpui_kit::test]
fn events_config_reload_syncs_the_theme_mode_and_keeps_it(cx: &mut TestAppContext) {
    let config_dir = checked!(tempfile::tempdir());
    let config_path = config_dir.path().join(bower_config::defaults::CONFIG_FILE);
    let write_config = |text: &str| {
        let storage = Local::new();
        let file = Location::new_local(config_path.clone());
        storage
            .write(&file, text.as_bytes())
            .expect("the config write");
        bower_config::load_dir(config_dir.path()).expect("the config files load")
    };
    let dark = write_config("[general]\ntheme = \"dark\"\nhint_delay = 300\n");
    let light = write_config("[general]\ntheme = \"light\"\nhint_delay = 300\n");
    let other = write_config("[general]\ntheme = \"light\"\nhint_delay = 450\n");
    let back = write_config("[general]\ntheme = \"dark\"\nhint_delay = 450\n");
    let start = checked!(tempfile::tempdir());
    let root = checked!(root_elsewhere(&start));
    let (window, view) = live_window(root, cx);
    checked!(cx.update_window(window, |_, window, cx| {
        for (loaded, expected, hint_delay) in [
            (dark, bower_config::ThemeMode::Dark, 300),
            (light, bower_config::ThemeMode::Light, 300),
            (other, bower_config::ThemeMode::Light, 450),
            (back, bower_config::ThemeMode::Dark, 450),
        ] {
            view.update(cx, |root, cx| {
                root.handle_external_event(
                    ExternalEvent::ConfigReloaded(Box::new(loaded)),
                    window,
                    cx,
                );
            });
            view.read_with(cx, |root, _| {
                assert_eq!(root.theme.mode, expected);
                assert_eq!(root.state.theme_mode, expected);
                assert_eq!(root.hint_delay, hint_delay);
            });
        }
    }));
}

#[gpui_kit::test]
fn events_config_reload_failed_keeps_the_live_state_and_notifies(cx: &mut TestAppContext) {
    let start = checked!(tempfile::tempdir());
    let root = checked!(root_elsewhere(&start));
    let (window, view) = live_window(root, cx);
    checked!(cx.update_window(window, |_, window, cx| {
        view.update(cx, |root, cx| {
            root.handle_external_event(
                ExternalEvent::ConfigReloaded(Box::new(custom_loaded())),
                window,
                cx,
            );
        });
        let before = view.read_with(cx, |root, _| {
            (
                root.theme.clone(),
                root.sidebar_share,
                root.state.linemode,
                root.state.config.clone(),
            )
        });
        view.update(cx, |root, cx| {
            root.handle_external_event(
                ExternalEvent::ConfigReloadFailed("config.toml:3: bad key here".to_string()),
                window,
                cx,
            );
        });
        view.read_with(cx, |root, _| {
            assert_eq!(root.theme, before.0);
            assert_eq!(root.sidebar_share, before.1);
            assert_eq!(root.state.linemode, before.2);
            assert_eq!(root.state.config, before.3);
            let notices = root.notifier.snapshot();
            assert!(
                notices.iter().any(|notice| notice.kind == NoticeKind::Error
                    && notice.text.contains("bad key here")),
                "the failed reload shows an error notice"
            );
        });
    }));
}

#[gpui_kit::test]
fn events_mounts_changed_updates_mounts_and_keeps_favorite_files(cx: &mut TestAppContext) {
    let dir = checked!(tempfile::tempdir());
    let storage = bower_fs::Local::new();
    let home = Location::new_local(dir.path());
    let usb = Location::new_local("/mnt/bower-test-usb");
    let listing = checked!(storage.read_dir(&home));
    let mut state = AppState::new(Tab::new(TabId(1), Pane::new(PaneId(1), listing)));
    state.sidebar.places = vec![bower_core::Place {
        name: "Home".to_string(),
        icon: IconId::new("home"),
        at: home.clone(),
        kind: bower_core::PlaceKind::Fixed,
    }];
    bower_core::sidebar::set_favorite_files(
        &mut state.sidebar,
        &[(
            "notes.txt".to_string(),
            dir.path().join("notes.txt").to_string_lossy().into_owned(),
        )],
        &home.path,
    );
    let mount = Mount {
        at: usb.clone(),
        name: "USB".to_string(),
        free: None,
    };
    let test_storage: Arc<dyn Storage> = Arc::new(TestStorage::with_mounts(vec![mount]));
    let mut window_handles = handles();
    window_handles.storage = Arc::clone(&test_storage);
    window_handles.tasks = TaskEngine::new(1, Arc::clone(&test_storage));
    window_handles.fixed_folders = bower_core::FixedFolders {
        home: Some(home),
        ..bower_core::FixedFolders::default()
    };
    let root = Root::new(state, Theme::default(), window_handles);
    let (window, view) = live_window(root, cx);
    checked!(cx.update_window(window, |_, window, cx| {
        view.update(cx, |root, cx| {
            root.handle_external_event(ExternalEvent::MountsChanged, window, cx);
            assert!(
                wait_until(|| root.poll_mount_refresh()),
                "the background mount read applies"
            );
        });
        view.read_with(cx, |root, _| {
            let places = &root.state.sidebar.places;
            let device = places
                .iter()
                .find(|place| place.kind == bower_core::PlaceKind::Device)
                .expect("the live mount appears in Devices");
            assert_eq!(device.name, "USB");
            assert_eq!(device.at, usb);
            assert!(places.iter().any(|place| {
                place.kind == bower_core::PlaceKind::FavoriteFile && place.name == "notes.txt"
            }));
        });
    }));
}

#[gpui_kit::test]
fn events_fs_changed_refreshes_a_pane_and_keeps_cursor_and_marks(cx: &mut TestAppContext) {
    let dir = checked!(tempfile::tempdir());
    let storage = bower_fs::Local::new();
    let at = Location::new_local(dir.path());
    checked!(storage.write(&at.join("beta.txt"), b"b"));
    let mut root = checked!(root_elsewhere(&dir));
    let beta = at.join("beta.txt");
    root.state.marks.insert(beta.clone());
    let (window, view) = live_window(root, cx);
    checked!(cx.update_window(window, |_, window, cx| {
        view.update(cx, |root, cx| {
            checked!(root.storage.write(&at.join("alpha.txt"), b"a"));
            root.handle_external_event(ExternalEvent::FsChanged(at.clone()), window, cx);
        });
        view.read_with(cx, |root, _| {
            let pane = root
                .state
                .active_tab()
                .and_then(Tab::focused)
                .expect("the pane");
            let names: Vec<String> = pane
                .listing
                .entries
                .iter()
                .map(|entry| entry.name_lossy().into_owned())
                .collect();
            assert_eq!(names, vec!["alpha.txt", "beta.txt"]);
            assert_eq!(pane.cursor, 1, "the cursor stays on beta.txt");
            assert!(root.state.marks.contains(&beta), "the mark stays");
        });
    }));
}

#[gpui_kit::test]
fn events_fs_watch_refreshes_the_pane_after_a_file_creation(cx: &mut TestAppContext) {
    let dir = checked!(tempfile::tempdir());
    let storage = bower_fs::Local::new();
    let at = Location::new_local(dir.path());
    checked!(storage.write(&at.join("beta.txt"), b"b"));
    let root = checked!(root_elsewhere(&dir));
    let (window, view) = live_window(root, cx);
    checked!(cx.update_window(window, |_, window, cx| {
        view.update(cx, |root, _| {
            checked!(root.storage.write(&at.join("alpha.txt"), b"a"));
        });
        let done = wait_until(|| {
            view.update(cx, |root, cx| {
                root.poll_external_events(window, cx);
                root.state
                    .active_tab()
                    .and_then(Tab::focused)
                    .is_some_and(|pane| {
                        pane.listing
                            .entries
                            .iter()
                            .any(|entry| entry.name_lossy() == "alpha.txt")
                    })
            })
        });
        assert!(done, "the debounced watch event refreshes the pane");
    }));
}

/// One favorite save recorded by `EventPersist`.
type EventFavoriteSave = (Vec<(String, String)>, Vec<(String, String)>);

/// One persistence hook that records each sidebar, favorite, and server save.
#[derive(Default)]
struct EventPersist {
    sessions: Mutex<Vec<AppState>>,
    favorites: Mutex<Vec<EventFavoriteSave>>,
    servers: Mutex<Vec<Vec<ServerRow>>>,
    frecency: Mutex<Vec<Vec<FrecencyRow>>>,
    sidebar: Mutex<Vec<bower_config::SidebarPersist>>,
}

impl EventPersist {
    fn sidebar_saves(&self) -> Vec<bower_config::SidebarPersist> {
        lock_value(&self.sidebar).clone()
    }

    fn favorite_saves(&self) -> Vec<EventFavoriteSave> {
        lock_value(&self.favorites).clone()
    }

    fn server_saves(&self) -> Vec<Vec<ServerRow>> {
        lock_value(&self.servers).clone()
    }
}

impl Persist for EventPersist {
    fn session(&self, state: &AppState) {
        lock_value(&self.sessions).push(state.clone());
    }

    fn favorites(&self, folders: &[(String, String)], files: &[(String, String)]) {
        lock_value(&self.favorites).push((folders.to_vec(), files.to_vec()));
    }

    fn servers(&self, rows: &[ServerRow]) {
        lock_value(&self.servers).push(rows.to_vec());
    }

    fn frecency(&self, rows: &[FrecencyRow]) {
        lock_value(&self.frecency).push(rows.to_vec());
    }

    fn sidebar(&self, data: &bower_config::SidebarPersist) {
        lock_value(&self.sidebar).push(data.clone());
    }
}

/// Handles with one recording persistence hook.
fn event_handles(persist: Arc<EventPersist>) -> WindowHandles {
    let mut window_handles = handles();
    window_handles.persist = persist;
    window_handles
}

/// One command that records its id when it runs.
struct RecordCommand {
    id: CommandId,
    calls: Arc<Mutex<Vec<&'static str>>>,
}

impl Command for RecordCommand {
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
fn device_record_handles(calls: Arc<Mutex<Vec<&'static str>>>) -> WindowHandles {
    let mut window_handles = handles();
    let mut registry = Registry::new();
    for id in ["device:unmount", "device:eject"] {
        registry
            .add(Box::new(RecordCommand {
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

#[gpui_kit::test]
fn events_mount_refresh_updates_devices_missing_favorites_and_trash(cx: &mut TestAppContext) {
    let dir = checked!(tempfile::tempdir());
    let storage = bower_fs::Local::new();
    let home = Location::new_local(dir.path());
    let usb = Location::new_local("/mnt/bower-test-usb");
    let trash = home.join("Trash").join("files");
    checked!(storage.create_dir(&home.join("Trash")));
    checked!(storage.create_dir(&trash));
    checked!(storage.write(&trash.join("old.txt"), b"old"));
    let gone = home.join("gone");
    let listing = checked!(storage.read_dir(&home));
    let mut state = AppState::new(Tab::new(TabId(1), Pane::new(PaneId(1), listing)));
    state.sidebar.places = vec![
        bower_core::Place {
            name: "Home".to_string(),
            icon: IconId::new("home"),
            at: home.clone(),
            kind: bower_core::PlaceKind::Fixed,
        },
        bower_core::Place {
            name: "Gone".to_string(),
            icon: IconId::new("dir"),
            at: gone.clone(),
            kind: bower_core::PlaceKind::Favorite,
        },
    ];
    let free = 42 * 1024 * 1024 * 1024;
    let mount = Mount {
        at: usb.clone(),
        name: "USB".to_string(),
        free: Some(free),
    };
    let test_storage: Arc<dyn Storage> = Arc::new(TestStorage::with_mounts(vec![mount]));
    let mut window_handles = handles();
    window_handles.storage = Arc::clone(&test_storage);
    window_handles.tasks = TaskEngine::new(1, Arc::clone(&test_storage));
    window_handles.fixed_folders = bower_core::FixedFolders {
        home: Some(home.clone()),
        trash: Some(trash),
        ..bower_core::FixedFolders::default()
    };
    let root = Root::new(state, Theme::default(), window_handles);
    let (window, view) = live_window(root, cx);
    checked!(cx.update_window(window, |_, window, cx| {
        view.update(cx, |root, cx| {
            root.handle_external_event(ExternalEvent::MountsChanged, window, cx);
            assert!(
                wait_until(|| root.poll_mount_refresh()),
                "the background mount read applies"
            );
        });
        view.read_with(cx, |root, _| {
            let sidebar = &root.state.sidebar;
            let device = sidebar
                .places
                .iter()
                .find(|place| place.kind == bower_core::PlaceKind::Device)
                .expect("the mount appears in Devices");
            assert_eq!(device.at, usb);
            assert_eq!(sidebar.device_free.get(&usb), Some(&free));
            assert!(sidebar.missing_places.contains(&gone));
            assert!(sidebar.trash_has_items);
        });
    }));
}

#[test]
fn reorder_sidebar_moves_the_row_and_persists_the_order() {
    let dir = tempfile::tempdir().expect("a temp directory");
    let state = two_places_state(&dir);
    let persist = Arc::new(EventPersist::default());
    let mut root = Root::new(state, Theme::default(), event_handles(Arc::clone(&persist)));
    assert!(root.reorder_sidebar(0, 1));
    let names: Vec<&str> = root
        .state
        .sidebar
        .places
        .iter()
        .map(|place| place.name.as_str())
        .collect();
    assert_eq!(names, vec!["Work", "Home"]);
    let expected = bower_core::sidebar::persist_snapshot(
        &root.state.sidebar,
        &bower_config::SidebarPersist::default(),
    );
    assert_eq!(root.sidebar_order, expected);
    assert_eq!(
        persist.sidebar_saves().last(),
        Some(&expected),
        "the new order reaches sidebar.toml"
    );
    assert_eq!(persist.favorite_saves().len(), 1);
    assert_eq!(persist.server_saves().len(), 1);
}

#[test]
fn toggle_sidebar_section_collapses_and_persists_the_section() {
    let dir = tempfile::tempdir().expect("a temp directory");
    let state = two_places_state(&dir);
    let persist = Arc::new(EventPersist::default());
    let mut root = Root::new(state, Theme::default(), event_handles(Arc::clone(&persist)));
    root.toggle_sidebar_section(bower_core::SidebarSection::Places);
    assert!(
        root.state
            .sidebar
            .collapsed_sections
            .contains(&bower_core::SidebarSection::Places)
    );
    assert!(root.stale);
    let snapshot = bower_core::sidebar::persist_snapshot(
        &root.state.sidebar,
        &bower_config::SidebarPersist::default(),
    );
    assert_eq!(snapshot.collapsed, vec!["places".to_string()]);
    assert_eq!(root.sidebar_order, snapshot);
    assert_eq!(persist.sidebar_saves().last(), Some(&snapshot));
}

#[test]
fn middle_click_sidebar_opens_the_selected_place_in_a_new_tab() {
    let dir = tempfile::tempdir().expect("a temp directory");
    let state = two_places_state(&dir);
    let work = Location::new_local(dir.path().join("sub"));
    let mut root = Root::new(state, Theme::default(), handles());
    let before = root.state.tabs.len();
    root.middle_click_sidebar(1);
    assert_eq!(root.state.sidebar.cursor, 1);
    assert_eq!(root.state.tabs.len(), before + 1);
    let pane = root
        .state
        .active_tab()
        .and_then(Tab::focused)
        .expect("the new tab holds a focused pane");
    assert_eq!(pane.at, work);
    assert!(!root.sidebar.focused);
}

#[test]
fn eject_sidebar_device_selects_the_row_and_dispatches_the_device_action() {
    let dir = tempfile::tempdir().expect("a temp directory");
    let calls = Arc::new(Mutex::new(Vec::new()));
    let mut state = two_places_state(&dir);
    state.sidebar.places.push(bower_core::Place {
        name: "USB".to_string(),
        icon: IconId::new("mount"),
        at: Location::new_local(dir.path().join("usb")),
        kind: bower_core::PlaceKind::Device,
    });
    let mut root = Root::new(
        state,
        Theme::default(),
        device_record_handles(Arc::clone(&calls)),
    );
    root.eject_sidebar_device(2, false);
    assert_eq!(root.state.focus, CoreFocusId::Sidebar);
    assert_eq!(root.state.sidebar.cursor, 2);
    assert_eq!(*lock_value(&calls), vec!["device:unmount"]);
    root.eject_sidebar_device(2, true);
    assert_eq!(*lock_value(&calls), vec!["device:unmount", "device:eject"]);
    root.eject_sidebar_device(0, false);
    assert_eq!(
        *lock_value(&calls),
        vec!["device:unmount", "device:eject"],
        "a non-device row dispatches no device command"
    );
}

#[test]
fn keyboard_menu_anchor_follows_the_visible_sidebar_row() {
    let dir = tempfile::tempdir().expect("a temp directory");
    let at = Location::new_local(dir.path());
    let mut state = state();
    state.focus = CoreFocusId::Sidebar;
    state.sidebar.places = vec![
        bower_core::Place {
            name: "Home".to_string(),
            icon: IconId::new("home"),
            at: at.clone(),
            kind: bower_core::PlaceKind::Fixed,
        },
        bower_core::Place {
            name: "USB".to_string(),
            icon: IconId::new("mount"),
            at: at.join("usb"),
            kind: bower_core::PlaceKind::Device,
        },
        bower_core::Place {
            name: "box".to_string(),
            icon: IconId::new("server"),
            at: Location::parse_stored("ssh://box/"),
            kind: bower_core::PlaceKind::Server,
        },
    ];
    state.sidebar.cursor = 0;
    let mut root = Root::new(state, Theme::default(), handles());
    let row_height = crate::pane::row_height(&crate::surface::resolve(
        &root.theme,
        crate::surface::SectionId::MainPane,
    ));
    let sidebar = crate::surface::resolve(&root.theme, crate::surface::SectionId::Sidebar);
    let heading = crate::surface::resolve(&root.theme, crate::surface::SectionId::SidebarHeading);
    let metrics = crate::layout_metrics::LayoutMetrics::for_text_size(sidebar.font.size);
    let heading_height = heading.heading_size
        + metrics.heading_margin_top.as_f32()
        + metrics.heading_padding_top.as_f32()
        + heading.border.width.as_f32();
    assert_eq!(root.keyboard_menu_anchor(), (24.0, 96.0 + heading_height));
    root.state.sidebar.cursor = 2;
    assert_eq!(
        root.keyboard_menu_anchor(),
        (24.0, 96.0 + 2.0 * row_height + 3.0 * heading_height),
        "the menu anchor follows row two and counts three headings"
    );
    root.state
        .sidebar
        .collapsed_sections
        .insert(bower_core::SidebarSection::Devices);
    assert_eq!(
        root.keyboard_menu_anchor(),
        (24.0, 96.0 + row_height + 3.0 * heading_height),
        "a collapsed row does not count in the visible row index"
    );
}

#[gpui_kit::test]
fn rebuild_views_syncs_the_active_location_and_ready_remote_destinations(cx: &mut TestAppContext) {
    let dir = checked!(tempfile::tempdir());
    let remote = Location::from_parts(
        Scheme::Ssh {
            destination: "box".to_string(),
            session: SshSession(7),
        },
        dir.path().to_path_buf(),
    );
    let listing = Listing::empty(remote.clone(), 0);
    let mut state = AppState::new(Tab::new(TabId(1), Pane::new(PaneId(1), listing)));
    state.tabs[0].ssh_sessions.insert(
        SshSession(7),
        SshSessionEntry {
            destination: "box".to_string(),
            state: SshState::Ready,
        },
    );
    state.tabs[0].ssh_sessions.insert(
        SshSession(8),
        SshSessionEntry {
            destination: "lost".to_string(),
            state: SshState::Disconnected,
        },
    );
    let root = Root::new(state, Theme::default(), handles());
    let (window, view) = live_window(root, cx);
    checked!(cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        view.read_with(cx, |root, _| {
            assert_eq!(root.sidebar.active_location, Some(remote.clone()));
            assert!(root.sidebar.connected_destinations.contains("box"));
            assert!(!root.sidebar.connected_destinations.contains("lost"));
        });
    }));
}

#[test]
fn sidebar_reorder_and_toggle_commands_persist_the_sidebar_snapshot() {
    let dir = tempfile::tempdir().expect("a temp directory");
    let mut state = two_places_state(&dir);
    state.focus = FocusId::Sidebar;
    let persist = Arc::new(EventPersist::default());
    let mut root = Root::new(state, Theme::default(), event_handles(Arc::clone(&persist)));
    assert!(root.run_command(CommandId("sidebar:toggle-section"), None));
    let collapsed = persist
        .sidebar_saves()
        .last()
        .cloned()
        .expect("the toggle saves sidebar.toml");
    assert_eq!(collapsed.collapsed, vec!["places".to_string()]);
    assert_eq!(
        collapsed,
        bower_core::sidebar::persist_snapshot(
            &root.state.sidebar,
            &bower_config::SidebarPersist::default()
        )
    );

    root.toggle_sidebar_section(bower_core::SidebarSection::Places);
    let saves = persist.sidebar_saves().len();
    assert!(root.run_command(CommandId("sidebar:favorite-move-down"), None));
    assert_eq!(persist.sidebar_saves().len(), saves + 1);
    assert_eq!(
        persist.sidebar_saves().last(),
        Some(&bower_core::sidebar::persist_snapshot(
            &root.state.sidebar,
            &bower_config::SidebarPersist::default()
        ))
    );
}
