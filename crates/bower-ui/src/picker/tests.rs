//! The picker view tests (R-229, R-234 to R-236, N-46, N-48, C-44, C-46,
//! AG-37, A-110, D-230, D-232).

use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use bower_config::{Theme, ThemeMode, defaults};
use bower_core::{
    Bundle, Choice, ChoiceKind, Filter, FilterKind, FilterPattern, MAX_LIST_ITEMS, PickerMode,
    PickerOutcome, PickerRequest, Place, PlaceKind,
};
use bower_fs::{Local, Storage};
use bower_shared::format::{size_label, stamp_label};
use bower_shared::{IconId, Kind, Location};

use crate::colour::hex;
use crate::gpui_prelude::assets::IconName;
use crate::gpui_prelude::test::TestWindowExt;
use crate::gpui_prelude::{
    AnyWindowHandle, AppContext, Bounds, Entity, FileDropEvent, InputEvent, Modifiers, Role,
    ScrollDelta, TestAppContext, WindowBounds, WindowOptions, point, px, size,
};
use crate::layout_metrics::{LayoutMetrics, LayoutRole, RoleMetrics};
use crate::picker::keys::{PickerTarget, PointerGesture, pointer_action};
use crate::picker::model::{PickerEntry, PickerFocus, PickerPlaces, PickerSortKey};
use crate::picker::run::{PickerOutcomeMessage, PickerRunConfig, PickerRunner};
use crate::picker::view::{
    PickerHover, PickerSurfaces, PickerView, entry_icon, visible_list_rows, visible_place_rows,
};
use crate::surface::{ResolvedSection, SectionId, resolve_section};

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

fn surfaces_for_theme(theme: Theme) -> PickerSurfaces {
    PickerSurfaces {
        window: resolve_section(&theme, SectionId::Window),
        path: resolve_section(&theme, SectionId::MainHeader),
        path_field: resolve_section(&theme, SectionId::OverlayInput),
        places: resolve_section(&theme, SectionId::Sidebar),
        entries: resolve_section(&theme, SectionId::MainPane),
        filter: resolve_section(&theme, SectionId::Picker),
        choices: resolve_section(&theme, SectionId::Picker),
        save: resolve_section(&theme, SectionId::Picker),
        new_folder: resolve_section(&theme, SectionId::Picker),
        dialog: resolve_section(&theme, SectionId::Picker),
        messages: resolve_section(&theme, SectionId::OverlayNotice),
        tooltip: resolve_section(&theme, SectionId::OverlayTooltip),
        menu: resolve_section(&theme, SectionId::OverlayMenu),
    }
}

fn picker_window_role(style: &ResolvedSection) -> RoleMetrics {
    LayoutMetrics::for_text_size(style.font.size).picker_window()
}

fn picker_path_role(style: &ResolvedSection) -> RoleMetrics {
    LayoutMetrics::for_text_size(style.font.size).picker_path()
}

fn picker_places_role(style: &ResolvedSection) -> RoleMetrics {
    LayoutMetrics::for_text_size(style.font.size).picker_places()
}

fn picker_entries_role(style: &ResolvedSection) -> RoleMetrics {
    LayoutMetrics::for_text_size(style.font.size).picker_entries()
}

fn picker_bar_role(style: &ResolvedSection, role: LayoutRole) -> RoleMetrics {
    LayoutMetrics::for_text_size(style.font.size).picker_bar(role)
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
    let places = resolve_section(&Theme::default(), SectionId::Sidebar);
    let (hover_bg, cursor_bg) = (places.hover_bg, places.active_bg);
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
fn picker_row_fills_and_active_marker_come_from_the_theme() {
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
    theme.palette.accent = Some("#123456".to_string());
    theme.palette.active = Some("#111111".to_string());
    theme.palette.hover = Some("#222222".to_string());
    theme.palette.marked = Some("#333333".to_string());
    view.theme = theme.clone();
    view.refresh_surfaces();
    let entries = resolve_section(&theme, SectionId::MainPane);
    let places = resolve_section(&theme, SectionId::Sidebar);
    assert_eq!(entries.active_bg, hex("#111111"));
    assert_eq!(entries.hover_bg, hex("#222222"));
    assert_eq!(entries.marked_bg, hex("#333333"));
    assert_eq!(entries.border.focus_color, hex("#123456"));
    view.model.cursor = 1;
    view.model.place_cursor = 0;
    view.hover = Some(PickerHover::Row(0));
    assert_eq!(view.row_fill(1, false), Some(entries.active_bg));
    assert_eq!(view.row_fill(0, false), Some(entries.hover_bg));
    assert_eq!(view.row_fill(2, true), Some(entries.marked_bg));
    assert_eq!(view.row_fill(2, false), None);
    view.hover = Some(PickerHover::Place(1));
    assert_eq!(view.place_fill(0), Some(places.active_bg));
    assert_eq!(view.place_fill(1), Some(places.hover_bg));
    assert_eq!(view.place_fill(2), None);
    assert_eq!(view.marker_fill(true), entries.border.focus_color);
    assert_eq!(view.marker_fill(false), entries.clear);
}

#[test]
fn picker_window_and_path_keep_the_built_in_default_look() {
    let surfaces = surfaces_for_theme(shipped_theme());
    let window_role = picker_window_role(&surfaces.window);
    let path_role = picker_path_role(&surfaces.path);

    assert_eq!(surfaces.window.bg, hex("#14161a"));
    assert_eq!(surfaces.window.fg, hex("#e8e6e3"));
    assert_eq!(surfaces.window.font.size, 13.0);
    assert_eq!(window_role.padding_x, px(8.0));
    assert_eq!(window_role.padding_y, px(6.0));
    assert_eq!(window_role.gap, px(4.0));
    assert_eq!(surfaces.window.radius, px(0.0));
    assert!(surfaces.window.shadow.boxes.is_empty());

    assert_eq!(surfaces.path.bg, hex("#14161a"));
    assert_eq!(surfaces.path.fg, hex("#9aa0a6"));
    assert_eq!(path_role.padding_x, px(8.0));
    assert_eq!(path_role.padding_y, px(2.0));
    assert_eq!(path_role.item_padding_x, px(6.0));
    assert_eq!(path_role.item_padding_y, px(2.0));
    assert_eq!(path_role.gap, px(2.0));
    assert_eq!(surfaces.path.caret.color, hex("#d7a86e"));
    assert_eq!(surfaces.path.caret.width, px(2.0));
    assert_eq!(surfaces.path.caret.height, px(16.0));
}

#[test]
fn picker_places_and_entries_keep_the_built_in_default_look() {
    let theme = shipped_theme();
    let surfaces = surfaces_for_theme(theme.clone());
    let entries_role = picker_entries_role(&surfaces.entries);
    let heading = resolve_section(&theme, SectionId::SidebarHeading);

    assert_eq!(surfaces.places.bg, hex("#0f1115"));
    assert_eq!(surfaces.places.icon_size, 15.0);
    assert_places_geometry(&surfaces.places);
    assert_eq!(heading.heading_size, 11.0);
    assert_eq!(heading.fg, hex("#9aa0a6"));
    assert_eq!(surfaces.places.font.size, 13.0);

    let text_size = theme.typography.size.unwrap_or(13.0);
    assert_eq!(surfaces.entries.font.size, text_size);
    assert_eq!(entries_role.row_height, px(text_size + 9.0));
    assert_entries_geometry(&surfaces.entries);
    assert_eq!(surfaces.entries.radius, px(0.0));
}

#[test]
fn picker_bars_and_messages_keep_the_built_in_default_look() {
    let surfaces = surfaces_for_theme(shipped_theme());
    let filter_role = picker_bar_role(&surfaces.filter, LayoutRole::PickerFilter);
    let choices_role = picker_bar_role(&surfaces.choices, LayoutRole::PickerChoices);
    let save_role = picker_bar_role(&surfaces.save, LayoutRole::PickerSave);
    let new_folder_role = picker_bar_role(&surfaces.new_folder, LayoutRole::PickerNewFolder);
    let dialog_role = picker_bar_role(&surfaces.dialog, LayoutRole::PickerDialog);
    let messages_role = picker_bar_role(&surfaces.messages, LayoutRole::PickerMessages);

    assert_eq!(filter_role.padding_x, px(6.0));
    assert_eq!(filter_role.padding_y, px(2.0));
    assert_eq!(filter_role.gap, px(8.0));
    assert_eq!(filter_role.item_gap, px(2.0));
    assert_eq!(filter_role.option_padding_x, px(12.0));
    assert_eq!(filter_role.option_padding_y, px(2.0));
    assert_eq!(filter_role.option_gap, px(1.0));

    assert_eq!(choices_role.padding_x, px(6.0));
    assert_eq!(choices_role.padding_y, px(2.0));
    assert_eq!(choices_role.gap, px(8.0));
    assert_eq!(choices_role.option_padding_x, px(14.0));
    assert_eq!(choices_role.option_padding_y, px(2.0));

    assert_eq!(save_role.padding_x, px(6.0));
    assert_eq!(save_role.padding_y, px(2.0));
    assert_eq!(save_role.gap, px(8.0));
    assert_eq!(save_role.control_padding_x, px(6.0));
    assert_eq!(save_role.control_padding_y, px(2.0));

    assert_eq!(new_folder_role.padding_x, px(6.0));
    assert_eq!(new_folder_role.padding_y, px(2.0));
    assert_eq!(new_folder_role.gap, px(8.0));
    assert_eq!(new_folder_role.control_padding_x, px(6.0));
    assert_eq!(new_folder_role.control_padding_y, px(0.0));
    assert_eq!(new_folder_role.button_padding_x, px(8.0));
    assert_eq!(new_folder_role.button_padding_y, px(2.0));

    assert_eq!(surfaces.dialog.bg, hex("#14161a"));
    assert_eq!(surfaces.dialog.border.color, hex("#343a42"));
    assert_eq!(dialog_role.padding_x, px(10.0));
    assert_eq!(dialog_role.padding_y, px(6.0));
    assert_eq!(dialog_role.gap, px(8.0));
    assert_eq!(dialog_role.button_padding_x, px(12.0));
    assert_eq!(dialog_role.button_padding_y, px(4.0));

    assert_eq!(surfaces.messages.border.color, hex("#343a42"));
    assert_eq!(messages_role.padding_x, px(10.0));
    assert_eq!(messages_role.padding_y, px(4.0));
    assert_eq!(messages_role.item_padding_x, px(6.0));
    assert_eq!(messages_role.item_padding_y, px(4.0));
    assert_eq!(messages_role.gap, px(8.0));
    assert_eq!(surfaces.messages.hover_bg, hex("#1b1e24"));
}

const PICKER_OVERRIDE_THEME: &str = r##"
[typography]
heading_size = 10.5

[window]
bg = "#101010"
fg = "#111111"
opacity = 0.9
font_family = "Iosevka"
font_size = 14.0
font_weight = 500.0

[main.header]
bg = "#202020"
fg = "#212121"
hover_bg = "#222222"
border_color = "#232323"
focus_color = "#242424"
border_width = 1.5
focus_width = 2.5
radius = 3.0
font_size = 13.0

[sidebar]
bg = "#303030"
fg = "#313131"
muted = "#323232"
hover_bg = "#333333"
active_bg = "#343434"
border_color = "#353535"
focus_color = "#363636"
border_width = 1.5
focus_width = 2.5
radius = 4.0
font_size = 12.5

[sidebar.heading]
fg = "#373737"
border_color = "#383838"
border_width = 1.5

[main.pane]
bg = "#404040"
fg = "#414141"
hidden = "#424242"
hover_bg = "#434343"
active_bg = "#444444"
marked_bg = "#454545"
border_color = "#464646"
focus_color = "#474747"
border_width = 1.5
focus_width = 2.5
radius = 6.0
font_size = 15.0

[picker]
bg = "#505050"
fg = "#515151"
hover_bg = "#525252"
border_color = "#535353"
focus_color = "#545454"
border_width = 1.5
focus_width = 2.5
radius = 5.0
font_size = 13.5

[overlay.notice]
bg = "#a0a0a0"
fg = "#a1a1a1"
hover_bg = "#a2a2a2"
border_color = "#a3a3a3"
focus_color = "#a4a4a4"
border_width = 1.5
focus_width = 2.5
radius = 12.0
font_size = 13.25
"##;

fn picker_override_theme() -> Theme {
    theme_with(PICKER_OVERRIDE_THEME)
}

fn assert_places_geometry(style: &ResolvedSection) {
    let role = picker_places_role(style);
    assert!((role.width_share - 0.18).abs() < 0.001);
    assert_eq!(role.min_width, px(120.0));
    assert_eq!(role.padding_x, px(8.0));
    assert_eq!(role.padding_y, px(6.0));
    assert_eq!(role.gap, px(2.0));
    assert_eq!(role.item_padding_x, px(0.0));
    assert_eq!(role.item_padding_y, px(0.0));
    assert_eq!(role.item_gap, px(6.0));
    assert_eq!(role.icon_width, px(18.0));
}

fn assert_entries_geometry(style: &ResolvedSection) {
    let role = picker_entries_role(style);
    assert_eq!(role.item_padding_x, px(8.0));
    assert_eq!(role.item_padding_y, px(0.0));
    assert_eq!(role.item_gap, px(6.0));
    assert_eq!(role.padding_x, px(6.0));
    assert_eq!(role.padding_y, px(4.0));
    assert_eq!(role.min_height, px(40.0));
    assert_eq!(role.icon_width, px(14.0));
}

#[test]
fn picker_window_and_path_take_section_overrides() {
    let surfaces = surfaces_for_theme(picker_override_theme());
    let window_role = picker_window_role(&surfaces.window);
    let path_role = picker_path_role(&surfaces.path);

    assert_eq!(surfaces.window.bg, hex("#101010"));
    assert_eq!(surfaces.window.fg, hex("#111111"));
    assert!((surfaces.window.opacity - 0.9).abs() < 0.001);
    assert_eq!(surfaces.window.font.family.as_deref(), Some("Iosevka"));
    assert_eq!(surfaces.window.font.size, 14.0);
    assert_eq!(surfaces.window.font.weight, Some(500.0));
    assert_eq!(window_role.padding_x, px(8.0));
    assert_eq!(window_role.padding_y, px(6.0));
    assert_eq!(window_role.gap, px(4.0));

    assert_eq!(surfaces.path.bg, hex("#202020"));
    assert_eq!(surfaces.path.fg, hex("#212121"));
    assert_eq!(surfaces.path.hover_bg, hex("#222222"));
    assert_eq!(surfaces.path.border.color, hex("#232323"));
    assert_eq!(surfaces.path.border.focus_color, hex("#242424"));
    assert_eq!(surfaces.path.border.width, px(1.5));
    assert_eq!(surfaces.path.border.focus_width, px(2.5));
    assert_eq!(surfaces.path.radius, px(3.0));
    assert_eq!(surfaces.path.font.size, 13.0);
    assert_eq!(surfaces.path.caret.color, hex("#d7a86e"));
    assert_eq!(surfaces.path.caret.width, px(2.0));
    assert_eq!(surfaces.path.caret.height, px(16.0));
    assert_eq!(path_role.padding_x, px(8.0));
    assert_eq!(path_role.padding_y, px(2.0));
    assert_eq!(path_role.gap, px(2.0));
    assert_eq!(path_role.control_padding_x, px(0.0));
    assert_eq!(path_role.min_height, px(0.0));
}

#[test]
fn picker_places_take_section_overrides() {
    let theme = picker_override_theme();
    let surfaces = surfaces_for_theme(theme.clone());
    let heading = resolve_section(&theme, SectionId::SidebarHeading);
    let metrics = LayoutMetrics::for_text_size(surfaces.places.font.size);

    assert_eq!(surfaces.places.bg, hex("#303030"));
    assert_eq!(surfaces.places.fg, hex("#313131"));
    assert_eq!(surfaces.places.muted, hex("#323232"));
    assert_eq!(surfaces.places.hover_bg, hex("#333333"));
    assert_eq!(surfaces.places.active_bg, hex("#343434"));
    assert_eq!(surfaces.places.border.color, hex("#353535"));
    assert_eq!(surfaces.places.border.focus_color, hex("#363636"));
    assert_eq!(surfaces.places.border.width, px(1.5));
    assert_eq!(surfaces.places.border.focus_width, px(2.5));
    assert_eq!(surfaces.places.radius, px(4.0));
    assert_eq!(surfaces.places.font.size, 12.5);
    assert_eq!(heading.heading_size, 10.5);
    assert_eq!(heading.fg, hex("#373737"));
    assert_eq!(metrics.heading_margin_top, px(4.0));
    assert_eq!(metrics.heading_padding_top, px(6.0));
    assert_eq!(heading.border.color, hex("#383838"));
    assert_eq!(heading.border.width, px(1.5));
    assert_places_geometry(&surfaces.places);
}

#[test]
fn picker_entries_take_section_overrides() {
    let surfaces = surfaces_for_theme(picker_override_theme());
    let entry_role = picker_entries_role(&surfaces.entries);
    assert_eq!(surfaces.entries.bg, hex("#404040"));
    assert_eq!(surfaces.entries.fg, hex("#414141"));
    assert_eq!(surfaces.entries.hidden, hex("#424242"));
    assert_eq!(surfaces.entries.hover_bg, hex("#434343"));
    assert_eq!(surfaces.entries.active_bg, hex("#444444"));
    assert_eq!(surfaces.entries.marked_bg, hex("#454545"));
    assert_eq!(surfaces.entries.border.color, hex("#464646"));
    assert_eq!(surfaces.entries.border.focus_color, hex("#474747"));
    assert_eq!(surfaces.entries.border.width, px(1.5));
    assert_eq!(surfaces.entries.border.focus_width, px(2.5));
    assert_eq!(surfaces.entries.radius, px(6.0));
    assert_eq!(surfaces.entries.font.size, 15.0);
    assert_eq!(entry_role.row_height, px(24.0));
    assert_entries_geometry(&surfaces.entries);
}

#[test]
fn picker_bars_take_section_overrides() {
    let surfaces = surfaces_for_theme(picker_override_theme());
    let filter_role = picker_bar_role(&surfaces.filter, LayoutRole::PickerFilter);
    let choices_role = picker_bar_role(&surfaces.choices, LayoutRole::PickerChoices);
    let save_role = picker_bar_role(&surfaces.save, LayoutRole::PickerSave);
    let new_folder_role = picker_bar_role(&surfaces.new_folder, LayoutRole::PickerNewFolder);
    let dialog_role = picker_bar_role(&surfaces.dialog, LayoutRole::PickerDialog);
    for surface in [
        &surfaces.filter,
        &surfaces.choices,
        &surfaces.save,
        &surfaces.new_folder,
        &surfaces.dialog,
    ] {
        assert_eq!(surface.bg, hex("#505050"));
        assert_eq!(surface.fg, hex("#515151"));
        assert_eq!(surface.hover_bg, hex("#525252"));
        assert_eq!(surface.border.color, hex("#535353"));
        assert_eq!(surface.border.focus_color, hex("#545454"));
        assert_eq!(surface.border.width, px(1.5));
        assert_eq!(surface.border.focus_width, px(2.5));
        assert_eq!(surface.radius, px(5.0));
        assert_eq!(surface.font.size, 13.5);
    }
    assert_eq!(filter_role.padding_x, px(6.0));
    assert_eq!(filter_role.padding_y, px(2.0));
    assert_eq!(filter_role.gap, px(8.0));
    assert_eq!(filter_role.option_padding_x, px(12.0));
    assert_eq!(filter_role.option_padding_y, px(2.0));
    assert_eq!(filter_role.option_gap, px(1.0));
    assert_eq!(choices_role.option_padding_x, px(14.0));
    assert_eq!(choices_role.option_padding_y, px(2.0));
    assert_eq!(save_role.control_padding_x, px(6.0));
    assert_eq!(save_role.control_padding_y, px(2.0));
    assert_eq!(new_folder_role.control_padding_x, px(6.0));
    assert_eq!(new_folder_role.control_padding_y, px(0.0));
    assert_eq!(new_folder_role.button_padding_x, px(8.0));
    assert_eq!(new_folder_role.button_padding_y, px(2.0));
    assert_eq!(dialog_role.padding_x, px(10.0));
    assert_eq!(dialog_role.padding_y, px(6.0));
    assert_eq!(dialog_role.gap, px(8.0));
    assert_eq!(dialog_role.button_padding_x, px(12.0));
    assert_eq!(dialog_role.button_padding_y, px(4.0));
}

#[test]
fn picker_messages_take_the_notice_section_override() {
    let surfaces = surfaces_for_theme(picker_override_theme());
    let role = picker_bar_role(&surfaces.messages, LayoutRole::PickerMessages);
    assert_eq!(surfaces.messages.bg, hex("#a0a0a0"));
    assert_eq!(surfaces.messages.fg, hex("#a1a1a1"));
    assert_eq!(surfaces.messages.hover_bg, hex("#a2a2a2"));
    assert_eq!(surfaces.messages.border.color, hex("#a3a3a3"));
    assert_eq!(surfaces.messages.border.focus_color, hex("#a4a4a4"));
    assert_eq!(surfaces.messages.border.width, px(1.5));
    assert_eq!(surfaces.messages.border.focus_width, px(2.5));
    assert_eq!(surfaces.messages.radius, px(12.0));
    assert_eq!(surfaces.messages.font.size, 13.25);
    assert_eq!(role.padding_x, px(10.0));
    assert_eq!(role.padding_y, px(4.0));
    assert_eq!(role.item_padding_x, px(6.0));
    assert_eq!(role.item_padding_y, px(4.0));
    assert_eq!(role.gap, px(8.0));
}

fn pane_only_picker_theme() -> Theme {
    theme_with(
        r##"
[main.pane]
bg = "#112233"
active_bg = "#445566"
focus_color = "#778899"
font_size = 22.0
"##,
    )
}

#[test]
fn a_picker_section_override_changes_only_its_surface() {
    let before = surfaces_for_theme(shipped_theme());
    let after = surfaces_for_theme(pane_only_picker_theme());
    assert_ne!(after.entries, before.entries);
    assert_eq!(after.entries.bg, hex("#112233"));
    assert_eq!(after.entries.active_bg, hex("#445566"));
    assert_eq!(after.entries.border.focus_color, hex("#778899"));
    assert_eq!(picker_entries_role(&after.entries).row_height, px(31.0));
    assert_eq!(after.window, before.window);
    assert_eq!(after.path, before.path);
    assert_eq!(after.path_field, before.path_field);
    assert_eq!(after.places, before.places);
    assert_eq!(after.filter, before.filter);
    assert_eq!(after.choices, before.choices);
    assert_eq!(after.save, before.save);
    assert_eq!(after.new_folder, before.new_folder);
    assert_eq!(after.dialog, before.dialog);
    assert_eq!(after.messages, before.messages);
    assert_eq!(after.tooltip, before.tooltip);
}

#[test]
fn a_picker_section_override_reaches_the_row_markers() {
    let dir = tempfile::tempdir().unwrap();
    let storage = fixture(&dir);
    let at = Location::new_local(dir.path());
    let before = surfaces_for_theme(shipped_theme());
    let (mut view, _outcomes, _delivered) = new_view_with_theme(
        "isolation",
        open_request(&at, false, false),
        storage,
        vec![place("Home", &at.to_string())],
        pane_only_picker_theme(),
    );
    view.model.cursor = 0;
    assert_eq!(view.row_fill(0, false), Some(hex("#445566")));
    assert_eq!(view.marker_fill(true), hex("#778899"));
    assert_eq!(view.marker_fill(false), before.entries.clear);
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
fn picker_sections_follow_the_resolved_shadows() {
    let dir = tempfile::tempdir().unwrap();
    let storage = fixture(&dir);
    let at = Location::new_local(dir.path());
    let theme = theme_with(
        r##"
[metrics.shadow]
color = "#00000080"
offset_y = 2.0
blur = 4.0
"##,
    );
    let (view, _outcomes, _delivered) = new_view_with_theme(
        "shadow-global",
        open_request(&at, false, false),
        Arc::clone(&storage) as Arc<dyn Storage>,
        vec![place("Home", &at.to_string())],
        theme,
    );
    assert_eq!(view.surfaces().window.shadow.boxes.len(), 1);
    assert_eq!(view.surfaces().window.shadow.boxes[0].blur_radius, px(4.0));
    assert_eq!(view.surfaces().path.shadow.boxes.len(), 1);
    assert_eq!(view.surfaces().dialog.shadow.boxes.len(), 1);

    let themed = theme_with(
        r##"
[metrics.shadow]
color = "#00000080"
offset_y = 2.0
blur = 4.0

[window]
shadow = { blur = 6.0 }
"##,
    );
    let (view, _outcomes, _delivered) = new_view_with_theme(
        "shadow-surface",
        open_request(&at, false, false),
        storage,
        vec![place("Home", &at.to_string())],
        themed,
    );
    assert_eq!(view.surfaces().window.shadow.boxes.len(), 1);
    assert_eq!(view.surfaces().window.shadow.boxes[0].blur_radius, px(6.0));
    assert_eq!(view.surfaces().dialog.shadow.boxes[0].blur_radius, px(4.0));
}

#[test]
fn picker_matches_the_main_app_in_light_mode() {
    let dark = surfaces_for_theme(Theme::default());
    let light_theme = Theme::default().with_mode(ThemeMode::Light);
    let light = surfaces_for_theme(light_theme.clone());
    assert_ne!(light.window, dark.window);
    assert_ne!(light.entries, dark.entries);
    assert_ne!(light.places, dark.places);
    assert_ne!(light.menu, dark.menu);
    assert_eq!(light.window.bg, hex("#f6f7f9"));
    assert_eq!(light.path.bg, hex("#f6f7f9"));
    assert_eq!(light.path_field.bg, hex("#f6f7f9"));
    assert_eq!(light.places.bg, hex("#eceef2"));
    assert_eq!(light.entries.bg, hex("#f6f7f9"));
    assert_eq!(light.filter.bg, hex("#f6f7f9"));
    assert_eq!(light.messages.bg, hex("#f6f7f9"));
    assert_eq!(light.tooltip.bg, hex("#f6f7f9"));
    for (style, section) in [
        (&light.window, SectionId::Window),
        (&light.path, SectionId::MainHeader),
        (&light.path_field, SectionId::OverlayInput),
        (&light.places, SectionId::Sidebar),
        (&light.entries, SectionId::MainPane),
        (&light.filter, SectionId::Picker),
        (&light.messages, SectionId::OverlayNotice),
        (&light.tooltip, SectionId::OverlayTooltip),
        (&light.menu, SectionId::OverlayMenu),
    ] {
        assert_eq!(
            style,
            &resolve_section(&light_theme, section),
            "{section:?}"
        );
    }
}

const PALETTE_SIDEBAR_PANE_OVERRIDES: &str = r##"
[palette]
bg = "#010203"
surface = "#040506"
accent = "#070809"

[sidebar]
bg = "#101112"

[main.pane]
bg = "#202122"
active_bg = "#232425"
"##;

#[test]
fn picker_follows_palette_sidebar_and_main_pane_overrides() {
    let theme = theme_with(PALETTE_SIDEBAR_PANE_OVERRIDES);
    let surfaces = surfaces_for_theme(theme.clone());
    assert_eq!(surfaces.window.bg, hex("#010203"));
    assert_eq!(surfaces.path.bg, hex("#010203"));
    assert_eq!(surfaces.path_field.bg, hex("#010203"));
    assert_eq!(surfaces.entries.bg, hex("#202122"));
    assert_eq!(surfaces.entries.active_bg, hex("#232425"));
    assert_eq!(surfaces.places.bg, hex("#101112"));
    assert_eq!(surfaces.filter.bg, hex("#010203"));
    assert_eq!(surfaces.messages.bg, hex("#010203"));
    assert_eq!(surfaces.tooltip.bg, hex("#010203"));
}

#[test]
fn picker_row_fills_follow_palette_sidebar_and_main_pane_overrides() {
    let theme = theme_with(PALETTE_SIDEBAR_PANE_OVERRIDES);
    let dir = tempfile::tempdir().unwrap();
    let storage = fixture(&dir);
    let at = Location::new_local(dir.path());
    let (mut view, _outcomes, _delivered) = new_view_with_theme(
        "parity",
        open_request(&at, false, false),
        storage,
        vec![place("Home", &at.to_string())],
        theme.clone(),
    );
    view.model.cursor = 0;
    view.model.place_cursor = 0;
    assert_eq!(
        view.row_fill(0, false),
        Some(resolve_section(&theme, SectionId::MainPane).active_bg)
    );
    assert_eq!(
        view.place_fill(0),
        Some(resolve_section(&theme, SectionId::Sidebar).active_bg)
    );
    assert_eq!(
        view.marker_fill(true),
        resolve_section(&theme, SectionId::MainPane)
            .border
            .focus_color
    );
    assert_eq!(view.marker_fill(true), hex("#070809"));
}

#[test]
fn picker_path_field_and_tooltip_use_overlay_sections() {
    let theme = theme_with(
        r##"
[overlay.input]
bg = "#313233"
border_color = "#343536"
focus_color = "#373839"

[overlay.tooltip]
bg = "#414243"
fg = "#444546"
radius = 7.0
opacity = 0.85
"##,
    );
    let surfaces = surfaces_for_theme(theme.clone());
    assert_eq!(surfaces.path_field.bg, hex("#313233"));
    assert_eq!(surfaces.path_field.border.color, hex("#343536"));
    assert_eq!(surfaces.path_field.border.focus_color, hex("#373839"));
    assert_eq!(
        surfaces.path_field,
        resolve_section(&theme, SectionId::OverlayInput)
    );
    assert_eq!(surfaces.filter.bg, hex("#313233"));
    assert_eq!(surfaces.tooltip.bg, hex("#414243"));
    assert_eq!(surfaces.tooltip.fg, hex("#444546"));
    assert_eq!(surfaces.tooltip.radius, px(7.0));
    assert!((surfaces.tooltip.opacity - 0.85).abs() < 0.001);
    assert_eq!(
        surfaces.tooltip,
        resolve_section(&theme, SectionId::OverlayTooltip)
    );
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
