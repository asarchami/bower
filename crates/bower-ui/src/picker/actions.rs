//! The picker action state machine (R-229, R-234 to R-236, N-48, C-44,
//! D-230, D-235, D-236).
//!
//! `PickerModel::apply` changes state and answers the storage work that the
//! io worker must run. `execute_effect` is the worker seam. It uses only the
//! `bower_fs::Storage` trait, with no direct file system call in the UI.

use std::collections::HashSet;
use std::ffi::{OsStr, OsString};

use bower_core::{PickerMode, PickerOutcome, unique_file_name, valid_file_name};
use bower_fs::Storage;
use bower_shared::{Entry, ErrorKind, Kind, Listing, Location, Result};

use super::model::{
    ERROR_FOLDER_EXISTS, ERROR_FOLDER_INVALID, ERROR_FOLDER_UNREADABLE, ERROR_INVALID_NAME,
    ERROR_NO_FOLDER, ERROR_NO_PARENT, ERROR_PATH_ABSOLUTE, ERROR_PATH_EMPTY, ERROR_PATH_INVALID,
    HistoryMove, PendingNav, PickerAction, PickerEffect, PickerFocus, PickerModel, PickerReply,
    PickerSortKey, StatPurpose,
};

/// Run one storage effect with the `bower_fs::Storage` trait.
///
/// The io worker calls this function off the UI thread. An `Outcome` effect
/// answers `None` because it holds no storage work.
pub fn execute_effect(storage: &dyn Storage, effect: PickerEffect) -> Option<PickerReply> {
    match effect {
        PickerEffect::ReadDir { at, generation } => {
            let result = storage.read_dir(&at);
            Some(PickerReply::Listing {
                generation,
                at,
                result,
            })
        }
        PickerEffect::Stat {
            at,
            purpose,
            generation,
        } => {
            let result = storage.stat(&at);
            Some(PickerReply::Stat {
                generation,
                at,
                purpose,
                result,
            })
        }
        PickerEffect::CreateDir {
            at,
            name,
            generation,
        } => {
            let result = storage.create_dir(&at);
            Some(PickerReply::CreatedDir {
                generation,
                at,
                name,
                result,
            })
        }
        PickerEffect::Outcome(_) => None,
    }
}

struct StatReply {
    generation: u64,
    at: Location,
    purpose: StatPurpose,
    result: Result<Entry>,
}

struct RowClick {
    index: usize,
    click_count: usize,
    ctrl: bool,
    shift: bool,
}

struct NavTarget {
    target: Location,
    history: HistoryMove,
    save_name: Option<String>,
}

struct ListingReply {
    generation: u64,
    at: Location,
    result: Result<Listing>,
}

struct CreatedDirReply {
    generation: u64,
    at: Location,
    name: String,
    result: Result<()>,
}

impl PickerModel {
    /// Request the first directory read (R-229, D-235).
    ///
    /// The call answers one `ReadDir` effect and sets the busy flag. A second
    /// call, or a call after close, answers an empty list.
    pub fn start(&mut self) -> Vec<PickerEffect> {
        if self.closed || self.started {
            return Vec::new();
        }
        self.started = true;
        let effect = self.request_read(self.folder.clone());
        vec![effect]
    }

    /// Apply one user action and answer the effects that it causes.
    ///
    /// The model drops every action after close (R-228, AG-36).
    pub fn apply(&mut self, action: PickerAction) -> Vec<PickerEffect> {
        if self.closed {
            return Vec::new();
        }
        match action {
            PickerAction::MoveCursor(_)
            | PickerAction::Top
            | PickerAction::Bottom
            | PickerAction::Page(_)
            | PickerAction::Focus(_)
            | PickerAction::FocusNext
            | PickerAction::FocusPrev
            | PickerAction::SelectPlace(_) => self.apply_motion(action),
            PickerAction::ToggleHidden
            | PickerAction::SetFilter(_)
            | PickerAction::MoveSection(_)
            | PickerAction::OpenQuickFilter
            | PickerAction::CloseQuickFilter
            | PickerAction::SetQuickFilter(_)
            | PickerAction::SetSort(_)
            | PickerAction::TogglePreview => self.apply_view(action),
            PickerAction::ToggleMark
            | PickerAction::MarkRange
            | PickerAction::SelectAll
            | PickerAction::SetChoice(..)
            | PickerAction::SaveName(_)
            | PickerAction::OpenPathEdit
            | PickerAction::OpenNewFolder => self.apply_select(action),
            PickerAction::Enter
            | PickerAction::Back
            | PickerAction::Forward
            | PickerAction::Up
            | PickerAction::OpenLocation(_)
            | PickerAction::NewFolder(_)
            | PickerAction::Retry => self.apply_navigation(action),
            _ => self.apply_dialog(action),
        }
    }

    /// Apply one cursor, focus, or visibility action.
    fn apply_motion(&mut self, action: PickerAction) -> Vec<PickerEffect> {
        match action {
            PickerAction::MoveCursor(delta) | PickerAction::Page(delta) => {
                self.move_cursor(delta);
            }
            PickerAction::Top => self.cursor_edge(true),
            PickerAction::Bottom => self.cursor_edge(false),
            PickerAction::Focus(focus) => self.set_focus(focus),
            PickerAction::FocusNext => self.focus_step(true),
            PickerAction::FocusPrev => self.focus_step(false),
            PickerAction::SelectPlace(index) => self.select_place(index),
            _ => {}
        }
        Vec::new()
    }

    /// Apply one visibility, filter, sort, or preview action.
    fn apply_view(&mut self, action: PickerAction) -> Vec<PickerEffect> {
        match action {
            PickerAction::ToggleHidden => self.toggle_hidden(),
            PickerAction::SetFilter(index) => self.set_filter(index),
            PickerAction::MoveSection(delta) => self.move_section(delta),
            PickerAction::OpenQuickFilter => self.open_quick_filter(),
            PickerAction::CloseQuickFilter => self.close_quick_filter(),
            PickerAction::SetQuickFilter(text) => self.set_quick_filter(text),
            PickerAction::SetSort(key) => self.set_sort(key),
            PickerAction::TogglePreview => self.toggle_preview(),
            _ => {}
        }
        Vec::new()
    }

    /// Apply one selection or field edit action.
    fn apply_select(&mut self, action: PickerAction) -> Vec<PickerEffect> {
        match action {
            PickerAction::ToggleMark => self.toggle_mark(),
            PickerAction::MarkRange => self.mark_range(),
            PickerAction::SelectAll => self.select_all(),
            PickerAction::SetChoice(id, value) => self.set_choice(&id, &value),
            PickerAction::SaveName(text) => self.set_save_name(text),
            PickerAction::OpenPathEdit => self.open_path_edit(),
            PickerAction::OpenNewFolder => self.open_new_folder(),
            _ => {}
        }
        Vec::new()
    }

    /// Apply one navigation or retry action.
    fn apply_navigation(&mut self, action: PickerAction) -> Vec<PickerEffect> {
        match action {
            PickerAction::Enter => self.enter(),
            PickerAction::Back => self.history_step(true),
            PickerAction::Forward => self.history_step(false),
            PickerAction::Up => self.go_up(),
            PickerAction::OpenLocation(text) => {
                self.retry = Some(PickerAction::OpenLocation(text.clone()));
                self.open_location(&text)
            }
            PickerAction::NewFolder(name) => {
                self.retry = Some(PickerAction::NewFolder(name.clone()));
                self.new_folder(name)
            }
            PickerAction::Retry => self.retry_failed(),
            _ => Vec::new(),
        }
    }

    /// Apply one dialog or row click action.
    fn apply_dialog(&mut self, action: PickerAction) -> Vec<PickerEffect> {
        match action {
            PickerAction::ConfirmOverwrite(confirm) => self.confirm_overwrite(confirm),
            PickerAction::Cancel | PickerAction::Close => {
                vec![self.finish(PickerOutcome::Cancelled)]
            }
            PickerAction::Accept => {
                self.retry = Some(PickerAction::Accept);
                self.accept()
            }
            PickerAction::ClickRow {
                index,
                click_count,
                ctrl,
                shift,
            } => self.click_row(RowClick {
                index,
                click_count,
                ctrl,
                shift,
            }),
            PickerAction::OpenRowMenu { index } => {
                self.open_row_menu(index);
                Vec::new()
            }
            PickerAction::CloseMenu => {
                self.close_menu();
                Vec::new()
            }
            PickerAction::CopyFocusedPath => {
                self.copy_focused_path();
                Vec::new()
            }
            _ => Vec::new(),
        }
    }

    /// Apply one worker reply and answer any follow-up effects.
    ///
    /// A reply from a closed picker or a replaced generation drops.
    pub fn apply_reply(&mut self, reply: PickerReply) -> Vec<PickerEffect> {
        if self.closed {
            return Vec::new();
        }
        match reply {
            PickerReply::Listing {
                generation,
                at,
                result,
            } => self.apply_listing(ListingReply {
                generation,
                at,
                result,
            }),
            PickerReply::Stat {
                generation,
                at,
                purpose,
                result,
            } => self.apply_stat(StatReply {
                generation,
                at,
                purpose,
                result,
            }),
            PickerReply::CreatedDir {
                generation,
                at,
                name,
                result,
            } => self.apply_created_dir(CreatedDirReply {
                generation,
                at,
                name,
                result,
            }),
        }
    }

    /// Advance the global request counter.
    fn next_generation(&mut self) -> u64 {
        self.generation = self.generation.saturating_add(1);
        self.generation
    }

    /// Refresh the public busy flag.
    fn sync_busy(&mut self) {
        self.busy = self.read_pending || self.stat_pending || self.create_pending;
    }

    /// Start one directory read and answer its effect.
    fn request_read(&mut self, at: Location) -> PickerEffect {
        let generation = self.next_generation();
        self.read_generation = generation;
        self.read_pending = true;
        self.sync_busy();
        PickerEffect::ReadDir { at, generation }
    }

    /// Start one stat call and answer its effect.
    fn request_stat(&mut self, at: Location, purpose: StatPurpose) -> PickerEffect {
        let generation = self.next_generation();
        self.stat_generation = generation;
        self.stat_pending = true;
        self.sync_busy();
        PickerEffect::Stat {
            at,
            purpose,
            generation,
        }
    }

    /// Start one create directory call and answer its effect.
    fn request_create(&mut self, at: Location, name: String) -> PickerEffect {
        let generation = self.next_generation();
        self.create_generation = generation;
        self.create_pending = true;
        self.sync_busy();
        PickerEffect::CreateDir {
            at,
            name,
            generation,
        }
    }

    /// Close the model with one terminal outcome.
    fn finish(&mut self, outcome: PickerOutcome) -> PickerEffect {
        self.closed = true;
        self.busy = false;
        self.outcome = Some(outcome.clone());
        PickerEffect::Outcome(outcome)
    }

    /// Close the model with one Accepted outcome.
    fn finish_accept(&mut self, paths: Vec<Location>) -> Vec<PickerEffect> {
        let outcome = PickerOutcome::Accepted {
            paths,
            choices: self.choice_values(),
            current_filter: self.filter.clone(),
        };
        vec![self.finish(outcome)]
    }

    /// Move the places cursor or the list cursor.
    fn move_cursor(&mut self, delta: i32) {
        if self.focus == PickerFocus::Places {
            if self.places.is_empty() {
                self.place_cursor = 0;
                return;
            }
            let max = (self.places.len() - 1) as i64;
            let next = (self.place_cursor as i64 + delta as i64).clamp(0, max);
            self.place_cursor = next as usize;
            return;
        }
        if self.entries.is_empty() {
            self.cursor = 0;
            self.anchor = None;
            return;
        }
        let max = (self.entries.len() - 1) as i64;
        let next = (self.cursor as i64 + delta as i64).clamp(0, max);
        self.cursor = next as usize;
        if self.anchor.is_none() {
            self.anchor = Some(self.cursor);
        }
    }

    /// Move the places cursor to the next or previous section.
    fn move_section(&mut self, delta: i32) {
        if self.focus != PickerFocus::Places {
            return;
        }
        if let Some(next) =
            bower_core::sidebar::section_step(&self.places, self.place_cursor, delta)
        {
            self.place_cursor = next;
        }
    }

    /// Move the active cursor to the top or the bottom.
    fn cursor_edge(&mut self, top: bool) {
        if self.focus == PickerFocus::Places {
            self.place_cursor = if top {
                0
            } else {
                self.places.len().saturating_sub(1)
            };
            return;
        }
        if self.entries.is_empty() {
            self.cursor = 0;
            self.anchor = None;
            return;
        }
        self.cursor = if top { 0 } else { self.entries.len() - 1 };
        if self.anchor.is_none() {
            self.anchor = Some(self.cursor);
        }
    }

    /// Toggle the mark of the cursor row in multiple mode.
    fn toggle_mark(&mut self) {
        if !self.is_multiple() {
            return;
        }
        let Some(entry) = self.current_entry().cloned() else {
            return;
        };
        if !self.selectable(&entry) {
            return;
        }
        if !self.marks.remove(&entry.at) {
            self.marks.insert(entry.at);
        }
        self.anchor = Some(self.cursor);
    }

    /// Mark every row from the anchor to the cursor in multiple mode.
    fn mark_range(&mut self) {
        if !self.is_multiple() || self.entries.is_empty() {
            return;
        }
        let cursor = self.cursor.min(self.entries.len() - 1);
        let anchor = self.anchor.unwrap_or(cursor).min(self.entries.len() - 1);
        let (start, end) = if anchor <= cursor {
            (anchor, cursor)
        } else {
            (cursor, anchor)
        };
        let paths: Vec<Location> = self.entries[start..=end]
            .iter()
            .filter(|entry| self.selectable(entry))
            .map(|entry| entry.at.clone())
            .collect();
        self.marks.extend(paths);
    }

    /// Mark every visible row in multiple mode.
    fn select_all(&mut self) {
        if !self.is_multiple() {
            return;
        }
        self.marks = self
            .entries
            .iter()
            .filter(|entry| self.selectable(entry))
            .map(|entry| entry.at.clone())
            .collect();
        self.anchor = if self.entries.is_empty() {
            None
        } else {
            Some(self.cursor.min(self.entries.len() - 1))
        };
    }

    /// Show or hide dot names and rebuild the visible rows.
    fn toggle_hidden(&mut self) {
        self.hidden = !self.hidden;
        self.error = None;
        self.retry = None;
        self.rebuild_entries();
    }

    /// Open the quick-filter input bar.
    fn open_quick_filter(&mut self) {
        self.quick_filter_open = true;
        self.close_menu();
        self.error = None;
        self.retry = None;
    }

    /// Close the quick-filter input bar and show every row again.
    fn close_quick_filter(&mut self) {
        self.quick_filter_open = false;
        if self.quick_filter.is_empty() {
            return;
        }
        self.quick_filter.clear();
        self.error = None;
        self.retry = None;
        self.rebuild_entries();
        self.cursor = 0;
        self.anchor = if self.entries.is_empty() {
            None
        } else {
            Some(0)
        };
    }

    /// Set the quick-filter text and rebuild the visible rows.
    fn set_quick_filter(&mut self, text: String) {
        self.quick_filter = text;
        self.error = None;
        self.retry = None;
        self.rebuild_entries();
        self.cursor = 0;
        self.anchor = if self.entries.is_empty() {
            None
        } else {
            Some(0)
        };
    }

    /// Sort the visible rows, or reverse the active key.
    fn set_sort(&mut self, key: PickerSortKey) {
        if self.sort_key == key {
            self.sort_reverse = !self.sort_reverse;
        } else {
            self.sort_key = key;
            self.sort_reverse = false;
        }
        self.error = None;
        self.retry = None;
        self.rebuild_entries();
    }

    /// Toggle the preview panel and clear its stale text.
    fn toggle_preview(&mut self) {
        self.preview_open = !self.preview_open;
        self.preview_text = None;
        self.close_menu();
    }

    /// Close the row context menu.
    fn close_menu(&mut self) {
        self.menu_open = false;
        self.menu_cursor = 0;
    }

    /// Copy the path of the focused row or folder.
    ///
    /// The view copies the path to the clipboard. The model closes the menu.
    fn copy_focused_path(&mut self) {
        self.close_menu();
    }

    /// Select one filter from the request filters.
    fn set_filter(&mut self, index: usize) {
        let Some(filter) = self.request.filters.get(index).cloned() else {
            return;
        };
        self.filter = Some(filter);
        self.error = None;
        self.retry = None;
        self.rebuild_entries();
        self.cursor = 0;
        self.anchor = if self.entries.is_empty() {
            None
        } else {
            Some(0)
        };
    }

    /// Set one choice value and focus the choices controls.
    fn set_choice(&mut self, id: &str, value: &str) {
        let Some(choice) = self.choices.iter_mut().find(|choice| choice.id == id) else {
            return;
        };
        match &choice.kind {
            bower_core::ChoiceKind::Bool => {
                choice.value = if value.eq_ignore_ascii_case("true") {
                    "true".to_string()
                } else {
                    "false".to_string()
                };
            }
            bower_core::ChoiceKind::List(options) => {
                if options.iter().any(|(option, _label)| option == value) {
                    choice.value = value.to_string();
                }
            }
        }
        self.focus = PickerFocus::Choices;
    }

    /// Set the save name and hide a stale overwrite row.
    fn set_save_name(&mut self, text: String) {
        self.save_name = text;
        self.overwrite = None;
        if self.focus == PickerFocus::Overwrite {
            self.focus = PickerFocus::SaveName;
        }
        self.error = None;
        self.retry = None;
    }

    /// Apply one pointer click to one list row.
    fn click_row(&mut self, click: RowClick) -> Vec<PickerEffect> {
        let RowClick {
            index,
            click_count,
            ctrl,
            shift,
        } = click;
        if index >= self.entries.len() {
            return Vec::new();
        }
        self.focus = PickerFocus::List;
        self.error = None;
        if click_count >= 2 {
            self.cursor = index;
            self.anchor = Some(index);
            return self.enter_list_row();
        }
        if shift {
            self.click_range(index);
        } else if ctrl && self.is_multiple() {
            self.click_toggle(index);
        } else {
            self.click_plain(index);
        }
        Vec::new()
    }

    /// Mark the visible range from the anchor to one row.
    fn click_range(&mut self, index: usize) {
        if !self.is_multiple() {
            self.anchor = Some(index);
            self.cursor = index;
            return;
        }
        let anchor = self.anchor.unwrap_or(index).min(self.entries.len() - 1);
        let (start, end) = if anchor <= index {
            (anchor, index)
        } else {
            (index, anchor)
        };
        let paths: Vec<Location> = self.entries[start..=end]
            .iter()
            .filter(|entry| self.selectable(entry))
            .map(|entry| entry.at.clone())
            .collect();
        self.marks.clear();
        self.marks.extend(paths);
        self.anchor = Some(anchor);
        self.cursor = index;
    }

    /// Toggle the mark of one row in multiple mode.
    fn click_toggle(&mut self, index: usize) {
        self.cursor = index;
        self.anchor = Some(index);
        if !self.selectable(&self.entries[index]) {
            return;
        }
        let at = self.entries[index].at.clone();
        if !self.marks.remove(&at) {
            self.marks.insert(at);
        }
    }

    /// Select one row and clear other marks when needed.
    fn click_plain(&mut self, index: usize) {
        let marked = self.marks.contains(&self.entries[index].at);
        self.cursor = index;
        self.anchor = Some(index);
        if self.is_multiple() && !marked {
            self.marks.clear();
        }
    }

    /// Open the row context menu on one list row.
    fn open_row_menu(&mut self, index: usize) {
        if index >= self.entries.len() {
            return;
        }
        self.focus = PickerFocus::List;
        self.error = None;
        self.click_plain(index);
        self.menu_open = true;
        self.menu_cursor = 0;
    }

    /// Select one place row without opening it.
    fn select_place(&mut self, index: usize) {
        if index < self.places.len() {
            self.place_cursor = index;
            self.focus = PickerFocus::Places;
        }
    }

    /// Move the focus to one stop when the current mode shows it.
    fn set_focus(&mut self, focus: PickerFocus) {
        if self.focus_order().contains(&focus) {
            if self.focus == PickerFocus::Path && focus != PickerFocus::Path {
                self.path_edit = None;
            }
            self.focus = focus;
        }
    }

    /// Walk the focus ring one stop.
    fn focus_step(&mut self, forward: bool) {
        let order = self.focus_order();
        if order.is_empty() {
            return;
        }
        let current = order.iter().position(|focus| *focus == self.focus);
        let next = match (current, forward) {
            (Some(index), true) => (index + 1) % order.len(),
            (Some(index), false) => (index + order.len() - 1) % order.len(),
            (None, true) => 0,
            (None, false) => order.len() - 1,
        };
        self.focus = order[next];
    }

    /// Open the location entry with the current folder text (`Ctrl+L`).
    fn open_path_edit(&mut self) {
        self.path_edit = Some(self.folder.to_string());
        self.focus = PickerFocus::Path;
        self.error = None;
        self.retry = None;
    }

    /// Open the New Folder field in save or directory mode (`Ctrl+Shift+N`).
    fn open_new_folder(&mut self) {
        if !self.allows_new_folder() {
            return;
        }
        if self.new_folder.is_none() {
            self.new_folder = Some(String::new());
        }
        self.focus = PickerFocus::NewFolder;
        self.error = None;
        self.retry = None;
    }

    /// Try the stored failed action, or refresh the current folder.
    fn retry_failed(&mut self) -> Vec<PickerEffect> {
        let action = self.retry.take();
        match action {
            Some(PickerAction::Retry) | None => {
                self.error = None;
                self.retry = Some(PickerAction::Retry);
                let effect = self.request_read(self.folder.clone());
                vec![effect]
            }
            Some(other) => self.apply(other),
        }
    }

    /// Apply one Enter key or button press to the focused control.
    fn enter(&mut self) -> Vec<PickerEffect> {
        if let Some(effects) = self.enter_editable() {
            return effects;
        }
        match self.focus {
            PickerFocus::Cancel => self.apply(PickerAction::Cancel),
            PickerFocus::Accept | PickerFocus::SaveName => {
                self.retry = Some(PickerAction::Accept);
                self.accept()
            }
            PickerFocus::Overwrite => self.confirm_overwrite(true),
            PickerFocus::Filter | PickerFocus::Choices => Vec::new(),
            PickerFocus::List => self.enter_list_row(),
            _ => Vec::new(),
        }
    }

    /// Apply Enter to the path, New Folder, or Places focus stop.
    fn enter_editable(&mut self) -> Option<Vec<PickerEffect>> {
        match self.focus {
            PickerFocus::Path => Some(self.enter_path()),
            PickerFocus::NewFolder => Some(self.enter_new_folder()),
            PickerFocus::Places => Some(self.enter_place()),
            _ => None,
        }
    }

    /// Apply Enter to the path entry.
    fn enter_path(&mut self) -> Vec<PickerEffect> {
        if let Some(text) = self.path_edit.clone()
            && !text.is_empty()
        {
            self.retry = Some(PickerAction::OpenLocation(text.clone()));
            return self.open_location(&text);
        }
        self.open_path_edit();
        Vec::new()
    }

    /// Apply Enter to the New Folder field.
    fn enter_new_folder(&mut self) -> Vec<PickerEffect> {
        if let Some(name) = self.new_folder.clone() {
            self.retry = Some(PickerAction::NewFolder(name.clone()));
            self.new_folder(name)
        } else {
            self.open_new_folder();
            Vec::new()
        }
    }

    /// Apply Enter to the places column.
    fn enter_place(&mut self) -> Vec<PickerEffect> {
        let Some(place) = self.current_place().cloned() else {
            return Vec::new();
        };
        let text = place.at.to_string();
        self.retry = Some(PickerAction::OpenLocation(text.clone()));
        self.open_location(&text)
    }

    /// Enter a folder or accept the row under the list cursor.
    fn enter_list_row(&mut self) -> Vec<PickerEffect> {
        let Some(entry) = self.current_entry().cloned() else {
            return Vec::new();
        };
        match entry.kind {
            Kind::Dir => {
                self.retry = Some(PickerAction::Enter);
                self.navigate(NavTarget {
                    target: entry.at,
                    history: HistoryMove::Push,
                    save_name: None,
                })
            }
            Kind::Symlink => {
                if let Some(target) = entry.link_to {
                    self.error = None;
                    let effect = self.request_stat(
                        target,
                        StatPurpose::ProbeSymlink {
                            entry: entry.at,
                            typed: false,
                        },
                    );
                    vec![effect]
                } else {
                    self.row_file_enter(entry.at)
                }
            }
            _ => self.row_file_enter(entry.at),
        }
    }

    /// Apply Enter to one file row.
    fn row_file_enter(&mut self, at: Location) -> Vec<PickerEffect> {
        if let Some(effects) = self.finish_open_if_selected() {
            return effects;
        }
        if matches!(self.request.mode, PickerMode::Save { .. }) {
            let Some(name) = at
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
            else {
                return Vec::new();
            };
            self.save_name = name;
            self.overwrite = None;
            self.focus = PickerFocus::List;
            self.error = None;
            self.retry = Some(PickerAction::Enter);
            return self.start_save_accept();
        }
        Vec::new()
    }

    /// Resolve one path text and check it with `Storage::stat`.
    fn open_location(&mut self, text: &str) -> Vec<PickerEffect> {
        if self.focus == PickerFocus::Path {
            self.path_edit = Some(text.to_string());
        }
        let resolved = match expand_path(text, &self.home) {
            Ok(at) => at,
            Err(reason) => {
                self.error = Some(reason);
                return Vec::new();
            }
        };
        self.error = None;
        let effect = self.request_stat(resolved, StatPurpose::OpenPath);
        vec![effect]
    }

    /// Apply a typed path that names a file.
    fn open_typed_path(&mut self, at: Location) -> Vec<PickerEffect> {
        if matches!(self.request.mode, PickerMode::Open { .. }) {
            return self.finish_accept(vec![at]);
        }
        if matches!(self.request.mode, PickerMode::Save { .. }) {
            let Some(parent) = at.parent() else {
                self.error = Some(ERROR_NO_PARENT.to_string());
                return Vec::new();
            };
            let Some(name) = at
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
            else {
                self.error = Some(ERROR_INVALID_NAME.to_string());
                return Vec::new();
            };
            if !valid_file_name(OsStr::new(&name)) {
                self.error = Some(ERROR_INVALID_NAME.to_string());
                return Vec::new();
            }
            if parent == self.folder {
                self.save_name = name;
                self.overwrite = None;
                self.path_edit = None;
                self.error = None;
                self.retry = None;
                self.focus = PickerFocus::SaveName;
                return Vec::new();
            }
            self.retry = Some(PickerAction::OpenLocation(at.to_string()));
            return self.navigate(NavTarget {
                target: parent,
                history: HistoryMove::Push,
                save_name: Some(name),
            });
        }
        self.error = Some(ERROR_NO_FOLDER.to_string());
        Vec::new()
    }

    /// Start the save target existence check.
    fn start_save_accept(&mut self) -> Vec<PickerEffect> {
        let Some(target) = self.save_target() else {
            return Vec::new();
        };
        self.error = None;
        let effect = self.request_stat(target, StatPurpose::AcceptSaveTarget);
        vec![effect]
    }

    /// Finish an Open selection when one or more paths are selected.
    fn finish_open_if_selected(&mut self) -> Option<Vec<PickerEffect>> {
        if !matches!(self.request.mode, PickerMode::Open { .. }) {
            return None;
        }
        let paths = self.selection_paths();
        if paths.is_empty() {
            return Some(Vec::new());
        }
        Some(self.finish_accept(paths))
    }

    /// Apply the Accept action (R-227, A-107, A-113).
    fn accept(&mut self) -> Vec<PickerEffect> {
        if self.focus == PickerFocus::Path
            && let Some(text) = self.path_edit.clone()
            && !text.is_empty()
        {
            self.retry = Some(PickerAction::Accept);
            return self.open_location(&text);
        }
        if self.overwrite.is_some() {
            return self.confirm_overwrite(true);
        }
        if !self.accept_enabled() {
            return Vec::new();
        }
        if let Some(effects) = self.finish_open_if_selected() {
            return effects;
        }
        if matches!(self.request.mode, PickerMode::Save { .. }) {
            return self.start_save_accept();
        }
        match self.save_files_paths() {
            Ok(paths) => self.finish_accept(paths),
            Err(reason) => {
                self.error = Some(reason);
                Vec::new()
            }
        }
    }

    /// Build the SaveFiles paths in input order with unique names (R-227).
    fn save_files_paths(&self) -> std::result::Result<Vec<Location>, String> {
        let PickerMode::SaveFiles { files } = &self.request.mode else {
            return Err(ERROR_NO_FOLDER.to_string());
        };
        let mut taken: HashSet<OsString> = self.folder_names.iter().cloned().collect();
        let mut paths = Vec::with_capacity(files.len());
        for name in files {
            if !valid_file_name(name) {
                return Err(ERROR_INVALID_NAME.to_string());
            }
            let unique = unique_file_name(name, &|candidate: &OsStr| taken.contains(candidate));
            taken.insert(unique.clone());
            paths.push(self.folder.join(&unique));
        }
        Ok(paths)
    }

    /// Confirm or dismiss the overwrite row (R-227, A-107).
    fn confirm_overwrite(&mut self, confirm: bool) -> Vec<PickerEffect> {
        if confirm {
            let Some(target) = self.overwrite.take() else {
                return Vec::new();
            };
            self.error = None;
            self.retry = None;
            return self.finish_accept(vec![target]);
        }
        if self.overwrite.take().is_some() {
            self.error = None;
            self.retry = None;
            if self.focus == PickerFocus::Overwrite {
                self.focus = PickerFocus::SaveName;
            }
        }
        Vec::new()
    }

    /// Validate one New Folder name and check that it does not exist.
    fn new_folder(&mut self, name: String) -> Vec<PickerEffect> {
        if !self.allows_new_folder() {
            return Vec::new();
        }
        if self.stat_pending || self.create_pending {
            return Vec::new();
        }
        self.new_folder = Some(name.clone());
        self.focus = PickerFocus::NewFolder;
        self.error = None;
        if name.is_empty() || !valid_file_name(OsStr::new(&name)) {
            self.error = Some(ERROR_FOLDER_INVALID.to_string());
            return Vec::new();
        }
        let target = self.folder.join(name.as_str());
        let effect = self.request_stat(target, StatPurpose::NewFolder { name });
        vec![effect]
    }

    /// Navigate to one history target.
    fn history_step(&mut self, back: bool) -> Vec<PickerEffect> {
        let target = if back {
            self.history.back.last().cloned()
        } else {
            self.history.forward.last().cloned()
        };
        let Some(target) = target else {
            return Vec::new();
        };
        self.retry = Some(if back {
            PickerAction::Back
        } else {
            PickerAction::Forward
        });
        self.navigate(NavTarget {
            target,
            history: if back {
                HistoryMove::Back
            } else {
                HistoryMove::Forward
            },
            save_name: None,
        })
    }

    /// Navigate to the parent folder.
    fn go_up(&mut self) -> Vec<PickerEffect> {
        let Some(parent) = self.folder.parent() else {
            return Vec::new();
        };
        self.retry = Some(PickerAction::Up);
        self.navigate(NavTarget {
            target: parent,
            history: HistoryMove::Push,
            save_name: None,
        })
    }

    /// Request one folder read and commit it on success.
    fn navigate(&mut self, nav: NavTarget) -> Vec<PickerEffect> {
        let target = nav.target.clone();
        self.pending_nav = Some(PendingNav {
            target: nav.target,
            history: nav.history,
            save_name: nav.save_name,
        });
        self.error = None;
        let effect = self.request_read(target);
        vec![effect]
    }

    /// Apply one directory read reply.
    fn apply_listing(&mut self, reply: ListingReply) -> Vec<PickerEffect> {
        let ListingReply {
            generation,
            at,
            result,
        } = reply;
        if !self.read_pending || generation != self.read_generation {
            return Vec::new();
        }
        self.read_pending = false;
        self.sync_busy();
        match result {
            Ok(listing) if listing.readable => self.commit_listing(at, listing),
            Ok(_) => self.unreadable_listing(at),
            Err(error) => self.failed_listing(at, error.to_string()),
        }
    }

    /// Apply one pending navigation and answer its save name.
    fn apply_nav(&mut self, nav: PendingNav) -> Option<String> {
        let old = self.folder.clone();
        let target = nav.target;
        let changed = target != old;
        match nav.history {
            HistoryMove::Push => {
                if changed {
                    self.history.visit(old);
                }
            }
            HistoryMove::Back => {
                let _ = self.history.back(old);
            }
            HistoryMove::Forward => {
                let _ = self.history.forward(old);
            }
        }
        if changed {
            self.marks.clear();
            self.cursor = 0;
            self.anchor = None;
        }
        self.folder = target;
        nav.save_name
    }

    /// Store one readable listing and rebuild the visible rows.
    fn store_listing(&mut self, listing: Listing) {
        self.unreadable = false;
        self.raw_entries = listing.entries.as_ref().to_vec();
        self.folder_names = listing
            .entries
            .iter()
            .map(|entry| entry.name.clone())
            .collect();
        self.loaded = true;
        self.rebuild_entries();
        if self.anchor.is_none() && !self.entries.is_empty() {
            self.anchor = Some(self.cursor);
        }
    }

    /// Commit one readable listing.
    fn commit_listing(&mut self, at: Location, listing: Listing) -> Vec<PickerEffect> {
        self.initial_pending = false;
        let nav = self.pending_nav.take();
        if let Some(nav) = nav {
            let save_name = self.apply_nav(nav);
            self.store_listing(listing);
            if let Some(name) = save_name {
                self.save_name = name;
                self.overwrite = None;
                self.focus = PickerFocus::SaveName;
            } else {
                self.focus = PickerFocus::List;
            }
            self.path_edit = None;
            self.error = None;
            self.retry = None;
            self.keep_error = false;
            return Vec::new();
        }
        self.folder = at;
        self.store_listing(listing);
        if self.keep_error {
            self.keep_error = false;
            self.retry = None;
        } else {
            self.error = None;
            self.retry = None;
        }
        Vec::new()
    }

    /// Handle one unreadable listing.
    fn unreadable_listing(&mut self, at: Location) -> Vec<PickerEffect> {
        let reason = ERROR_FOLDER_UNREADABLE.to_string();
        if self.initial_pending && at != self.home {
            return self.initial_fallback(reason);
        }
        self.initial_pending = false;
        let nav = self.pending_nav.take();
        if let Some(nav) = nav {
            let save_name = self.apply_nav(nav);
            if let Some(name) = save_name {
                self.save_name = name;
                self.overwrite = None;
            }
            self.focus = PickerFocus::List;
        } else {
            self.folder = at;
        }
        self.path_edit = None;
        self.unreadable = true;
        self.raw_entries.clear();
        self.folder_names.clear();
        self.entries.clear();
        self.cursor = 0;
        self.marks.clear();
        self.anchor = None;
        self.loaded = true;
        self.error = Some(reason);
        self.keep_error = false;
        if self.retry.is_none() {
            self.retry = Some(PickerAction::Retry);
        }
        Vec::new()
    }

    /// Handle one failed directory read.
    fn failed_listing(&mut self, at: Location, message: String) -> Vec<PickerEffect> {
        if self.initial_pending && at != self.home {
            return self.initial_fallback(message);
        }
        self.initial_pending = false;
        self.pending_nav = None;
        self.error = Some(message);
        self.keep_error = false;
        if self.retry.is_none() {
            self.retry = Some(PickerAction::Retry);
        }
        Vec::new()
    }

    /// Start at home after the start folder failed (R-234, R-238).
    fn initial_fallback(&mut self, reason: String) -> Vec<PickerEffect> {
        self.initial_pending = false;
        self.pending_nav = None;
        self.folder = self.home.clone();
        self.unreadable = false;
        self.entries.clear();
        self.raw_entries.clear();
        self.folder_names.clear();
        self.cursor = 0;
        self.marks.clear();
        self.anchor = None;
        self.error = Some(reason);
        self.keep_error = true;
        self.retry = Some(PickerAction::Retry);
        let effect = self.request_read(self.home.clone());
        vec![effect]
    }

    /// Apply one stat reply.
    fn apply_stat(&mut self, reply: StatReply) -> Vec<PickerEffect> {
        if !self.stat_pending || reply.generation != self.stat_generation {
            return Vec::new();
        }
        self.stat_pending = false;
        self.sync_busy();
        match reply.purpose {
            StatPurpose::OpenPath => self.apply_open_path_stat(reply.at, reply.result),
            StatPurpose::AcceptSaveTarget => self.apply_save_target_stat(reply.at, reply.result),
            StatPurpose::NewFolder { name } => {
                self.apply_new_folder_stat(reply.at, (name, reply.result))
            }
            StatPurpose::ProbeSymlink { entry, typed } => {
                self.apply_symlink_stat(entry, (typed, reply.result))
            }
        }
    }

    /// Apply the stat result of a typed or clicked path.
    fn apply_open_path_stat(&mut self, at: Location, result: Result<Entry>) -> Vec<PickerEffect> {
        match result {
            Ok(entry) if entry.kind == Kind::Dir => self.navigate(NavTarget {
                target: at,
                history: HistoryMove::Push,
                save_name: None,
            }),
            Ok(entry) if entry.kind == Kind::Symlink => {
                let Some(target) = entry.link_to else {
                    return self.open_typed_path(at);
                };
                self.error = None;
                let purpose = StatPurpose::ProbeSymlink {
                    entry: at,
                    typed: true,
                };
                let effect = self.request_stat(target, purpose);
                vec![effect]
            }
            Ok(_) => self.open_typed_path(at),
            Err(error) => {
                self.error = Some(error.to_string());
                Vec::new()
            }
        }
    }

    /// Apply the stat result of a save target check.
    fn apply_save_target_stat(&mut self, at: Location, result: Result<Entry>) -> Vec<PickerEffect> {
        if self.save_target().as_ref() != Some(&at) {
            return Vec::new();
        }
        match result {
            Ok(_) => {
                self.overwrite = Some(at);
                self.error = None;
                self.retry = None;
                self.focus = PickerFocus::Overwrite;
                Vec::new()
            }
            Err(error) if error.kind == ErrorKind::NotFound => {
                self.overwrite = None;
                self.finish_accept(vec![at])
            }
            Err(error) => {
                self.error = Some(error.to_string());
                Vec::new()
            }
        }
    }

    /// Apply the stat result of a New Folder target check.
    fn apply_new_folder_stat(
        &mut self,
        at: Location,
        name: (String, Result<Entry>),
    ) -> Vec<PickerEffect> {
        let (name, result) = name;
        if self.new_folder.as_deref() != Some(name.as_str()) {
            return Vec::new();
        }
        match result {
            Ok(_) => {
                self.error = Some(ERROR_FOLDER_EXISTS.to_string());
                self.focus = PickerFocus::NewFolder;
                self.retry = Some(PickerAction::NewFolder(name));
                Vec::new()
            }
            Err(error) if error.kind == ErrorKind::NotFound => {
                self.error = None;
                let effect = self.request_create(at, name);
                vec![effect]
            }
            Err(error) => {
                self.error = Some(error.to_string());
                self.focus = PickerFocus::NewFolder;
                self.retry = Some(PickerAction::NewFolder(name));
                Vec::new()
            }
        }
    }

    /// Apply the stat result of a symlink probe.
    fn apply_symlink_stat(
        &mut self,
        entry: Location,
        probe: (bool, Result<Entry>),
    ) -> Vec<PickerEffect> {
        let (typed, result) = probe;
        let is_dir = matches!(&result, Ok(meta) if meta.kind == Kind::Dir);
        if is_dir {
            self.retry = Some(if typed {
                PickerAction::OpenLocation(entry.to_string())
            } else {
                PickerAction::Enter
            });
            self.navigate(NavTarget {
                target: entry,
                history: HistoryMove::Push,
                save_name: None,
            })
        } else if typed {
            self.open_typed_path(entry)
        } else {
            self.row_file_enter(entry)
        }
    }

    /// Apply one create directory reply.
    fn apply_created_dir(&mut self, reply: CreatedDirReply) -> Vec<PickerEffect> {
        if !self.create_pending || reply.generation != self.create_generation {
            return Vec::new();
        }
        self.create_pending = false;
        self.sync_busy();
        let CreatedDirReply {
            at, name, result, ..
        } = reply;
        match result {
            Ok(()) => {
                let target_folder = at.parent().unwrap_or_else(|| self.folder.clone());
                let same = target_folder == self.folder;
                let cleared = self.new_folder.as_deref() == Some(name.as_str());
                if cleared {
                    self.new_folder = None;
                    self.focus = PickerFocus::List;
                }
                self.error = None;
                self.retry = None;
                if same {
                    let effect = self.request_read(self.folder.clone());
                    vec![effect]
                } else {
                    Vec::new()
                }
            }
            Err(error) => {
                self.error = Some(error.to_string());
                self.focus = PickerFocus::NewFolder;
                if self.new_folder.is_none() {
                    self.new_folder = Some(name.clone());
                }
                self.retry = Some(PickerAction::NewFolder(name));
                Vec::new()
            }
        }
    }
}

/// Expand one path entry text to a local location (R-234).
///
/// The text accepts `~`, `~/...`, and an absolute path.
fn expand_path(input: &str, home: &Location) -> std::result::Result<Location, String> {
    if input.is_empty() {
        return Err(ERROR_PATH_EMPTY.to_string());
    }
    if input.contains('\0') {
        return Err(ERROR_PATH_INVALID.to_string());
    }
    if input == "~" {
        return Ok(home.clone());
    }
    if let Some(rest) = input.strip_prefix("~/") {
        return Ok(home.join(rest.trim_start_matches('/')));
    }
    if input.starts_with('/') {
        return Ok(Location::new_local(input));
    }
    Err(ERROR_PATH_ABSOLUTE.to_string())
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::ops::Range;
    use std::sync::{Arc, Mutex};

    use bower_core::{Choice, ChoiceKind, Filter, FilterKind, FilterPattern, PickerRequest};
    use bower_fs::{BoxReader, Mount, Progress, Storage, WatchSink, WatcherHandle};
    use bower_shared::{
        BowerError, CancelToken, Entry, ErrorKind, Kind, Listing, Location, Result,
    };

    use super::*;
    use crate::picker::model::{PickerEntry, PickerModel, PickerReply};
    use bower_core::PickerOutcome;

    /// One in-memory storage fake for the picker tests.
    struct FakeStorage {
        dirs: Mutex<HashMap<Location, Result<Listing>>>,
        stats: Mutex<HashMap<Location, Result<Entry>>>,
        created: Mutex<Vec<Location>>,
        calls: Mutex<Vec<String>>,
    }

    impl FakeStorage {
        fn new() -> Self {
            Self {
                dirs: Mutex::new(HashMap::new()),
                stats: Mutex::new(HashMap::new()),
                created: Mutex::new(Vec::new()),
                calls: Mutex::new(Vec::new()),
            }
        }

        fn with_dir(&self, at: &str, entries: Vec<Entry>) {
            let location = Location::new_local(at);
            let listing = Listing {
                at: location.clone(),
                entries: Arc::from(entries.clone()),
                generation: 0,
                readable: true,
                truncated: false,
            };
            self.dirs
                .lock()
                .unwrap()
                .insert(location.clone(), Ok(listing));
            let mut stats = self.stats.lock().unwrap();
            stats.insert(location.clone(), Ok(folder_entry(&location)));
            for entry in entries {
                stats.insert(location.join(&entry.name), Ok(entry));
            }
        }

        fn with_unreadable(&self, at: &str) {
            let location = Location::new_local(at);
            self.dirs.lock().unwrap().insert(
                location.clone(),
                Ok(Listing::unreadable(location.clone(), 0)),
            );
            self.stats
                .lock()
                .unwrap()
                .insert(location.clone(), Ok(folder_entry(&location)));
        }

        fn with_stat_error(&self, at: &str, error: BowerError) {
            self.stats
                .lock()
                .unwrap()
                .insert(Location::new_local(at), Err(error));
        }

        fn with_dir_error(&self, at: &str, error: BowerError) {
            self.dirs
                .lock()
                .unwrap()
                .insert(Location::new_local(at), Err(error));
        }

        fn created(&self) -> Vec<Location> {
            self.created.lock().unwrap().clone()
        }

        fn calls(&self) -> Vec<String> {
            self.calls.lock().unwrap().clone()
        }
    }

    fn missing(at: &Location) -> BowerError {
        BowerError::at(ErrorKind::NotFound, "missing", at.clone())
    }

    fn unsupported() -> BowerError {
        BowerError::new(ErrorKind::NotSupported, "the test fake holds no call")
    }

    impl Storage for FakeStorage {
        fn read_dir(&self, at: &Location) -> Result<Listing> {
            self.calls.lock().unwrap().push(format!("read_dir:{at}"));
            match self.dirs.lock().unwrap().get(at) {
                Some(result) => result.clone(),
                None => Err(missing(at)),
            }
        }

        fn stat(&self, at: &Location) -> Result<Entry> {
            self.calls.lock().unwrap().push(format!("stat:{at}"));
            match self.stats.lock().unwrap().get(at) {
                Some(result) => result.clone(),
                None => Err(missing(at)),
            }
        }

        fn read_prefix(&self, _at: &Location, _max: u64) -> Result<Vec<u8>> {
            Err(unsupported())
        }

        fn read(&self, _at: &Location, _range: Range<u64>) -> Result<BoxReader> {
            Err(unsupported())
        }

        fn write(&self, _at: &Location, _data: &[u8]) -> Result<()> {
            Err(unsupported())
        }

        fn create_dir(&self, at: &Location) -> Result<()> {
            self.calls.lock().unwrap().push(format!("create_dir:{at}"));
            self.created.lock().unwrap().push(at.clone());
            Ok(())
        }

        fn create_file(&self, _at: &Location) -> Result<()> {
            Err(unsupported())
        }

        fn remove(&self, _at: &Location) -> Result<()> {
            Err(unsupported())
        }

        fn trash(&self, _at: &Location) -> Result<()> {
            Err(unsupported())
        }

        fn rename(&self, _from: &Location, _to: &Location) -> Result<()> {
            Err(unsupported())
        }

        fn copy(
            &self,
            _from: &Location,
            _to: &Location,
            _watch: Progress,
            _cancel: &CancelToken,
        ) -> Result<()> {
            Err(unsupported())
        }

        fn symlink(&self, _target: &Location, _at: &Location) -> Result<()> {
            Err(unsupported())
        }

        fn hard_link(&self, _from: &Location, _to: &Location) -> Result<()> {
            Err(unsupported())
        }

        fn free_space(&self, _at: &Location) -> Result<Option<u64>> {
            Err(unsupported())
        }

        fn mounts(&self) -> Result<Vec<Mount>> {
            Err(unsupported())
        }

        fn watch(&self, _at: &Location, _sink: WatchSink) -> Result<WatcherHandle> {
            Err(unsupported())
        }
    }

    /// One model plus the fake storage worker.
    struct Driver {
        model: PickerModel,
        storage: Arc<FakeStorage>,
        outcomes: Vec<PickerOutcome>,
    }

    impl Driver {
        fn new(model: PickerModel, storage: FakeStorage) -> Self {
            Self {
                model,
                storage: Arc::new(storage),
                outcomes: Vec::new(),
            }
        }

        fn start(&mut self) {
            let effects = self.model.start();
            self.drive(effects);
        }

        fn apply(&mut self, action: PickerAction) {
            let effects = self.model.apply(action);
            self.drive(effects);
        }

        fn drive(&mut self, effects: Vec<PickerEffect>) {
            let mut pending = effects;
            while !pending.is_empty() {
                let mut next = Vec::new();
                for effect in pending {
                    if let PickerEffect::Outcome(outcome) = effect {
                        self.outcomes.push(outcome);
                        continue;
                    }
                    if let Some(reply) = execute_effect(self.storage.as_ref(), effect) {
                        let follow = self.model.apply_reply(reply);
                        next.extend(follow);
                    }
                }
                pending = next;
            }
        }
    }

    use crate::picker::test_support::request;

    fn home() -> Location {
        Location::new_local("/home/ada")
    }

    fn folder_entry(location: &Location) -> Entry {
        let mut folder = Entry::file(
            location
                .file_name()
                .map(|name| name.to_os_string())
                .unwrap_or_default(),
        );
        folder.kind = Kind::Dir;
        folder
    }

    fn entry_names(entries: &[PickerEntry]) -> Vec<String> {
        entries.iter().map(PickerEntry::display_name).collect()
    }

    fn open_request(multiple: bool, directory: bool) -> PickerRequest {
        request(PickerMode::Open {
            multiple,
            directory,
        })
    }

    fn save_request(name: Option<&str>) -> PickerRequest {
        request(PickerMode::Save {
            current_name: name.map(str::to_string),
            current_folder: Some(Location::new_local("/work")),
            current_file: None,
        })
    }

    fn dir_entry(name: &str) -> Entry {
        let mut entry = Entry::file(name);
        entry.kind = Kind::Dir;
        entry
    }

    fn symlink_entry(name: &str, target: &str) -> Entry {
        let mut entry = Entry::file(name);
        entry.kind = Kind::Symlink;
        entry.link_to = Some(Location::new_local(target));
        entry
    }

    fn standard_storage() -> FakeStorage {
        let storage = FakeStorage::new();
        storage.with_dir(
            "/home/ada",
            vec![
                Entry::file("notes.txt"),
                dir_entry("docs"),
                Entry::file("photo.png"),
                Entry::file(".hidden"),
            ],
        );
        storage.with_dir(
            "/home/ada/docs",
            vec![Entry::file("readme.md"), dir_entry("inner")],
        );
        storage.with_dir("/home/ada/docs/inner", Vec::new());
        storage.with_dir("/work", vec![Entry::file("existing.txt")]);
        storage.with_dir("/home", vec![dir_entry("ada")]);
        storage.with_dir("/root", vec![dir_entry("etc"), Entry::file("file.txt")]);
        storage
    }

    fn open_model() -> (PickerModel, FakeStorage) {
        let storage = standard_storage();
        let model = PickerModel::new(open_request(false, false), Vec::new(), home());
        (model, storage)
    }

    #[test]
    fn start_lists_the_home_folder_and_clears_busy() {
        let (model, storage) = open_model();
        let mut driver = Driver::new(model, storage);
        let effects = driver.model.start();
        assert!(driver.model.busy);
        assert!(matches!(effects[0], PickerEffect::ReadDir { .. }));
        driver.drive(effects);
        assert!(!driver.model.busy);
        assert!(!driver.model.unreadable);
        let names = entry_names(&driver.model.entries);
        assert_eq!(names, ["docs", "notes.txt", "photo.png"]);
        assert!(
            driver
                .storage
                .calls()
                .iter()
                .any(|call| call == "read_dir:/home/ada")
        );
    }

    #[test]
    fn the_start_folder_falls_back_to_home_with_the_reason() {
        let storage = standard_storage();
        storage.with_dir_error(
            "/missing",
            BowerError::new(ErrorKind::NotFound, "the folder is gone"),
        );
        let request = request(PickerMode::Save {
            current_name: Some("a.txt".to_string()),
            current_folder: Some(Location::new_local("/missing")),
            current_file: None,
        });
        let model = PickerModel::new(request, Vec::new(), home());
        let mut driver = Driver::new(model, storage);
        driver.start();
        assert_eq!(driver.model.folder, home());
        assert_eq!(
            driver
                .model
                .error
                .as_deref()
                .map(|text| text.contains("gone")),
            Some(true)
        );
        assert!(!driver.model.entries.is_empty());
    }

    #[test]
    fn an_unreadable_start_folder_falls_back_to_home() {
        let storage = standard_storage();
        storage.with_unreadable("/locked");
        let request = request(PickerMode::Open {
            multiple: false,
            directory: false,
        });
        let mut model = PickerModel::new(request, Vec::new(), home());
        model.folder = Location::new_local("/locked");
        let mut driver = Driver::new(model, storage);
        driver.start();
        assert_eq!(driver.model.folder, home());
        assert_eq!(driver.model.error.as_deref(), Some(ERROR_FOLDER_UNREADABLE));
        assert!(!driver.model.entries.is_empty());
    }

    #[test]
    fn hidden_files_and_filters_rebuild_the_list() {
        let storage = standard_storage();
        let filter = Filter {
            name: "Text".to_string(),
            patterns: vec![FilterPattern {
                kind: FilterKind::Glob,
                pattern: "*.txt".to_string(),
            }],
        };
        let request = PickerRequest {
            filters: vec![filter.clone()],
            current_filter: None,
            ..open_request(false, false)
        };
        let model = PickerModel::new(request, Vec::new(), home());
        let mut driver = Driver::new(model, storage);
        driver.start();
        let names = entry_names(&driver.model.entries);
        assert_eq!(names, ["docs", "notes.txt"]);
        driver.apply(PickerAction::ToggleHidden);
        assert!(driver.model.hidden);
        let names = entry_names(&driver.model.entries);
        assert_eq!(names, ["docs", "notes.txt"]);
        driver.apply(PickerAction::SetFilter(9));
        assert_eq!(driver.model.filter, Some(filter));
        let all = Filter {
            name: "All".to_string(),
            patterns: vec![FilterPattern {
                kind: FilterKind::Mime,
                pattern: "*/*".to_string(),
            }],
        };
        let mut request = open_request(false, false);
        request.filters = vec![all];
        let model = PickerModel::new(request, Vec::new(), home());
        let mut driver = Driver::new(model, standard_storage());
        driver.start();
        driver.apply(PickerAction::SetFilter(0));
        let names = entry_names(&driver.model.entries);
        assert_eq!(names, ["docs", "notes.txt", "photo.png"]);
    }

    #[test]
    fn navigation_updates_history_back_and_forward() {
        let (model, storage) = open_model();
        let mut driver = Driver::new(model, storage);
        driver.start();
        let docs = Location::new_local("/home/ada/docs");
        driver.apply(PickerAction::ClickRow {
            index: 0,
            click_count: 2,
            ctrl: false,
            shift: false,
        });
        assert_eq!(driver.model.folder, docs);
        assert!(driver.model.can_back());
        assert!(!driver.model.can_forward());
        driver.apply(PickerAction::Up);
        assert_eq!(driver.model.folder, home());
        driver.apply(PickerAction::Back);
        assert_eq!(driver.model.folder, docs);
        assert!(driver.model.can_forward());
        driver.apply(PickerAction::Forward);
        assert_eq!(driver.model.folder, home());
        driver.apply(PickerAction::Up);
        // /home/ada is not the root, so up reaches /home.
        let parent = Location::new_local("/home");
        assert_eq!(driver.model.folder, parent);
    }

    #[test]
    fn an_open_location_accepts_tilde_and_absolute_paths() {
        let (model, storage) = open_model();
        let mut driver = Driver::new(model, storage);
        driver.start();
        driver.apply(PickerAction::OpenLocation("~/docs".to_string()));
        assert_eq!(driver.model.folder, Location::new_local("/home/ada/docs"));
        driver.apply(PickerAction::OpenLocation("/root".to_string()));
        assert_eq!(driver.model.folder, Location::new_local("/root"));
        assert_eq!(driver.model.entries.len(), 2);
    }

    #[test]
    fn a_relative_or_missing_path_shows_one_error_line() {
        let (model, storage) = open_model();
        let mut driver = Driver::new(model, storage);
        driver.start();
        driver.apply(PickerAction::OpenLocation("relative/path".to_string()));
        assert_eq!(driver.model.error.as_deref(), Some(ERROR_PATH_ABSOLUTE));
        assert_eq!(driver.model.folder, home());
        driver.apply(PickerAction::OpenLocation("/no/such/folder".to_string()));
        assert!(
            driver
                .model
                .error
                .as_deref()
                .is_some_and(|text| text.contains("missing"))
        );
        assert_eq!(driver.model.folder, home());
        assert!(!driver.model.entries.is_empty());
        driver.apply(PickerAction::OpenLocation(String::new()));
        assert_eq!(driver.model.error.as_deref(), Some(ERROR_PATH_EMPTY));
    }

    #[test]
    fn a_filter_hidden_typed_path_accepts_with_the_filter() {
        let storage = standard_storage();
        let filter = Filter {
            name: "Images".to_string(),
            patterns: vec![FilterPattern {
                kind: FilterKind::Glob,
                pattern: "*.png".to_string(),
            }],
        };
        let request = PickerRequest {
            filters: vec![filter.clone()],
            current_filter: None,
            ..open_request(false, false)
        };
        let model = PickerModel::new(request, Vec::new(), home());
        let mut driver = Driver::new(model, storage);
        driver.start();
        assert_eq!(driver.model.entries.len(), 2); // docs and photo.png
        driver.apply(PickerAction::OpenLocation(
            "/home/ada/notes.txt".to_string(),
        ));
        // The stat fake holds notes.txt because standard_storage fills stats.
        match driver.outcomes.as_slice() {
            [
                PickerOutcome::Accepted {
                    paths,
                    current_filter,
                    ..
                },
            ] => {
                assert_eq!(paths, &vec![Location::new_local("/home/ada/notes.txt")]);
                assert_eq!(current_filter, &Some(filter));
            }
            other => panic!("expected one accepted outcome, got {other:?}"),
        }
    }

    #[test]
    fn marks_range_and_select_all_work_in_multiple_mode() {
        let storage = standard_storage();
        let model = PickerModel::new(open_request(true, false), Vec::new(), home());
        let mut driver = Driver::new(model, storage);
        driver.start();
        driver.apply(PickerAction::ToggleMark);
        assert_eq!(driver.model.marks.len(), 1);
        driver.apply(PickerAction::MoveCursor(2));
        driver.apply(PickerAction::MarkRange);
        assert_eq!(driver.model.marks.len(), 3);
        driver.apply(PickerAction::SelectAll);
        assert_eq!(driver.model.marks.len(), 3);
        driver.apply(PickerAction::ClickRow {
            index: 1,
            click_count: 1,
            ctrl: true,
            shift: false,
        });
        assert_eq!(driver.model.marks.len(), 2);
        driver.apply(PickerAction::ClickRow {
            index: 0,
            click_count: 1,
            ctrl: false,
            shift: true,
        });
        assert_eq!(driver.model.marks.len(), 2);
        let paths = driver.model.selection_paths();
        assert_eq!(
            paths,
            vec![
                Location::new_local("/home/ada/docs"),
                Location::new_local("/home/ada/notes.txt")
            ]
        );
    }

    #[test]
    fn single_mode_ignores_mark_actions() {
        let (model, storage) = open_model();
        let mut driver = Driver::new(model, storage);
        driver.start();
        driver.apply(PickerAction::ToggleMark);
        driver.apply(PickerAction::SelectAll);
        driver.apply(PickerAction::MarkRange);
        assert!(driver.model.marks.is_empty());
    }

    #[test]
    fn accept_returns_many_folders_in_directory_mode() {
        let storage = FakeStorage::new();
        storage.with_dir(
            "/home/ada",
            vec![
                dir_entry("docs"),
                Entry::file("notes.txt"),
                dir_entry("pictures"),
            ],
        );
        let model = PickerModel::new(open_request(true, true), Vec::new(), home());
        let mut driver = Driver::new(model, storage);
        driver.start();
        driver.apply(PickerAction::SelectAll);
        assert_eq!(driver.model.marks.len(), 2);
        driver.apply(PickerAction::Accept);
        match driver.outcomes.as_slice() {
            [PickerOutcome::Accepted { paths, .. }] => {
                assert_eq!(
                    paths,
                    &vec![
                        Location::new_local("/home/ada/docs"),
                        Location::new_local("/home/ada/pictures"),
                    ]
                );
            }
            other => panic!("expected one accepted outcome, got {other:?}"),
        }
    }

    #[test]
    fn choices_keep_every_id_in_order() {
        let storage = standard_storage();
        let mut request = open_request(false, false);
        request.choices = vec![
            Choice {
                id: "mode".to_string(),
                label: "Mode".to_string(),
                kind: ChoiceKind::List(vec![
                    ("a".to_string(), "A".to_string()),
                    ("b".to_string(), "B".to_string()),
                ]),
                initial: String::new(),
            },
            Choice {
                id: "fast".to_string(),
                label: "Fast".to_string(),
                kind: ChoiceKind::Bool,
                initial: String::new(),
            },
        ];
        let model = PickerModel::new(request, Vec::new(), home());
        let mut driver = Driver::new(model, storage);
        driver.start();
        driver.apply(PickerAction::SetChoice("mode".to_string(), "b".to_string()));
        driver.apply(PickerAction::SetChoice(
            "fast".to_string(),
            "true".to_string(),
        ));
        driver.apply(PickerAction::SetChoice(
            "mode".to_string(),
            "missing".to_string(),
        ));
        driver.apply(PickerAction::SetChoice(
            "unknown".to_string(),
            "x".to_string(),
        ));
        assert_eq!(driver.model.focus, PickerFocus::Choices);
        assert_eq!(
            driver.model.choice_values(),
            vec![
                ("mode".to_string(), "b".to_string()),
                ("fast".to_string(), "true".to_string())
            ]
        );
        driver.apply(PickerAction::Accept);
        match driver.outcomes.as_slice() {
            [PickerOutcome::Accepted { choices, .. }] => assert_eq!(
                choices,
                &vec![
                    ("mode".to_string(), "b".to_string()),
                    ("fast".to_string(), "true".to_string())
                ]
            ),
            other => panic!("expected one accepted outcome, got {other:?}"),
        }
    }

    #[test]
    fn the_save_flow_confirms_overwrite_and_creates_no_file() {
        let storage = standard_storage();
        let model = PickerModel::new(save_request(Some("new.txt")), Vec::new(), home());
        let mut driver = Driver::new(model, storage);
        driver.start();
        driver.apply(PickerAction::Accept);
        match driver.outcomes.as_slice() {
            [PickerOutcome::Accepted { paths, .. }] => {
                assert_eq!(paths, &vec![Location::new_local("/work/new.txt")]);
            }
            other => panic!("expected one accepted outcome, got {other:?}"),
        }
        assert!(
            !driver
                .storage
                .calls()
                .iter()
                .any(|call| call.contains("create"))
        );
    }

    #[test]
    fn an_existing_save_target_shows_the_overwrite_row() {
        let storage = standard_storage();
        let model = PickerModel::new(save_request(Some("existing.txt")), Vec::new(), home());
        let mut driver = Driver::new(model, storage);
        driver.start();
        driver.apply(PickerAction::Accept);
        assert_eq!(
            driver.model.overwrite,
            Some(Location::new_local("/work/existing.txt"))
        );
        assert_eq!(driver.model.focus, PickerFocus::Overwrite);
        assert!(driver.outcomes.is_empty());
        driver.apply(PickerAction::ConfirmOverwrite(false));
        assert!(driver.model.overwrite.is_none());
        assert!(driver.outcomes.is_empty());
        driver.apply(PickerAction::Accept);
        assert!(driver.model.overwrite.is_some());
        driver.apply(PickerAction::ConfirmOverwrite(true));
        match driver.outcomes.as_slice() {
            [PickerOutcome::Accepted { paths, .. }] => {
                assert_eq!(paths, &vec![Location::new_local("/work/existing.txt")]);
            }
            other => panic!("expected one accepted outcome, got {other:?}"),
        }
    }

    #[test]
    fn an_empty_save_name_keeps_accept_disabled() {
        let storage = standard_storage();
        let model = PickerModel::new(save_request(Some("")), Vec::new(), home());
        let mut driver = Driver::new(model, storage);
        driver.start();
        assert!(!driver.model.accept_enabled());
        driver.apply(PickerAction::Accept);
        assert!(driver.outcomes.is_empty());
        driver.apply(PickerAction::SaveName("name.txt".to_string()));
        assert!(driver.model.accept_enabled());
        driver.apply(PickerAction::Accept);
        assert_eq!(driver.outcomes.len(), 1);
    }

    #[test]
    fn save_files_uses_unique_names_in_input_order() {
        let storage = standard_storage();
        let request = request(PickerMode::SaveFiles {
            files: vec![
                OsString::from("existing.txt"),
                OsString::from("new.txt"),
                OsString::from("existing.txt"),
            ],
        });
        let model = PickerModel::new(request, Vec::new(), home());
        let mut driver = Driver::new(model, storage);
        driver.start();
        driver.apply(PickerAction::OpenLocation("/work".to_string()));
        driver.apply(PickerAction::Accept);
        match driver.outcomes.as_slice() {
            [PickerOutcome::Accepted { paths, .. }] => {
                assert_eq!(
                    paths,
                    &vec![
                        Location::new_local("/work/existing (1).txt"),
                        Location::new_local("/work/new.txt"),
                        Location::new_local("/work/existing (2).txt"),
                    ]
                );
            }
            other => panic!("expected one accepted outcome, got {other:?}"),
        }
    }

    #[test]
    fn new_folder_creates_a_directory_and_refreshes() {
        let storage = standard_storage();
        let model = PickerModel::new(save_request(Some("a.txt")), Vec::new(), home());
        let mut driver = Driver::new(model, storage);
        driver.start();
        driver.apply(PickerAction::OpenNewFolder);
        assert_eq!(driver.model.new_folder.as_deref(), Some(""));
        assert_eq!(driver.model.focus, PickerFocus::NewFolder);
        driver.apply(PickerAction::NewFolder("fresh".to_string()));
        assert_eq!(
            driver.storage.created(),
            vec![Location::new_local("/work/fresh")]
        );
        assert!(driver.model.new_folder.is_none());
        assert_eq!(driver.model.focus, PickerFocus::List);
        assert!(driver.model.error.is_none());
    }

    #[test]
    fn an_existing_or_invalid_new_folder_name_keeps_the_field_open() {
        let storage = standard_storage();
        let model = PickerModel::new(save_request(Some("a.txt")), Vec::new(), home());
        let mut driver = Driver::new(model, storage);
        driver.start();
        driver.apply(PickerAction::NewFolder("existing.txt".to_string()));
        assert_eq!(driver.model.error.as_deref(), Some(ERROR_FOLDER_EXISTS));
        assert_eq!(driver.model.new_folder.as_deref(), Some("existing.txt"));
        assert!(driver.storage.created().is_empty());
        driver.apply(PickerAction::NewFolder("../bad".to_string()));
        assert_eq!(driver.model.error.as_deref(), Some(ERROR_FOLDER_INVALID));
        assert_eq!(driver.model.new_folder.as_deref(), Some("../bad"));
        assert!(driver.storage.created().is_empty());
        driver.apply(PickerAction::NewFolder(String::new()));
        assert_eq!(driver.model.error.as_deref(), Some(ERROR_FOLDER_INVALID));
        assert!(driver.storage.created().is_empty());
    }

    #[test]
    fn new_folder_follows_the_request_mode() {
        let (model, storage) = open_model();
        assert!(!model.is_directory_mode());
        let mut driver = Driver::new(model, storage);
        driver.start();
        driver.apply(PickerAction::OpenNewFolder);
        assert!(driver.model.new_folder.is_none());
        driver.apply(PickerAction::NewFolder("fresh".to_string()));
        assert!(driver.storage.created().is_empty());

        let storage = standard_storage();
        let model = PickerModel::new(open_request(false, true), Vec::new(), home());
        let mut driver = Driver::new(model, storage);
        driver.start();
        driver.apply(PickerAction::OpenNewFolder);
        assert_eq!(driver.model.new_folder.as_deref(), Some(""));
        assert_eq!(driver.model.focus, PickerFocus::NewFolder);
        driver.apply(PickerAction::NewFolder("fresh".to_string()));
        assert_eq!(
            driver.storage.created(),
            vec![Location::new_local("/home/ada/fresh")]
        );
    }

    #[test]
    fn quick_filter_actions_open_filter_and_restore_the_list() {
        let (model, storage) = open_model();
        let mut driver = Driver::new(model, storage);
        driver.start();
        assert_eq!(
            entry_names(&driver.model.entries),
            ["docs", "notes.txt", "photo.png"]
        );
        driver.apply(PickerAction::OpenQuickFilter);
        assert!(driver.model.quick_filter_open);
        driver.apply(PickerAction::SetQuickFilter("TXT".to_string()));
        assert_eq!(entry_names(&driver.model.entries), ["notes.txt"]);
        driver.apply(PickerAction::CloseQuickFilter);
        assert!(!driver.model.quick_filter_open);
        assert!(driver.model.quick_filter.is_empty());
        assert_eq!(
            entry_names(&driver.model.entries),
            ["docs", "notes.txt", "photo.png"]
        );
    }

    #[test]
    fn set_sort_orders_rows_and_toggles_reverse() {
        let storage = standard_storage();
        let mut big = Entry::file("big");
        big.size = 30;
        let mut small = Entry::file("small");
        small.size = 10;
        let mut mid = Entry::file("mid");
        mid.size = 20;
        storage.with_dir(
            "/home/ada",
            vec![big, small, mid, dir_entry("zdir"), dir_entry("adir")],
        );
        let model = PickerModel::new(open_request(false, false), Vec::new(), home());
        let mut driver = Driver::new(model, storage);
        driver.start();
        assert_eq!(
            entry_names(&driver.model.entries),
            ["adir", "zdir", "big", "mid", "small"]
        );
        driver.apply(PickerAction::SetSort(PickerSortKey::Name));
        assert!(driver.model.sort_reverse);
        assert_eq!(
            entry_names(&driver.model.entries),
            ["zdir", "adir", "small", "mid", "big"]
        );
        driver.apply(PickerAction::SetSort(PickerSortKey::Size));
        assert_eq!(driver.model.sort_key, PickerSortKey::Size);
        assert!(!driver.model.sort_reverse);
        assert_eq!(
            entry_names(&driver.model.entries),
            ["zdir", "adir", "small", "mid", "big"]
        );
        driver.apply(PickerAction::SetSort(PickerSortKey::Size));
        assert!(driver.model.sort_reverse);
        assert_eq!(
            entry_names(&driver.model.entries),
            ["zdir", "adir", "big", "mid", "small"]
        );
    }

    #[test]
    fn row_menu_and_preview_actions_update_the_state() {
        let (model, storage) = open_model();
        let mut driver = Driver::new(model, storage);
        driver.start();
        driver.apply(PickerAction::OpenRowMenu { index: 1 });
        assert!(driver.model.menu_open);
        assert_eq!(driver.model.menu_cursor, 0);
        assert_eq!(driver.model.cursor, 1);
        assert_eq!(driver.model.focus, PickerFocus::List);
        driver.apply(PickerAction::CloseMenu);
        assert!(!driver.model.menu_open);
        assert_eq!(driver.model.menu_cursor, 0);
        driver.apply(PickerAction::OpenRowMenu { index: 99 });
        assert!(!driver.model.menu_open);
        driver.apply(PickerAction::OpenRowMenu { index: 0 });
        driver.model.preview_text = Some("old".to_string());
        driver.apply(PickerAction::TogglePreview);
        assert!(driver.model.preview_open);
        assert!(driver.model.preview_text.is_none());
        assert!(!driver.model.menu_open);
        driver.model.preview_text = Some("old".to_string());
        driver.apply(PickerAction::TogglePreview);
        assert!(!driver.model.preview_open);
        assert!(driver.model.preview_text.is_none());
        driver.apply(PickerAction::OpenRowMenu { index: 0 });
        driver.model.menu_cursor = 2;
        driver.apply(PickerAction::CopyFocusedPath);
        assert!(!driver.model.menu_open);
        assert_eq!(driver.model.menu_cursor, 0);
    }

    #[test]
    fn a_symlink_to_a_folder_enters_the_folder() {
        let storage = standard_storage();
        storage.with_dir("/home/ada", vec![symlink_entry("linked", "/home/ada/docs")]);
        storage.with_dir("/home/ada/linked", vec![Entry::file("readme.md")]);
        let model = PickerModel::new(open_request(false, false), Vec::new(), home());
        let mut driver = Driver::new(model, storage);
        driver.start();
        driver.apply(PickerAction::Enter);
        assert_eq!(driver.model.folder, Location::new_local("/home/ada/linked"));
        assert_eq!(driver.model.entries.len(), 1);
    }

    #[test]
    fn a_symlink_to_a_file_accepts_the_link_path() {
        let storage = standard_storage();
        storage.with_dir(
            "/home/ada",
            vec![symlink_entry("linked.txt", "/home/ada/notes.txt")],
        );
        let model = PickerModel::new(open_request(false, false), Vec::new(), home());
        let mut driver = Driver::new(model, storage);
        driver.start();
        driver.apply(PickerAction::Enter);
        match driver.outcomes.as_slice() {
            [PickerOutcome::Accepted { paths, .. }] => {
                assert_eq!(paths, &vec![Location::new_local("/home/ada/linked.txt")]);
            }
            other => panic!("expected one accepted outcome, got {other:?}"),
        }
    }

    #[test]
    fn a_stat_error_on_accept_keeps_the_dialog_open() {
        let storage = standard_storage();
        storage.with_stat_error(
            "/work/existing.txt",
            BowerError::new(ErrorKind::Denied, "denied"),
        );
        let model = PickerModel::new(save_request(Some("existing.txt")), Vec::new(), home());
        let mut driver = Driver::new(model, storage);
        driver.start();
        driver.apply(PickerAction::Accept);
        assert!(
            driver
                .model
                .error
                .as_deref()
                .is_some_and(|text| text.contains("denied"))
        );
        assert!(driver.outcomes.is_empty());
        assert!(!driver.model.is_closed());
        // A retry repeats the failed accept.
        driver.apply(PickerAction::Retry);
        assert!(driver.model.error.is_some());
        assert!(driver.outcomes.is_empty());
    }

    #[test]
    fn close_and_cancel_emit_one_cancelled_outcome_and_drop_late_actions() {
        let (model, storage) = open_model();
        let mut driver = Driver::new(model, storage);
        let effects = driver.model.start();
        driver.drive(effects);
        driver.apply(PickerAction::Cancel);
        assert!(driver.model.is_closed());
        assert!(matches!(
            driver.outcomes.as_slice(),
            [PickerOutcome::Cancelled]
        ));
        let before_entries = driver.model.entries.clone();
        let before_folder = driver.model.folder.clone();
        let before_outcome = driver.model.outcome().cloned();
        driver.apply(PickerAction::Accept);
        driver.apply(PickerAction::Close);
        assert_eq!(driver.model.entries, before_entries);
        assert_eq!(driver.model.folder, before_folder);
        assert_eq!(driver.model.outcome().cloned(), before_outcome);
        assert_eq!(driver.outcomes.len(), 1);
        // A late reply from the closed picker drops too.
        let late = PickerReply::Listing {
            generation: 1,
            at: home(),
            result: Ok(Listing::empty(home(), 0)),
        };
        assert!(driver.model.apply_reply(late).is_empty());
        driver.apply(PickerAction::Close);
        assert_eq!(driver.outcomes.len(), 1);
    }

    #[test]
    fn a_replaced_read_generation_drops_the_old_reply() {
        let (model, storage) = open_model();
        let mut driver = Driver::new(model, storage);
        let first = driver.model.start();
        let PickerEffect::ReadDir {
            generation: first_generation,
            ..
        } = first[0].clone()
        else {
            panic!("expected a read effect");
        };
        let docs = Location::new_local("/home/ada/docs");
        let second = driver
            .model
            .apply(PickerAction::OpenLocation(docs.to_string()));
        driver.drive(second);
        // The old listing reply has a stale generation.
        let stale = PickerReply::Listing {
            generation: first_generation,
            at: home(),
            result: Ok(Listing::empty(home(), 0)),
        };
        assert!(driver.model.apply_reply(stale).is_empty());
        assert_eq!(driver.model.folder, docs);
        assert!(!driver.model.entries.is_empty());
    }

    #[test]
    fn enter_works_on_buttons_and_focus_stops() {
        let (model, storage) = open_model();
        let mut driver = Driver::new(model, storage);
        driver.start();
        driver.apply(PickerAction::Focus(PickerFocus::Places));
        driver.apply(PickerAction::Enter);
        // The places list is empty in this test, so no dialog action runs.
        assert!(!driver.model.is_closed());

        let storage = standard_storage();
        let request = open_request(false, false);
        let model = PickerModel::new(request, Vec::new(), home());
        let mut driver = Driver::new(model, storage);
        driver.start();
        driver.apply(PickerAction::Focus(PickerFocus::Accept));
        driver.apply(PickerAction::Enter);
        assert_eq!(driver.outcomes.len(), 1);

        let storage = standard_storage();
        let request = open_request(false, false);
        let model = PickerModel::new(request, Vec::new(), home());
        let mut driver = Driver::new(model, storage);
        driver.start();
        driver.apply(PickerAction::Focus(PickerFocus::Cancel));
        driver.apply(PickerAction::Enter);
        assert!(matches!(
            driver.outcomes.as_slice(),
            [PickerOutcome::Cancelled]
        ));
    }

    #[test]
    fn top_bottom_and_page_clamp_the_cursor() {
        let (model, storage) = open_model();
        let mut driver = Driver::new(model, storage);
        driver.start();
        driver.apply(PickerAction::Bottom);
        assert_eq!(driver.model.cursor, 2);
        driver.apply(PickerAction::Page(-10));
        assert_eq!(driver.model.cursor, 0);
        driver.apply(PickerAction::Page(10));
        assert_eq!(driver.model.cursor, 2);
        driver.apply(PickerAction::Top);
        assert_eq!(driver.model.cursor, 0);
        driver.apply(PickerAction::MoveCursor(-5));
        assert_eq!(driver.model.cursor, 0);
    }

    #[test]
    fn a_place_row_opens_its_folder_from_the_keyboard() {
        let storage = standard_storage();
        let places = vec![bower_core::Place {
            name: "Root".to_string(),
            icon: bower_shared::IconId::new("home"),
            at: Location::new_local("/root"),
            kind: bower_core::PlaceKind::Fixed,
        }];
        let request = open_request(false, false);
        let model = PickerModel::new(request, places, home());
        let mut driver = Driver::new(model, storage);
        driver.start();
        driver.apply(PickerAction::SelectPlace(0));
        assert_eq!(driver.model.focus, PickerFocus::Places);
        driver.apply(PickerAction::Enter);
        assert_eq!(driver.model.folder, Location::new_local("/root"));
        assert_eq!(driver.model.entries.len(), 2);
    }

    #[test]
    fn an_explicit_unreadable_folder_shows_the_unreadable_state() {
        let storage = standard_storage();
        storage.with_unreadable("/locked");
        let model = PickerModel::new(open_request(false, false), Vec::new(), home());
        let mut driver = Driver::new(model, storage);
        driver.start();
        driver.apply(PickerAction::OpenLocation("/locked".to_string()));
        assert_eq!(driver.model.folder, Location::new_local("/locked"));
        assert!(driver.model.unreadable);
        assert!(driver.model.entries.is_empty());
        assert_eq!(driver.model.error.as_deref(), Some(ERROR_FOLDER_UNREADABLE));
    }

    #[test]
    fn an_empty_folder_keeps_the_cancel_and_accept_rules() {
        let storage = standard_storage();
        storage.with_dir("/home/ada/empty", Vec::new());
        let model = PickerModel::new(open_request(false, false), Vec::new(), home());
        let mut driver = Driver::new(model, storage);
        driver.start();
        driver.apply(PickerAction::OpenLocation("/home/ada/empty".to_string()));
        assert_eq!(driver.model.folder, Location::new_local("/home/ada/empty"));
        assert!(driver.model.entries.is_empty());
        assert!(!driver.model.unreadable);
        assert!(!driver.model.accept_enabled());
        driver.apply(PickerAction::Cancel);
        assert!(matches!(
            driver.outcomes.as_slice(),
            [PickerOutcome::Cancelled]
        ));
    }

    #[test]
    fn the_close_action_emits_cancelled() {
        let (model, storage) = open_model();
        let mut driver = Driver::new(model, storage);
        driver.start();
        driver.apply(PickerAction::Close);
        assert!(driver.model.is_closed());
        assert!(matches!(
            driver.outcomes.as_slice(),
            [PickerOutcome::Cancelled]
        ));
    }

    #[test]
    fn the_path_entry_retries_after_it_fails() {
        let storage = standard_storage();
        storage.with_dir_error("/missing", BowerError::new(ErrorKind::NotFound, "missing"));
        let model = PickerModel::new(open_request(false, false), Vec::new(), home());
        let mut driver = Driver::new(model, storage);
        driver.start();
        driver.apply(PickerAction::OpenPathEdit);
        assert_eq!(driver.model.path_edit.as_deref(), Some("/home/ada"));
        driver.model.path_edit = Some("/missing".to_string());
        driver.apply(PickerAction::Enter);
        assert_eq!(driver.model.focus, PickerFocus::Path);
        assert!(driver.model.error.is_some());
        assert_eq!(driver.model.folder, home());
        // The target becomes readable, then Retry repeats the failed open.
        driver
            .storage
            .with_dir("/missing", vec![Entry::file("found.txt")]);
        driver.apply(PickerAction::Retry);
        assert_eq!(driver.model.folder, Location::new_local("/missing"));
        assert_eq!(driver.model.entries.len(), 1);
        assert!(driver.model.error.is_none());
    }
}
