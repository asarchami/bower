//! The picker view tests (R-229, R-234 to R-236, N-46, N-48, C-44, C-46,
//! AG-37, A-110, D-230, D-232).

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use bower_config::Theme;
use bower_core::{
    Bundle, Choice, ChoiceKind, Filter, FilterKind, FilterPattern, MAX_LIST_ITEMS, PickerMode,
    PickerOutcome, PickerRequest, Place, PlaceKind,
};
use bower_fs::{Local, Storage};
use bower_shared::{IconId, Location};

use crate::colour::token;
use crate::gpui_prelude::test::TestWindowExt;
use crate::gpui_prelude::{
    AnyWindowHandle, AppContext, Bounds, Entity, FileDropEvent, InputEvent, Modifiers, Role,
    ScrollDelta, TestAppContext, WindowBounds, WindowOptions, point, px,
};
use crate::picker::keys::{PickerTarget, PointerGesture, pointer_action};
use crate::picker::model::PickerFocus;
use crate::picker::run::{PickerOutcomeMessage, PickerRunConfig, PickerRunner};
use crate::picker::view::{PickerHover, PickerView};

fn home() -> Location {
    Location::new_local("/home/ada")
}

fn place(name: &str, path: &str) -> Place {
    Place {
        name: name.to_string(),
        icon: IconId::new("dir"),
        at: Location::new_local(path),
        kind: PlaceKind::Fixed,
    }
}

fn filter(name: &str, pattern: &str) -> Filter {
    Filter {
        name: name.to_string(),
        patterns: vec![FilterPattern {
            kind: FilterKind::Glob,
            pattern: pattern.to_string(),
        }],
    }
}

fn choices() -> Vec<Choice> {
    vec![
        Choice {
            id: "remember".to_string(),
            label: "Remember".to_string(),
            kind: ChoiceKind::Bool,
            initial: String::new(),
        },
        Choice {
            id: "kind".to_string(),
            label: "Kind".to_string(),
            kind: ChoiceKind::List(vec![
                ("one".to_string(), "One".to_string()),
                ("two".to_string(), "Two".to_string()),
            ]),
            initial: String::new(),
        },
    ]
}

fn open_request(folder: &Location, multiple: bool, directory: bool) -> PickerRequest {
    PickerRequest {
        mode: PickerMode::Open {
            multiple,
            directory,
        },
        title: "Open report".to_string(),
        accept_label: Some("Open now".to_string()),
        modal: true,
        parent_window: Some("wayland:parent".to_string()),
        current_folder: Some(folder.clone()),
        filters: vec![filter("Text", "*.txt"), filter("Rust", "*.rs")],
        current_filter: None,
        choices: choices(),
    }
}

fn save_request(folder: &Location) -> PickerRequest {
    PickerRequest {
        mode: PickerMode::Save {
            current_name: Some("draft.txt".to_string()),
            current_folder: Some(folder.clone()),
            current_file: None,
        },
        title: "Save report".to_string(),
        accept_label: Some("Save now".to_string()),
        modal: true,
        parent_window: Some("wayland:parent".to_string()),
        current_folder: Some(folder.clone()),
        filters: vec![filter("Text", "*.txt"), filter("Rust", "*.rs")],
        current_filter: None,
        choices: choices(),
    }
}

fn fixture(dir: &tempfile::TempDir) -> Arc<Local> {
    let storage = Arc::new(Local::new());
    let at = Location::new_local(dir.path());
    storage.create_dir(&at.join("sub")).unwrap();
    storage.write(&at.join("a.txt"), b"a").unwrap();
    storage.write(&at.join("b.txt"), b"b").unwrap();
    storage
}

fn new_view(
    id: &str,
    request: PickerRequest,
    storage: Arc<dyn Storage>,
    places: Vec<Place>,
) -> (
    PickerView,
    mpsc::Receiver<PickerOutcomeMessage>,
    Arc<AtomicBool>,
) {
    let (outcomes, receiver) = mpsc::channel();
    let delivered = Arc::new(AtomicBool::new(false));
    let config = PickerRunConfig {
        storage,
        places,
        home: home(),
        theme: Theme::default(),
    };
    let view = PickerView::new(crate::picker::view::PickerViewInit {
        id: id.to_string(),
        request,
        config,
        outcomes: outcomes.clone(),
        delivered: Arc::clone(&delivered),
    });
    (view, receiver, delivered)
}

fn open_live(view: PickerView, cx: &mut TestAppContext) -> (AnyWindowHandle, Entity<PickerView>) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        crate::picker::view::install_key_bindings(cx);
        let bounds = Bounds::maximized(None, cx);
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                ..Default::default()
            },
            cx,
            |_, cx| cx.new(|_| view),
        )
        .expect("the test window opens")
    })
}

fn settle(entity: &Entity<PickerView>, cx: &mut TestAppContext) {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(2) {
        let busy = entity.update(cx, |view, _| {
            view.tick_io();
            view.model.busy
        });
        if !busy {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("the picker worker did not settle");
}

fn render(window: AnyWindowHandle, cx: &mut TestAppContext) {
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
    })
    .unwrap();
}

#[test]
fn picker_fluent_ids_resolve_and_keep_existing_ids() {
    let bundle = Bundle::load();
    for id in ["app-name", "region-pane", "region-sidebar"] {
        assert!(bundle.has(id), "the existing id {id} stays");
    }
    for id in [
        "picker-title",
        "picker-files",
        "picker-favorites",
        "picker-favorite-files",
        "picker-path",
        "picker-filter",
        "picker-all-files",
        "picker-choices",
        "picker-checked",
        "picker-unchecked",
        "picker-save-name",
        "picker-new-folder",
        "picker-cancel",
        "picker-accept",
        "picker-overwrite",
        "picker-error",
        "picker-retry",
        "picker-empty",
    ] {
        assert!(bundle.has(id), "missing picker id {id}");
        assert_ne!(bundle.message(id), id, "the picker id {id} resolves");
    }
}

#[gpui_kit::test]
fn picker_view_draws_every_region_with_roles_and_labels(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let storage = fixture(&dir);
    let at = Location::new_local(dir.path());
    let (view, _outcomes, _delivered) = new_view(
        "one",
        save_request(&at),
        storage,
        vec![place("Home", &at.to_string()), place("Work", "/tmp")],
    );
    let (window, entity) = open_live(view, cx);
    settle(&entity, cx);
    entity.update(cx, |view, cx| {
        view.model.cursor = 1;
        let marked = view.model.entries[1].at.clone();
        view.model.marks.insert(marked);
        view.model.error = Some("missing".to_string());
        view.model.overwrite = Some(view.model.entries[1].at.clone());
        cx.notify();
    });
    render(window, cx);
    cx.update_window(window, |_, window, cx| {
        let places = window.find("picker-places");
        assert_eq!(places.role(), Some(Role::List));
        assert_eq!(places.label(), Some("Places"));
        let place = window.find(("picker-place", 0usize));
        assert_eq!(place.role(), Some(Role::ListItem));
        assert_eq!(place.label(), Some("Home, current"));
        assert_eq!(place.selected(), Some(true));
        assert_eq!(window.find(("picker-place", 1usize)).label(), Some("Work"));
        let list = window.find("picker-list");
        assert_eq!(list.role(), Some(Role::List));
        assert_eq!(list.label(), Some("Files"));
        let directory = window.find(("picker-row", 0usize));
        assert_eq!(directory.role(), Some(Role::ListItem));
        assert_eq!(directory.label(), Some("sub, directory"));
        let file = window.find(("picker-row", 1usize));
        assert_eq!(file.label(), Some("a.txt, file, marked, current"));
        assert_eq!(file.selected(), Some(true));
        assert_eq!(
            window.find(("picker-row", 2usize)).label(),
            Some("b.txt, file")
        );
        let path = window.find("picker-path");
        assert_eq!(path.role(), Some(Role::TextInput));
        assert_eq!(path.label(), Some(format!("Path, {at}").as_str()));
        let filter = window.find("picker-filter");
        assert_eq!(filter.role(), Some(Role::ComboBox));
        assert_eq!(filter.label(), Some("Filter, Text"));
        let check = window.find(("picker-choice", 0usize));
        assert_eq!(check.role(), Some(Role::CheckBox));
        assert_eq!(check.label(), Some("Remember, unchecked"));
        assert_eq!(check.checked(), Some(false));
        let combo = window.find(("picker-choice", 1usize));
        assert_eq!(combo.role(), Some(Role::ComboBox));
        assert_eq!(combo.label(), Some("Kind, One"));
        let save = window.find("picker-save-name");
        assert_eq!(save.role(), Some(Role::TextInput));
        assert_eq!(save.label(), Some("Save name, draft.txt"));
        assert_eq!(save.value(), Some("draft.txt"));
        let new_folder = window.find("picker-new-folder-button");
        assert_eq!(new_folder.role(), Some(Role::Button));
        assert_eq!(new_folder.label(), Some("New folder"));
        let cancel = window.find("picker-cancel");
        assert_eq!(cancel.role(), Some(Role::Button));
        assert_eq!(cancel.label(), Some("Cancel"));
        let accept = window.find("picker-accept");
        assert_eq!(accept.role(), Some(Role::Button));
        assert_eq!(accept.label(), Some("Save now"));
        let overwrite = window.find("picker-overwrite");
        assert_eq!(overwrite.role(), Some(Role::Button));
        assert_eq!(
            overwrite.label(),
            Some(format!("Overwrite, {}", at.join("a.txt")).as_str())
        );
        let error = window.find("picker-error");
        assert_eq!(error.role(), Some(Role::Button));
        assert_eq!(error.label(), Some("Error, missing"));
        entity.update(cx, |view, cx| {
            view.model.save_name.clear();
            cx.notify();
        });
        window.render_frame(cx);
        let accept = window.find("picker-accept");
        assert_eq!(accept.label(), Some("Save now, disabled"));
    })
    .unwrap();
}

#[gpui_kit::test]
fn picker_view_hover_sets_each_surface_and_hover_tint(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let storage = fixture(&dir);
    let at = Location::new_local(dir.path());
    let (view, _outcomes, _delivered) = new_view(
        "hover",
        save_request(&at),
        storage,
        vec![place("Home", &at.to_string()), place("Work", "/tmp")],
    );
    let (window, entity) = open_live(view, cx);
    settle(&entity, cx);
    let hover_bg = token(&Theme::default(), "row", "hover_bg");
    let cursor_bg = token(&Theme::default(), "row", "cursor_bg");
    entity.update(cx, |view, cx| {
        view.model.error = Some("missing".to_string());
        view.model.overwrite = Some(view.model.entries[1].at.clone());
        view.model.new_folder = Some("fresh".to_string());
        cx.notify();
    });
    render(window, cx);
    cx.update_window(window, |_, window, cx| {
        window.hover(("picker-row", 1usize), cx);
        entity.read_with(cx, |view, _| {
            assert_eq!(view.hover, Some(PickerHover::Row(1)));
            assert_eq!(view.hover_fill(&PickerHover::Row(1)), Some(hover_bg));
            assert_eq!(view.hover_fill(&PickerHover::Row(0)), None);
            assert_eq!(view.row_fill(1, false), Some(hover_bg));
            assert_eq!(view.row_fill(0, false), Some(cursor_bg));
        });
        window.hover(("picker-place", 1usize), cx);
        entity.read_with(cx, |view, _| {
            assert_eq!(view.hover, Some(PickerHover::Place(1)));
            assert_eq!(view.place_fill(1), Some(hover_bg));
            assert_eq!(view.place_fill(0), Some(cursor_bg));
        });
        for (id, expected) in [
            ("picker-path", PickerHover::Path),
            ("picker-filter", PickerHover::Filter),
            ("picker-save-name", PickerHover::SaveName),
            ("picker-new-folder-button", PickerHover::NewFolderButton),
            ("picker-new-folder", PickerHover::NewFolderField),
            ("picker-cancel", PickerHover::Cancel),
            ("picker-accept", PickerHover::Accept),
            ("picker-overwrite", PickerHover::Overwrite),
            ("picker-error", PickerHover::ErrorLine),
            ("picker-list-empty", PickerHover::ListEmpty),
        ] {
            window.hover(id, cx);
            entity.read_with(cx, |view, _| {
                assert_eq!(view.hover, Some(expected.clone()));
                assert_eq!(view.hover_fill(&expected), Some(hover_bg));
            });
        }
        for (id, expected) in [
            (("picker-choice", 0usize), PickerHover::Choice(0)),
            (("picker-breadcrumb", 0usize), PickerHover::Breadcrumb(0)),
        ] {
            window.hover(id, cx);
            entity.read_with(cx, |view, _| {
                assert_eq!(view.hover, Some(expected.clone()));
                assert_eq!(view.hover_fill(&expected), Some(hover_bg));
            });
        }
    })
    .unwrap();
}

#[test]
fn picker_row_fill_tokens_and_active_marker_come_from_the_theme() {
    let dir = tempfile::tempdir().unwrap();
    let storage = fixture(&dir);
    let at = Location::new_local(dir.path());
    let (mut view, _outcomes, _delivered) = new_view(
        "theme",
        open_request(&at, false, false),
        storage,
        vec![place("Home", &at.to_string())],
    );
    let mut theme = Theme::default();
    theme
        .palette
        .insert("accent".to_string(), "#123456".to_string());
    theme
        .palette
        .insert("transparent".to_string(), "#00000000".to_string());
    theme
        .row
        .insert("cursor_bg".to_string(), "#111111".to_string());
    theme
        .row
        .insert("hover_bg".to_string(), "#222222".to_string());
    theme
        .row
        .insert("marked_bg".to_string(), "#333333".to_string());
    view.theme = theme.clone();
    view.model.cursor = 1;
    view.model.place_cursor = 0;
    view.hover = Some(PickerHover::Row(0));
    assert_eq!(
        view.row_fill(1, false),
        Some(token(&theme, "row", "cursor_bg"))
    );
    assert_eq!(
        view.row_fill(0, false),
        Some(token(&theme, "row", "hover_bg"))
    );
    assert_eq!(
        view.row_fill(2, true),
        Some(token(&theme, "row", "marked_bg"))
    );
    assert_eq!(view.row_fill(2, false), None);
    view.hover = Some(PickerHover::Place(1));
    assert_eq!(view.place_fill(0), Some(token(&theme, "row", "cursor_bg")));
    assert_eq!(view.place_fill(1), Some(token(&theme, "row", "hover_bg")));
    assert_eq!(view.place_fill(2), None);
    assert_eq!(view.marker_fill(true), token(&theme, "palette", "accent"));
    assert_eq!(
        view.marker_fill(false),
        token(&theme, "palette", "transparent")
    );
}

#[gpui_kit::test]
fn picker_places_show_favorites_headings_and_file_favorites(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let storage = fixture(&dir);
    let at = Location::new_local(dir.path());
    let mut work = place("Work", "/tmp");
    work.kind = PlaceKind::Favorite;
    let mut notes = place("notes.txt", "/home/ada/notes.txt");
    notes.kind = PlaceKind::FavoriteFile;
    notes.icon = IconId::new("file");
    let (view, _outcomes, _delivered) = new_view(
        "favorites",
        save_request(&at),
        storage,
        vec![place("Home", &at.to_string()), work, notes],
    );
    let (window, entity) = open_live(view, cx);
    settle(&entity, cx);
    render(window, cx);
    cx.update_window(window, |_, window, _| {
        assert_eq!(
            window.find(("picker-place-heading", 1usize)).label(),
            Some("★ Favorites")
        );
        assert_eq!(
            window.find(("picker-place-heading", 2usize)).label(),
            Some("★ Favorite files")
        );
        assert_eq!(
            window.find(("picker-place", 2usize)).label(),
            Some("notes.txt")
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn picker_view_focus_walk_matches_the_design_order(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let storage = fixture(&dir);
    let at = Location::new_local(dir.path());
    let (view, _outcomes, _delivered) = new_view(
        "focus",
        save_request(&at),
        storage,
        vec![place("Home", &at.to_string())],
    );
    let (window, entity) = open_live(view, cx);
    settle(&entity, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        assert_eq!(
            entity.read_with(cx, |view, _| view.model.focus),
            PickerFocus::List
        );
        let mut expected = crate::picker::test_support::FOCUS_ORDER;
        expected.rotate_left(2);
        for focus in expected {
            window.press("tab", cx);
            assert_eq!(entity.read_with(cx, |view, _| view.model.focus), focus);
        }
        window.press("shift-tab", cx);
        assert_eq!(
            entity.read_with(cx, |view, _| view.model.focus),
            PickerFocus::Places
        );
        let labels = entity.read_with(cx, |view, _| view.model.focus_stop_labels());
        assert_eq!(labels.len(), 9);
        assert!(labels[0].ends_with(", focused"));
    })
    .unwrap();
}

#[gpui_kit::test]
fn picker_row_pointer_paths_cover_click_double_right_wheel_and_drop(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let storage = fixture(&dir);
    let at = Location::new_local(dir.path());
    let mut places = vec![place("Home", &at.to_string())];
    for index in 1..12 {
        places.push(place(&format!("Place {index}"), "/tmp"));
    }
    let (view, outcomes, _delivered) =
        new_view("pointer", open_request(&at, true, false), storage, places);
    let (window, entity) = open_live(view, cx);
    settle(&entity, cx);
    render(window, cx);
    cx.update_window(window, |_, window, cx| {
        window.click(("picker-row", 1usize), cx);
        entity.read_with(cx, |view, _| {
            assert_eq!(view.model.cursor, 1);
            assert_eq!(view.model.focus, PickerFocus::List);
        });
        window.click_with_modifiers(("picker-row", 1usize), Modifiers::shift(), cx);
        entity.read_with(cx, |view, _| {
            assert_eq!(view.model.marks.len(), 1);
        });
        window.click_with_modifiers(("picker-row", 2usize), Modifiers::shift(), cx);
        entity.read_with(cx, |view, _| {
            assert_eq!(view.model.marks.len(), 2);
        });
        window.click_with_modifiers(("picker-row", 2usize), Modifiers::control(), cx);
        entity.read_with(cx, |view, _| {
            assert_eq!(view.model.marks.len(), 1);
            assert_eq!(view.model.cursor, 2);
        });
        window.right_click(("picker-row", 2usize), cx);
        entity.read_with(cx, |view, _| {
            assert_eq!(view.model.folder, at);
            assert_eq!(view.model.cursor, 2);
            assert_eq!(view.model.focus, PickerFocus::List);
        });
        window.scroll(
            ("picker-row", 2usize),
            ScrollDelta::Lines(point(0.0, 1.0)),
            cx,
        );
        entity.read_with(cx, |view, _| assert_eq!(view.model.cursor, 1));
        window.scroll("picker-places", ScrollDelta::Lines(point(0.0, -1.0)), cx);
        entity.read_with(cx, |view, _| {
            assert_eq!(view.places_first, 1, "the place wheel scrolls the column");
            assert_eq!(view.model.place_cursor, 0, "the place wheel moves no row");
        });
        window.dispatch_event(
            FileDropEvent::Submit {
                position: point(px(40.0), px(40.0)),
            }
            .to_platform_input(),
            cx,
        );
        entity.read_with(cx, |view, _| {
            assert_eq!(view.model.folder, at);
            assert_eq!(view.model.cursor, 1);
            let _ = pointer_action(
                &view.model,
                &PickerTarget::Row { index: 1 },
                &PointerGesture::Drop,
            );
        });
        assert!(outcomes.try_recv().is_err(), "the drop sends no outcome");
        window.double_click(("picker-row", 0usize), cx);
    })
    .unwrap();
    settle(&entity, cx);
    entity.read_with(cx, |view, _| {
        assert_eq!(view.model.folder, at.join("sub"));
        assert_eq!(view.model.focus, PickerFocus::List);
    });
}

#[gpui_kit::test]
fn picker_place_breadcrumb_and_path_pointer_paths(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let storage = fixture(&dir);
    let at = Location::new_local(dir.path());
    let (view, _outcomes, _delivered) = new_view(
        "place",
        open_request(&at, false, true),
        storage,
        vec![
            place("Home", &at.to_string()),
            place("Work", &at.join("sub").to_string()),
        ],
    );
    let (window, entity) = open_live(view, cx);
    settle(&entity, cx);
    render(window, cx);
    cx.update_window(window, |_, window, cx| {
        window.right_click(("picker-place", 0usize), cx);
        entity.read_with(cx, |view, _| {
            assert_eq!(view.model.place_cursor, 0);
            assert_eq!(view.model.focus, PickerFocus::Places);
            assert_eq!(view.model.folder, at);
        });
        window.click(("picker-place", 1usize), cx);
    })
    .unwrap();
    settle(&entity, cx);
    render(window, cx);
    entity.read_with(cx, |view, _| assert_eq!(view.model.folder, at.join("sub")));
    let root_index = entity.read_with(cx, |view, _| {
        view.model
            .breadcrumb()
            .iter()
            .position(|segment| segment.at == at)
            .expect("the temp folder segment")
    });
    cx.update_window(window, |_, window, cx| {
        window.click(("picker-breadcrumb", root_index), cx);
    })
    .unwrap();
    settle(&entity, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        entity.read_with(cx, |view, _| assert_eq!(view.model.folder, at));
        window.click("picker-path", cx);
        entity.read_with(cx, |view, _| {
            assert_eq!(view.model.focus, PickerFocus::Path);
            assert_eq!(view.select_all, None);
        });
        window.right_click("picker-path", cx);
        entity.read_with(cx, |view, _| {
            assert_eq!(view.model.focus, PickerFocus::Path)
        });
        window.double_click("picker-path", cx);
        entity.read_with(cx, |view, _| {
            assert_eq!(view.select_all, Some(PickerFocus::Path));
        });
    })
    .unwrap();
}

#[gpui_kit::test]
fn picker_controls_filter_choices_fields_and_new_folder_pointer_paths(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let storage = fixture(&dir);
    let at = Location::new_local(dir.path());
    let (view, outcomes, _delivered) = new_view(
        "controls",
        save_request(&at),
        storage,
        vec![place("Home", &at.to_string())],
    );
    let (window, entity) = open_live(view, cx);
    settle(&entity, cx);
    render(window, cx);
    cx.update_window(window, |_, window, cx| {
        window.click("picker-filter", cx);
        entity.read_with(cx, |view, _| {
            assert_eq!(view.model.focus, PickerFocus::Filter);
            assert!(view.filter_open);
        });
        window.click(("picker-filter-option", 1usize), cx);
        entity.read_with(cx, |view, _| {
            assert_eq!(view.model.filter_index(), Some(1));
            assert!(!view.filter_open);
        });
        window.click(("picker-choice", 0usize), cx);
        entity.read_with(cx, |view, _| {
            assert_eq!(view.model.choice_values()[0].1, "true");
            assert_eq!(view.model.focus, PickerFocus::Choices);
        });
        window.click(("picker-choice", 1usize), cx);
        entity.read_with(cx, |view, _| assert_eq!(view.choice_open, Some(1)));
        window.click(("picker-choice-option", MAX_LIST_ITEMS + 1usize), cx);
        entity.read_with(cx, |view, _| {
            assert_eq!(view.model.choice_values()[1].1, "two");
            assert_eq!(view.choice_open, None);
        });
        window.click("picker-save-name", cx);
        entity.read_with(cx, |view, _| {
            assert_eq!(view.model.focus, PickerFocus::SaveName);
            assert_eq!(view.select_all, None);
        });
        window.double_click("picker-save-name", cx);
        entity.read_with(cx, |view, _| {
            assert_eq!(view.select_all, Some(PickerFocus::SaveName));
        });
        window.input("x", cx);
        entity.read_with(cx, |view, _| {
            assert_eq!(view.model.save_name, "x");
            assert_eq!(view.model.focus, PickerFocus::SaveName);
            assert_eq!(view.select_all, None);
        });
        window.click("picker-new-folder-button", cx);
        entity.read_with(cx, |view, _| {
            assert_eq!(view.model.focus, PickerFocus::NewFolder);
            assert_eq!(view.model.new_folder.as_deref(), Some(""));
        });
        window.click("picker-new-folder", cx);
        entity.read_with(cx, |view, _| {
            assert_eq!(view.model.focus, PickerFocus::NewFolder);
        });
    })
    .unwrap();
    // Type a name and confirm New Folder through the key path.
    cx.update_window(window, |_, window, cx| {
        window.input("fresh", cx);
        window.press("enter", cx);
    })
    .unwrap();
    settle(&entity, cx);
    assert!(
        dir.path().join("fresh").is_dir(),
        "the New Folder worker creates the directory"
    );
    entity.read_with(cx, |view, _| {
        assert_eq!(view.model.new_folder, None);
        assert_eq!(view.model.error, None);
    });
    render(window, cx);
    cx.update_window(window, |_, window, cx| {
        entity.update(cx, |view, cx| {
            view.model.overwrite = Some(view.model.folder.join("a.txt"));
            cx.notify();
        });
        window.render_frame(cx);
        window.click("picker-overwrite", cx);
    })
    .unwrap();
    match outcomes.recv_timeout(Duration::from_secs(2)) {
        Ok(PickerOutcomeMessage { outcome, .. }) => match outcome {
            PickerOutcome::Accepted { paths, .. } => {
                assert_eq!(paths, vec![at.join("a.txt")]);
            }
            other => panic!("expected accepted outcome, got {other:?}"),
        },
        other => panic!("missing accepted outcome: {other:?}"),
    }
}

#[gpui_kit::test]
fn picker_error_line_retry_and_cancel_send_one_outcome(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let storage = fixture(&dir);
    let at = Location::new_local(dir.path());
    let (view, outcomes, _delivered) = new_view(
        "error",
        open_request(&at, false, false),
        storage,
        vec![place("Home", &at.to_string())],
    );
    let (window, entity) = open_live(view, cx);
    settle(&entity, cx);
    entity.update(cx, |view, cx| {
        view.model.error = Some("missing".to_string());
        cx.notify();
    });
    render(window, cx);
    cx.update_window(window, |_, window, cx| {
        window.click("picker-error", cx);
    })
    .unwrap();
    settle(&entity, cx);
    entity.read_with(cx, |view, _| {
        assert_eq!(view.model.error, None);
    });
    cx.update_window(window, |_, window, cx| {
        window.click("picker-cancel", cx);
    })
    .unwrap();
    let outcome = outcomes.recv_timeout(Duration::from_secs(2)).unwrap();
    assert_eq!(outcome.id, "error");
    assert_eq!(outcome.outcome, PickerOutcome::Cancelled);
    assert!(outcomes.try_recv().is_err(), "a second outcome is dropped");
}

#[gpui_kit::test]
fn picker_runner_opens_one_window_per_request_and_cancels_on_close(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let storage = fixture(&dir);
    let at = Location::new_local(dir.path());
    let (outcomes, receiver) = mpsc::channel();
    let config = PickerRunConfig {
        storage: Arc::clone(&storage) as Arc<dyn Storage>,
        places: vec![place("Home", &at.to_string())],
        home: home(),
        theme: Theme::default(),
    };
    let mut runner = PickerRunner::new(config, outcomes);
    let (first, second) = cx.update(|cx| {
        gpui_kit::init(cx);
        let first = runner
            .open(
                crate::picker::run::OpenRequest {
                    id: "first".to_string(),
                    request: open_request(&at, false, false),
                },
                cx,
            )
            .unwrap();
        let second = runner
            .open(
                crate::picker::run::OpenRequest {
                    id: "second".to_string(),
                    request: open_request(&at, false, false),
                },
                cx,
            )
            .unwrap();
        assert!(
            runner
                .open(
                    crate::picker::run::OpenRequest {
                        id: "first".to_string(),
                        request: open_request(&at, false, false),
                    },
                    cx,
                )
                .is_err(),
            "a duplicate request id opens no window"
        );
        (first, second)
    });
    assert_eq!(runner.open_count(), 2);
    assert_eq!(runner.window_for("first"), Some(first));
    assert_eq!(runner.window_for("second"), Some(second));
    assert_ne!(first.window_id(), second.window_id());

    cx.update(|cx| {
        first
            .update(cx, |_, window, _| window.remove_window())
            .unwrap();
    });
    let outcome = receiver.recv_timeout(Duration::from_secs(2)).unwrap();
    assert_eq!(
        outcome,
        PickerOutcomeMessage {
            id: "first".to_string(),
            outcome: PickerOutcome::Cancelled,
        }
    );
    assert_eq!(runner.open_count(), 1);
    assert!(!runner.is_open("first"));
    assert!(runner.is_open("second"));
    assert!(receiver.try_recv().is_err());

    cx.update(|cx| {
        assert!(runner.close("second", cx));
        assert!(!runner.close("missing", cx));
    });
    let outcome = receiver.recv_timeout(Duration::from_secs(2)).unwrap();
    assert_eq!(
        outcome,
        PickerOutcomeMessage {
            id: "second".to_string(),
            outcome: PickerOutcome::Cancelled,
        }
    );
    assert_eq!(runner.open_count(), 0);
}
