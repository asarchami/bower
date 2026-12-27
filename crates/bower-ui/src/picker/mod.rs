//! The picker model, actions, keys, and pointer map (R-229, R-234 to
//! R-236, N-48, C-44, C-46, D-230, D-235, D-236).
//!
//! The picker is a separate modal service. It holds its own state and focus,
//! and it uses the fixed `PickerAction` table instead of `keymap.toml`.
//! The view of W3 reads this module and draws the window.

pub mod actions;
pub mod keys;
pub mod model;
pub mod run;
#[cfg(test)]
mod test_support;
#[cfg(test)]
mod tests;
pub mod view;

pub use actions::execute_effect;
pub use keys::{
    PAGE_ROWS, PickerTarget, PointerGesture, apply_key, focus_order, focus_step, key_action,
    pointer_action,
};
pub use model::{
    BreadcrumbSegment, CHECKED_STATE, ChoiceState, DEFAULT_ACCEPT_LABEL, DISABLED_STATE,
    ERROR_FOLDER_EXISTS, ERROR_FOLDER_INVALID, ERROR_FOLDER_UNREADABLE, ERROR_INVALID_NAME,
    ERROR_NO_FOLDER, ERROR_NO_PARENT, ERROR_PATH_ABSOLUTE, ERROR_PATH_EMPTY, ERROR_PATH_INVALID,
    PickerAction, PickerEffect, PickerEntry, PickerFocus, PickerModel, PickerPlaces, PickerReply,
    REGION_CHOICES, REGION_DIALOG, REGION_ERROR, REGION_FILTER, REGION_LIST, REGION_NEW_FOLDER,
    REGION_OVERWRITE, REGION_PATH, REGION_PLACES, REGION_SAVE_NAME, StatPurpose, UNCHECKED_STATE,
    breadcrumb_label, cancel_button_label, choice_control_label, close_action_label,
    entry_row_label, new_folder_button_label, place_row_label, places_region_label, retry_label,
    row_state_words,
};
pub use run::{PickerOutcomeMessage, PickerRequestMessage, PickerRunConfig, PickerRunner};
pub use view::{PickerHover, PickerView};

/// The screen reader name of the Accept button.
pub fn accept_button_label(model: &PickerModel) -> String {
    model.accept_button_label()
}

/// The screen reader name of the save name field.
pub fn save_name_field_label(model: &PickerModel) -> String {
    model.save_name_field_label()
}

/// The screen reader name of the error line.
pub fn error_line_label(model: &PickerModel) -> Option<String> {
    model.error_line_label()
}

/// The screen reader name of the overwrite row.
pub fn overwrite_row_label(model: &PickerModel) -> Option<String> {
    model.overwrite_row_label()
}
