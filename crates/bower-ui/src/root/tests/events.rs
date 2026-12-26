use super::overlays::live_window;
use super::*;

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
        sort_options: bower_fs::SortOptions::default(),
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
    let usb = home.join("usb");
    checked!(storage.create_dir(&usb));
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
            assert!(
                !places
                    .iter()
                    .any(|place| place.icon == IconId::new("mount")),
                "sidebar mount rows stay hidden"
            );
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
