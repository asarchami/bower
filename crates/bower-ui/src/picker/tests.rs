//! The picker view tests (R-229, R-234 to R-236, N-46, N-48, C-44, C-46,
//! AG-37, A-110, D-230, D-232).

use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use bower_config::{Theme, defaults};
use bower_core::{
    Bundle, Choice, ChoiceKind, Filter, FilterKind, FilterPattern, MAX_LIST_ITEMS, PickerMode,
    PickerOutcome, PickerRequest, Place, PlaceKind,
};
use bower_fs::{Local, Storage};
use bower_shared::format::{size_label, stamp_label};
use bower_shared::{IconId, Kind, Location};

use crate::colour::{hex, token};
use crate::gpui_prelude::assets::IconName;
use crate::gpui_prelude::test::TestWindowExt;
use crate::gpui_prelude::{
    AnyWindowHandle, AppContext, Bounds, Entity, FileDropEvent, InputEvent, Modifiers, Role,
    ScrollDelta, TestAppContext, WindowBounds, WindowOptions, point, px, size,
};
use crate::picker::keys::{PickerTarget, PointerGesture, pointer_action};
use crate::picker::model::{PickerEntry, PickerFocus, PickerPlaces, PickerSortKey};
use crate::picker::run::{PickerOutcomeMessage, PickerRunConfig, PickerRunner};
use crate::picker::view::{
    PickerHover, PickerView, entry_icon, visible_list_rows, visible_place_rows,
};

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

#[derive(Default)]
struct RecordingClipboard {
    written: Mutex<Vec<String>>,
}

impl bower_core::Clipboard for RecordingClipboard {
    fn copy(&self, text: &str) -> bower_shared::Result<Option<()>> {
        self.written
            .lock()
            .expect("the clipboard lock")
            .push(text.to_string());
        Ok(Some(()))
    }

    fn paste(&self) -> bower_shared::Result<Option<String>> {
        Ok(None)
    }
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
    new_view_with_theme(id, request, storage, places, Theme::default())
}

fn new_view_with_theme(
    id: &str,
    request: PickerRequest,
    storage: Arc<dyn Storage>,
    places: Vec<Place>,
    theme: Theme,
) -> (
    PickerView,
    mpsc::Receiver<PickerOutcomeMessage>,
    Arc<AtomicBool>,
) {
    let (outcomes, receiver) = mpsc::channel();
    let delivered = Arc::new(AtomicBool::new(false));
    let config = PickerRunConfig {
        storage,
        places: PickerPlaces {
            places,
            ..Default::default()
        },
        home: home(),
        theme,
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

fn shipped_theme() -> Theme {
    Theme::from_text(Path::new("/tmp/picker-theme.toml"), defaults::THEME_TEXT)
        .expect("the shipped theme parses")
}

fn theme_with(extra: &str) -> Theme {
    Theme::from_text(
        Path::new("/tmp/picker-theme-inline.toml"),
        &format!("{}\n{extra}", defaults::THEME_TEXT),
    )
    .expect("the inline picker theme parses")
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
        "picker-places",
        "picker-devices",
        "picker-remote",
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
        let breadcrumb = window.find(("picker-breadcrumb", 0usize));
        assert_eq!(breadcrumb.role(), Some(Role::Button));
        assert_eq!(breadcrumb.label(), Some("Open /"));
        let _ = window.find("picker-path-empty");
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
            ("picker-filter", PickerHover::Filter),
            ("picker-save-name", PickerHover::SaveName),
            ("picker-new-folder-button", PickerHover::NewFolderButton),
            ("picker-new-folder", PickerHover::NewFolderField),
            ("picker-cancel", PickerHover::Cancel),
            ("picker-accept", PickerHover::Accept),
            ("picker-overwrite", PickerHover::Overwrite),
            ("picker-error", PickerHover::ErrorLine),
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
        window.hover("picker-list-empty", cx);
        entity.read_with(cx, |view, _| {
            assert_ne!(view.hover, Some(PickerHover::ListEmpty));
        });
        window.click("picker-path-empty", cx);
        window.render_frame(cx);
        window.hover("picker-path", cx);
        entity.read_with(cx, |view, _| {
            assert_eq!(view.hover, Some(PickerHover::Path));
            assert_eq!(view.hover_fill(&PickerHover::Path), Some(hover_bg));
        });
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
    view.refresh_surfaces();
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

#[test]
fn picker_surfaces_keep_the_built_in_default_look() {
    let dir = tempfile::tempdir().unwrap();
    let storage = fixture(&dir);
    let at = Location::new_local(dir.path());
    let theme = shipped_theme();
    let (view, _outcomes, _delivered) = new_view_with_theme(
        "default-look",
        save_request(&at),
        storage,
        vec![place("Home", &at.to_string())],
        theme.clone(),
    );
    let surfaces = view.surfaces();

    assert_eq!(surfaces.window.bg, token(&theme, "region", "pane_bg"));
    assert_eq!(surfaces.window.fg, token(&theme, "row", "name"));
    assert_eq!(surfaces.window.font.size, 12.0);
    assert_eq!(surfaces.window.shape.padding_x, px(8.0));
    assert_eq!(surfaces.window.shape.padding_y, px(6.0));
    assert_eq!(surfaces.window.shape.gap, px(4.0));
    assert_eq!(surfaces.window.radius, px(0.0));
    assert!(surfaces.window.shadow.boxes.is_empty());

    assert_eq!(surfaces.path.bg, token(&theme, "region", "pane_bg"));
    assert_eq!(surfaces.path.fg, token(&theme, "row", "meta"));
    assert_eq!(surfaces.path.shape.padding_x, px(8.0));
    assert_eq!(surfaces.path.shape.padding_y, px(2.0));
    assert_eq!(surfaces.path.shape.item_padding_x, px(6.0));
    assert_eq!(surfaces.path.shape.item_padding_y, px(2.0));
    assert_eq!(surfaces.path.shape.gap, px(2.0));
    assert_eq!(
        surfaces.path.caret.color,
        token(&theme, "palette", "accent")
    );
    assert_eq!(surfaces.path.caret.width, px(2.0));
    assert_eq!(surfaces.path.caret.height, px(16.0));

    assert_eq!(surfaces.places.bg, token(&theme, "region", "sidebar_bg"));
    assert_eq!(surfaces.places.shape.padding_x, px(8.0));
    assert_eq!(surfaces.places.shape.padding_y, px(6.0));
    assert_eq!(surfaces.places.shape.gap, px(2.0));
    assert_eq!(surfaces.places.shape.item_padding_x, px(0.0));
    assert_eq!(surfaces.places.shape.item_padding_y, px(0.0));
    assert_eq!(surfaces.places.shape.item_gap, px(6.0));
    assert_eq!(surfaces.places.shape.icon_width, px(18.0));
    assert_eq!(surfaces.places.shape.icon_size, 15.0);
    assert!((surfaces.places.shape.width_share - 0.18).abs() < 0.001);
    assert_eq!(surfaces.places.shape.min_width, px(120.0));
    assert_eq!(surfaces.places.heading.size, 11.0);
    assert_eq!(surfaces.places.heading.color, token(&theme, "row", "meta"));
    assert_eq!(surfaces.places.font.size, 12.0);

    assert_eq!(surfaces.entries.font.size, theme.text.size);
    assert_eq!(surfaces.entries.shape.row_height, px(theme.text.size + 9.0));
    assert_eq!(surfaces.entries.shape.item_padding_x, px(8.0));
    assert_eq!(surfaces.entries.shape.item_padding_y, px(0.0));
    assert_eq!(surfaces.entries.shape.item_gap, px(6.0));
    assert_eq!(surfaces.entries.shape.padding_x, px(6.0));
    assert_eq!(surfaces.entries.shape.padding_y, px(4.0));
    assert_eq!(surfaces.entries.shape.min_height, px(40.0));
    assert_eq!(surfaces.entries.shape.icon_width, px(14.0));
    assert_eq!(surfaces.entries.radius, px(0.0));

    assert_eq!(surfaces.filter.shape.padding_x, px(6.0));
    assert_eq!(surfaces.filter.shape.padding_y, px(2.0));
    assert_eq!(surfaces.filter.shape.gap, px(8.0));
    assert_eq!(surfaces.filter.shape.item_gap, px(2.0));
    assert_eq!(surfaces.filter.shape.option_padding_x, px(12.0));
    assert_eq!(surfaces.filter.shape.option_padding_y, px(2.0));
    assert_eq!(surfaces.filter.shape.option_gap, px(1.0));

    assert_eq!(surfaces.choices.shape.padding_x, px(6.0));
    assert_eq!(surfaces.choices.shape.padding_y, px(2.0));
    assert_eq!(surfaces.choices.shape.gap, px(8.0));
    assert_eq!(surfaces.choices.shape.item_gap, px(2.0));
    assert_eq!(surfaces.choices.shape.option_padding_x, px(14.0));
    assert_eq!(surfaces.choices.shape.option_padding_y, px(2.0));
    assert_eq!(surfaces.choices.shape.option_gap, px(1.0));

    assert_eq!(surfaces.save.shape.padding_x, px(6.0));
    assert_eq!(surfaces.save.shape.padding_y, px(2.0));
    assert_eq!(surfaces.save.shape.gap, px(8.0));
    assert_eq!(surfaces.save.shape.control_padding_x, px(6.0));
    assert_eq!(surfaces.save.shape.control_padding_y, px(2.0));

    assert_eq!(surfaces.new_folder.shape.padding_x, px(6.0));
    assert_eq!(surfaces.new_folder.shape.padding_y, px(2.0));
    assert_eq!(surfaces.new_folder.shape.gap, px(8.0));
    assert_eq!(surfaces.new_folder.shape.control_padding_x, px(6.0));
    assert_eq!(surfaces.new_folder.shape.control_padding_y, px(0.0));
    assert_eq!(surfaces.new_folder.shape.button_padding_x, px(8.0));
    assert_eq!(surfaces.new_folder.shape.button_padding_y, px(2.0));

    assert_eq!(surfaces.dialog.bg, token(&theme, "region", "sidebar_bg"));
    assert_eq!(
        surfaces.dialog.border.color,
        token(&theme, "row", "hover_bg")
    );
    assert_eq!(surfaces.dialog.shape.padding_x, px(10.0));
    assert_eq!(surfaces.dialog.shape.padding_y, px(6.0));
    assert_eq!(surfaces.dialog.shape.gap, px(8.0));
    assert_eq!(surfaces.dialog.shape.button_padding_x, px(12.0));
    assert_eq!(surfaces.dialog.shape.button_padding_y, px(4.0));

    assert_eq!(
        surfaces.messages.border.color,
        token(&theme, "row", "hover_bg")
    );
    assert_eq!(surfaces.messages.shape.padding_x, px(10.0));
    assert_eq!(surfaces.messages.shape.padding_y, px(4.0));
    assert_eq!(surfaces.messages.shape.item_padding_x, px(6.0));
    assert_eq!(surfaces.messages.shape.item_padding_y, px(4.0));
    assert_eq!(surfaces.messages.shape.gap, px(8.0));
    assert_eq!(surfaces.messages.hover_bg, token(&theme, "row", "hover_bg"));
}

#[test]
fn picker_surface_overrides_reach_every_picker_area() {
    let dir = tempfile::tempdir().unwrap();
    let storage = fixture(&dir);
    let at = Location::new_local(dir.path());
    let theme = theme_with(
        r##"
[surface.picker_window]
bg = "#101010"
fg = "#111111"
opacity = 0.9
font.family = "Iosevka"
font.size = 14.0
font.weight = 500.0
shape.padding_x = 11.0
shape.padding_y = 7.0
shape.gap = 5.0

[surface.picker_path]
bg = "#202020"
fg = "#212121"
hover_bg = "#222222"
border.color = "#232323"
border.focus_color = "#242424"
border.width = 1.5
border.focus_width = 2.5
radius = 3.0
font.size = 13.0
caret.color = "#252525"
caret.width = 4.0
caret.height = 5.0
shape.padding_x = 12.0
shape.padding_y = 8.0
shape.gap = 6.0
shape.control_padding_x = 9.0
shape.min_height = 23.0

[surface.picker_places]
bg = "#303030"
fg = "#313131"
muted_fg = "#323232"
hover_bg = "#333333"
active_bg = "#343434"
border.color = "#353535"
border.focus_color = "#363636"
border.width = 1.5
border.focus_width = 2.5
radius = 4.0
font.size = 12.5
heading.size = 10.5
heading.color = "#373737"
heading.margin_top = 1.0
heading.padding_top = 2.0
heading.border_color = "#383838"
heading.border_width = 1.5
shape.width_share = 0.25
shape.min_width = 130.0
shape.padding_x = 13.0
shape.padding_y = 5.0
shape.gap = 3.0
shape.item_padding_x = 7.0
shape.item_padding_y = 1.0
shape.item_gap = 5.0
shape.icon_width = 17.0

[surface.picker_entries]
bg = "#404040"
fg = "#414141"
hidden_fg = "#424242"
hover_bg = "#434343"
active_bg = "#444444"
marked_bg = "#454545"
border.color = "#464646"
border.focus_color = "#474747"
border.width = 1.5
border.focus_width = 2.5
radius = 6.0
font.size = 15.0
shape.row_height = 33.0
shape.item_padding_x = 10.0
shape.item_padding_y = 2.0
shape.item_gap = 7.0
shape.padding_x = 9.0
shape.padding_y = 8.0
shape.min_height = 44.0
shape.icon_width = 18.0

[surface.picker_filter]
bg = "#505050"
fg = "#515151"
hover_bg = "#525252"
border.color = "#535353"
border.focus_color = "#545454"
border.width = 1.5
border.focus_width = 2.5
radius = 5.0
font.size = 13.5
shape.padding_x = 7.0
shape.padding_y = 3.0
shape.gap = 9.0
shape.item_gap = 4.0
shape.option_padding_x = 15.0
shape.option_padding_y = 3.0
shape.option_gap = 2.0

[surface.picker_choices]
bg = "#606060"
fg = "#616161"
hover_bg = "#626262"
border.color = "#636363"
border.focus_color = "#646464"
border.width = 1.5
border.focus_width = 2.5
radius = 5.5
font.size = 13.75
shape.padding_x = 7.5
shape.padding_y = 3.5
shape.gap = 9.5
shape.item_gap = 4.5
shape.option_padding_x = 16.0
shape.option_padding_y = 3.0
shape.option_gap = 2.0

[surface.picker_save]
bg = "#707070"
fg = "#717171"
hover_bg = "#727272"
border.color = "#737373"
border.focus_color = "#747474"
border.width = 1.5
border.focus_width = 2.5
radius = 7.0
font.size = 13.25
caret.color = "#757575"
caret.width = 3.5
caret.height = 4.5
shape.padding_x = 8.0
shape.padding_y = 4.0
shape.gap = 9.0
shape.control_padding_x = 10.0
shape.control_padding_y = 5.0

[surface.picker_new_folder]
bg = "#808080"
fg = "#818181"
hover_bg = "#828282"
border.color = "#838383"
border.focus_color = "#848484"
border.width = 1.5
border.focus_width = 2.5
radius = 9.0
font.size = 13.75
caret.color = "#858585"
caret.width = 3.0
caret.height = 4.0
shape.padding_x = 8.5
shape.padding_y = 4.5
shape.gap = 9.5
shape.control_padding_x = 10.5
shape.control_padding_y = 1.5
shape.button_padding_x = 11.5
shape.button_padding_y = 3.5

[surface.picker_dialog]
bg = "#909090"
fg = "#919191"
hover_bg = "#929292"
border.color = "#939393"
border.focus_color = "#949494"
border.width = 1.5
border.focus_width = 2.5
radius = 11.0
font.size = 13.0
shape.padding_x = 14.0
shape.padding_y = 9.0
shape.gap = 10.0
shape.button_padding_x = 15.0
shape.button_padding_y = 6.0

[surface.picker_messages]
bg = "#a0a0a0"
fg = "#a1a1a1"
hover_bg = "#a2a2a2"
border.color = "#a3a3a3"
border.focus_color = "#a4a4a4"
border.width = 1.5
border.focus_width = 2.5
radius = 12.0
font.size = 13.25
shape.padding_x = 16.0
shape.padding_y = 5.0
shape.item_padding_x = 7.5
shape.item_padding_y = 6.0
shape.gap = 9.0
"##,
    );
    let (mut view, _outcomes, _delivered) = new_view_with_theme(
        "override",
        open_request(&at, false, false),
        storage,
        vec![place("Home", &at.to_string())],
        theme.clone(),
    );
    let surfaces = view.surfaces();

    assert_eq!(surfaces.window.bg, hex("#101010"));
    assert_eq!(surfaces.window.fg, hex("#111111"));
    assert!((surfaces.window.opacity - 0.9).abs() < 0.001);
    assert_eq!(surfaces.window.font.family.as_deref(), Some("Iosevka"));
    assert_eq!(surfaces.window.font.size, 14.0);
    assert_eq!(surfaces.window.font.weight, Some(500.0));
    assert_eq!(surfaces.window.shape.padding_x, px(11.0));
    assert_eq!(surfaces.window.shape.padding_y, px(7.0));
    assert_eq!(surfaces.window.shape.gap, px(5.0));

    assert_eq!(surfaces.path.bg, hex("#202020"));
    assert_eq!(surfaces.path.fg, hex("#212121"));
    assert_eq!(surfaces.path.hover_bg, hex("#222222"));
    assert_eq!(surfaces.path.border.color, hex("#232323"));
    assert_eq!(surfaces.path.border.focus_color, hex("#242424"));
    assert_eq!(surfaces.path.border.width, px(1.5));
    assert_eq!(surfaces.path.border.focus_width, px(2.5));
    assert_eq!(surfaces.path.radius, px(3.0));
    assert_eq!(surfaces.path.font.size, 13.0);
    assert_eq!(surfaces.path.caret.color, hex("#252525"));
    assert_eq!(surfaces.path.caret.width, px(4.0));
    assert_eq!(surfaces.path.caret.height, px(5.0));
    assert_eq!(surfaces.path.shape.padding_x, px(12.0));
    assert_eq!(surfaces.path.shape.padding_y, px(8.0));
    assert_eq!(surfaces.path.shape.gap, px(6.0));
    assert_eq!(surfaces.path.shape.control_padding_x, px(9.0));
    assert_eq!(surfaces.path.shape.min_height, px(23.0));

    assert_eq!(surfaces.places.bg, hex("#303030"));
    assert_eq!(surfaces.places.fg, hex("#313131"));
    assert_eq!(surfaces.places.muted_fg, hex("#323232"));
    assert_eq!(surfaces.places.hover_bg, hex("#333333"));
    assert_eq!(surfaces.places.active_bg, hex("#343434"));
    assert_eq!(surfaces.places.border.color, hex("#353535"));
    assert_eq!(surfaces.places.border.focus_color, hex("#363636"));
    assert_eq!(surfaces.places.border.width, px(1.5));
    assert_eq!(surfaces.places.border.focus_width, px(2.5));
    assert_eq!(surfaces.places.radius, px(4.0));
    assert_eq!(surfaces.places.font.size, 12.5);
    assert_eq!(surfaces.places.heading.size, 10.5);
    assert_eq!(surfaces.places.heading.color, hex("#373737"));
    assert_eq!(surfaces.places.heading.margin_top, px(1.0));
    assert_eq!(surfaces.places.heading.padding_top, px(2.0));
    assert_eq!(surfaces.places.heading.border_color, hex("#383838"));
    assert_eq!(surfaces.places.heading.border_width, px(1.5));
    assert!((surfaces.places.shape.width_share - 0.25).abs() < 0.001);
    assert_eq!(surfaces.places.shape.min_width, px(130.0));
    assert_eq!(surfaces.places.shape.padding_x, px(13.0));
    assert_eq!(surfaces.places.shape.padding_y, px(5.0));
    assert_eq!(surfaces.places.shape.gap, px(3.0));
    assert_eq!(surfaces.places.shape.item_padding_x, px(7.0));
    assert_eq!(surfaces.places.shape.item_padding_y, px(1.0));
    assert_eq!(surfaces.places.shape.item_gap, px(5.0));
    assert_eq!(surfaces.places.shape.icon_width, px(17.0));

    assert_eq!(surfaces.entries.bg, hex("#404040"));
    assert_eq!(surfaces.entries.fg, hex("#414141"));
    assert_eq!(surfaces.entries.hidden_fg, hex("#424242"));
    assert_eq!(surfaces.entries.hover_bg, hex("#434343"));
    assert_eq!(surfaces.entries.active_bg, hex("#444444"));
    assert_eq!(surfaces.entries.marked_bg, hex("#454545"));
    assert_eq!(surfaces.entries.border.color, hex("#464646"));
    assert_eq!(surfaces.entries.border.focus_color, hex("#474747"));
    assert_eq!(surfaces.entries.border.width, px(1.5));
    assert_eq!(surfaces.entries.border.focus_width, px(2.5));
    assert_eq!(surfaces.entries.radius, px(6.0));
    assert_eq!(surfaces.entries.font.size, 15.0);
    assert_eq!(surfaces.entries.shape.row_height, px(33.0));
    assert_eq!(surfaces.entries.shape.item_padding_x, px(10.0));
    assert_eq!(surfaces.entries.shape.item_padding_y, px(2.0));
    assert_eq!(surfaces.entries.shape.item_gap, px(7.0));
    assert_eq!(surfaces.entries.shape.padding_x, px(9.0));
    assert_eq!(surfaces.entries.shape.padding_y, px(8.0));
    assert_eq!(surfaces.entries.shape.min_height, px(44.0));
    assert_eq!(surfaces.entries.shape.icon_width, px(18.0));

    assert_eq!(surfaces.filter.bg, hex("#505050"));
    assert_eq!(surfaces.filter.fg, hex("#515151"));
    assert_eq!(surfaces.filter.hover_bg, hex("#525252"));
    assert_eq!(surfaces.filter.border.color, hex("#535353"));
    assert_eq!(surfaces.filter.border.focus_color, hex("#545454"));
    assert_eq!(surfaces.filter.border.width, px(1.5));
    assert_eq!(surfaces.filter.radius, px(5.0));
    assert_eq!(surfaces.filter.font.size, 13.5);
    assert_eq!(surfaces.filter.shape.padding_x, px(7.0));
    assert_eq!(surfaces.filter.shape.padding_y, px(3.0));
    assert_eq!(surfaces.filter.shape.gap, px(9.0));
    assert_eq!(surfaces.filter.shape.item_gap, px(4.0));
    assert_eq!(surfaces.filter.shape.option_padding_x, px(15.0));
    assert_eq!(surfaces.filter.shape.option_padding_y, px(3.0));
    assert_eq!(surfaces.filter.shape.option_gap, px(2.0));

    assert_eq!(surfaces.choices.bg, hex("#606060"));
    assert_eq!(surfaces.choices.fg, hex("#616161"));
    assert_eq!(surfaces.choices.hover_bg, hex("#626262"));
    assert_eq!(surfaces.choices.border.color, hex("#636363"));
    assert_eq!(surfaces.choices.border.focus_color, hex("#646464"));
    assert_eq!(surfaces.choices.border.width, px(1.5));
    assert_eq!(surfaces.choices.radius, px(5.5));
    assert_eq!(surfaces.choices.font.size, 13.75);
    assert_eq!(surfaces.choices.shape.padding_x, px(7.5));
    assert_eq!(surfaces.choices.shape.padding_y, px(3.5));
    assert_eq!(surfaces.choices.shape.gap, px(9.5));
    assert_eq!(surfaces.choices.shape.item_gap, px(4.5));
    assert_eq!(surfaces.choices.shape.option_padding_x, px(16.0));
    assert_eq!(surfaces.choices.shape.option_padding_y, px(3.0));
    assert_eq!(surfaces.choices.shape.option_gap, px(2.0));

    assert_eq!(surfaces.save.bg, hex("#707070"));
    assert_eq!(surfaces.save.fg, hex("#717171"));
    assert_eq!(surfaces.save.hover_bg, hex("#727272"));
    assert_eq!(surfaces.save.border.color, hex("#737373"));
    assert_eq!(surfaces.save.border.focus_color, hex("#747474"));
    assert_eq!(surfaces.save.border.width, px(1.5));
    assert_eq!(surfaces.save.radius, px(7.0));
    assert_eq!(surfaces.save.font.size, 13.25);
    assert_eq!(surfaces.save.caret.color, hex("#757575"));
    assert_eq!(surfaces.save.caret.width, px(3.5));
    assert_eq!(surfaces.save.caret.height, px(4.5));
    assert_eq!(surfaces.save.shape.padding_x, px(8.0));
    assert_eq!(surfaces.save.shape.padding_y, px(4.0));
    assert_eq!(surfaces.save.shape.gap, px(9.0));
    assert_eq!(surfaces.save.shape.control_padding_x, px(10.0));
    assert_eq!(surfaces.save.shape.control_padding_y, px(5.0));

    assert_eq!(surfaces.new_folder.bg, hex("#808080"));
    assert_eq!(surfaces.new_folder.fg, hex("#818181"));
    assert_eq!(surfaces.new_folder.hover_bg, hex("#828282"));
    assert_eq!(surfaces.new_folder.border.color, hex("#838383"));
    assert_eq!(surfaces.new_folder.border.focus_color, hex("#848484"));
    assert_eq!(surfaces.new_folder.border.width, px(1.5));
    assert_eq!(surfaces.new_folder.radius, px(9.0));
    assert_eq!(surfaces.new_folder.font.size, 13.75);
    assert_eq!(surfaces.new_folder.caret.color, hex("#858585"));
    assert_eq!(surfaces.new_folder.caret.width, px(3.0));
    assert_eq!(surfaces.new_folder.caret.height, px(4.0));
    assert_eq!(surfaces.new_folder.shape.padding_x, px(8.5));
    assert_eq!(surfaces.new_folder.shape.padding_y, px(4.5));
    assert_eq!(surfaces.new_folder.shape.gap, px(9.5));
    assert_eq!(surfaces.new_folder.shape.control_padding_x, px(10.5));
    assert_eq!(surfaces.new_folder.shape.control_padding_y, px(1.5));
    assert_eq!(surfaces.new_folder.shape.button_padding_x, px(11.5));
    assert_eq!(surfaces.new_folder.shape.button_padding_y, px(3.5));

    assert_eq!(surfaces.dialog.bg, hex("#909090"));
    assert_eq!(surfaces.dialog.fg, hex("#919191"));
    assert_eq!(surfaces.dialog.hover_bg, hex("#929292"));
    assert_eq!(surfaces.dialog.border.color, hex("#939393"));
    assert_eq!(surfaces.dialog.border.focus_color, hex("#949494"));
    assert_eq!(surfaces.dialog.border.width, px(1.5));
    assert_eq!(surfaces.dialog.radius, px(11.0));
    assert_eq!(surfaces.dialog.font.size, 13.0);
    assert_eq!(surfaces.dialog.shape.padding_x, px(14.0));
    assert_eq!(surfaces.dialog.shape.padding_y, px(9.0));
    assert_eq!(surfaces.dialog.shape.gap, px(10.0));
    assert_eq!(surfaces.dialog.shape.button_padding_x, px(15.0));
    assert_eq!(surfaces.dialog.shape.button_padding_y, px(6.0));

    assert_eq!(surfaces.messages.bg, hex("#a0a0a0"));
    assert_eq!(surfaces.messages.fg, hex("#a1a1a1"));
    assert_eq!(surfaces.messages.hover_bg, hex("#a2a2a2"));
    assert_eq!(surfaces.messages.border.color, hex("#a3a3a3"));
    assert_eq!(surfaces.messages.border.focus_color, hex("#a4a4a4"));
    assert_eq!(surfaces.messages.border.width, px(1.5));
    assert_eq!(surfaces.messages.radius, px(12.0));
    assert_eq!(surfaces.messages.font.size, 13.25);
    assert_eq!(surfaces.messages.shape.padding_x, px(16.0));
    assert_eq!(surfaces.messages.shape.padding_y, px(5.0));
    assert_eq!(surfaces.messages.shape.item_padding_x, px(7.5));
    assert_eq!(surfaces.messages.shape.item_padding_y, px(6.0));
    assert_eq!(surfaces.messages.shape.gap, px(9.0));

    for (hover, expected) in [
        (PickerHover::Place(0), hex("#333333")),
        (PickerHover::Breadcrumb(0), hex("#222222")),
        (PickerHover::Path, hex("#222222")),
        (PickerHover::Row(0), hex("#434343")),
        (PickerHover::ListEmpty, hex("#434343")),
        (PickerHover::Filter, hex("#525252")),
        (PickerHover::FilterOption(0), hex("#525252")),
        (PickerHover::Choice(0), hex("#626262")),
        (
            PickerHover::ChoiceOption {
                choice: 0,
                value: "one".to_string(),
            },
            hex("#626262"),
        ),
        (PickerHover::SaveName, hex("#727272")),
        (PickerHover::NewFolderField, hex("#828282")),
        (PickerHover::NewFolderButton, hex("#828282")),
        (PickerHover::Cancel, hex("#929292")),
        (PickerHover::Accept, hex("#929292")),
        (PickerHover::Overwrite, hex("#a2a2a2")),
        (PickerHover::ErrorLine, hex("#a2a2a2")),
    ] {
        view.hover = Some(hover.clone());
        assert_eq!(view.hover_fill(&hover), Some(expected), "{hover:?}");
    }

    view.model.cursor = 0;
    view.hover = Some(PickerHover::Row(1));
    assert_eq!(view.row_fill(0, false), Some(hex("#444444")));
    assert_eq!(view.row_fill(1, false), Some(hex("#434343")));
    assert_eq!(view.row_fill(2, true), Some(hex("#454545")));
    assert_eq!(view.row_fill(2, false), None);

    view.model.place_cursor = 0;
    view.hover = Some(PickerHover::Place(1));
    assert_eq!(view.place_fill(0), Some(hex("#343434")));
    assert_eq!(view.place_fill(1), Some(hex("#333333")));
    assert_eq!(view.place_fill(2), None);
    assert_eq!(view.marker_fill(true), hex("#474747"));
    assert_eq!(
        view.marker_fill(false),
        token(&theme, "palette", "transparent")
    );
}

#[test]
fn a_picker_surface_override_changes_only_its_surface() {
    let dir = tempfile::tempdir().unwrap();
    let storage = fixture(&dir);
    let at = Location::new_local(dir.path());
    let (base_view, _outcomes, _delivered) = new_view_with_theme(
        "isolation-base",
        open_request(&at, false, false),
        Arc::clone(&storage) as Arc<dyn Storage>,
        vec![place("Home", &at.to_string())],
        shipped_theme(),
    );
    let before = base_view.surfaces().clone();
    let theme = theme_with(
        r##"
[surface.picker_entries]
bg = "#112233"
active_bg = "#445566"
border.focus_color = "#778899"
shape.row_height = 31.0
"##,
    );
    let (mut view, _outcomes, _delivered) = new_view_with_theme(
        "isolation",
        open_request(&at, false, false),
        storage,
        vec![place("Home", &at.to_string())],
        theme,
    );
    let after = view.surfaces();
    assert_ne!(after.entries, before.entries);
    assert_eq!(after.entries.bg, hex("#112233"));
    assert_eq!(after.entries.active_bg, hex("#445566"));
    assert_eq!(after.entries.border.focus_color, hex("#778899"));
    assert_eq!(after.entries.shape.row_height, px(31.0));
    assert_eq!(after.window, before.window);
    assert_eq!(after.path, before.path);
    assert_eq!(after.places, before.places);
    assert_eq!(after.filter, before.filter);
    assert_eq!(after.choices, before.choices);
    assert_eq!(after.save, before.save);
    assert_eq!(after.new_folder, before.new_folder);
    assert_eq!(after.dialog, before.dialog);
    assert_eq!(after.messages, before.messages);

    view.model.cursor = 0;
    assert_eq!(view.row_fill(0, false), Some(hex("#445566")));
    assert_eq!(view.marker_fill(true), hex("#778899"));
    view.model.place_cursor = 0;
    view.hover = Some(PickerHover::Place(0));
    assert_eq!(view.place_fill(0), Some(before.places.active_bg));
    assert_eq!(
        view.hover_fill(&PickerHover::Place(0)),
        Some(before.places.hover_bg)
    );
    view.hover = Some(PickerHover::Filter);
    assert_eq!(
        view.hover_fill(&PickerHover::Filter),
        Some(before.filter.hover_bg)
    );
}

#[test]
fn picker_window_takes_a_shadow_only_when_its_surface_sets_one() {
    let dir = tempfile::tempdir().unwrap();
    let storage = fixture(&dir);
    let at = Location::new_local(dir.path());
    let mut theme = shipped_theme();
    theme.shadow.color = "#00000080".to_string();
    theme.shadow.offset_y = 2.0;
    theme.shadow.blur = 4.0;
    let (view, _outcomes, _delivered) = new_view_with_theme(
        "shadow-global",
        open_request(&at, false, false),
        Arc::clone(&storage) as Arc<dyn Storage>,
        vec![place("Home", &at.to_string())],
        theme.clone(),
    );
    assert!(view.surfaces().window.shadow.boxes.is_empty());
    assert!(view.surfaces().path.shadow.boxes.is_empty());
    assert!(view.surfaces().dialog.shadow.boxes.is_empty());

    let mut themed = theme_with(
        r##"
[surface.picker_window]
shadow.blur = 6.0
"##,
    );
    themed.shadow = theme.shadow;
    let (view, _outcomes, _delivered) = new_view_with_theme(
        "shadow-surface",
        open_request(&at, false, false),
        storage,
        vec![place("Home", &at.to_string())],
        themed,
    );
    assert!(!view.surfaces().window.shadow.boxes.is_empty());
    assert!(view.surfaces().dialog.shadow.boxes.is_empty());
}

#[gpui_kit::test]
fn picker_places_use_the_bower_sidebar_headings(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let storage = fixture(&dir);
    let at = Location::new_local(dir.path());
    let mut work = place("Work", "/tmp");
    work.kind = PlaceKind::Favorite;
    let mut usb = place("USB", "/media/usb");
    usb.kind = PlaceKind::Device;
    usb.icon = IconId::new("mount");
    let mut notes = place("notes.txt", "/home/ada/notes.txt");
    notes.kind = PlaceKind::FavoriteFile;
    notes.icon = IconId::new("file");
    let mut server = place("ssh://box", "ssh://box");
    server.kind = PlaceKind::Server;
    server.icon = IconId::new("server");
    let (view, _outcomes, _delivered) = new_view(
        "favorites",
        save_request(&at),
        storage,
        vec![place("Home", &at.to_string()), work, usb, server, notes],
    );
    let (window, entity) = open_live(view, cx);
    settle(&entity, cx);
    render(window, cx);
    cx.update_window(window, |_, window, _| {
        assert_eq!(
            window.find(("picker-place-heading", 0usize)).label(),
            Some("Places")
        );
        assert_eq!(
            window.find(("picker-place-heading", 2usize)).label(),
            Some("Devices")
        );
        assert_eq!(
            window.find(("picker-place-heading", 3usize)).label(),
            Some("Remote")
        );
        assert_eq!(
            window.find(("picker-place-heading", 4usize)).label(),
            Some("Favorite files")
        );
        assert_eq!(
            window.find(("picker-place", 4usize)).label(),
            Some("notes.txt")
        );
        let _ = window.find(("sidebar-eject", 2usize));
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
fn picker_vim_motion_and_panel_focus_keys(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let storage = fixture(&dir);
    let at = Location::new_local(dir.path());
    let (view, _outcomes, _delivered) = new_view(
        "vim",
        open_request(&at, false, false),
        storage,
        vec![place("Home", &at.to_string())],
    );
    let (window, entity) = open_live(view, cx);
    settle(&entity, cx);
    render(window, cx);
    cx.update_window(window, |_, window, cx| {
        assert_eq!(entity.read_with(cx, |view, _| view.model.cursor), 0);
        window.press("j", cx);
        assert_eq!(entity.read_with(cx, |view, _| view.model.cursor), 1);
        window.press("k", cx);
        assert_eq!(entity.read_with(cx, |view, _| view.model.cursor), 0);

        window.press("ctrl-h", cx);
        assert_eq!(
            entity.read_with(cx, |view, _| view.model.focus),
            PickerFocus::Places
        );
        window.press("ctrl-l", cx);
        assert_eq!(
            entity.read_with(cx, |view, _| view.model.focus),
            PickerFocus::List
        );
        window.press("ctrl-l", cx);
        assert_eq!(
            entity.read_with(cx, |view, _| view.model.focus),
            PickerFocus::Path
        );
        let before = entity.read_with(cx, |view, _| view.model.path_edit.clone());
        window.press("j", cx);
        let after = entity.read_with(cx, |view, _| view.model.path_edit.clone());
        assert_eq!(after, Some(format!("{}j", before.unwrap())));
        assert_eq!(entity.read_with(cx, |view, _| view.model.cursor), 0);
        window.press("ctrl-l", cx);
        assert_eq!(
            entity.read_with(cx, |view, _| view.model.focus),
            PickerFocus::List
        );
        assert_eq!(
            entity.read_with(cx, |view, _| view.model.path_edit.clone()),
            None
        );
        window.press("ctrl-l", cx);
        assert_eq!(
            entity.read_with(cx, |view, _| view.model.focus),
            PickerFocus::Path
        );
        window.press("ctrl-j", cx);
        assert_eq!(
            entity.read_with(cx, |view, _| view.model.focus),
            PickerFocus::List
        );
        window.press("ctrl-k", cx);
        assert_eq!(
            entity.read_with(cx, |view, _| view.model.focus),
            PickerFocus::Path
        );
        window.press("ctrl-k", cx);
        assert_eq!(
            entity.read_with(cx, |view, _| view.model.focus),
            PickerFocus::List
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn picker_h_and_l_navigate_folders(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let storage = fixture(&dir);
    let at = Location::new_local(dir.path());
    let (view, _outcomes, _delivered) = new_view(
        "folders",
        open_request(&at, false, false),
        storage,
        vec![place("Home", &at.to_string())],
    );
    let (window, entity) = open_live(view, cx);
    settle(&entity, cx);
    render(window, cx);
    cx.update_window(window, |_, window, cx| {
        window.press("l", cx);
    })
    .unwrap();
    settle(&entity, cx);
    render(window, cx);
    entity.read_with(cx, |view, _| {
        assert_eq!(view.model.folder, at.join("sub"));
    });
    cx.update_window(window, |_, window, cx| {
        window.press("h", cx);
    })
    .unwrap();
    settle(&entity, cx);
    render(window, cx);
    entity.read_with(cx, |view, _| {
        assert_eq!(view.model.folder, at);
    });
}

#[gpui_kit::test]
fn picker_path_edit_escape_and_enter_leave_the_edit_mode(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let storage = fixture(&dir);
    let at = Location::new_local(dir.path());
    let (view, outcomes, _delivered) = new_view(
        "path-edit",
        open_request(&at, false, false),
        storage,
        vec![place("Home", &at.to_string())],
    );
    let (window, entity) = open_live(view, cx);
    settle(&entity, cx);
    render(window, cx);
    cx.update_window(window, |_, window, cx| {
        window.click("picker-path-empty", cx);
        window.render_frame(cx);
        entity.read_with(cx, |view, _| {
            assert_eq!(view.model.focus, PickerFocus::Path);
            assert!(view.model.path_edit.is_some());
        });
        window.press("escape", cx);
        window.render_frame(cx);
        entity.read_with(cx, |view, _| {
            assert_eq!(view.model.focus, PickerFocus::List);
            assert_eq!(view.model.path_edit, None);
            assert!(!view.model.is_closed());
        });
        window.click("picker-path-empty", cx);
        window.render_frame(cx);
        window.press("enter", cx);
        window.render_frame(cx);
        entity.read_with(cx, |view, _| {
            assert_eq!(view.model.focus, PickerFocus::List);
            assert_eq!(view.model.path_edit, None);
            assert!(!view.model.is_closed());
        });
        window.press("escape", cx);
    })
    .unwrap();
    let outcome = outcomes.recv_timeout(Duration::from_secs(2)).unwrap();
    assert_eq!(outcome.id, "path-edit");
    assert_eq!(outcome.outcome, PickerOutcome::Cancelled);
}

#[gpui_kit::test]
fn picker_row_pointer_paths_cover_click_double_right_wheel_and_drop(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let storage = fixture(&dir);
    let at = Location::new_local(dir.path());
    let mut places = vec![place("Home", &at.to_string())];
    for index in 1..64 {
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
        window.click("picker-path-empty", cx);
        window.render_frame(cx);
        entity.read_with(cx, |view, _| {
            assert_eq!(
                view.model.path_edit.as_deref(),
                Some(at.to_string().as_str())
            );
        });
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
        places: PickerPlaces {
            places: vec![place("Home", &at.to_string())],
            ..Default::default()
        },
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

#[test]
fn picker_visible_row_counts_scale_with_viewport_height() {
    assert_eq!(visible_list_rows(240.0), 4);
    assert_eq!(visible_place_rows(240.0), 4);
    assert_eq!(visible_list_rows(0.0), 4);
    assert_eq!(visible_place_rows(0.0), 4);
    assert!(visible_list_rows(1200.0) > visible_list_rows(300.0));
    assert!(visible_place_rows(1200.0) > visible_place_rows(300.0));
}

#[gpui_kit::test]
fn picker_rows_follow_small_and_tall_viewports(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let storage = fixture(&dir);
    let at = Location::new_local(dir.path());
    for index in 0..40 {
        storage
            .write(&at.join(format!("file{index:02}.txt")), b"x")
            .unwrap();
    }
    let mut places = vec![place("Home", &at.to_string())];
    for index in 1..48 {
        places.push(place(&format!("Place {index}"), "/tmp"));
    }
    let (view, _outcomes, _delivered) =
        new_view("viewport", open_request(&at, false, false), storage, places);
    let (window, entity) = open_live(view, cx);
    settle(&entity, cx);
    render(window, cx);
    cx.simulate_window_resize(window, size(px(500.0), px(240.0)));
    render(window, cx);
    let small = entity.read_with(cx, |view, _| view.row_capacities());
    assert_eq!(small, (visible_list_rows(240.0), visible_place_rows(240.0)));
    assert_eq!(small.0, 4);
    cx.simulate_window_resize(window, size(px(900.0), px(1200.0)));
    render(window, cx);
    let tall = entity.read_with(cx, |view, _| view.row_capacities());
    assert_eq!(
        tall,
        (visible_list_rows(1200.0), visible_place_rows(1200.0))
    );
    assert!(tall.0 > small.0);
    assert!(tall.1 > small.1);
}

#[gpui_kit::test]
fn picker_sort_headers_click_reverse_and_metadata_columns(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let storage = fixture(&dir);
    let at = Location::new_local(dir.path());
    storage
        .write(&at.join("long.txt"), b"012345678901")
        .unwrap();
    let (view, _outcomes, _delivered) = new_view(
        "sort",
        open_request(&at, false, false),
        storage,
        vec![place("Home", &at.to_string())],
    );
    let (window, entity) = open_live(view, cx);
    settle(&entity, cx);
    render(window, cx);
    let (size, modified) = entity.read_with(cx, |view, _| {
        let entry = view.model.entries.last().expect("the long file row");
        assert_eq!(entry.display_name(), "long.txt");
        (entry.size, entry.modified)
    });
    let expected_size = size_label(size);
    let expected_modified = stamp_label(modified);
    cx.update_window(window, |_, window, cx| {
        assert_eq!(
            window.find(("picker-row-size", 3usize)).label(),
            Some(expected_size.as_str())
        );
        assert_eq!(
            window.find(("picker-row-modified", 3usize)).label(),
            Some(expected_modified.as_str())
        );
        window.hover(("picker-sort-header", 1usize), cx);
        entity.read_with(cx, |view, _| {
            assert_eq!(
                view.hover,
                Some(PickerHover::SortHeader(PickerSortKey::Size))
            );
            assert!(
                view.hover_fill(&PickerHover::SortHeader(PickerSortKey::Size))
                    .is_some()
            );
        });
        window.click(("picker-sort-header", 1usize), cx);
        entity.read_with(cx, |view, _| {
            assert_eq!(view.model.sort_key, PickerSortKey::Size);
            assert!(!view.model.sort_reverse);
            let long = view
                .model
                .entries
                .iter()
                .rev()
                .find(|entry| entry.kind == Kind::File)
                .expect("a file row");
            assert_eq!(long.display_name(), "long.txt");
        });
        window.click(("picker-sort-header", 1usize), cx);
        entity.read_with(cx, |view, _| {
            assert!(view.model.sort_reverse);
            let long = view
                .model
                .entries
                .iter()
                .find(|entry| entry.kind == Kind::File)
                .expect("a file row");
            assert_eq!(long.display_name(), "long.txt");
        });
        let label = window
            .find(("picker-sort-header", 1usize))
            .label()
            .unwrap_or_default()
            .to_string();
        assert_eq!(label, "Size");
    })
    .unwrap();
}

#[gpui_kit::test]
fn picker_quick_filter_filters_rows_and_clears(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let storage = fixture(&dir);
    let at = Location::new_local(dir.path());
    storage.write(&at.join("long.txt"), b"long").unwrap();
    let (view, _outcomes, _delivered) = new_view(
        "filter",
        open_request(&at, false, false),
        storage,
        vec![place("Home", &at.to_string())],
    );
    let (window, entity) = open_live(view, cx);
    settle(&entity, cx);
    render(window, cx);
    cx.update_window(window, |_, window, cx| {
        window.press("/", cx);
        entity.read_with(cx, |view, _| assert!(view.model.quick_filter_open));
        window.render_frame(cx);
        window.hover("picker-quick-filter", cx);
        entity.read_with(cx, |view, _| {
            assert_eq!(view.hover, Some(PickerHover::QuickFilterField));
            assert!(view.hover_fill(&PickerHover::QuickFilterField).is_some());
        });
        window.input("long", cx);
        entity.read_with(cx, |view, _| {
            assert_eq!(view.model.quick_filter, "long");
            let names: Vec<String> = view
                .model
                .entries
                .iter()
                .map(PickerEntry::display_name)
                .collect();
            assert_eq!(names, ["long.txt"]);
        });
        assert_eq!(window.find("picker-quick-filter").value(), Some("long"));
        window.press("backspace", cx);
        entity.read_with(cx, |view, _| {
            assert_eq!(view.model.quick_filter, "lon");
            assert_eq!(view.model.entries.len(), 1);
        });
        window.hover("picker-quick-filter-clear", cx);
        entity.read_with(cx, |view, _| {
            assert_eq!(view.hover, Some(PickerHover::QuickFilterClear));
            assert!(view.hover_fill(&PickerHover::QuickFilterClear).is_some());
        });
        window.click("picker-quick-filter-clear", cx);
        entity.read_with(cx, |view, _| {
            assert!(!view.model.quick_filter_open);
            assert!(view.model.quick_filter.is_empty());
            assert_eq!(view.model.entries.len(), 4);
        });
    })
    .unwrap();
}

#[gpui_kit::test]
fn picker_new_folder_is_available_in_directory_open_mode(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let storage = fixture(&dir);
    let at = Location::new_local(dir.path());
    let (view, _outcomes, _delivered) = new_view(
        "new-folder-dir",
        open_request(&at, false, true),
        storage,
        vec![place("Home", &at.to_string())],
    );
    let (window, entity) = open_live(view, cx);
    settle(&entity, cx);
    render(window, cx);
    cx.update_window(window, |_, window, cx| {
        let button = window.find("picker-new-folder-button");
        assert_eq!(button.role(), Some(Role::Button));
        assert_eq!(button.label(), Some("New folder"));
        window.click("picker-new-folder-button", cx);
        entity.read_with(cx, |view, _| {
            assert_eq!(view.model.focus, PickerFocus::NewFolder);
            assert_eq!(view.model.new_folder.as_deref(), Some(""));
        });
        window.render_frame(cx);
        assert!(window.try_find("picker-new-folder").is_some());
    })
    .unwrap();
    cx.update_window(window, |_, window, cx| {
        window.input("fresh", cx);
        window.press("enter", cx);
    })
    .unwrap();
    settle(&entity, cx);
    assert!(
        dir.path().join("fresh").is_dir(),
        "the picker creates the folder in directory open mode"
    );
}

#[gpui_kit::test]
fn picker_context_menu_opens_and_dispatches_rows(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let storage = fixture(&dir);
    let at = Location::new_local(dir.path());
    let clipboard = Arc::new(RecordingClipboard::default());
    let (mut view, _outcomes, _delivered) = new_view(
        "menu",
        open_request(&at, false, true),
        storage,
        vec![place("Home", &at.to_string())],
    );
    view.set_clipboard(clipboard.clone());
    let (window, entity) = open_live(view, cx);
    settle(&entity, cx);
    render(window, cx);
    cx.update_window(window, |_, window, cx| {
        window.right_click(("picker-row", 0usize), cx);
        entity.read_with(cx, |view, _| {
            assert!(view.model.menu_open);
            assert_eq!(view.model.cursor, 0);
        });
        window.render_frame(cx);
        assert!(window.try_find("picker-menu").is_some());
        assert_eq!(
            window.find(("picker-menu-row", 2usize)).label(),
            Some("Copy Path")
        );
        window.hover(("picker-menu-row", 2usize), cx);
        entity.read_with(cx, |view, _| {
            assert_eq!(view.hover, Some(PickerHover::MenuRow(2)));
            assert!(view.hover_fill(&PickerHover::MenuRow(2)).is_some());
        });
        window.click("picker-menu-backdrop", cx);
        entity.read_with(cx, |view, _| {
            assert!(!view.model.menu_open);
        });
    })
    .unwrap();
    settle(&entity, cx);
    render(window, cx);
    cx.update_window(window, |_, window, cx| {
        window.right_click(("picker-row", 1usize), cx);
        window.render_frame(cx);
        window.click(("picker-menu-row", 2usize), cx);
        entity.read_with(cx, |view, _| {
            assert!(!view.model.menu_open);
            assert_eq!(view.model.cursor, 1);
        });
    })
    .unwrap();
    let written = clipboard
        .written
        .lock()
        .expect("the clipboard lock")
        .clone();
    assert_eq!(written, vec![at.join("a.txt").to_string()]);
}

#[gpui_kit::test]
fn picker_long_names_truncate_and_show_full_name_tooltips(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let storage = fixture(&dir);
    let at = Location::new_local(dir.path());
    let long_name = format!("{}notes.txt", "a-very-long-picker-file-name-".repeat(7));
    storage.write(&at.join(&long_name), b"x").unwrap();
    let long_place = format!("{} folder", "a-very-long-place-name-".repeat(12));
    let (view, _outcomes, _delivered) = new_view(
        "tooltip",
        open_request(&at, false, false),
        storage,
        vec![place("Home", &at.to_string()), place(&long_place, "/tmp")],
    );
    let (window, entity) = open_live(view, cx);
    settle(&entity, cx);
    render(window, cx);
    let row_index = entity.read_with(cx, |view, _| {
        view.model
            .entries
            .iter()
            .position(|entry| entry.display_name() == long_name)
            .expect("the long row")
    });
    cx.update_window(window, |_, window, cx| {
        window.hover(("picker-row", row_index), cx);
        entity.read_with(cx, |view, _| {
            let tooltip = view.hover_tooltip.as_ref();
            assert_eq!(
                tooltip.map(|(_, name, _)| name.as_str()),
                Some(long_name.as_str())
            );
        });
        window.render_frame(cx);
        assert!(window.try_find("picker-tooltip").is_some());
        window.hover(("picker-row", 0usize), cx);
        window.render_frame(cx);
        entity.read_with(cx, |view, _| assert!(view.hover_tooltip.is_none()));
        assert!(window.try_find("picker-tooltip").is_none());
        window.hover(("picker-place", 1usize), cx);
        entity.read_with(cx, |view, _| {
            let tooltip = view.hover_tooltip.as_ref();
            assert_eq!(
                tooltip.map(|(_, name, _)| name.as_str()),
                Some(long_place.as_str())
            );
        });
        window.render_frame(cx);
        assert!(window.try_find("picker-tooltip").is_some());
    })
    .unwrap();
}

#[test]
fn picker_broken_symlink_uses_the_file_x_icon() {
    let broken = PickerEntry {
        at: Location::new_local("/work/broken"),
        name: "broken".into(),
        kind: Kind::Symlink,
        hidden: false,
        link_to: None,
        size: 0,
        modified: None,
    };
    assert_eq!(entry_icon(&broken), IconName::FileX);
    let linked = PickerEntry {
        link_to: Some(Location::new_local("/work/target")),
        ..broken
    };
    assert_eq!(entry_icon(&linked), IconName::Link);
}

#[gpui_kit::test]
fn escape_and_backdrop_close_the_picker_menu_without_closing_the_picker(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let storage = fixture(&dir);
    let at = Location::new_local(dir.path());
    let (view, _outcomes, _delivered) = new_view(
        "menu-close",
        open_request(&at, false, true),
        storage,
        vec![place("Home", &at.to_string())],
    );
    let (window, entity) = open_live(view, cx);
    settle(&entity, cx);
    render(window, cx);
    cx.update_window(window, |_, window, cx| {
        window.right_click(("picker-row", 0usize), cx);
        window.render_frame(cx);
        entity.read_with(cx, |view, _| assert!(view.model.menu_open));
        window.press("escape", cx);
        entity.read_with(cx, |view, _| {
            assert!(!view.model.menu_open);
            assert!(!view.model.is_closed());
        });
        window.right_click(("picker-row", 0usize), cx);
        window.render_frame(cx);
        entity.read_with(cx, |view, _| assert!(view.model.menu_open));
        window.click("picker-menu-backdrop", cx);
        entity.read_with(cx, |view, _| {
            assert!(!view.model.menu_open);
            assert!(!view.model.is_closed());
        });
    })
    .unwrap();
    let _ = view;
}
