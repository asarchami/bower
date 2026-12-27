//! The picker key map and pointer map (R-229, R-234 to R-236, C-46,
//! A-111, D-230).
//!
//! Every key and pointer gesture maps to one `PickerAction`. The picker adds
//! no global keymap rows, so the map stays in this module. The map uses the
//! same action for a key path and a pointer path (AG-37).

use bower_shared::Location;

use super::model::{PickerAction, PickerEffect, PickerFocus, PickerModel, PickerSortKey};

/// The number of rows that one page key moves.
pub const PAGE_ROWS: usize = 10;

/// The focus ring order of the current mode (R-236, A-111).
pub fn focus_order(model: &PickerModel) -> Vec<PickerFocus> {
    model.focus_order()
}

/// The next focus stop, or the previous one when `forward` is false.
pub fn focus_step(model: &PickerModel, forward: bool) -> PickerFocus {
    let order = focus_order(model);
    if order.is_empty() {
        return model.focus;
    }
    let current = order.iter().position(|focus| *focus == model.focus);
    let next = match (current, forward) {
        (Some(index), true) => (index + 1) % order.len(),
        (Some(index), false) => (index + order.len() - 1) % order.len(),
        (None, true) => 0,
        (None, false) => order.len() - 1,
    };
    order[next]
}

/// One key press with its modifiers.
#[derive(Clone, Copy, Debug)]
pub struct KeyChord<'a> {
    /// The key name.
    pub key: &'a str,
    /// True holds Control.
    pub ctrl: bool,
    /// True holds Shift.
    pub shift: bool,
    /// True holds Alt.
    pub alt: bool,
}

impl<'a> KeyChord<'a> {
    /// Build one key press without modifiers.
    pub fn new(key: &'a str) -> Self {
        Self {
            key,
            ctrl: false,
            shift: false,
            alt: false,
        }
    }

    /// Add Control.
    pub fn ctrl(mut self) -> Self {
        self.ctrl = true;
        self
    }

    /// Add Shift.
    pub fn shift(mut self) -> Self {
        self.shift = true;
        self
    }

    /// Add Alt.
    pub fn alt(mut self) -> Self {
        self.alt = true;
        self
    }
}

/// Map one key press to one picker action (R-235, A-111).
///
/// The key names follow `bower_ui::root::keys::key_of_event`. A shifted
/// letter arrives as an upper-case key with `shift` false.
pub fn key_action(model: &PickerModel, chord: KeyChord<'_>) -> Option<PickerAction> {
    match (chord.ctrl, chord.alt) {
        (false, false) => unmodified_action(model, chord),
        (true, false) => ctrl_action(model, chord.key, chord.shift),
        (false, true) => alt_action(chord.key),
        (true, true) => None,
    }
}

/// Map one key without Ctrl or Alt.
fn unmodified_action(model: &PickerModel, chord: KeyChord<'_>) -> Option<PickerAction> {
    match chord.key {
        "Tab" if chord.shift => Some(PickerAction::FocusPrev),
        "Tab" => Some(PickerAction::FocusNext),
        "Esc" if model.menu_open => Some(PickerAction::CloseMenu),
        "Esc" => Some(PickerAction::Cancel),
        _ => plain_action(model, chord.key),
    }
}

/// Map one Alt chord.
fn alt_action(key: &str) -> Option<PickerAction> {
    match key {
        "Left" => Some(PickerAction::Back),
        "Right" => Some(PickerAction::Forward),
        "Up" => Some(PickerAction::Up),
        _ => None,
    }
}

/// Map one Ctrl chord.
fn ctrl_action(model: &PickerModel, key: &str, shift: bool) -> Option<PickerAction> {
    if key.eq_ignore_ascii_case("a") {
        return Some(PickerAction::SelectAll);
    }
    if key.eq_ignore_ascii_case("h") {
        return Some(PickerAction::Focus(PickerFocus::Places));
    }
    if key.eq_ignore_ascii_case("j") {
        return match model.focus {
            PickerFocus::Places => Some(PickerAction::MoveSection(1)),
            PickerFocus::Path => Some(PickerAction::Focus(PickerFocus::List)),
            _ => None,
        };
    }
    if key.eq_ignore_ascii_case("k") {
        return match model.focus {
            PickerFocus::Places => Some(PickerAction::MoveSection(-1)),
            PickerFocus::Path => Some(PickerAction::Focus(PickerFocus::List)),
            PickerFocus::List => Some(PickerAction::OpenPathEdit),
            _ => None,
        };
    }
    if key.eq_ignore_ascii_case("l") {
        if matches!(model.focus, PickerFocus::Places | PickerFocus::Path) {
            return Some(PickerAction::Focus(PickerFocus::List));
        }
        return Some(PickerAction::OpenPathEdit);
    }
    if (key == "N" || shift) && key.eq_ignore_ascii_case("n") && model.allows_new_folder() {
        return Some(PickerAction::OpenNewFolder);
    }
    None
}

/// Map one key without a modifier.
fn plain_action(model: &PickerModel, key: &str) -> Option<PickerAction> {
    match key {
        "Up" | "k" => Some(PickerAction::MoveCursor(-1)),
        "Down" | "j" => Some(PickerAction::MoveCursor(1)),
        "h" if model.focus == PickerFocus::List => Some(PickerAction::Up),
        "l" if matches!(model.focus, PickerFocus::List | PickerFocus::Places) => {
            Some(PickerAction::Enter)
        }
        "Home" => Some(PickerAction::Top),
        "End" => Some(PickerAction::Bottom),
        "PageUp" => Some(PickerAction::Page(-(PAGE_ROWS as i32))),
        "PageDown" => Some(PickerAction::Page(PAGE_ROWS as i32)),
        "Enter" => Some(PickerAction::Enter),
        "Space" | " " => Some(PickerAction::ToggleMark),
        "." => Some(PickerAction::ToggleHidden),
        "/" => Some(PickerAction::OpenQuickFilter),
        _ => None,
    }
}

/// Apply one key press to the model and answer its effects.
pub fn apply_key(model: &mut PickerModel, chord: KeyChord<'_>) -> Vec<PickerEffect> {
    match key_action(model, chord) {
        Some(action) => model.apply(action),
        None => Vec::new(),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
/// One pointer surface of the picker (R-236, mouse parity).
pub enum PickerTarget {
    /// One place row.
    Place {
        /// The row index.
        index: usize,
    },
    /// One breadcrumb segment.
    Breadcrumb {
        /// The parent folder that the segment opens.
        at: Location,
    },
    /// The location entry.
    LocationEntry,
    /// One file or folder row.
    Row {
        /// The row index.
        index: usize,
    },
    /// The empty area of the list.
    ListEmpty,
    /// The filter combo box.
    Filter,
    /// One choice control.
    Choice {
        /// The choice index.
        index: usize,
    },
    /// One option of a combo choice.
    ChoiceOption {
        /// The choice index.
        choice: usize,
        /// The option value.
        value: String,
    },
    /// The save name field.
    SaveName,
    /// The New Folder field.
    NewFolderField,
    /// The New Folder button.
    NewFolderButton,
    /// The Cancel button.
    CancelButton,
    /// The Accept button.
    AcceptButton,
    /// The close action.
    CloseAction,
    /// The overwrite confirmation row.
    OverwriteRow,
    /// The error line retry action.
    ErrorLine,
    /// One column sort header.
    SortHeader(PickerSortKey),
    /// The quick-filter input field.
    QuickFilterField,
    /// One row of the context menu.
    MenuRow(usize),
    /// The preview toggle control.
    PreviewToggle,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// One pointer gesture of the mouse support table (C-46).
pub enum PointerGesture {
    /// One left click with its modifier keys.
    Left {
        /// True toggles a mark or a choice.
        ctrl: bool,
        /// True marks a range.
        shift: bool,
    },
    /// One double click.
    Double,
    /// One right click.
    Right,
    /// One wheel step in rows.
    Wheel(i32),
    /// One drag start.
    Drag,
    /// One drop attempt.
    Drop,
}

/// Map one pointer gesture on one surface to one picker action.
///
/// A right click opens no menu (NG-52). A drag starts nothing and a drop
/// rejects the payload (NG-51). The list wheel moves the cursor and the
/// places wheel stays with the view scroll. A click on an out of range row
/// answers `None`.
pub fn pointer_action(
    model: &PickerModel,
    target: &PickerTarget,
    gesture: &PointerGesture,
) -> Option<PickerAction> {
    match gesture {
        PointerGesture::Left { ctrl, shift } => left_action(model, target, (*ctrl, *shift)),
        PointerGesture::Double => double_action(model, target),
        PointerGesture::Right => right_action(model, target),
        PointerGesture::Wheel(rows) => wheel_action(model, target, *rows),
        PointerGesture::Drag | PointerGesture::Drop => None,
    }
}

/// Map one left click with its modifier keys.
fn left_action(
    model: &PickerModel,
    target: &PickerTarget,
    mods: (bool, bool),
) -> Option<PickerAction> {
    left_navigation(model, target, mods).or_else(|| left_control(model, target))
}

/// Map a left click on a navigation surface.
fn left_navigation(
    model: &PickerModel,
    target: &PickerTarget,
    mods: (bool, bool),
) -> Option<PickerAction> {
    match target {
        PickerTarget::Place { index } => model
            .places
            .get(*index)
            .map(|place| PickerAction::OpenLocation(place.at.to_string())),
        PickerTarget::Breadcrumb { at } => Some(PickerAction::OpenLocation(at.to_string())),
        PickerTarget::LocationEntry => Some(PickerAction::Focus(PickerFocus::Path)),
        PickerTarget::SaveName => Some(PickerAction::Focus(PickerFocus::SaveName)),
        PickerTarget::Row { index } => row_click(model, *index, (1, mods.0, mods.1)),
        PickerTarget::ListEmpty => Some(PickerAction::Focus(PickerFocus::List)),
        PickerTarget::Filter => Some(PickerAction::Focus(PickerFocus::Filter)),
        PickerTarget::SortHeader(key) => Some(PickerAction::SetSort(*key)),
        PickerTarget::QuickFilterField => Some(PickerAction::OpenQuickFilter),
        PickerTarget::MenuRow(index) => menu_row_action(model, *index),
        PickerTarget::PreviewToggle => Some(PickerAction::TogglePreview),
        _ => None,
    }
}

/// Map a left click on a control.
fn left_control(model: &PickerModel, target: &PickerTarget) -> Option<PickerAction> {
    match target {
        PickerTarget::Choice { index } => choice_click(model, *index),
        PickerTarget::ChoiceOption { choice, value } => option_click(model, *choice, value),
        PickerTarget::NewFolderField | PickerTarget::NewFolderButton => model
            .allows_new_folder()
            .then_some(PickerAction::OpenNewFolder),
        PickerTarget::CancelButton => Some(PickerAction::Cancel),
        PickerTarget::AcceptButton => Some(PickerAction::Accept),
        PickerTarget::CloseAction => Some(PickerAction::Close),
        PickerTarget::OverwriteRow => model
            .overwrite
            .is_some()
            .then_some(PickerAction::ConfirmOverwrite(true)),
        PickerTarget::ErrorLine => Some(PickerAction::Retry),
        _ => None,
    }
}

/// Map one double click.
fn double_action(model: &PickerModel, target: &PickerTarget) -> Option<PickerAction> {
    match target {
        PickerTarget::Place { index } => model
            .places
            .get(*index)
            .map(|place| PickerAction::OpenLocation(place.at.to_string())),
        PickerTarget::LocationEntry => Some(PickerAction::Focus(PickerFocus::Path)),
        PickerTarget::Row { index } => row_click(model, *index, (2, false, false)),
        PickerTarget::SaveName => Some(PickerAction::Focus(PickerFocus::SaveName)),
        _ => None,
    }
}

/// Map one right click. A row right click opens the picker context menu.
fn right_action(model: &PickerModel, target: &PickerTarget) -> Option<PickerAction> {
    match target {
        PickerTarget::Place { index } => {
            (*index < model.places.len()).then_some(PickerAction::SelectPlace(*index))
        }
        PickerTarget::Row { index } => {
            (*index < model.entries.len()).then_some(PickerAction::OpenRowMenu { index: *index })
        }
        _ => None,
    }
}

/// Map one context menu row to its action.
///
/// The rows are Open, New Folder when the mode allows it, Copy Path, and
/// Toggle Preview.
fn menu_row_action(model: &PickerModel, index: usize) -> Option<PickerAction> {
    if model.allows_new_folder() {
        match index {
            0 => Some(PickerAction::Enter),
            1 => Some(PickerAction::OpenNewFolder),
            2 => Some(PickerAction::CopyFocusedPath),
            3 => Some(PickerAction::TogglePreview),
            _ => None,
        }
    } else {
        match index {
            0 => Some(PickerAction::Enter),
            1 => Some(PickerAction::CopyFocusedPath),
            2 => Some(PickerAction::TogglePreview),
            _ => None,
        }
    }
}

/// Map one list wheel step. The places wheel scrolls the column in the view.
fn wheel_action(model: &PickerModel, target: &PickerTarget, rows: i32) -> Option<PickerAction> {
    match target {
        PickerTarget::Row { index } if *index < model.entries.len() => {
            Some(PickerAction::MoveCursor(rows))
        }
        _ => None,
    }
}

/// Build one row click action for an in-range row.
fn row_click(
    model: &PickerModel,
    index: usize,
    click: (usize, bool, bool),
) -> Option<PickerAction> {
    let (click_count, ctrl, shift) = click;
    (index < model.entries.len()).then_some(PickerAction::ClickRow {
        index,
        click_count,
        ctrl,
        shift,
    })
}

/// Toggle a boolean choice or focus a list choice.
fn choice_click(model: &PickerModel, index: usize) -> Option<PickerAction> {
    let choice = model.choices.get(index)?;
    match &choice.kind {
        bower_core::ChoiceKind::Bool => {
            let next = if choice.checked() { "false" } else { "true" };
            Some(PickerAction::SetChoice(choice.id.clone(), next.to_string()))
        }
        bower_core::ChoiceKind::List(_) => Some(PickerAction::Focus(PickerFocus::Choices)),
    }
}

/// Select one valid option of a choice.
fn option_click(model: &PickerModel, index: usize, value: &str) -> Option<PickerAction> {
    let choice = model.choices.get(index)?;
    let valid = match &choice.kind {
        bower_core::ChoiceKind::List(options) => {
            options.iter().any(|(option, _label)| option == value)
        }
        bower_core::ChoiceKind::Bool => value == "true" || value == "false",
    };
    valid.then(|| PickerAction::SetChoice(choice.id.clone(), value.to_string()))
}

#[cfg(test)]
mod tests {
    use bower_core::{Choice, ChoiceKind, PickerMode, PickerOutcome, PickerRequest};
    use bower_shared::IconId;

    use super::*;
    use crate::picker::model::{PickerModel, REGION_PLACES};

    fn request(mode: PickerMode) -> PickerRequest {
        let mut request = crate::picker::test_support::request(mode);
        request.filters = vec![bower_core::Filter {
            name: "Text".to_string(),
            patterns: vec![bower_core::FilterPattern {
                kind: bower_core::FilterKind::Glob,
                pattern: "*.txt".to_string(),
            }],
        }];
        request.choices = vec![
            Choice {
                id: "check".to_string(),
                label: "Check".to_string(),
                kind: ChoiceKind::Bool,
                initial: String::new(),
            },
            Choice {
                id: "pick".to_string(),
                label: "Pick".to_string(),
                kind: ChoiceKind::List(vec![
                    ("one".to_string(), "One".to_string()),
                    ("two".to_string(), "Two".to_string()),
                ]),
                initial: String::new(),
            },
        ];
        request
    }

    fn open_model() -> PickerModel {
        PickerModel::new(
            request(PickerMode::Open {
                multiple: true,
                directory: true,
            }),
            Vec::new(),
            bower_shared::Location::new_local("/home/ada"),
        )
    }

    fn save_model() -> PickerModel {
        PickerModel::new(
            request(PickerMode::Save {
                current_name: Some("a.txt".to_string()),
                current_folder: Some(bower_shared::Location::new_local("/work")),
                current_file: None,
            }),
            Vec::new(),
            bower_shared::Location::new_local("/home/ada"),
        )
    }

    fn with_entries(mut model: PickerModel) -> PickerModel {
        model.entries = vec![
            crate::picker::model::PickerEntry {
                at: bower_shared::Location::new_local("/work/a.txt"),
                name: "a.txt".into(),
                kind: bower_shared::Kind::File,
                hidden: false,
                link_to: None,
                size: 0,
                modified: None,
            },
            crate::picker::model::PickerEntry {
                at: bower_shared::Location::new_local("/work/b.txt"),
                name: "b.txt".into(),
                kind: bower_shared::Kind::File,
                hidden: false,
                link_to: None,
                size: 0,
                modified: None,
            },
        ];
        model
    }

    #[test]
    fn every_key_maps_to_one_action() {
        let model = save_model();
        let cases = [
            ("Up", false, false, false, PickerAction::MoveCursor(-1)),
            ("Down", false, false, false, PickerAction::MoveCursor(1)),
            ("j", false, false, false, PickerAction::MoveCursor(1)),
            ("k", false, false, false, PickerAction::MoveCursor(-1)),
            ("h", false, false, false, PickerAction::Up),
            ("l", false, false, false, PickerAction::Enter),
            ("Home", false, false, false, PickerAction::Top),
            ("End", false, false, false, PickerAction::Bottom),
            (
                "PageUp",
                false,
                false,
                false,
                PickerAction::Page(-(PAGE_ROWS as i32)),
            ),
            (
                "PageDown",
                false,
                false,
                false,
                PickerAction::Page(PAGE_ROWS as i32),
            ),
            ("Enter", false, false, false, PickerAction::Enter),
            ("Space", false, false, false, PickerAction::ToggleMark),
            ("Tab", false, false, false, PickerAction::FocusNext),
            ("Tab", false, true, false, PickerAction::FocusPrev),
            ("Esc", false, false, false, PickerAction::Cancel),
            ("a", true, false, false, PickerAction::SelectAll),
            (
                "h",
                true,
                false,
                false,
                PickerAction::Focus(PickerFocus::Places),
            ),
            ("l", true, false, false, PickerAction::OpenPathEdit),
            (".", false, false, false, PickerAction::ToggleHidden),
            ("/", false, false, false, PickerAction::OpenQuickFilter),
            ("N", true, false, false, PickerAction::OpenNewFolder),
            ("Left", false, false, true, PickerAction::Back),
            ("Right", false, false, true, PickerAction::Forward),
            ("Up", false, false, true, PickerAction::Up),
        ];
        for (key, ctrl, shift, alt, action) in cases {
            assert_eq!(
                key_action(
                    &model,
                    KeyChord {
                        key,
                        ctrl,
                        shift,
                        alt
                    }
                ),
                Some(action),
                "key {key}"
            );
        }
    }

    #[test]
    fn new_folder_key_follows_the_request_mode() {
        let file_open = PickerModel::new(
            crate::picker::test_support::request(PickerMode::Open {
                multiple: false,
                directory: false,
            }),
            Vec::new(),
            bower_shared::Location::new_local("/home/ada"),
        );
        assert_eq!(key_action(&file_open, KeyChord::new("N").ctrl()), None);
        assert_eq!(
            key_action(&file_open, KeyChord::new("n").ctrl().shift()),
            None
        );
        let dir_open = open_model();
        assert_eq!(
            key_action(&dir_open, KeyChord::new("N").ctrl()),
            Some(PickerAction::OpenNewFolder)
        );
        assert_eq!(
            key_action(&dir_open, KeyChord::new("n").ctrl().shift()),
            Some(PickerAction::OpenNewFolder)
        );
    }

    #[test]
    fn the_focus_order_is_the_design_order() {
        let model = with_entries(save_model());
        assert_eq!(
            focus_order(&model),
            crate::picker::test_support::FOCUS_ORDER
        );
        let mut model = model;
        model.overwrite = Some(bower_shared::Location::new_local("/work/a.txt"));
        assert_eq!(focus_order(&model).last(), Some(&PickerFocus::Overwrite));
    }

    #[test]
    fn tab_walks_the_focus_ring_and_wraps() {
        let mut model = save_model();
        assert_eq!(model.focus, PickerFocus::List);
        model.apply(PickerAction::FocusNext);
        assert_eq!(model.focus, PickerFocus::Path);
        model.apply(PickerAction::FocusPrev);
        assert_eq!(model.focus, PickerFocus::List);
        model.apply(PickerAction::Focus(PickerFocus::Accept));
        model.apply(PickerAction::FocusNext);
        assert_eq!(model.focus, PickerFocus::Places);
        model.apply(PickerAction::FocusPrev);
        assert_eq!(model.focus, PickerFocus::Accept);
        assert_eq!(focus_step(&model, true), PickerFocus::Places);
    }

    #[test]
    fn ctrl_l_opens_the_path_entry_and_escape_cancels() {
        let mut model = save_model();
        let effects = apply_key(&mut model, KeyChord::new("l").ctrl());
        assert!(effects.is_empty());
        assert_eq!(model.focus, PickerFocus::Path);
        assert_eq!(model.path_edit.as_deref(), Some("/work"));
        let effects = apply_key(&mut model, KeyChord::new("Esc"));
        assert_eq!(
            effects,
            vec![PickerEffect::Outcome(PickerOutcome::Cancelled)]
        );
        assert!(model.is_closed());
    }

    #[test]
    fn ctrl_l_moves_from_places_or_path_to_the_list() {
        let mut model = open_model();
        model.focus = PickerFocus::Places;
        assert_eq!(
            key_action(&model, KeyChord::new("l").ctrl()),
            Some(PickerAction::Focus(PickerFocus::List))
        );
        model.focus = PickerFocus::Path;
        assert_eq!(
            key_action(&model, KeyChord::new("l").ctrl()),
            Some(PickerAction::Focus(PickerFocus::List))
        );
        assert_eq!(
            key_action(&model, KeyChord::new("j").ctrl()),
            Some(PickerAction::Focus(PickerFocus::List))
        );
        assert_eq!(
            key_action(&model, KeyChord::new("k").ctrl()),
            Some(PickerAction::Focus(PickerFocus::List))
        );
        model.focus = PickerFocus::List;
        assert_eq!(
            key_action(&model, KeyChord::new("l").ctrl()),
            Some(PickerAction::OpenPathEdit)
        );
        assert_eq!(
            key_action(&model, KeyChord::new("k").ctrl()),
            Some(PickerAction::OpenPathEdit)
        );
        assert_eq!(key_action(&model, KeyChord::new("j").ctrl()), None);
    }

    #[test]
    fn h_and_l_reach_folder_motion_only_from_the_list() {
        let mut model = open_model();
        model.focus = PickerFocus::List;
        assert_eq!(
            key_action(&model, KeyChord::new("h")),
            Some(PickerAction::Up)
        );
        assert_eq!(
            key_action(&model, KeyChord::new("l")),
            Some(PickerAction::Enter)
        );
        model.focus = PickerFocus::Places;
        assert_eq!(key_action(&model, KeyChord::new("h")), None);
        assert_eq!(
            key_action(&model, KeyChord::new("l")),
            Some(PickerAction::Enter)
        );
        model.focus = PickerFocus::Path;
        assert_eq!(key_action(&model, KeyChord::new("h")), None);
        assert_eq!(key_action(&model, KeyChord::new("l")), None);
    }

    #[test]
    fn a_minimal_request_hides_the_absent_focus_stops() {
        let model = PickerModel::new(
            crate::picker::test_support::request(PickerMode::Open {
                multiple: false,
                directory: false,
            }),
            Vec::new(),
            bower_shared::Location::new_local("/home/ada"),
        );
        assert_eq!(
            focus_order(&model),
            vec![
                PickerFocus::Places,
                PickerFocus::List,
                PickerFocus::Path,
                PickerFocus::Cancel,
                PickerFocus::Accept,
            ]
        );
    }

    #[test]
    fn ctrl_h_focuses_places_and_ctrl_j_k_move_between_sections() {
        let mut model = open_model();
        model.places = vec![
            bower_core::Place {
                name: "Home".to_string(),
                icon: bower_shared::IconId::new("home"),
                at: bower_shared::Location::new_local("/home/ada"),
                kind: bower_core::PlaceKind::Fixed,
            },
            bower_core::Place {
                name: "Work".to_string(),
                icon: bower_shared::IconId::new("dir"),
                at: bower_shared::Location::new_local("/work"),
                kind: bower_core::PlaceKind::Favorite,
            },
            bower_core::Place {
                name: "Notes".to_string(),
                icon: bower_shared::IconId::new("file"),
                at: bower_shared::Location::new_local("/home/ada/notes.txt"),
                kind: bower_core::PlaceKind::FavoriteFile,
            },
        ];
        model.place_cursor = 0;
        model.focus = PickerFocus::List;
        apply_key(&mut model, KeyChord::new("h").ctrl());
        assert_eq!(model.focus, PickerFocus::Places);
        apply_key(&mut model, KeyChord::new("j").ctrl());
        assert_eq!(
            model.place_cursor, 2,
            "Home and Work share the merged Places section, so the next section is Favorite files"
        );
        apply_key(&mut model, KeyChord::new("j").ctrl());
        assert_eq!(
            model.place_cursor, 2,
            "the last section keeps the cursor when no later section follows"
        );
        apply_key(&mut model, KeyChord::new("k").ctrl());
        assert_eq!(
            model.place_cursor, 0,
            "the previous section starts at the first Places row"
        );
        assert_eq!(key_action(&open_model(), KeyChord::new("j").ctrl()), None);
    }

    #[test]
    fn ctrl_shift_n_opens_the_new_folder_field_in_save_modes() {
        let mut model = save_model();
        let effects = apply_key(&mut model, KeyChord::new("N").ctrl());
        assert!(effects.is_empty());
        assert_eq!(model.focus, PickerFocus::NewFolder);
        assert_eq!(model.new_folder.as_deref(), Some(""));
    }

    #[test]
    fn row_pointer_gestures_map_to_the_key_actions() {
        let model = with_entries(open_model());
        let row = PickerTarget::Row { index: 1 };
        let left = PointerGesture::Left {
            ctrl: false,
            shift: false,
        };
        assert_eq!(
            pointer_action(&model, &row, &left),
            row_click(&model, 1, (1, false, false))
        );
        assert_eq!(
            pointer_action(&model, &row, &PointerGesture::Double),
            row_click(&model, 1, (2, false, false))
        );
        assert_eq!(
            pointer_action(&model, &row, &PointerGesture::Right),
            Some(PickerAction::OpenRowMenu { index: 1 })
        );
        assert_eq!(
            pointer_action(&model, &row, &PointerGesture::Wheel(2)),
            key_action(&model, KeyChord::new("Down")).map(|_| PickerAction::MoveCursor(2))
        );
        assert_eq!(pointer_action(&model, &row, &PointerGesture::Drag), None);
        assert_eq!(pointer_action(&model, &row, &PointerGesture::Drop), None);
        for (ctrl, shift) in [(true, false), (false, true)] {
            let gesture = PointerGesture::Left { ctrl, shift };
            assert_eq!(
                pointer_action(&model, &row, &gesture),
                row_click(&model, 1, (1, ctrl, shift))
            );
        }
    }

    #[test]
    fn place_breadcrumb_and_empty_list_gestures_map() {
        let mut model = open_model();
        model.places = vec![bower_core::Place {
            name: "Home".to_string(),
            icon: IconId::new("home"),
            at: Location::new_local("/home/ada"),
            kind: bower_core::PlaceKind::Fixed,
        }];
        let left = PointerGesture::Left {
            ctrl: false,
            shift: false,
        };
        let place = PickerTarget::Place { index: 0 };
        let open = Some(PickerAction::OpenLocation("/home/ada".to_string()));
        assert_eq!(pointer_action(&model, &place, &left), open);
        assert_eq!(
            pointer_action(&model, &place, &PointerGesture::Double),
            open
        );
        assert_eq!(
            pointer_action(&model, &place, &PointerGesture::Right),
            Some(PickerAction::SelectPlace(0))
        );
        assert_eq!(
            pointer_action(&model, &place, &PointerGesture::Wheel(1)),
            None
        );
        let crumb = PickerTarget::Breadcrumb {
            at: Location::new_local("/home"),
        };
        assert_eq!(
            pointer_action(&model, &crumb, &left),
            Some(PickerAction::OpenLocation("/home".to_string()))
        );
        assert_eq!(
            pointer_action(&model, &PickerTarget::ListEmpty, &left),
            Some(PickerAction::Focus(PickerFocus::List))
        );
        assert_eq!(
            pointer_action(
                &model,
                &PickerTarget::LocationEntry,
                &PointerGesture::Double
            ),
            Some(PickerAction::Focus(PickerFocus::Path))
        );
        assert_eq!(
            pointer_action(&model, &PickerTarget::SaveName, &left),
            Some(PickerAction::Focus(PickerFocus::SaveName))
        );
    }

    #[test]
    fn control_pointer_gestures_use_the_same_actions_as_keys() {
        let mut model = save_model();
        let left = PointerGesture::Left {
            ctrl: false,
            shift: false,
        };
        let cases = [
            (PickerTarget::CancelButton, Some(PickerAction::Cancel)),
            (PickerTarget::AcceptButton, Some(PickerAction::Accept)),
            (PickerTarget::CloseAction, Some(PickerAction::Close)),
            (
                PickerTarget::NewFolderField,
                Some(PickerAction::OpenNewFolder),
            ),
            (
                PickerTarget::NewFolderButton,
                Some(PickerAction::OpenNewFolder),
            ),
            (
                PickerTarget::Filter,
                Some(PickerAction::Focus(PickerFocus::Filter)),
            ),
            (PickerTarget::ErrorLine, Some(PickerAction::Retry)),
        ];
        for (target, action) in cases {
            assert_eq!(pointer_action(&model, &target, &left), action);
        }
        model.overwrite = Some(Location::new_local("/work/a.txt"));
        assert_eq!(
            pointer_action(&model, &PickerTarget::OverwriteRow, &left),
            Some(PickerAction::ConfirmOverwrite(true))
        );
        assert_eq!(
            pointer_action(&model, &PickerTarget::CancelButton, &PointerGesture::Right),
            None
        );
        assert_eq!(
            pointer_action(
                &model,
                &PickerTarget::AcceptButton,
                &PointerGesture::Wheel(1)
            ),
            None
        );
    }

    #[test]
    fn choice_pointer_gestures_toggle_or_select_options() {
        let model = save_model();
        let left = PointerGesture::Left {
            ctrl: false,
            shift: false,
        };
        assert_eq!(
            pointer_action(&model, &PickerTarget::Choice { index: 0 }, &left),
            Some(PickerAction::SetChoice(
                "check".to_string(),
                "true".to_string()
            ))
        );
        assert_eq!(
            pointer_action(&model, &PickerTarget::Choice { index: 1 }, &left),
            Some(PickerAction::Focus(PickerFocus::Choices))
        );
        assert_eq!(
            pointer_action(
                &model,
                &PickerTarget::ChoiceOption {
                    choice: 1,
                    value: "two".to_string()
                },
                &left
            ),
            Some(PickerAction::SetChoice(
                "pick".to_string(),
                "two".to_string()
            ))
        );
        assert_eq!(
            pointer_action(
                &model,
                &PickerTarget::ChoiceOption {
                    choice: 1,
                    value: "bad".to_string()
                },
                &left
            ),
            None
        );
    }

    #[test]
    fn the_modal_has_no_right_click_menu_or_drop_action() {
        let model = with_entries(save_model());
        let targets = [
            PickerTarget::LocationEntry,
            PickerTarget::ListEmpty,
            PickerTarget::Filter,
            PickerTarget::Choice { index: 0 },
            PickerTarget::SaveName,
            PickerTarget::NewFolderField,
            PickerTarget::NewFolderButton,
            PickerTarget::CancelButton,
            PickerTarget::AcceptButton,
            PickerTarget::CloseAction,
            PickerTarget::OverwriteRow,
            PickerTarget::ErrorLine,
        ];
        for target in targets {
            assert_eq!(
                pointer_action(&model, &target, &PointerGesture::Right),
                None,
                "right click opened a menu for {target:?}"
            );
        }
        let row = PickerTarget::Row { index: 0 };
        assert_eq!(
            pointer_action(&model, &row, &PointerGesture::Right),
            Some(PickerAction::OpenRowMenu { index: 0 })
        );
        let mut opened = model.clone();
        if let Some(action) = pointer_action(&opened, &row, &PointerGesture::Right) {
            opened.apply(action);
        }
        assert!(opened.menu_open);
        assert_eq!(opened.cursor, 0);
        assert_eq!(opened.menu_cursor, 0);
        assert_eq!(pointer_action(&model, &row, &PointerGesture::Drop), None);
        assert_eq!(pointer_action(&model, &row, &PointerGesture::Drag), None);
        let _ = REGION_PLACES;
        let _ = model.focus_stop_labels();
    }

    #[test]
    fn sort_quick_filter_menu_and_preview_pointer_paths_map() {
        let left = PointerGesture::Left {
            ctrl: false,
            shift: false,
        };
        let model = with_entries(save_model());
        assert_eq!(
            pointer_action(
                &model,
                &PickerTarget::SortHeader(PickerSortKey::Size),
                &left
            ),
            Some(PickerAction::SetSort(PickerSortKey::Size))
        );
        assert_eq!(
            pointer_action(&model, &PickerTarget::QuickFilterField, &left),
            Some(PickerAction::OpenQuickFilter)
        );
        assert_eq!(
            pointer_action(&model, &PickerTarget::PreviewToggle, &left),
            Some(PickerAction::TogglePreview)
        );
        assert_eq!(
            pointer_action(&model, &PickerTarget::MenuRow(0), &left),
            Some(PickerAction::Enter)
        );
        assert_eq!(
            pointer_action(&model, &PickerTarget::MenuRow(1), &left),
            Some(PickerAction::OpenNewFolder)
        );
        assert_eq!(
            pointer_action(&model, &PickerTarget::MenuRow(2), &left),
            Some(PickerAction::CopyFocusedPath)
        );
        assert_eq!(
            pointer_action(&model, &PickerTarget::MenuRow(3), &left),
            Some(PickerAction::TogglePreview)
        );
        assert_eq!(
            pointer_action(&model, &PickerTarget::MenuRow(4), &left),
            None
        );
        let file_open = with_entries(PickerModel::new(
            crate::picker::test_support::request(PickerMode::Open {
                multiple: false,
                directory: false,
            }),
            Vec::new(),
            bower_shared::Location::new_local("/home/ada"),
        ));
        assert_eq!(
            pointer_action(&file_open, &PickerTarget::MenuRow(1), &left),
            Some(PickerAction::CopyFocusedPath)
        );
        assert_eq!(
            pointer_action(&file_open, &PickerTarget::MenuRow(2), &left),
            Some(PickerAction::TogglePreview)
        );
        assert_eq!(
            pointer_action(&file_open, &PickerTarget::MenuRow(3), &left),
            None
        );
        let dir_open = with_entries(open_model());
        assert_eq!(
            pointer_action(&dir_open, &PickerTarget::NewFolderButton, &left),
            Some(PickerAction::OpenNewFolder)
        );
        assert_eq!(
            pointer_action(&file_open, &PickerTarget::NewFolderButton, &left),
            None
        );
        for target in [
            PickerTarget::SortHeader(PickerSortKey::Name),
            PickerTarget::QuickFilterField,
            PickerTarget::MenuRow(0),
            PickerTarget::PreviewToggle,
        ] {
            assert_eq!(
                pointer_action(&model, &target, &PointerGesture::Right),
                None,
                "right click opened a menu for {target:?}"
            );
        }
    }
}
