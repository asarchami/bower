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
            assert_eq!(index, Some(0));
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
