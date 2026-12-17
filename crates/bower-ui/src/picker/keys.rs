//! The picker key map and pointer map (R-229, R-234 to R-236, C-46,
//! A-111, D-230).
//!
//! Every key and pointer gesture maps to one `PickerAction`. The picker adds
//! no global keymap rows, so the map stays in this module. The map uses the
//! same action for a key path and a pointer path (AG-37).

use bower_shared::Location;

use super::model::{PickerAction, PickerEffect, PickerFocus, PickerModel};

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

/// Map one key press to one picker action (R-235, A-111).
///
/// The key names follow `bower_ui::root::keys::key_of_event`. A shifted
/// letter arrives as an upper-case key with `shift` false.
pub fn key_action(
    model: &PickerModel,
    key: &str,
    ctrl: bool,
    shift: bool,
    alt: bool,
) -> Option<PickerAction> {
    if key == "Tab" && !ctrl && !alt {
        return Some(if shift {
            PickerAction::FocusPrev
        } else {
            PickerAction::FocusNext
        });
    }
    if key == "Esc" && !alt {
        return Some(PickerAction::Cancel);
    }
    if alt && !ctrl {
        return match key {
            "Left" => Some(PickerAction::Back),
            "Right" => Some(PickerAction::Forward),
            "Up" => Some(PickerAction::Up),
            _ => None,
        };
    }
    if ctrl && !alt {
        if key.eq_ignore_ascii_case("a") {
            return Some(PickerAction::SelectAll);
        }
        if key.eq_ignore_ascii_case("h") {
            return Some(PickerAction::ToggleHidden);
        }
        if key.eq_ignore_ascii_case("l") {
            return Some(PickerAction::OpenPathEdit);
        }
        if (key == "N" || shift) && key.eq_ignore_ascii_case("n") {
            if model.is_save_mode() {
                return Some(PickerAction::OpenNewFolder);
            }
            return None;
        }
        return None;
    }
    if ctrl || alt {
        return None;
    }
    match key {
        "Up" => Some(PickerAction::MoveCursor(-1)),
        "Down" => Some(PickerAction::MoveCursor(1)),
        "Home" => Some(PickerAction::Top),
        "End" => Some(PickerAction::Bottom),
        "PageUp" => Some(PickerAction::Page(-(PAGE_ROWS as i32))),
        "PageDown" => Some(PickerAction::Page(PAGE_ROWS as i32)),
        "Enter" => Some(PickerAction::Enter),
        "Space" | " " => Some(PickerAction::ToggleMark),
        _ => None,
    }
}

/// Apply one key press to the model and answer its effects.
pub fn apply_key(
    model: &mut PickerModel,
    key: &str,
    ctrl: bool,
    shift: bool,
    alt: bool,
) -> Vec<PickerEffect> {
    match key_action(model, key, ctrl, shift, alt) {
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
    match target {
        PickerTarget::Place { index } => match gesture {
            PointerGesture::Left { .. } | PointerGesture::Double => model
                .places
                .get(*index)
                .map(|place| PickerAction::OpenLocation(place.at.to_string())),
            PointerGesture::Right => {
                if *index < model.places.len() {
                    Some(PickerAction::SelectPlace(*index))
                } else {
                    None
                }
            }
            PointerGesture::Wheel(_) | PointerGesture::Drag | PointerGesture::Drop => None,
        },
        PickerTarget::Breadcrumb { at } => match gesture {
            PointerGesture::Left { .. } => Some(PickerAction::OpenLocation(at.to_string())),
            PointerGesture::Double
            | PointerGesture::Right
            | PointerGesture::Wheel(_)
            | PointerGesture::Drag
            | PointerGesture::Drop => None,
        },
        PickerTarget::LocationEntry => match gesture {
            PointerGesture::Left { .. } | PointerGesture::Double => {
                Some(PickerAction::Focus(PickerFocus::Path))
            }
            PointerGesture::Right
            | PointerGesture::Wheel(_)
            | PointerGesture::Drag
            | PointerGesture::Drop => None,
        },
        PickerTarget::Row { index } => match gesture {
            PointerGesture::Left { ctrl, shift } => {
                if *index < model.entries.len() {
                    Some(PickerAction::ClickRow {
                        index: *index,
                        click_count: 1,
                        ctrl: *ctrl,
                        shift: *shift,
                    })
                } else {
                    None
                }
            }
            PointerGesture::Double => {
                if *index < model.entries.len() {
                    Some(PickerAction::ClickRow {
                        index: *index,
                        click_count: 2,
                        ctrl: false,
                        shift: false,
                    })
                } else {
                    None
                }
            }
            PointerGesture::Right => {
                if *index < model.entries.len() {
                    Some(PickerAction::ClickRow {
                        index: *index,
                        click_count: 1,
                        ctrl: false,
                        shift: false,
                    })
                } else {
                    None
                }
            }
            PointerGesture::Wheel(rows) => Some(PickerAction::MoveCursor(*rows)),
            PointerGesture::Drag | PointerGesture::Drop => None,
        },
        PickerTarget::ListEmpty => match gesture {
            PointerGesture::Left { .. } => Some(PickerAction::Focus(PickerFocus::List)),
            PointerGesture::Double
            | PointerGesture::Right
            | PointerGesture::Wheel(_)
            | PointerGesture::Drag
            | PointerGesture::Drop => None,
        },
        PickerTarget::Filter => match gesture {
            PointerGesture::Left { .. } => Some(PickerAction::Focus(PickerFocus::Filter)),
            PointerGesture::Double
            | PointerGesture::Right
            | PointerGesture::Wheel(_)
            | PointerGesture::Drag
            | PointerGesture::Drop => None,
        },
        PickerTarget::Choice { index } => match gesture {
            PointerGesture::Left { .. } => {
                let choice = model.choices.get(*index)?;
                match &choice.kind {
                    bower_core::ChoiceKind::Bool => {
                        let next = if choice.checked() { "false" } else { "true" };
                        Some(PickerAction::SetChoice(choice.id.clone(), next.to_string()))
                    }
                    bower_core::ChoiceKind::List(_) => {
                        Some(PickerAction::Focus(PickerFocus::Choices))
                    }
                }
            }
            PointerGesture::Double
            | PointerGesture::Right
            | PointerGesture::Wheel(_)
            | PointerGesture::Drag
            | PointerGesture::Drop => None,
        },
        PickerTarget::ChoiceOption { choice, value } => match gesture {
            PointerGesture::Left { .. } => {
                let choice = model.choices.get(*choice)?;
                let valid = match &choice.kind {
                    bower_core::ChoiceKind::List(options) => {
                        options.iter().any(|(option, _label)| option == value)
                    }
                    bower_core::ChoiceKind::Bool => value == "true" || value == "false",
                };
                if valid {
                    Some(PickerAction::SetChoice(choice.id.clone(), value.clone()))
                } else {
                    None
                }
            }
            PointerGesture::Double
            | PointerGesture::Right
            | PointerGesture::Wheel(_)
            | PointerGesture::Drag
            | PointerGesture::Drop => None,
        },
        PickerTarget::SaveName => match gesture {
            PointerGesture::Left { .. } | PointerGesture::Double => {
                Some(PickerAction::Focus(PickerFocus::SaveName))
            }
            PointerGesture::Right
            | PointerGesture::Wheel(_)
            | PointerGesture::Drag
            | PointerGesture::Drop => None,
        },
        PickerTarget::NewFolderField | PickerTarget::NewFolderButton => match gesture {
            PointerGesture::Left { .. } => {
                if model.is_save_mode() {
                    Some(PickerAction::OpenNewFolder)
                } else {
                    None
                }
            }
            PointerGesture::Double
            | PointerGesture::Right
            | PointerGesture::Wheel(_)
            | PointerGesture::Drag
            | PointerGesture::Drop => None,
        },
        PickerTarget::CancelButton => match gesture {
            PointerGesture::Left { .. } => Some(PickerAction::Cancel),
            PointerGesture::Double
            | PointerGesture::Right
            | PointerGesture::Wheel(_)
            | PointerGesture::Drag
            | PointerGesture::Drop => None,
        },
        PickerTarget::AcceptButton => match gesture {
            PointerGesture::Left { .. } => Some(PickerAction::Accept),
            PointerGesture::Double
            | PointerGesture::Right
            | PointerGesture::Wheel(_)
            | PointerGesture::Drag
            | PointerGesture::Drop => None,
        },
        PickerTarget::CloseAction => match gesture {
            PointerGesture::Left { .. } => Some(PickerAction::Close),
            PointerGesture::Double
            | PointerGesture::Right
            | PointerGesture::Wheel(_)
            | PointerGesture::Drag
            | PointerGesture::Drop => None,
        },
        PickerTarget::OverwriteRow => match gesture {
            PointerGesture::Left { .. } => {
                if model.overwrite.is_some() {
                    Some(PickerAction::ConfirmOverwrite(true))
                } else {
                    None
                }
            }
            PointerGesture::Double
            | PointerGesture::Right
            | PointerGesture::Wheel(_)
            | PointerGesture::Drag
            | PointerGesture::Drop => None,
        },
        PickerTarget::ErrorLine => match gesture {
            PointerGesture::Left { .. } => Some(PickerAction::Retry),
            PointerGesture::Double
            | PointerGesture::Right
            | PointerGesture::Wheel(_)
            | PointerGesture::Drag
            | PointerGesture::Drop => None,
        },
    }
}

#[cfg(test)]
mod tests {
    use bower_core::{Choice, ChoiceKind, PickerMode, PickerOutcome, PickerRequest};
    use bower_shared::IconId;

    use super::*;
    use crate::picker::model::{PickerModel, REGION_PLACES};

    fn request(mode: PickerMode) -> PickerRequest {
        PickerRequest {
            mode,
            title: "Picker".to_string(),
            accept_label: None,
            modal: true,
            parent_window: None,
            current_folder: None,
            filters: Vec::new(),
            current_filter: None,
            choices: vec![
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
            ],
        }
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
            },
            crate::picker::model::PickerEntry {
                at: bower_shared::Location::new_local("/work/b.txt"),
                name: "b.txt".into(),
                kind: bower_shared::Kind::File,
                hidden: false,
                link_to: None,
            },
        ];
        model
    }

    #[test]
    fn every_key_maps_to_one_action() {
        let model = save_model();
        assert_eq!(
            key_action(&model, "Up", false, false, false),
            Some(PickerAction::MoveCursor(-1))
        );
        assert_eq!(
            key_action(&model, "Down", false, false, false),
            Some(PickerAction::MoveCursor(1))
        );
        assert_eq!(
            key_action(&model, "Home", false, false, false),
            Some(PickerAction::Top)
        );
        assert_eq!(
            key_action(&model, "End", false, false, false),
            Some(PickerAction::Bottom)
        );
        assert_eq!(
            key_action(&model, "PageUp", false, false, false),
            Some(PickerAction::Page(-(PAGE_ROWS as i32)))
        );
        assert_eq!(
            key_action(&model, "PageDown", false, false, false),
            Some(PickerAction::Page(PAGE_ROWS as i32))
        );
        assert_eq!(
            key_action(&model, "Enter", false, false, false),
            Some(PickerAction::Enter)
        );
        assert_eq!(
            key_action(&model, "Space", false, false, false),
            Some(PickerAction::ToggleMark)
        );
        assert_eq!(
            key_action(&model, "Tab", false, false, false),
            Some(PickerAction::FocusNext)
        );
        assert_eq!(
            key_action(&model, "Tab", false, true, false),
            Some(PickerAction::FocusPrev)
        );
        assert_eq!(
            key_action(&model, "Esc", false, false, false),
            Some(PickerAction::Cancel)
        );
        assert_eq!(
            key_action(&model, "a", true, false, false),
            Some(PickerAction::SelectAll)
        );
        assert_eq!(
            key_action(&model, "h", true, false, false),
            Some(PickerAction::ToggleHidden)
        );
        assert_eq!(
            key_action(&model, "l", true, false, false),
            Some(PickerAction::OpenPathEdit)
        );
        assert_eq!(
            key_action(&model, "N", true, false, false),
            Some(PickerAction::OpenNewFolder)
        );
        assert_eq!(
            key_action(&model, "Left", false, false, true),
            Some(PickerAction::Back)
        );
        assert_eq!(
            key_action(&model, "Right", false, false, true),
            Some(PickerAction::Forward)
        );
        assert_eq!(
            key_action(&model, "Up", false, false, true),
            Some(PickerAction::Up)
        );
    }

    #[test]
    fn new_folder_key_stays_inactive_outside_save_modes() {
        let model = open_model();
        assert_eq!(key_action(&model, "N", true, false, false), None);
        assert_eq!(key_action(&model, "n", true, true, false), None);
    }

    #[test]
    fn the_focus_order_is_the_design_order() {
        let model = with_entries(save_model());
        assert_eq!(
            focus_order(&model),
            vec![
                PickerFocus::Places,
                PickerFocus::List,
                PickerFocus::Path,
                PickerFocus::Filter,
                PickerFocus::Choices,
                PickerFocus::SaveName,
                PickerFocus::NewFolder,
                PickerFocus::Cancel,
                PickerFocus::Accept,
            ]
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
        let effects = apply_key(&mut model, "l", true, false, false);
        assert!(effects.is_empty());
        assert_eq!(model.focus, PickerFocus::Path);
        assert_eq!(model.path_edit.as_deref(), Some("/work"));
        let effects = apply_key(&mut model, "Esc", false, false, false);
        assert_eq!(
            effects,
            vec![PickerEffect::Outcome(PickerOutcome::Cancelled)]
        );
        assert!(model.is_closed());
    }

    #[test]
    fn ctrl_shift_n_opens_the_new_folder_field_in_save_modes() {
        let mut model = save_model();
        let effects = apply_key(&mut model, "N", true, false, false);
        assert!(effects.is_empty());
        assert_eq!(model.focus, PickerFocus::NewFolder);
        assert_eq!(model.new_folder.as_deref(), Some(""));
    }

    #[test]
    fn row_pointer_gestures_map_to_the_key_actions() {
        let model = with_entries(open_model());
        let row = PickerTarget::Row { index: 1 };
        assert_eq!(
            pointer_action(
                &model,
                &row,
                &PointerGesture::Left {
                    ctrl: false,
                    shift: false,
                }
            ),
            Some(PickerAction::ClickRow {
                index: 1,
                click_count: 1,
                ctrl: false,
                shift: false,
            })
        );
        assert_eq!(
            pointer_action(&model, &row, &PointerGesture::Double),
            Some(PickerAction::ClickRow {
                index: 1,
                click_count: 2,
                ctrl: false,
                shift: false,
            })
        );
        assert_eq!(
            pointer_action(&model, &row, &PointerGesture::Right),
            Some(PickerAction::ClickRow {
                index: 1,
                click_count: 1,
                ctrl: false,
                shift: false,
            })
        );
        assert_eq!(
            pointer_action(&model, &row, &PointerGesture::Wheel(2)),
            key_action(&model, "Down", false, false, false).map(|_| PickerAction::MoveCursor(2))
        );
        assert_eq!(pointer_action(&model, &row, &PointerGesture::Drag), None);
        assert_eq!(pointer_action(&model, &row, &PointerGesture::Drop), None);
        assert_eq!(
            pointer_action(
                &model,
                &row,
                &PointerGesture::Left {
                    ctrl: true,
                    shift: false,
                }
            ),
            Some(PickerAction::ClickRow {
                index: 1,
                click_count: 1,
                ctrl: true,
                shift: false,
            })
        );
        assert_eq!(
            pointer_action(
                &model,
                &row,
                &PointerGesture::Left {
                    ctrl: false,
                    shift: true,
                }
            ),
            Some(PickerAction::ClickRow {
                index: 1,
                click_count: 1,
                ctrl: false,
                shift: true,
            })
        );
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
        let place = PickerTarget::Place { index: 0 };
        assert_eq!(
            pointer_action(
                &model,
                &place,
                &PointerGesture::Left {
                    ctrl: false,
                    shift: false
                }
            ),
            Some(PickerAction::OpenLocation("/home/ada".to_string()))
        );
        assert_eq!(
            pointer_action(&model, &place, &PointerGesture::Double),
            Some(PickerAction::OpenLocation("/home/ada".to_string()))
        );
        assert_eq!(
            pointer_action(&model, &place, &PointerGesture::Right),
            Some(PickerAction::SelectPlace(0))
        );
        assert_eq!(
            pointer_action(&model, &place, &PointerGesture::Wheel(1)),
            None
        );
        assert_eq!(
            pointer_action(
                &model,
                &PickerTarget::Breadcrumb {
                    at: Location::new_local("/home")
                },
                &PointerGesture::Left {
                    ctrl: false,
                    shift: false
                }
            ),
            Some(PickerAction::OpenLocation("/home".to_string()))
        );
        assert_eq!(
            pointer_action(
                &model,
                &PickerTarget::ListEmpty,
                &PointerGesture::Left {
                    ctrl: false,
                    shift: false
                }
            ),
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
            pointer_action(
                &model,
                &PickerTarget::SaveName,
                &PointerGesture::Left {
                    ctrl: false,
                    shift: false
                }
            ),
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
        assert_eq!(
            pointer_action(&model, &PickerTarget::CancelButton, &left),
            key_action(&model, "Esc", false, false, false)
        );
        assert_eq!(
            pointer_action(&model, &PickerTarget::AcceptButton, &left),
            Some(PickerAction::Accept)
        );
        assert_eq!(
            pointer_action(&model, &PickerTarget::CloseAction, &left),
            Some(PickerAction::Close)
        );
        assert_eq!(
            pointer_action(&model, &PickerTarget::NewFolderField, &left),
            key_action(&model, "N", true, false, false)
        );
        assert_eq!(
            pointer_action(&model, &PickerTarget::NewFolderButton, &left),
            key_action(&model, "N", true, false, false)
        );
        assert_eq!(
            pointer_action(&model, &PickerTarget::Filter, &left),
            Some(PickerAction::Focus(PickerFocus::Filter))
        );
        assert_eq!(
            pointer_action(&model, &PickerTarget::ErrorLine, &left),
            Some(PickerAction::Retry)
        );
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
            Some(PickerAction::ClickRow {
                index: 0,
                click_count: 1,
                ctrl: false,
                shift: false,
            })
        );
        assert_eq!(pointer_action(&model, &row, &PointerGesture::Drop), None);
        assert_eq!(pointer_action(&model, &row, &PointerGesture::Drag), None);
        let _ = REGION_PLACES;
        let _ = model.focus_stop_labels();
    }
}
