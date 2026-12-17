//! Shared test helpers for the picker modules.

use bower_core::{PickerMode, PickerRequest};

use crate::picker::model::PickerFocus;

/// One picker request with empty options.
pub fn request(mode: PickerMode) -> PickerRequest {
    PickerRequest {
        mode,
        title: "Picker request".to_string(),
        accept_label: None,
        modal: true,
        parent_window: None,
        current_folder: None,
        filters: Vec::new(),
        current_filter: None,
        choices: Vec::new(),
    }
}

/// The focus ring order of a picker without the overwrite row.
pub const FOCUS_ORDER: [PickerFocus; 9] = [
    PickerFocus::Places,
    PickerFocus::List,
    PickerFocus::Path,
    PickerFocus::Filter,
    PickerFocus::Choices,
    PickerFocus::SaveName,
    PickerFocus::NewFolder,
    PickerFocus::Cancel,
    PickerFocus::Accept,
];
