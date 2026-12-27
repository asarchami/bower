//! The picker model and its data types (R-229, R-234 to R-236, N-48,
//! C-44, D-230, D-235, D-236).
//!
//! The module holds plain data and pure helpers. It runs no file system call
//! and no D-Bus call. The model sends storage work through `PickerEffect`
//! values. The io worker runs each effect with `execute_effect`, which uses
//! only `Storage::read_dir`, `Storage::stat`, and `Storage::create_dir`.

use std::borrow::Cow;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::path::{Component, PathBuf};
use std::time::SystemTime;

use bower_core::{
    Choice, ChoiceKind, DirHistory, Filter, PickerMode, PickerOutcome, PickerRequest, Place,
    SidebarSection, SidebarState, initial_choice_value, valid_file_name,
};
use bower_fs::{SortKey, SortOptions, sort_entries_with};
use bower_shared::{Entry, Kind, Listing, Location, Result, Scheme};

use crate::accessibility::{ROW_CURRENT, ROW_MARKED, row_label};

/// The state word of a disabled button.
pub const DISABLED_STATE: &str = "disabled";
/// The state word of a checked check box.
pub const CHECKED_STATE: &str = "checked";
/// The state word of an unchecked check box.
pub const UNCHECKED_STATE: &str = "unchecked";
/// The screen reader name of the places region.
pub const REGION_PLACES: &str = "Places";
/// The screen reader name of the files region.
pub const REGION_LIST: &str = "Files";
/// The screen reader name of the path region.
pub const REGION_PATH: &str = "Path";
/// The screen reader name of the filter region.
pub const REGION_FILTER: &str = "Filter";
/// The screen reader name of the choices region.
pub const REGION_CHOICES: &str = "Choices";
/// The screen reader name of the save name region.
pub const REGION_SAVE_NAME: &str = "Save name";
/// The screen reader name of the New Folder region.
pub const REGION_NEW_FOLDER: &str = "New folder";
/// The screen reader name of the dialog button region.
pub const REGION_DIALOG: &str = "Dialog buttons";
/// The screen reader name of the overwrite row.
pub const REGION_OVERWRITE: &str = "Overwrite confirmation";
/// The screen reader name of the error line.
pub const REGION_ERROR: &str = "Error";
/// The default text of the accept button.
pub const DEFAULT_ACCEPT_LABEL: &str = "Accept";

/// The error line text of an unreadable folder.
pub const ERROR_FOLDER_UNREADABLE: &str = "the folder cannot be read";
/// The error line text of an empty path edit.
pub const ERROR_PATH_EMPTY: &str = "the path is empty";
/// The error line text of a relative path edit.
pub const ERROR_PATH_ABSOLUTE: &str = "the path must be absolute";
/// The error line text of a path with a NUL byte.
pub const ERROR_PATH_INVALID: &str = "the path is not valid";
/// The error line text of an existing New Folder name.
pub const ERROR_FOLDER_EXISTS: &str = "an entry with this name already exists";
/// The error line text of an invalid New Folder name.
pub const ERROR_FOLDER_INVALID: &str = "the folder name is not valid";
/// The error line text of a save path with no parent folder.
pub const ERROR_NO_PARENT: &str = "the path has no parent folder";
/// The error line text of a path that names no folder.
pub const ERROR_NO_FOLDER: &str = "the path names no folder";
/// The error line text of an invalid file name.
pub const ERROR_INVALID_NAME: &str = "the file name is not valid";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
/// One focus stop of the picker (R-236, A-111).
pub enum PickerFocus {
    /// The places column.
    Places,
    /// The file and folder list.
    List,
    /// The location entry.
    Path,
    /// The filter combo box.
    Filter,
    /// The choices controls.
    Choices,
    /// The save name field.
    SaveName,
    /// The New Folder field or button.
    NewFolder,
    /// The Cancel button.
    Cancel,
    /// The Accept button.
    Accept,
    /// The overwrite confirmation row.
    Overwrite,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
/// The sort key of the picker list (R-11).
pub enum PickerSortKey {
    /// Sort by the natural entry name.
    #[default]
    Name,
    /// Sort by the entry size.
    Size,
    /// Sort by the modification time.
    Modified,
}

#[derive(Clone, Debug, PartialEq, Eq)]
/// One picker action (R-235, A-111, D-230).
///
/// Keys, pointer gestures, and controls send these values. The first group is
/// the design contract. The second group completes the focus walk, the field
/// open keys, the pointer row actions, and the error retry path.
pub enum PickerAction {
    MoveCursor(i32),
    Top,
    Bottom,
    Page(i32),
    Enter,
    ToggleMark,
    MarkRange,
    SelectAll,
    Back,
    Forward,
    Up,
    OpenLocation(String),
    ToggleHidden,
    SetFilter(usize),
    SetChoice(String, String),
    SaveName(String),
    NewFolder(String),
    ConfirmOverwrite(bool),
    Cancel,
    Accept,
    Close,
    /// Move the focus to one stop.
    Focus(PickerFocus),
    /// Walk the focus to the next stop.
    FocusNext,
    /// Walk the focus to the previous stop.
    FocusPrev,
    /// Open the location entry (`Ctrl+L`).
    OpenPathEdit,
    /// Open the New Folder field (`Ctrl+Shift+N`).
    OpenNewFolder,
    /// Select one row or apply one pointer click gesture to it.
    ClickRow {
        /// The row index.
        index: usize,
        /// The click count. Two or more enters or accepts the row.
        click_count: usize,
        /// True toggles the mark of the row.
        ctrl: bool,
        /// True marks the range from the anchor to the row.
        shift: bool,
    },
    /// Select one place row without opening it.
    SelectPlace(usize),
    /// Retry the failed read or action, or refresh the current folder.
    Retry,
    /// Jump the places cursor by one section.
    MoveSection(i32),
    /// Open the quick-filter input bar (`/`).
    OpenQuickFilter,
    /// Close the quick-filter input bar.
    CloseQuickFilter,
    /// Set the quick-filter text and rebuild the visible rows.
    SetQuickFilter(String),
    /// Sort by one key, or toggle reverse when the key is active.
    SetSort(PickerSortKey),
    /// Open the context menu on one list row.
    OpenRowMenu {
        /// The row index.
        index: usize,
    },
    /// Close the context menu.
    CloseMenu,
    /// Copy the path of the focused row or folder.
    CopyFocusedPath,
}

#[derive(Clone, Debug, PartialEq, Eq)]
/// One row of the file and folder list.
pub struct PickerEntry {
    /// The full location of the row.
    pub at: Location,
    /// The raw name of the entry.
    pub name: OsString,
    /// The kind of the entry.
    pub kind: Kind,
    /// True when the name starts with a dot.
    pub hidden: bool,
    /// The target of a symbolic link.
    pub link_to: Option<Location>,
    /// The size in bytes.
    pub size: u64,
    /// The modification time.
    pub modified: Option<SystemTime>,
}

impl PickerEntry {
    /// True when the row is a directory.
    pub fn is_dir(&self) -> bool {
        self.kind == Kind::Dir
    }

    /// The name as a lossy string.
    pub fn name_lossy(&self) -> Cow<'_, str> {
        self.name.to_string_lossy()
    }

    /// The name as an owned lossy string.
    pub fn display_name(&self) -> String {
        self.name_lossy().into_owned()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
/// One choice control with its live value (R-235, R-238).
pub struct ChoiceState {
    /// The choice id.
    pub id: String,
    /// The visible label.
    pub label: String,
    /// The combo box or check box shape.
    pub kind: ChoiceKind,
    /// The live value.
    pub value: String,
}

impl ChoiceState {
    /// Start one choice from its initial value (R-238).
    pub fn from_choice(choice: &Choice) -> Self {
        Self {
            id: choice.id.clone(),
            label: choice.label.clone(),
            kind: choice.kind.clone(),
            value: initial_choice_value(choice),
        }
    }

    /// The combo box options. A boolean choice holds no options.
    pub fn options(&self) -> &[(String, String)] {
        match &self.kind {
            ChoiceKind::List(options) => options,
            ChoiceKind::Bool => &[],
        }
    }

    /// True when a boolean choice holds the checked value.
    pub fn checked(&self) -> bool {
        self.value == "true"
    }

    /// The screen reader state word of the choice.
    pub fn state_word(&self) -> String {
        match &self.kind {
            ChoiceKind::Bool => {
                if self.checked() {
                    CHECKED_STATE.to_string()
                } else {
                    UNCHECKED_STATE.to_string()
                }
            }
            ChoiceKind::List(options) => options
                .iter()
                .find(|(value, _label)| *value == self.value)
                .map(|(_value, label)| label.clone())
                .unwrap_or_else(|| self.value.clone()),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
/// The sidebar place data that a picker window draws.
pub struct PickerPlaces {
    /// The place rows in sidebar order.
    pub places: Vec<Place>,
    /// The free bytes of each device row.
    pub device_free: HashMap<Location, u64>,
    /// The favorite locations that are absent on disk.
    pub missing_places: HashSet<Location>,
    /// True when the Trash folder holds at least one item.
    pub trash_has_items: bool,
    /// The sidebar sections that are collapsed.
    pub collapsed_sections: BTreeSet<SidebarSection>,
}

impl From<SidebarState> for PickerPlaces {
    fn from(state: SidebarState) -> Self {
        Self {
            places: state.places,
            device_free: state.device_free,
            missing_places: state.missing_places,
            trash_has_items: state.trash_has_items,
            collapsed_sections: state.collapsed_sections,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
/// One segment of the breadcrumb path bar (R-234).
pub struct BreadcrumbSegment {
    /// The visible segment name.
    pub name: String,
    /// The location that a click opens.
    pub at: Location,
}

#[derive(Clone, Debug, PartialEq, Eq)]
/// The cause of one `Storage::stat` call.
pub enum StatPurpose {
    /// Check a typed or clicked location before the picker opens it.
    OpenPath,
    /// Check whether a save target exists.
    AcceptSaveTarget,
    /// Check whether a New Folder target name exists.
    NewFolder {
        /// The folder name that the user entered.
        name: String,
    },
    /// Check whether a symbolic link points to a directory.
    ProbeSymlink {
        /// The symbolic link location.
        entry: Location,
        /// True when the path came from the location entry.
        typed: bool,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
/// One storage request or one terminal outcome of the picker model.
///
/// The UI sends storage effects to the io worker. The worker calls
/// `execute_effect` and sends the reply back to the model.
pub enum PickerEffect {
    /// Read one directory.
    ReadDir {
        /// The folder to read.
        at: Location,
        /// The request generation.
        generation: u64,
    },
    /// Read the metadata of one location.
    Stat {
        /// The location to check.
        at: Location,
        /// The cause of the check.
        purpose: StatPurpose,
        /// The request generation.
        generation: u64,
    },
    /// Create one directory.
    CreateDir {
        /// The new directory location.
        at: Location,
        /// The new directory name.
        name: String,
        /// The request generation.
        generation: u64,
    },
    /// The request ended with one outcome.
    Outcome(PickerOutcome),
}

#[derive(Clone, Debug, PartialEq, Eq)]
/// One answer from the io worker for one storage effect.
pub enum PickerReply {
    /// The answer of a `Storage::read_dir` call.
    Listing {
        /// The request generation.
        generation: u64,
        /// The folder of the read.
        at: Location,
        /// The read result.
        result: Result<Listing>,
    },
    /// The answer of a `Storage::stat` call.
    Stat {
        /// The request generation.
        generation: u64,
        /// The checked location.
        at: Location,
        /// The cause of the check.
        purpose: StatPurpose,
        /// The metadata result.
        result: Result<Entry>,
    },
    /// The answer of a `Storage::create_dir` call.
    CreatedDir {
        /// The request generation.
        generation: u64,
        /// The directory location.
        at: Location,
        /// The new directory name.
        name: String,
        /// The create result.
        result: Result<()>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// How a folder navigation changes the jump history.
pub(super) enum HistoryMove {
    /// Record the old folder on the back stack.
    Push,
    /// Pop the back stack.
    Back,
    /// Pop the forward stack.
    Forward,
}

#[derive(Clone, Debug, PartialEq, Eq)]
/// One navigation that waits for its directory read.
pub(super) struct PendingNav {
    /// The target folder.
    pub(super) target: Location,
    /// The history change on success.
    pub(super) history: HistoryMove,
    /// A save name to set on success.
    pub(super) save_name: Option<String>,
}

#[derive(Clone, Debug)]
/// The picker model state (R-229, R-234 to R-236, D-230).
pub struct PickerModel {
    pub request: PickerRequest,
    pub folder: Location,
    pub history: DirHistory,
    pub entries: Vec<PickerEntry>,
    pub cursor: usize,
    pub marks: HashSet<Location>,
    pub filter: Option<Filter>,
    pub choices: Vec<ChoiceState>,
    pub save_name: String,
    pub path_edit: Option<String>,
    pub hidden: bool,
    /// The active sort key.
    pub sort_key: PickerSortKey,
    /// True when the active sort reverses the order.
    pub sort_reverse: bool,
    /// The quick-filter text.
    pub quick_filter: String,
    /// True while the quick-filter input bar is open.
    pub quick_filter_open: bool,
    /// True while the row context menu is open.
    pub menu_open: bool,
    /// The cursor row of the context menu.
    pub menu_cursor: usize,
    pub places: Vec<Place>,
    /// The free bytes of each device row.
    pub device_free: HashMap<Location, u64>,
    /// The favorite locations that are absent on disk.
    pub missing_places: HashSet<Location>,
    /// True when the Trash folder holds at least one item.
    pub trash_has_items: bool,
    /// The sidebar sections that are collapsed.
    pub collapsed_sections: BTreeSet<SidebarSection>,
    pub error: Option<String>,
    pub overwrite: Option<Location>,
    pub new_folder: Option<String>,
    pub focus: PickerFocus,
    pub hover: Option<PickerFocus>,
    pub busy: bool,
    /// True when the current folder read answered with `readable = false`.
    pub unreadable: bool,
    /// The home folder for `~` expansion and the start fallback.
    pub home: Location,
    /// The place row under the places cursor.
    pub place_cursor: usize,
    pub(super) closed: bool,
    pub(super) outcome: Option<PickerOutcome>,
    pub(super) anchor: Option<usize>,
    pub(super) raw_entries: Vec<Entry>,
    pub(super) folder_names: Vec<OsString>,
    pub(super) started: bool,
    pub(super) loaded: bool,
    pub(super) initial_pending: bool,
    pub(super) keep_error: bool,
    pub(super) generation: u64,
    pub(super) read_generation: u64,
    pub(super) read_pending: bool,
    pub(super) stat_generation: u64,
    pub(super) stat_pending: bool,
    pub(super) create_generation: u64,
    pub(super) create_pending: bool,
    pub(super) pending_nav: Option<PendingNav>,
    pub(super) retry: Option<PickerAction>,
}

/// The static screen reader names of focus stops.
fn static_focus_label(focus: PickerFocus) -> Option<&'static str> {
    match focus {
        PickerFocus::Places => Some(REGION_PLACES),
        PickerFocus::List => Some(REGION_LIST),
        PickerFocus::Choices => Some(REGION_CHOICES),
        PickerFocus::Cancel => Some("Cancel"),
        _ => None,
    }
}

/// Build the filter, choices, and start values of one model.
fn new_parts(
    request: &PickerRequest,
    home: &Location,
) -> (
    Option<Filter>,
    Vec<ChoiceState>,
    StartValues,
    Option<String>,
) {
    let filter = start_filter(request);
    let choices = request
        .choices
        .iter()
        .map(ChoiceState::from_choice)
        .collect();
    let start = start_values(request, home);
    let initial_error = start.error.clone();
    (filter, choices, start, initial_error)
}

impl PickerModel {
    /// Build one picker model from the request, the places, and the home folder.
    ///
    /// The call does no storage call. Call `start` to request the first
    /// directory read (R-229, R-238, D-235).
    pub fn new(request: PickerRequest, places: Vec<Place>, home: Location) -> Self {
        let (filter, choices, start, initial_error) = new_parts(&request, &home);
        Self {
            request,
            folder: start.folder,
            history: DirHistory::default(),
            entries: Vec::new(),
            cursor: 0,
            marks: HashSet::new(),
            filter,
            choices,
            save_name: start.save_name,
            path_edit: None,
            hidden: false,
            sort_key: PickerSortKey::Name,
            sort_reverse: false,
            quick_filter: String::new(),
            quick_filter_open: false,
            menu_open: false,
            menu_cursor: 0,
            places,
            device_free: HashMap::new(),
            missing_places: HashSet::new(),
            trash_has_items: false,
            collapsed_sections: BTreeSet::new(),
            error: start.error,
            overwrite: None,
            new_folder: None,
            focus: PickerFocus::List,
            hover: None,
            busy: false,
            unreadable: false,
            home,
            place_cursor: 0,
            closed: false,
            outcome: None,
            anchor: None,
            raw_entries: Vec::new(),
            folder_names: Vec::new(),
            started: false,
            loaded: false,
            initial_pending: true,
            keep_error: initial_error.is_some(),
            generation: 0,
            read_generation: 0,
            read_pending: false,
            stat_generation: 0,
            stat_pending: false,
            create_generation: 0,
            create_pending: false,
            pending_nav: None,
            retry: None,
        }
    }

    /// True when the model sent its terminal outcome. Late actions drop.
    pub fn is_closed(&self) -> bool {
        self.closed
    }

    /// The terminal outcome when the picker closed.
    pub fn outcome(&self) -> Option<&PickerOutcome> {
        self.outcome.as_ref()
    }

    /// True when the request accepts several paths.
    pub fn is_multiple(&self) -> bool {
        matches!(self.request.mode, PickerMode::Open { multiple: true, .. })
    }

    /// True when the request accepts folders.
    pub fn is_directory_mode(&self) -> bool {
        matches!(
            self.request.mode,
            PickerMode::Open {
                directory: true,
                ..
            }
        )
    }

    /// True for the Save and SaveFiles modes.
    pub fn is_save_mode(&self) -> bool {
        matches!(
            self.request.mode,
            PickerMode::Save { .. } | PickerMode::SaveFiles { .. }
        )
    }

    /// True when the request accepts New Folder (R-11).
    ///
    /// Save modes and `Open { directory: true }` accept a new folder.
    pub fn allows_new_folder(&self) -> bool {
        self.is_save_mode() || self.is_directory_mode()
    }

    /// True when the Accept button takes a click (A-113, R-235).
    pub fn accept_enabled(&self) -> bool {
        if self.closed {
            return false;
        }
        match &self.request.mode {
            PickerMode::Open { .. } => self.open_accept_enabled(),
            PickerMode::Save { .. } => self.save_accept_enabled(),
            PickerMode::SaveFiles { files } => self.save_files_accept_enabled(files),
        }
    }

    /// True when Open mode can accept one selection or typed path.
    fn open_accept_enabled(&self) -> bool {
        if self.busy_read() {
            return false;
        }
        let typed_path = self.focus == PickerFocus::Path
            && self
                .path_edit
                .as_deref()
                .is_some_and(|text| !text.is_empty());
        typed_path || !self.selection_paths().is_empty()
    }

    /// True when Save mode can accept one target path.
    fn save_accept_enabled(&self) -> bool {
        !self.stat_pending && !self.create_pending && self.save_target().is_some()
    }

    /// True when SaveFiles mode can accept its file list.
    fn save_files_accept_enabled(&self, files: &[OsString]) -> bool {
        !self.busy_read()
            && self.loaded
            && !files.is_empty()
            && files.iter().all(|name| valid_file_name(name))
    }

    /// True when a read, stat, or create call is in flight.
    fn busy_read(&self) -> bool {
        self.read_pending || self.stat_pending || self.create_pending
    }

    /// The paths that the current selection accepts in Open mode.
    ///
    /// A directory chooser accepts directories only (R-226).
    pub fn selection_paths(&self) -> Vec<Location> {
        if self.is_multiple() && !self.marks.is_empty() {
            return self
                .entries
                .iter()
                .filter(|entry| self.selectable(entry) && self.marks.contains(&entry.at))
                .map(|entry| entry.at.clone())
                .collect();
        }
        self.current_entry()
            .filter(|entry| self.selectable(entry))
            .map(|entry| entry.at.clone())
            .into_iter()
            .collect()
    }

    /// True when one row takes a selection in the current mode.
    pub(super) fn selectable(&self, entry: &PickerEntry) -> bool {
        !self.is_directory_mode() || entry.is_dir()
    }

    /// The save target in Save mode, or `None` for an empty or invalid name.
    pub fn save_target(&self) -> Option<Location> {
        if !matches!(self.request.mode, PickerMode::Save { .. }) {
            return None;
        }
        if !valid_file_name(OsStr::new(&self.save_name)) {
            return None;
        }
        Some(self.folder.join(self.save_name.as_str()))
    }

    /// The choice `(id, value)` pairs in input order (R-238).
    pub fn choice_values(&self) -> Vec<(String, String)> {
        self.choices
            .iter()
            .map(|choice| (choice.id.clone(), choice.value.clone()))
            .collect()
    }

    /// The entry under the list cursor.
    pub fn current_entry(&self) -> Option<&PickerEntry> {
        self.entries.get(self.cursor)
    }

    /// The place under the places cursor.
    pub fn current_place(&self) -> Option<&Place> {
        self.places.get(self.place_cursor)
    }

    /// Replace the place rows and keep the selected place when it remains.
    ///
    /// The call matches the selected place by its location. When the selected
    /// place is absent, the cursor clamps into the new place count.
    pub fn update_places(&mut self, places: Vec<Place>) {
        let next = PickerPlaces {
            places,
            device_free: self.device_free.clone(),
            missing_places: self.missing_places.clone(),
            trash_has_items: self.trash_has_items,
            collapsed_sections: self.collapsed_sections.clone(),
        };
        self.set_places(next);
    }

    /// Replace the sidebar place rows and the row cues together.
    pub fn set_places(&mut self, places: PickerPlaces) {
        let selected = self.current_place().map(|place| place.at.clone());
        self.places = places.places;
        self.device_free = places.device_free;
        self.missing_places = places.missing_places;
        self.trash_has_items = places.trash_has_items;
        self.collapsed_sections = places.collapsed_sections;
        if let Some(at) = selected
            && let Some(index) = self.places.iter().position(|place| place.at == at)
        {
            self.place_cursor = index;
            return;
        }
        self.place_cursor = self.place_cursor.min(self.places.len().saturating_sub(1));
    }

    /// True when the back stack holds a place.
    pub fn can_back(&self) -> bool {
        self.history.can_back()
    }

    /// True when the forward stack holds a place.
    pub fn can_forward(&self) -> bool {
        self.history.can_forward()
    }

    /// True when a parent folder exists.
    pub fn can_up(&self) -> bool {
        self.folder.parent().is_some()
    }

    /// The index of the current filter in the request filters.
    pub fn filter_index(&self) -> Option<usize> {
        let filter = self.filter.as_ref()?;
        self.request
            .filters
            .iter()
            .position(|candidate| candidate == filter)
    }

    /// The breadcrumb segments from the root to the current folder (R-234).
    pub fn breadcrumb(&self) -> Vec<BreadcrumbSegment> {
        if !matches!(self.folder.scheme, Scheme::Local) {
            return vec![BreadcrumbSegment {
                name: self.folder.to_string(),
                at: self.folder.clone(),
            }];
        }
        let mut path = PathBuf::from("/");
        let mut segments = vec![BreadcrumbSegment {
            name: "/".to_string(),
            at: Location::new_local("/"),
        }];
        for component in self.folder.path.components() {
            if let Component::Normal(name) = component {
                path.push(name);
                segments.push(BreadcrumbSegment {
                    name: name.to_string_lossy().into_owned(),
                    at: Location::new_local(&path),
                });
            }
        }
        segments
    }

    /// The focus ring order of the current mode (R-236, A-111).
    ///
    /// The order is Places, List, Path, Filter, Choices, SaveName, NewFolder,
    /// Cancel, Accept, and Overwrite when the overwrite row shows. A filter or
    /// choice stop stays out when the request has no filter or choice.
    pub fn focus_order(&self) -> Vec<PickerFocus> {
        let mut order = vec![PickerFocus::Places, PickerFocus::List, PickerFocus::Path];
        if !self.request.filters.is_empty() {
            order.push(PickerFocus::Filter);
        }
        if !self.choices.is_empty() {
            order.push(PickerFocus::Choices);
        }
        if matches!(self.request.mode, PickerMode::Save { .. }) {
            order.push(PickerFocus::SaveName);
        }
        if self.allows_new_folder() {
            order.push(PickerFocus::NewFolder);
        }
        order.push(PickerFocus::Cancel);
        order.push(PickerFocus::Accept);
        if self.overwrite.is_some() {
            order.push(PickerFocus::Overwrite);
        }
        order
    }

    /// The screen reader name of one focus stop.
    pub fn focus_stop_label(&self, focus: PickerFocus) -> String {
        if let Some(label) = static_focus_label(focus) {
            return label.to_string();
        }
        match focus {
            PickerFocus::Path => self.path_field_label(),
            PickerFocus::Filter => self.filter_control_label(),
            PickerFocus::SaveName => self.save_name_field_label(),
            PickerFocus::NewFolder => self.new_folder_control_label(),
            PickerFocus::Accept => self.accept_button_label(),
            PickerFocus::Overwrite => self
                .overwrite_row_label()
                .unwrap_or_else(|| REGION_OVERWRITE.to_string()),
            _ => String::new(),
        }
    }

    /// The focus order labels with `, focused` on the active stop.
    pub fn focus_stop_labels(&self) -> Vec<String> {
        self.focus_order()
            .into_iter()
            .map(|focus| {
                let mut label = self.focus_stop_label(focus);
                if focus == self.focus {
                    label.push_str(", focused");
                }
                label
            })
            .collect()
    }

    /// The screen reader name of the location field.
    pub fn path_field_label(&self) -> String {
        match &self.path_edit {
            Some(text) => format!("{REGION_PATH}, {text}"),
            None => format!("{REGION_PATH}, {}", self.folder),
        }
    }

    /// The screen reader name of the filter control.
    pub fn filter_control_label(&self) -> String {
        let name = match &self.filter {
            Some(filter) => filter.name.as_str(),
            None => "All files",
        };
        format!("{REGION_FILTER}, {name}")
    }

    /// The screen reader name of the save name field.
    pub fn save_name_field_label(&self) -> String {
        format!("{REGION_SAVE_NAME}, {}", self.save_name)
    }

    /// The screen reader name of the New Folder field or button.
    pub fn new_folder_control_label(&self) -> String {
        match &self.new_folder {
            Some(text) => format!("{REGION_NEW_FOLDER}, {text}"),
            None => REGION_NEW_FOLDER.to_string(),
        }
    }

    /// The screen reader name of the Accept button.
    pub fn accept_button_label(&self) -> String {
        let base = match &self.request.accept_label {
            Some(label) if !label.is_empty() => label.as_str(),
            _ => DEFAULT_ACCEPT_LABEL,
        };
        if self.accept_enabled() {
            base.to_string()
        } else {
            format!("{base}, {DISABLED_STATE}")
        }
    }

    /// The screen reader name of the overwrite row.
    pub fn overwrite_row_label(&self) -> Option<String> {
        self.overwrite.as_ref().map(|at| format!("Overwrite, {at}"))
    }

    /// The screen reader name of the error line.
    pub fn error_line_label(&self) -> Option<String> {
        self.error
            .as_ref()
            .map(|reason| format!("{REGION_ERROR}, {reason}"))
    }

    /// Rebuild the visible entries from the raw listing and the current
    /// hidden flag, filter, quick filter, and sort.
    pub(super) fn rebuild_entries(&mut self) {
        self.entries = build_entries(
            &self.raw_entries,
            &self.folder,
            self.hidden,
            self.filter.as_ref(),
            &self.quick_filter,
            self.sort_key,
            self.sort_reverse,
        );
        let visible: HashSet<Location> =
            self.entries.iter().map(|entry| entry.at.clone()).collect();
        self.marks.retain(|at| visible.contains(at));
        if self.entries.is_empty() {
            self.cursor = 0;
            self.anchor = None;
        } else {
            self.cursor = self.cursor.min(self.entries.len() - 1);
            self.anchor = self.anchor.map(|anchor| anchor.min(self.entries.len() - 1));
        }
    }
}

/// The screen reader name of the places region.
pub fn places_region_label() -> &'static str {
    REGION_PLACES
}

/// The screen reader name of one place row.
pub fn place_row_label(place: &Place, current: bool) -> String {
    row_label(&place.name, false, current)
}

/// The screen reader name of one list row (R-236).
///
/// The name holds the entry name, the kind, and the `, marked` and
/// `, current` state words in that order.
pub fn entry_row_label(entry: &PickerEntry, marked: bool, current: bool) -> String {
    let base = format!("{}, {}", entry.name_lossy(), entry.kind.label());
    row_label(&base, marked, current)
}

/// The screen reader name of one breadcrumb segment.
pub fn breadcrumb_label(segment: &BreadcrumbSegment) -> String {
    format!("Open {}", segment.name)
}

/// The screen reader name of one choice control.
pub fn choice_control_label(choice: &ChoiceState) -> String {
    format!("{}, {}", choice.label, choice.state_word())
}

/// The screen reader name of the Cancel button.
pub fn cancel_button_label() -> &'static str {
    "Cancel"
}

/// The screen reader name of the close action.
pub fn close_action_label() -> &'static str {
    "Close"
}

/// The screen reader name of the New Folder button.
pub fn new_folder_button_label() -> &'static str {
    "New folder"
}

/// The screen reader name of the error line retry action.
pub fn retry_label() -> &'static str {
    "Retry"
}

/// The screen reader state words that one row can hold.
pub fn row_state_words(marked: bool, current: bool) -> Vec<&'static str> {
    let mut words = Vec::new();
    if marked {
        words.push(ROW_MARKED);
    }
    if current {
        words.push(ROW_CURRENT);
    }
    words
}

/// The visible rows for one folder (R-11, R-234).
///
/// The filter hides non-matching files and keeps directories (R-235, A-114).
/// The quick filter matches a case-insensitive substring of every name. The
/// hidden flag hides dot names when false. The sort groups directories first
/// and compares names in natural order.
pub(super) fn build_entries(
    entries: &[Entry],
    folder: &Location,
    hidden: bool,
    filter: Option<&Filter>,
    quick_filter: &str,
    sort_key: PickerSortKey,
    sort_reverse: bool,
) -> Vec<PickerEntry> {
    let needle = quick_filter.to_lowercase();
    let mut selected: Vec<Entry> = entries
        .iter()
        .filter(|entry| hidden || !entry.hidden)
        .filter(|entry| {
            if entry.kind == Kind::Dir {
                return true;
            }
            filter.is_none_or(|filter| bower_core::filter_matches(filter, &entry.name))
        })
        .filter(|entry| {
            needle.is_empty()
                || entry
                    .name
                    .to_string_lossy()
                    .to_lowercase()
                    .contains(&needle)
        })
        .cloned()
        .collect();
    let key = match sort_key {
        PickerSortKey::Name => SortKey::Name,
        PickerSortKey::Size => SortKey::Size,
        PickerSortKey::Modified => SortKey::Mtime,
    };
    let options = SortOptions {
        dirs_first: true,
        natural: true,
        case_insensitive: false,
    };
    sort_entries_with(&mut selected, key, sort_reverse, options);
    selected
        .into_iter()
        .map(|entry| PickerEntry {
            at: folder.join(&entry.name),
            name: entry.name,
            kind: entry.kind,
            hidden: entry.hidden,
            link_to: entry.link_to,
            size: entry.size,
            modified: entry.modified,
        })
        .collect()
}

/// The filter that the picker starts with (R-238).
fn start_filter(request: &PickerRequest) -> Option<Filter> {
    request
        .current_filter
        .clone()
        .or_else(|| request.filters.first().cloned())
}

/// The start folder and save name of one request (R-238, A-113).
struct StartValues {
    folder: Location,
    save_name: String,
    error: Option<String>,
}

/// Choose the start folder and save name without a file system call.
fn start_values(request: &PickerRequest, home: &Location) -> StartValues {
    match &request.mode {
        PickerMode::Open { .. } | PickerMode::SaveFiles { .. } => {
            start_folder(request.current_folder.as_ref(), home)
        }
        PickerMode::Save {
            current_name,
            current_folder,
            current_file,
        } => save_start((current_name, current_folder, current_file), home),
    }
}

/// Start an Open or SaveFiles request from its current folder option.
fn start_folder(folder: Option<&Location>, home: &Location) -> StartValues {
    match folder {
        Some(folder) if valid_local_folder(folder) => StartValues {
            folder: folder.clone(),
            save_name: String::new(),
            error: None,
        },
        Some(_) => StartValues {
            folder: home.clone(),
            save_name: String::new(),
            error: Some("the current folder path is not absolute or not local".to_string()),
        },
        None => StartValues {
            folder: home.clone(),
            save_name: String::new(),
            error: None,
        },
    }
}

/// Start a Save request from its file, folder, and name options.
fn save_start(
    options: (&Option<String>, &Option<Location>, &Option<Location>),
    home: &Location,
) -> StartValues {
    let (current_name, current_folder, current_file) = options;
    if let Some(file) = current_file
        && let Some((folder, name)) = valid_current_file(file)
    {
        return StartValues {
            folder,
            save_name: name,
            error: None,
        };
    }
    let start = start_folder(current_folder.as_ref(), home);
    StartValues {
        folder: start.folder,
        save_name: current_name.clone().unwrap_or_default(),
        error: start.error,
    }
}

/// The parent folder and file name of a valid `current_file`.
fn valid_current_file(file: &Location) -> Option<(Location, String)> {
    let parent = file.parent()?;
    if !valid_local_folder(&parent) {
        return None;
    }
    let name = file.file_name()?;
    if !valid_file_name(name) {
        return None;
    }
    Some((parent, name.to_string_lossy().into_owned()))
}

/// True when one location is an absolute local folder path.
fn valid_local_folder(at: &Location) -> bool {
    matches!(at.scheme, Scheme::Local) && at.path.is_absolute()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    use bower_core::{Choice, ChoiceKind, FilterKind, FilterPattern, PickerMode};
    use bower_shared::{IconId, Kind, Location};

    use crate::picker::model::{DISABLED_STATE, REGION_LIST};
    use crate::picker::test_support::{FOCUS_ORDER, request};

    #[test]
    fn directories_sort_first_by_name_bytes() {
        let folder = Location::new_local("/work");
        let mut dir_b = Entry::file("b");
        dir_b.kind = Kind::Dir;
        let mut dir_a = Entry::file("A");
        dir_a.kind = Kind::Dir;
        let rows = build_entries(
            &[Entry::file("z.txt"), dir_b, Entry::file("a.txt"), dir_a],
            &folder,
            false,
            None,
            "",
            PickerSortKey::Name,
            false,
        );
        let names: Vec<String> = rows.iter().map(PickerEntry::display_name).collect();
        assert_eq!(names, ["A", "b", "a.txt", "z.txt"]);
        assert!(rows[0].is_dir());
        assert!(!rows[2].is_dir());
        assert_eq!(rows[0].at, folder.join("A"));
    }

    #[test]
    fn hidden_entries_stay_hidden_until_the_flag_is_set() {
        let folder = Location::new_local("/work");
        let raw = [Entry::file(".bashrc"), Entry::file("notes.txt")];
        let hidden_rows = build_entries(&raw, &folder, false, None, "", PickerSortKey::Name, false);
        assert_eq!(hidden_rows.len(), 1);
        assert_eq!(hidden_rows[0].display_name(), "notes.txt");
        let shown_rows = build_entries(&raw, &folder, true, None, "", PickerSortKey::Name, false);
        assert_eq!(shown_rows.len(), 2);
    }

    #[test]
    fn a_filter_hides_files_and_keeps_directories() {
        let folder = Location::new_local("/work");
        let mut dir = Entry::file("docs");
        dir.kind = Kind::Dir;
        let filter = Filter {
            name: "Text".to_string(),
            patterns: vec![FilterPattern {
                kind: FilterKind::Glob,
                pattern: "*.txt".to_string(),
            }],
        };
        let rows = build_entries(
            &[dir, Entry::file("notes.txt"), Entry::file("photo.png")],
            &folder,
            false,
            Some(&filter),
            "",
            PickerSortKey::Name,
            false,
        );
        let names: Vec<String> = rows.iter().map(PickerEntry::display_name).collect();
        assert_eq!(names, ["docs", "notes.txt"]);
    }

    #[test]
    fn entries_copy_size_and_modified_from_the_listing() {
        let folder = Location::new_local("/work");
        let modified = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let mut entry = Entry::file("data.bin");
        entry.size = 4096;
        entry.modified = Some(modified);
        let rows = build_entries(
            &[entry],
            &folder,
            false,
            None,
            "",
            PickerSortKey::Name,
            false,
        );
        assert_eq!(rows[0].size, 4096);
        assert_eq!(rows[0].modified, Some(modified));
    }

    #[test]
    fn quick_filter_matches_a_name_substring_without_case() {
        let folder = Location::new_local("/work");
        let mut docs = Entry::file("Docs");
        docs.kind = Kind::Dir;
        let raw = [docs, Entry::file("notes.txt"), Entry::file("photo.png")];
        let rows = build_entries(
            &raw,
            &folder,
            false,
            None,
            "TXT",
            PickerSortKey::Name,
            false,
        );
        let names: Vec<String> = rows.iter().map(PickerEntry::display_name).collect();
        assert_eq!(names, ["notes.txt"]);
        let dirs = build_entries(
            &raw,
            &folder,
            false,
            None,
            "doc",
            PickerSortKey::Name,
            false,
        );
        assert_eq!(dirs.len(), 1);
        assert_eq!(dirs[0].display_name(), "Docs");
    }

    #[test]
    fn sort_keys_order_rows_and_reverse_flips_the_order() {
        let folder = Location::new_local("/work");
        let mut dir = Entry::file("dir");
        dir.kind = Kind::Dir;
        let mut big = Entry::file("file10");
        big.size = 30;
        big.modified = Some(SystemTime::UNIX_EPOCH + Duration::from_secs(30));
        let mut small = Entry::file("file2");
        small.size = 10;
        small.modified = Some(SystemTime::UNIX_EPOCH + Duration::from_secs(10));
        let mut mid = Entry::file("file1");
        mid.size = 20;
        mid.modified = Some(SystemTime::UNIX_EPOCH + Duration::from_secs(20));
        let raw = [small.clone(), big.clone(), mid.clone(), dir];
        let names = |key, reverse| {
            build_entries(&raw, &folder, false, None, "", key, reverse)
                .iter()
                .map(PickerEntry::display_name)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            names(PickerSortKey::Name, false),
            ["dir", "file1", "file2", "file10"]
        );
        assert_eq!(
            names(PickerSortKey::Name, true),
            ["dir", "file10", "file2", "file1"]
        );
        assert_eq!(
            names(PickerSortKey::Size, false),
            ["dir", "file2", "file1", "file10"]
        );
        assert_eq!(
            names(PickerSortKey::Size, true),
            ["dir", "file10", "file1", "file2"]
        );
        assert_eq!(
            names(PickerSortKey::Modified, false),
            ["dir", "file2", "file1", "file10"]
        );
        assert_eq!(
            names(PickerSortKey::Modified, true),
            ["dir", "file10", "file1", "file2"]
        );
    }

    #[test]
    fn new_folder_follows_the_request_mode() {
        let home = Location::new_local("/home/ada");
        let open_file = PickerModel::new(
            request(PickerMode::Open {
                multiple: false,
                directory: false,
            }),
            Vec::new(),
            home.clone(),
        );
        assert!(!open_file.allows_new_folder());
        assert!(!open_file.focus_order().contains(&PickerFocus::NewFolder));
        let open_dir = PickerModel::new(
            request(PickerMode::Open {
                multiple: false,
                directory: true,
            }),
            Vec::new(),
            home.clone(),
        );
        assert!(open_dir.allows_new_folder());
        assert!(open_dir.focus_order().contains(&PickerFocus::NewFolder));
        let save = PickerModel::new(
            request(PickerMode::Save {
                current_name: None,
                current_folder: None,
                current_file: None,
            }),
            Vec::new(),
            home.clone(),
        );
        assert!(save.allows_new_folder());
        let save_files = PickerModel::new(
            request(PickerMode::SaveFiles { files: Vec::new() }),
            Vec::new(),
            home,
        );
        assert!(save_files.allows_new_folder());
    }

    #[test]
    fn current_file_sets_the_save_folder_and_name_first() {
        let home = Location::new_local("/home/ada");
        let request = request(PickerMode::Save {
            current_name: Some("other.txt".to_string()),
            current_folder: Some(Location::new_local("/tmp")),
            current_file: Some(Location::new_local("/work/existing.txt")),
        });
        let model = PickerModel::new(request, Vec::new(), home);
        assert_eq!(model.folder, Location::new_local("/work"));
        assert_eq!(model.save_name, "existing.txt");
        assert!(model.accept_enabled());
    }

    #[test]
    fn current_folder_and_current_name_set_the_save_start() {
        let home = Location::new_local("/home/ada");
        let request = request(PickerMode::Save {
            current_name: Some("draft.txt".to_string()),
            current_folder: Some(Location::new_local("/tmp")),
            current_file: None,
        });
        let model = PickerModel::new(request, Vec::new(), home);
        assert_eq!(model.folder, Location::new_local("/tmp"));
        assert_eq!(model.save_name, "draft.txt");
    }

    #[test]
    fn an_empty_save_name_keeps_accept_disabled() {
        let home = Location::new_local("/home/ada");
        let mut request = request(PickerMode::Save {
            current_name: Some(String::new()),
            current_folder: Some(Location::new_local("/tmp")),
            current_file: None,
        });
        request.accept_label = Some("Save".to_string());
        let model = PickerModel::new(request, Vec::new(), home);
        assert!(!model.accept_enabled());
        assert_eq!(
            model.accept_button_label(),
            format!("Save, {DISABLED_STATE}")
        );
    }

    #[test]
    fn a_relative_current_folder_starts_at_home_with_an_error() {
        let home = Location::new_local("/home/ada");
        let relative = Location::from_parts(Scheme::Local, PathBuf::from("work"));
        let request = request(PickerMode::Save {
            current_name: None,
            current_folder: Some(relative),
            current_file: None,
        });
        let model = PickerModel::new(request, Vec::new(), home.clone());
        assert_eq!(model.folder, home);
        assert!(model.error.is_some());
    }

    #[test]
    fn an_open_request_starts_at_its_current_folder() {
        let home = Location::new_local("/home/ada");
        let mut request = request(PickerMode::Open {
            multiple: false,
            directory: false,
        });
        request.current_folder = Some(Location::new_local("/work"));
        let model = PickerModel::new(request, Vec::new(), home);
        assert_eq!(model.folder, Location::new_local("/work"));
        assert!(model.error.is_none());
    }

    #[test]
    fn the_first_filter_applies_when_current_filter_is_absent() {
        let filter = Filter {
            name: "Text".to_string(),
            patterns: vec![FilterPattern {
                kind: FilterKind::Glob,
                pattern: "*.txt".to_string(),
            }],
        };
        let home = Location::new_local("/home/ada");
        let mut request = request(PickerMode::Open {
            multiple: false,
            directory: false,
        });
        request.filters = vec![filter.clone()];
        let model = PickerModel::new(request, Vec::new(), home);
        assert_eq!(model.filter, Some(filter));
        assert_eq!(model.filter_index(), Some(0));
    }

    #[test]
    fn a_choice_starts_from_core_defaults_and_keeps_order() {
        let home = Location::new_local("/home/ada");
        let mut request = request(PickerMode::Open {
            multiple: false,
            directory: false,
        });
        request.choices = vec![
            Choice {
                id: "one".to_string(),
                label: "One".to_string(),
                kind: ChoiceKind::Bool,
                initial: String::new(),
            },
            Choice {
                id: "two".to_string(),
                label: "Two".to_string(),
                kind: ChoiceKind::List(vec![
                    ("pdf".to_string(), "PDF".to_string()),
                    ("png".to_string(), "PNG".to_string()),
                ]),
                initial: String::new(),
            },
        ];
        let model = PickerModel::new(request, Vec::new(), home);
        assert_eq!(
            model.choice_values(),
            vec![
                ("one".to_string(), "false".to_string()),
                ("two".to_string(), "pdf".to_string())
            ]
        );
        assert_eq!(model.choices[0].state_word(), UNCHECKED_STATE);
        assert_eq!(model.choices[1].state_word(), "PDF");
    }

    #[test]
    fn row_labels_name_the_kind_and_the_state_words() {
        let entry = PickerEntry {
            at: Location::new_local("/work/notes.txt"),
            name: OsString::from("notes.txt"),
            kind: Kind::File,
            hidden: false,
            link_to: None,
            size: 0,
            modified: None,
        };
        assert_eq!(entry_row_label(&entry, false, false), "notes.txt, file");
        assert_eq!(
            entry_row_label(&entry, true, true),
            "notes.txt, file, marked, current"
        );
        assert_eq!(row_state_words(true, true), [ROW_MARKED, ROW_CURRENT]);
    }

    fn place_at(name: &str, path: &str) -> Place {
        Place {
            name: name.to_string(),
            icon: IconId::new("mount"),
            at: Location::new_local(path),
            kind: bower_core::PlaceKind::Fixed,
        }
    }

    #[test]
    fn update_places_keeps_the_selected_location_across_a_hotplug() {
        let home = Location::new_local("/home/ada");
        let mut model = PickerModel::new(
            request(PickerMode::Open {
                multiple: false,
                directory: false,
            }),
            vec![place_at("Home", "/home/ada"), place_at("Work", "/work")],
            home,
        );
        model.place_cursor = 1;
        model.update_places(vec![
            place_at("Home", "/home/ada"),
            place_at("USB", "/media/usb"),
            place_at("Work", "/work"),
        ]);
        assert_eq!(model.place_cursor, 2);
        assert_eq!(
            model.current_place().map(|place| place.name.as_str()),
            Some("Work")
        );
        model.update_places(vec![
            place_at("USB", "/media/usb"),
            place_at("Work", "/work"),
        ]);
        assert_eq!(model.place_cursor, 1);
        assert_eq!(
            model.current_place().map(|place| place.name.as_str()),
            Some("Work")
        );
    }

    #[test]
    fn update_places_clamps_when_the_selected_mount_disappears() {
        let home = Location::new_local("/home/ada");
        let mut model = PickerModel::new(
            request(PickerMode::Open {
                multiple: false,
                directory: false,
            }),
            vec![
                place_at("Home", "/home/ada"),
                place_at("USB", "/media/usb"),
                place_at("Work", "/work"),
            ],
            home,
        );
        model.place_cursor = 2;
        model.update_places(vec![
            place_at("Home", "/home/ada"),
            place_at("Work", "/work"),
        ]);
        assert_eq!(model.place_cursor, 1);
        assert_eq!(
            model.current_place().map(|place| place.name.as_str()),
            Some("Work")
        );
        model.update_places(Vec::new());
        assert_eq!(model.place_cursor, 0);
        assert!(model.current_place().is_none());
    }

    #[test]
    fn place_and_control_labels_hold_the_state_words() {
        let place = Place {
            name: "Home".to_string(),
            icon: IconId::new("home"),
            at: Location::new_local("/home/ada"),
            kind: bower_core::PlaceKind::Fixed,
        };
        assert_eq!(place_row_label(&place, true), "Home, current");
        assert_eq!(places_region_label(), "Places");
        let choice = ChoiceState {
            id: "bool".to_string(),
            label: "Show hidden".to_string(),
            kind: ChoiceKind::Bool,
            value: "true".to_string(),
        };
        assert_eq!(choice_control_label(&choice), "Show hidden, checked");
        let segment = BreadcrumbSegment {
            name: "work".to_string(),
            at: Location::new_local("/work"),
        };
        assert_eq!(breadcrumb_label(&segment), "Open work");
        assert_eq!(cancel_button_label(), "Cancel");
        assert_eq!(close_action_label(), "Close");
        assert_eq!(new_folder_button_label(), "New folder");
        assert_eq!(retry_label(), "Retry");
    }

    #[test]
    fn the_focus_stops_follow_the_design_order() {
        let home = Location::new_local("/home/ada");
        let mut request = request(PickerMode::Save {
            current_name: Some("a.txt".to_string()),
            current_folder: Some(Location::new_local("/tmp")),
            current_file: None,
        });
        request.filters = vec![Filter {
            name: "Text".to_string(),
            patterns: vec![FilterPattern {
                kind: FilterKind::Glob,
                pattern: "*.txt".to_string(),
            }],
        }];
        request.choices = vec![Choice {
            id: "check".to_string(),
            label: "Check".to_string(),
            kind: ChoiceKind::Bool,
            initial: String::new(),
        }];
        let mut model = PickerModel::new(request, Vec::new(), home);
        assert_eq!(model.focus_order(), FOCUS_ORDER);
        model.overwrite = Some(Location::new_local("/tmp/a.txt"));
        assert_eq!(model.focus_order().last(), Some(&PickerFocus::Overwrite));
        assert!(model.focus_stop_labels()[1].contains(REGION_LIST));
        assert!(model.focus_stop_labels()[1].ends_with(", focused"));
    }

    #[test]
    fn field_and_button_labels_name_their_region_and_value() {
        let home = Location::new_local("/home/ada");
        let mut request = request(PickerMode::Save {
            current_name: Some("draft.txt".to_string()),
            current_folder: Some(Location::new_local("/tmp")),
            current_file: None,
        });
        request.accept_label = Some("Save".to_string());
        request.filters = vec![Filter {
            name: "Text".to_string(),
            patterns: vec![FilterPattern {
                kind: FilterKind::Glob,
                pattern: "*.txt".to_string(),
            }],
        }];
        let mut model = PickerModel::new(request, Vec::new(), home);
        assert_eq!(model.path_field_label(), "Path, /tmp");
        model.path_edit = Some("~/docs".to_string());
        assert_eq!(model.path_field_label(), "Path, ~/docs");
        assert_eq!(model.filter_control_label(), "Filter, Text");
        assert_eq!(model.save_name_field_label(), "Save name, draft.txt");
        assert_eq!(model.new_folder_control_label(), "New folder");
        model.new_folder = Some("fresh".to_string());
        assert_eq!(model.new_folder_control_label(), "New folder, fresh");
        assert_eq!(model.accept_button_label(), "Save");
    }

    #[test]
    fn the_error_and_overwrite_labels_carry_their_reason() {
        let home = Location::new_local("/home/ada");
        let request = request(PickerMode::Open {
            multiple: false,
            directory: false,
        });
        let mut model = PickerModel::new(request, Vec::new(), home);
        model.error = Some("missing".to_string());
        model.overwrite = Some(Location::new_local("/tmp/a.txt"));
        assert_eq!(model.error_line_label(), Some("Error, missing".to_string()));
        assert_eq!(
            model.overwrite_row_label(),
            Some("Overwrite, /tmp/a.txt".to_string())
        );
    }
}
