//! The picker view (R-229, R-234 to R-236, N-48, C-44, C-46, AG-37, A-110,
//! D-230, D-232).
//!
//! The view draws one picker model with theme tokens and Fluent ids. Every
//! clickable row and control has an id, a hover state, and an accessible role,
//! name, and state. Every key and pointer path calls one `PickerAction`.
//! Storage work runs on one io worker thread through `execute_effect`.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};

use bower_config::Theme;
use bower_core::{Bundle, ChoiceKind, PickerMode, PickerOutcome, PickerRequest, Place, PlaceKind};
use bower_fs::Storage;
use bower_shared::Kind;

use crate::colour::token;
use crate::gpui_prelude::assets::IconName;
use crate::gpui_prelude::{
    AnyElement, App, ClickEvent, Context, Div, Entity, FocusHandle, Global, InteractiveElement,
    IntoElement, KeyBinding, KeyDownEvent, MouseButton, MouseDownEvent, ParentElement, Pixels,
    Render, Rgba, Role, ScrollDelta, ScrollEvent, Stateful, StatefulInteractiveElement, Styled,
    TestSupportExt, Toggled, Window, div, px, relative,
};

crate::gpui_prelude::actions!(picker_view, [PickerFocusNext, PickerFocusPrev]);

/// The key context of one picker window.
const PICKER_KEY_CONTEXT: &str = "Picker";

/// The marker that the picker Tab bindings are installed on the app.
struct PickerKeysInstalled;

impl Global for PickerKeysInstalled {}

/// Install the picker Tab bindings in the picker context one time.
///
/// The base window root binds Tab to focus traversal. A picker walks its own
/// focus ring, so it binds Tab to `PickerAction::FocusNext` and `FocusPrev`
/// in its own context (R-235, A-111).
pub fn install_key_bindings(cx: &mut App) {
    if cx.has_global::<PickerKeysInstalled>() {
        return;
    }
    cx.set_global(PickerKeysInstalled);
    cx.bind_keys([
        KeyBinding::new("tab", PickerFocusNext, Some(PICKER_KEY_CONTEXT)),
        KeyBinding::new("shift-tab", PickerFocusPrev, Some(PICKER_KEY_CONTEXT)),
    ]);
}
use crate::picker::actions::execute_effect;
use crate::picker::keys::{KeyChord, PickerTarget, PointerGesture, key_action, pointer_action};
use crate::picker::model::{
    BreadcrumbSegment, PickerAction, PickerEffect, PickerEntry, PickerFocus, PickerModel,
    PickerReply, REGION_CHOICES, REGION_ERROR, REGION_LIST, REGION_OVERWRITE, breadcrumb_label,
    cancel_button_label, choice_control_label, entry_row_label, new_folder_button_label,
    place_row_label, places_region_label,
};
use crate::picker::run::{PickerOutcomeMessage, PickerRunConfig};
use crate::surface::{self, ResolvedSurface};

/// The number of list rows that the view draws at one time (N-48).
const LIST_ROWS: usize = 20;

/// The number of place rows that the view draws at one time.
const PLACE_ROWS: usize = 10;

/// The zero minimum size that lets a flex row shrink below its content.
const ZERO_MIN: Pixels = px(0.0);

/// One surface under the pointer (R-236, C-46).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PickerHover {
    /// One place row.
    Place(usize),
    /// One breadcrumb segment.
    Breadcrumb(usize),
    /// The location entry.
    Path,
    /// One file or folder row.
    Row(usize),
    /// The empty area of the list.
    ListEmpty,
    /// The filter combo box.
    Filter,
    /// One option of the filter combo box.
    FilterOption(usize),
    /// One choice control.
    Choice(usize),
    /// One option of a choice combo box.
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
    Cancel,
    /// The Accept button.
    Accept,
    /// The overwrite confirmation row.
    Overwrite,
    /// The error line retry action.
    ErrorLine,
}

impl PickerHover {
    /// The focus stop that holds the hovered surface.
    fn focus_stop(&self) -> Option<PickerFocus> {
        match self {
            PickerHover::Place(_) => Some(PickerFocus::Places),
            PickerHover::Breadcrumb(_) | PickerHover::Path => Some(PickerFocus::Path),
            PickerHover::Row(_) | PickerHover::ListEmpty => Some(PickerFocus::List),
            PickerHover::Filter | PickerHover::FilterOption(_) => Some(PickerFocus::Filter),
            PickerHover::Choice(_) | PickerHover::ChoiceOption { .. } => Some(PickerFocus::Choices),
            PickerHover::SaveName => Some(PickerFocus::SaveName),
            PickerHover::NewFolderField | PickerHover::NewFolderButton => {
                Some(PickerFocus::NewFolder)
            }
            PickerHover::Cancel => Some(PickerFocus::Cancel),
            PickerHover::Accept => Some(PickerFocus::Accept),
            PickerHover::Overwrite => Some(PickerFocus::Overwrite),
            PickerHover::ErrorLine => None,
        }
    }
}

/// One storage worker and its reply channel (N-48, C-44).
struct PickerIo {
    jobs: mpsc::Sender<PickerEffect>,
    replies: Mutex<mpsc::Receiver<PickerReply>>,
}

impl PickerIo {
    /// Start one io worker for one picker window.
    fn start(storage: Arc<dyn Storage>) -> Self {
        let (job_tx, job_rx) = mpsc::channel::<PickerEffect>();
        let (reply_tx, reply_rx) = mpsc::channel::<PickerReply>();
        let _ = std::thread::Builder::new()
            .name("bower-picker-io".to_string())
            .spawn(move || {
                while let Ok(effect) = job_rx.recv() {
                    if let Some(reply) = execute_effect(storage.as_ref(), effect)
                        && reply_tx.send(reply).is_err()
                    {
                        break;
                    }
                }
            });
        Self {
            jobs: job_tx,
            replies: Mutex::new(reply_rx),
        }
    }

    /// Give one storage effect to the io worker.
    fn send(&self, effect: PickerEffect) -> bool {
        self.jobs.send(effect).is_ok()
    }

    /// Take every reply that arrived without a block.
    fn take_replies(&self) -> Vec<PickerReply> {
        let receiver = match self.replies.lock() {
            Ok(receiver) => receiver,
            Err(poisoned) => poisoned.into_inner(),
        };
        let mut replies = Vec::new();
        while let Ok(reply) = receiver.try_recv() {
            replies.push(reply);
        }
        replies
    }
}

/// The ten picker surfaces resolved one time per frame (D-254, D-255, A-131).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PickerSurfaces {
    pub(crate) window: ResolvedSurface,
    pub(crate) path: ResolvedSurface,
    pub(crate) places: ResolvedSurface,
    pub(crate) entries: ResolvedSurface,
    pub(crate) filter: ResolvedSurface,
    pub(crate) choices: ResolvedSurface,
    pub(crate) save: ResolvedSurface,
    pub(crate) new_folder: ResolvedSurface,
    pub(crate) dialog: ResolvedSurface,
    pub(crate) messages: ResolvedSurface,
    pub(crate) transparent: Rgba,
}

impl PickerSurfaces {
    /// Resolve each picker surface from the theme one time.
    fn resolve(theme: &Theme) -> Self {
        Self {
            window: surface::resolve(theme, "picker_window"),
            path: surface::resolve(theme, "picker_path"),
            places: surface::resolve(theme, "picker_places"),
            entries: surface::resolve(theme, "picker_entries"),
            filter: surface::resolve(theme, "picker_filter"),
            choices: surface::resolve(theme, "picker_choices"),
            save: surface::resolve(theme, "picker_save"),
            new_folder: surface::resolve(theme, "picker_new_folder"),
            dialog: surface::resolve(theme, "picker_dialog"),
            messages: surface::resolve(theme, "picker_messages"),
            transparent: token(theme, "palette", "transparent"),
        }
    }

    /// The surface style that owns one hovered element.
    fn for_hover(&self, surface: &PickerHover) -> &ResolvedSurface {
        match surface {
            PickerHover::Place(_) => &self.places,
            PickerHover::Breadcrumb(_) | PickerHover::Path => &self.path,
            PickerHover::Row(_) | PickerHover::ListEmpty => &self.entries,
            PickerHover::Filter | PickerHover::FilterOption(_) => &self.filter,
            PickerHover::Choice(_) | PickerHover::ChoiceOption { .. } => &self.choices,
            PickerHover::SaveName => &self.save,
            PickerHover::NewFolderField | PickerHover::NewFolderButton => &self.new_folder,
            PickerHover::Cancel | PickerHover::Accept => &self.dialog,
            PickerHover::Overwrite | PickerHover::ErrorLine => &self.messages,
        }
    }
}

/// One interactive control with its click target and hover state.
struct PickerControl {
    target: PickerTarget,
    surface: PickerHover,
    fill: Option<Rgba>,
}

/// The inputs of one new picker view.
pub struct PickerViewInit {
    /// The request id that the outcome names.
    pub id: String,
    /// The decoded picker request.
    pub request: PickerRequest,
    /// The shared storage and display settings.
    pub config: PickerRunConfig,
    /// The outcome channel of the portal boot.
    pub outcomes: mpsc::Sender<PickerOutcomeMessage>,
    /// The one-outcome guard of the request.
    pub delivered: Arc<AtomicBool>,
}

/// The view of one picker request (R-229, R-234 to R-236).
pub struct PickerView {
    /// The request id that the outcome names.
    pub id: String,
    /// The picker model.
    pub model: PickerModel,
    /// The theme of the window.
    pub theme: Theme,
    /// The resolved picker surfaces of the last frame.
    surfaces: PickerSurfaces,
    /// The surface under the pointer.
    pub hover: Option<PickerHover>,
    /// True while the filter list is open.
    pub filter_open: bool,
    /// The open choice combo box, if any.
    pub choice_open: Option<usize>,
    /// The first drawn place row.
    pub places_first: usize,
    /// The text field that holds the selected text, if any.
    pub select_all: Option<PickerFocus>,
    delivered: Arc<AtomicBool>,
    outcomes: mpsc::Sender<PickerOutcomeMessage>,
    io: PickerIo,
    bundle: Bundle,
    root_focus: Option<FocusHandle>,
    walk_scheduled: bool,
    last_place_cursor: usize,
}

impl PickerView {
    /// Build one picker view and start its first directory read.
    pub fn new(init: PickerViewInit) -> Self {
        let PickerViewInit {
            id,
            request,
            config,
            outcomes,
            delivered,
        } = init;
        let model = PickerModel::new(request, config.places, config.home);
        let surfaces = PickerSurfaces::resolve(&config.theme);
        let mut view = Self {
            id,
            model,
            theme: config.theme,
            surfaces,
            hover: None,
            filter_open: false,
            choice_open: None,
            places_first: 0,
            select_all: None,
            delivered,
            outcomes,
            io: PickerIo::start(config.storage),
            bundle: Bundle::load(),
            root_focus: None,
            walk_scheduled: false,
            last_place_cursor: 0,
        };
        let effects = view.model.start();
        view.dispatch_effects(effects);
        view
    }

    /// The window title of the request.
    pub fn window_title(&self) -> String {
        if self.model.request.title.is_empty() {
            self.bundle.message("picker-title")
        } else {
            self.model.request.title.clone()
        }
    }

    /// True after the view sent the one terminal outcome.
    pub fn outcome_sent(&self) -> bool {
        self.delivered.load(Ordering::SeqCst)
    }

    /// Apply one picker action and answer true when the model closed.
    ///
    /// A late action after close drops (R-228, AG-36).
    pub fn apply_action(&mut self, action: PickerAction) -> bool {
        if self.model.is_closed() {
            return true;
        }
        let effects = self.model.apply(action);
        self.dispatch_effects(effects);
        self.model.is_closed()
    }

    /// Poll the io worker replies and apply them.
    ///
    /// The answer is true when at least one reply arrived.
    pub fn tick_io(&mut self) -> bool {
        if self.model.is_closed() {
            return false;
        }
        let replies = self.io.take_replies();
        if replies.is_empty() {
            return false;
        }
        for reply in replies {
            let effects = self.model.apply_reply(reply);
            self.dispatch_effects(effects);
            if self.model.is_closed() {
                break;
            }
        }
        true
    }

    /// Resolve all ten picker surfaces again after a theme change.
    pub(crate) fn refresh_surfaces(&mut self) {
        self.surfaces = PickerSurfaces::resolve(&self.theme);
    }

    /// The resolved picker surfaces of the last frame.
    #[cfg(test)]
    pub(crate) fn surfaces(&self) -> &PickerSurfaces {
        &self.surfaces
    }

    /// The hover tint of one surface, or `None`.
    pub fn hover_fill(&self, surface: &PickerHover) -> Option<Rgba> {
        (self.hover.as_ref() == Some(surface)).then(|| self.surfaces.for_hover(surface).hover_bg)
    }

    /// The background of one list row: cursor, hover, marked, or none.
    pub fn row_fill(&self, index: usize, marked: bool) -> Option<Rgba> {
        let style = &self.surfaces.entries;
        if self.model.cursor == index {
            Some(style.active_bg)
        } else if self.hover == Some(PickerHover::Row(index)) {
            Some(style.hover_bg)
        } else if marked {
            Some(style.marked_bg)
        } else {
            None
        }
    }

    /// The background of one place row: cursor, hover, or none.
    pub fn place_fill(&self, index: usize) -> Option<Rgba> {
        let style = &self.surfaces.places;
        if self.model.place_cursor == index {
            Some(style.active_bg)
        } else if self.hover == Some(PickerHover::Place(index)) {
            Some(style.hover_bg)
        } else {
            None
        }
    }

    /// The left bar colour of one entry row.
    pub fn marker_fill(&self, active: bool) -> Rgba {
        self.marker_fill_for(&self.surfaces.entries, active)
    }

    /// The left bar colour of one row for its own surface.
    fn marker_fill_for(&self, style: &ResolvedSurface, active: bool) -> Rgba {
        if active {
            style.border.focus_color
        } else {
            self.surfaces.transparent
        }
    }

    /// Set the hovered surface and the matching model focus stop.
    pub fn set_hover(&mut self, surface: Option<PickerHover>) {
        if self.hover == surface {
            return;
        }
        self.model.hover = surface.as_ref().and_then(PickerHover::focus_stop);
        self.hover = surface;
    }

    /// Replace the place rows and keep the places view valid.
    ///
    /// The call delegates the cursor update to the model. The call then
    /// clamps the first drawn place row and clears an out of bounds place
    /// hover.
    pub fn update_places(&mut self, places: Vec<Place>) {
        self.model.update_places(places);
        let total = self.model.places.len();
        self.places_first = self.places_first.min(total.saturating_sub(PLACE_ROWS));
        if let Some(PickerHover::Place(index)) = self.hover.as_ref()
            && *index >= total
        {
            self.set_hover(None);
        }
    }

    /// Apply one hover enter or leave event.
    fn hovered(&mut self, surface: PickerHover, hovered: bool) {
        if hovered {
            self.set_hover(Some(surface));
        } else if self.hover.as_ref() == Some(&surface) {
            self.set_hover(None);
        }
    }

    /// Send each effect to the io worker or send the terminal outcome.
    fn dispatch_effects(&mut self, effects: Vec<PickerEffect>) {
        for effect in effects {
            match effect {
                PickerEffect::Outcome(outcome) => self.emit_outcome(outcome),
                other => {
                    if self.model.is_closed() {
                        continue;
                    }
                    let _ = self.io.send(other);
                }
            }
        }
    }

    /// Send one outcome one time for this request (R-228, AG-36).
    fn emit_outcome(&mut self, outcome: PickerOutcome) {
        if self.delivered.swap(true, Ordering::SeqCst) {
            return;
        }
        let _ = self.outcomes.send(PickerOutcomeMessage {
            id: self.id.clone(),
            outcome,
        });
    }

    /// Apply one action from an event listener and close the window on exit.
    fn perform(&mut self, action: PickerAction, window: &mut Window, cx: &mut Context<Self>) {
        if self.apply_action(action) {
            window.remove_window();
        }
        cx.notify();
    }

    /// Map one pointer gesture with `pointer_action` and update view state.
    fn pointer(
        &mut self,
        target: PickerTarget,
        gesture: PointerGesture,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let action = pointer_action(&self.model, &target, &gesture);
        self.pointer_view_state(&target, &gesture);
        if let Some(action) = action {
            self.perform(action, window, cx);
        } else {
            cx.notify();
        }
    }

    /// Update popups and text selection after one pointer gesture.
    fn pointer_view_state(&mut self, target: &PickerTarget, gesture: &PointerGesture) {
        match (target, gesture) {
            (PickerTarget::Filter, PointerGesture::Left { .. }) => {
                self.filter_open = !self.filter_open;
                self.choice_open = None;
                self.select_all = None;
            }
            (PickerTarget::Choice { index }, PointerGesture::Left { .. }) => {
                let list_choice = self
                    .model
                    .choices
                    .get(*index)
                    .is_some_and(|choice| matches!(choice.kind, ChoiceKind::List(_)));
                if list_choice {
                    self.choice_open = if self.choice_open == Some(*index) {
                        None
                    } else {
                        Some(*index)
                    };
                } else {
                    self.choice_open = None;
                }
                self.filter_open = false;
                self.select_all = None;
            }
            (PickerTarget::LocationEntry, PointerGesture::Left { .. } | PointerGesture::Double) => {
                if self.model.path_edit.is_none() {
                    self.model.path_edit = Some(self.model.folder.to_string());
                }
                self.select_all =
                    matches!(gesture, PointerGesture::Double).then_some(PickerFocus::Path);
            }
            (PickerTarget::SaveName, PointerGesture::Double) => {
                self.select_all = Some(PickerFocus::SaveName);
            }
            (PickerTarget::ChoiceOption { .. }, PointerGesture::Left { .. }) => {
                self.choice_open = None;
                self.filter_open = false;
                self.select_all = None;
            }
            (_, PointerGesture::Left { .. } | PointerGesture::Double) => {
                self.filter_open = false;
                self.choice_open = None;
                self.select_all = None;
            }
            _ => {}
        }
    }

    /// Apply one key press through `key_action` or the focused text field.
    fn handle_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (key, shift) = key_of_event(event);
        let ctrl = event.keystroke.modifiers.control;
        let alt = event.keystroke.modifiers.alt;
        if self.edit_text(&key, event, ctrl, alt, window, cx) {
            cx.stop_propagation();
            return;
        }
        if let Some(action) = key_action(
            &self.model,
            KeyChord {
                key: &key,
                ctrl,
                shift,
                alt,
            },
        ) {
            self.perform(action, window, cx);
            cx.stop_propagation();
        }
    }

    /// The focused text field, if any.
    fn text_focus(&self) -> Option<PickerFocus> {
        match self.model.focus {
            PickerFocus::Path if self.model.path_edit.is_some() => Some(PickerFocus::Path),
            PickerFocus::SaveName if matches!(self.model.request.mode, PickerMode::Save { .. }) => {
                Some(PickerFocus::SaveName)
            }
            PickerFocus::NewFolder if self.model.new_folder.is_some() => {
                Some(PickerFocus::NewFolder)
            }
            _ => None,
        }
    }

    /// Edit the focused text field for one typed character or Backspace.
    fn edit_text(
        &mut self,
        key: &str,
        event: &KeyDownEvent,
        ctrl: bool,
        alt: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if ctrl || alt {
            return false;
        }
        let Some(focus) = self.text_focus() else {
            return false;
        };
        let typed = typed_char(key, event);
        let replace = self.select_all == Some(focus);
        match key {
            "Backspace" => {
                let text = self.field_text(focus);
                let mut chars: Vec<char> = text.chars().collect();
                if replace {
                    chars.clear();
                } else {
                    chars.pop();
                }
                self.set_field_text(focus, chars.into_iter().collect(), window, cx);
                self.select_all = None;
                true
            }
            "Space" | " " => {
                self.insert_field_text(focus, ' ', replace, window, cx);
                true
            }
            _ => match typed {
                Some(text) => {
                    self.insert_field_text(
                        focus,
                        text.chars().next().unwrap_or('\0'),
                        replace,
                        window,
                        cx,
                    );
                    true
                }
                None => false,
            },
        }
    }

    /// The text of one field.
    fn field_text(&self, focus: PickerFocus) -> String {
        match focus {
            PickerFocus::Path => self.model.path_edit.clone().unwrap_or_default(),
            PickerFocus::SaveName => self.model.save_name.clone(),
            PickerFocus::NewFolder => self.model.new_folder.clone().unwrap_or_default(),
            _ => String::new(),
        }
    }

    /// Append one character to one field, replacing the text when selected.
    fn insert_field_text(
        &mut self,
        focus: PickerFocus,
        character: char,
        replace: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut text = if replace {
            String::new()
        } else {
            self.field_text(focus)
        };
        text.push(character);
        self.set_field_text(focus, text, window, cx);
        self.select_all = None;
    }

    /// Write one field text through its action or model field.
    fn set_field_text(
        &mut self,
        focus: PickerFocus,
        text: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match focus {
            PickerFocus::SaveName => {
                self.perform(PickerAction::SaveName(text), window, cx);
            }
            PickerFocus::Path => {
                self.model.path_edit = Some(text);
                self.model.error = None;
                cx.notify();
            }
            PickerFocus::NewFolder => {
                self.model.new_folder = Some(text);
                self.model.error = None;
                cx.notify();
            }
            _ => {}
        }
    }

    /// Scroll the places column by one wheel delta.
    fn scroll_places(&mut self, steps: i32) {
        let max = self.model.places.len().saturating_sub(PLACE_ROWS);
        let next = if steps >= 0 {
            self.places_first.saturating_add(steps as usize)
        } else {
            self.places_first
                .saturating_sub(steps.unsigned_abs() as usize)
        };
        self.places_first = next.min(max);
    }

    /// The first place row that the view draws.
    fn place_first(&mut self) -> usize {
        let total = self.model.places.len();
        if total <= PLACE_ROWS {
            self.places_first = 0;
            self.last_place_cursor = self.model.place_cursor;
            return 0;
        }
        let max = total - PLACE_ROWS;
        if self.model.place_cursor != self.last_place_cursor {
            if self.model.place_cursor < self.places_first {
                self.places_first = self.model.place_cursor;
            } else if self.model.place_cursor >= self.places_first + PLACE_ROWS {
                self.places_first = self.model.place_cursor + 1 - PLACE_ROWS;
            }
            self.last_place_cursor = self.model.place_cursor;
        }
        self.places_first = self.places_first.min(max);
        self.places_first
    }

    /// The visible list row range.
    fn entry_window(&self) -> std::ops::Range<usize> {
        let total = self.model.entries.len();
        if total == 0 {
            return 0..0;
        }
        let cursor = self.model.cursor.min(total - 1);
        let start = if cursor >= LIST_ROWS {
            cursor + 1 - LIST_ROWS
        } else {
            0
        };
        start..(start + LIST_ROWS).min(total)
    }

    /// The border colour of one focus stop for its surface.
    fn focus_border(&self, style: &ResolvedSurface, focus: PickerFocus) -> Rgba {
        if self.model.focus == focus {
            style.border.focus_color
        } else {
            style.border.color
        }
    }

    /// The icon colour of one icon class for its surface.
    fn icon_colour(&self, style: &ResolvedSurface, class: &str) -> Rgba {
        style
            .icon
            .get(class)
            .copied()
            .unwrap_or_else(|| token(&self.theme, "icon", class))
    }

    /// The visible accept button label.
    fn accept_text(&self) -> String {
        match &self.model.request.accept_label {
            Some(label) if !label.is_empty() => label.clone(),
            _ => self.bundle.message("picker-accept"),
        }
    }

    /// Attach the list wheel path that moves the cursor.
    fn attach_list_wheel(&self, element: Stateful<Div>, cx: &mut Context<Self>) -> Stateful<Div> {
        let context: &Context<Self> = cx;
        element.on_scroll(context.listener(|view, event: &ScrollEvent, window, cx| {
            cx.stop_propagation();
            let steps = wheel_rows(event.delta);
            if steps != 0 {
                view.pointer(
                    PickerTarget::Row {
                        index: view.model.cursor,
                    },
                    PointerGesture::Wheel(steps),
                    window,
                    cx,
                );
            }
        }))
    }

    /// Build the interaction data of one control.
    fn control(&self, target: PickerTarget, surface: PickerHover) -> PickerControl {
        let fill = self.hover_fill(&surface);
        PickerControl {
            target,
            surface,
            fill,
        }
    }

    /// Draw the breadcrumb path bar and the editable location entry.
    fn path_row(&self, cx: &mut Context<Self>) -> AnyElement {
        let segments = self.model.breadcrumb();
        let style = &self.surfaces.path;
        let mut bar = with_shadow(
            with_font(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(style.shape.gap)
                    .px(style.shape.padding_x)
                    .py(style.shape.padding_y)
                    .border_b(style.border.width)
                    .border_color(style.border.color)
                    .text_color(style.fg)
                    .opacity(style.opacity),
                style,
            ),
            style,
        );
        for (index, segment) in segments.iter().enumerate() {
            bar = bar.child(self.breadcrumb_control((index, segment), cx));
        }
        bar.child(self.path_field(cx)).into_any_element()
    }

    /// Draw one breadcrumb segment (R-234).
    fn breadcrumb_control(
        &self,
        step: (usize, &BreadcrumbSegment),
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (index, segment) = step;
        let target = PickerTarget::Breadcrumb {
            at: segment.at.clone(),
        };
        let surface = PickerHover::Breadcrumb(index);
        let style = &self.surfaces.path;
        let control = div()
            .px(style.shape.control_padding_x)
            .py(style.shape.control_padding_y)
            .child(segment.name.clone())
            .id(("picker-breadcrumb", index))
            .role(Role::Link)
            .aria_label(breadcrumb_label(segment));
        let control = wire_control(control, self.control(target, surface), cx);
        control.test_support().into_any_element()
    }

    /// Draw the location entry field (R-234, R-235).
    fn path_field(&self, cx: &mut Context<Self>) -> AnyElement {
        let text = match &self.model.path_edit {
            Some(text) => text.clone(),
            None => self.model.folder.to_string(),
        };
        let style = &self.surfaces.path;
        let mut field = with_font(
            div()
                .flex()
                .flex_row()
                .items_center()
                .flex_1()
                .min_h(style.shape.min_height)
                .px(style.shape.control_padding_x)
                .py(style.shape.control_padding_y)
                .bg(style.bg)
                .border(style.border.width)
                .rounded(style.radius)
                .border_color(self.focus_border(style, PickerFocus::Path))
                .text_color(style.fg)
                .opacity(style.opacity)
                .child(text.clone()),
            style,
        );
        if self.text_focus() == Some(PickerFocus::Path) {
            field = field.child(caret_mark(style));
        }
        let field = field
            .id("picker-path")
            .role(Role::TextInput)
            .aria_label(self.model.path_field_label())
            .aria_value(text);
        let field = wire_control(
            field,
            self.control(PickerTarget::LocationEntry, PickerHover::Path),
            cx,
        );
        field.test_support().into_any_element()
    }

    /// Draw the error line when the model holds an error (R-234, D-236).
    fn error_row(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(reason) = self.model.error.as_ref() else {
            return div().into_any_element();
        };
        let label = self
            .model
            .error_line_label()
            .unwrap_or_else(|| REGION_ERROR.to_string());
        let text = format!("{}: {}", self.bundle.message("picker-error"), reason);
        let style = &self.surfaces.messages;
        let row = with_shadow(
            with_font(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(style.shape.gap)
                    .px(style.shape.padding_x)
                    .py(style.shape.padding_y)
                    .bg(style.bg)
                    .border_b(style.border.width)
                    .border_color(style.border.color)
                    .rounded(style.radius)
                    .text_color(style.fg)
                    .opacity(style.opacity)
                    .child(text)
                    .child(self.bundle.message("picker-retry")),
                style,
            ),
            style,
        );
        let row = row.id("picker-error").role(Role::Button).aria_label(label);
        let row = wire_control(
            row,
            self.control(PickerTarget::ErrorLine, PickerHover::ErrorLine),
            cx,
        );
        row.test_support().into_any_element()
    }

    /// Draw the overwrite confirmation row when the save target exists.
    fn overwrite_row(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(at) = self.model.overwrite.as_ref() else {
            return div().into_any_element();
        };
        let label = self
            .model
            .overwrite_row_label()
            .unwrap_or_else(|| REGION_OVERWRITE.to_string());
        let text = format!("{} {}", self.bundle.message("picker-overwrite"), at);
        let style = &self.surfaces.messages;
        let row = with_shadow(
            with_font(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(style.shape.gap)
                    .px(style.shape.item_padding_x)
                    .py(style.shape.item_padding_y)
                    .bg(style.bg)
                    .border(style.border.width)
                    .rounded(style.radius)
                    .border_color(self.focus_border(style, PickerFocus::Overwrite))
                    .text_color(style.fg)
                    .opacity(style.opacity)
                    .child(text),
                style,
            ),
            style,
        );
        let row = row
            .id("picker-overwrite")
            .role(Role::Button)
            .aria_label(label);
        let row = wire_control(
            row,
            self.control(PickerTarget::OverwriteRow, PickerHover::Overwrite),
            cx,
        );
        row.test_support().into_any_element()
    }

    /// The section headings for folder favorites and file favorites.
    fn place_headings(&self) -> Vec<(usize, String)> {
        let mut headings = Vec::new();
        if let Some(index) = self
            .model
            .places
            .iter()
            .position(|place| place.kind == PlaceKind::Favorite)
        {
            headings.push((index, self.bundle.message("picker-favorites")));
        }
        if let Some(index) = self
            .model
            .places
            .iter()
            .position(|place| place.kind == PlaceKind::FavoriteFile)
        {
            headings.push((index, self.bundle.message("picker-favorite-files")));
        }
        headings
    }

    /// Draw the places column (R-234, R-239).
    fn places_column(&self, first: usize, cx: &mut Context<Self>) -> AnyElement {
        let style = &self.surfaces.places;
        let mut column = with_shadow(
            with_font(
                div()
                    .flex()
                    .flex_col()
                    .gap(style.shape.gap)
                    .w(relative(style.shape.width_share))
                    .h_full()
                    .min_w(style.shape.min_width)
                    .px(style.shape.padding_x)
                    .py(style.shape.padding_y)
                    .bg(style.bg)
                    .text_color(style.fg)
                    .opacity(style.opacity),
                style,
            ),
            style,
        );
        let headings = self.place_headings();
        let end = (first + PLACE_ROWS).min(self.model.places.len());
        for index in first..end {
            if let Some((_, label)) = headings.iter().find(|(at, _)| *at == index) {
                column = column.child(
                    with_font(
                        div()
                            .mt(style.heading.margin_top)
                            .pt(style.heading.padding_top)
                            .border_t(style.heading.border_width)
                            .border_color(style.heading.border_color)
                            .text_color(style.heading.color)
                            .truncate()
                            .child(label.clone()),
                        style,
                    )
                    .text_size(px(style.heading.size))
                    .id(("picker-place-heading", index))
                    .role(Role::Label)
                    .aria_label(label.clone())
                    .test_support(),
                );
            }
            column = column.child(self.place_row(index, cx));
        }
        let context: &Context<Self> = cx;
        let column =
            column.on_scroll(context.listener(|view, event: &ScrollEvent, _window, cx| {
                cx.stop_propagation();
                let steps = wheel_rows(event.delta);
                if steps != 0 {
                    view.scroll_places(steps);
                    cx.notify();
                }
            }));
        let column = column
            .id("picker-places")
            .role(Role::List)
            .aria_label(places_region_label());
        column.test_support().into_any_element()
    }

    /// Draw one place row (R-234, R-239).
    fn place_row(&self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let Some(place) = self.model.places.get(index) else {
            return div().into_any_element();
        };
        let current = self.model.place_cursor == index;
        let active = current && self.model.focus == PickerFocus::Places;
        let target = PickerTarget::Place { index };
        let surface = PickerHover::Place(index);
        let icon = if place.kind == PlaceKind::FavoriteFile {
            let name = place
                .at
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| place.name.clone());
            crate::icons::file_name_icon(&name)
        } else {
            crate::icons::place_icon(&place.icon)
        };
        let style = &self.surfaces.places;
        let mut row = with_font(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(style.shape.item_gap)
                .w_full()
                .min_w(ZERO_MIN)
                .overflow_hidden()
                .px(style.shape.item_padding_x)
                .py(style.shape.item_padding_y)
                .text_color(style.fg)
                .border_l(style.border.focus_width)
                .rounded(style.radius)
                .border_color(self.marker_fill_for(style, active))
                .child(
                    div()
                        .flex_shrink_0()
                        .w(style.shape.icon_width)
                        .text_color(self.icon_colour(style, &place.icon.to_string()))
                        .child(icon),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(ZERO_MIN)
                        .truncate()
                        .child(place.name.clone()),
                ),
            style,
        );
        if let Some(fill) = self.place_fill(index) {
            row = row.bg(fill);
        }
        let row = row
            .id(("picker-place", index))
            .role(Role::ListItem)
            .aria_label(place_row_label(place, current))
            .aria_selected(current);
        let row = wire_control(row, self.control(target, surface), cx);
        row.test_support().into_any_element()
    }

    /// Draw the filter combo box and its open option list (R-235).
    fn filter_section(&self, cx: &mut Context<Self>) -> AnyElement {
        if self.model.request.filters.is_empty() {
            return div().into_any_element();
        }
        let name = match &self.model.filter {
            Some(filter) => filter.name.clone(),
            None => self.bundle.message("picker-all-files"),
        };
        let style = &self.surfaces.filter;
        let combo = with_shadow(
            with_font(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(style.shape.gap)
                    .px(style.shape.padding_x)
                    .py(style.shape.padding_y)
                    .bg(style.bg)
                    .border(style.border.width)
                    .rounded(style.radius)
                    .border_color(self.focus_border(style, PickerFocus::Filter))
                    .text_color(style.fg)
                    .opacity(style.opacity)
                    .child(div().child(self.bundle.message("picker-filter")))
                    .child(name),
                style,
            ),
            style,
        );
        let combo = combo
            .id("picker-filter")
            .role(Role::ComboBox)
            .aria_label(self.model.filter_control_label())
            .aria_expanded(self.filter_open);
        let combo = wire_control(
            combo,
            self.control(PickerTarget::Filter, PickerHover::Filter),
            cx,
        );
        let mut section = with_font(div().flex().flex_col().gap(style.shape.item_gap), style);
        section = section.child(combo.test_support());
        if self.filter_open {
            section = section.child(self.filter_options(cx));
        }
        section.into_any_element()
    }

    /// Draw the open filter option list.
    fn filter_options(&self, cx: &mut Context<Self>) -> AnyElement {
        let style = &self.surfaces.filter;
        let mut column = with_font(
            div()
                .flex()
                .flex_col()
                .gap(style.shape.option_gap)
                .bg(style.bg)
                .text_color(style.fg)
                .opacity(style.opacity),
            style,
        );
        for (index, filter) in self.model.request.filters.iter().enumerate() {
            let selected = self.model.filter_index() == Some(index);
            let surface = PickerHover::FilterOption(index);
            let mut option = with_font(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(style.shape.item_gap)
                    .px(style.shape.option_padding_x)
                    .py(style.shape.option_padding_y)
                    .rounded(style.radius)
                    .child(filter.name.clone()),
                style,
            );
            if let Some(fill) = self.hover_fill(&surface) {
                option = option.bg(fill);
            }
            let option = option
                .id(("picker-filter-option", index))
                .role(Role::ListBoxOption)
                .aria_label(filter.name.clone())
                .aria_selected(selected);
            let option = attach_hover(option, surface, cx);
            let context: &Context<Self> = cx;
            let option = option
                .on_click(context.listener(move |view, _: &ClickEvent, window, cx| {
                    cx.stop_propagation();
                    view.filter_open = false;
                    view.perform(PickerAction::SetFilter(index), window, cx);
                }))
                .on_mouse_down(
                    MouseButton::Right,
                    context.listener(move |view, _: &MouseDownEvent, window, cx| {
                        cx.stop_propagation();
                        view.pointer(PickerTarget::Filter, PointerGesture::Right, window, cx);
                    }),
                )
                .test_support();
            column = column.child(option);
        }
        column.into_any_element()
    }

    /// Draw the file and folder list (R-234, R-235).
    fn list_section(&self, cx: &mut Context<Self>) -> AnyElement {
        let style = &self.surfaces.entries;
        let mut list = with_shadow(
            with_font(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h(ZERO_MIN)
                    .bg(style.bg)
                    .text_color(style.fg)
                    .opacity(style.opacity),
                style,
            ),
            style,
        );
        let range = self.entry_window();
        for index in range {
            list = list.child(self.entry_row(index, cx));
        }
        let empty = self.list_empty(cx);
        list = list.child(empty);
        let list = list
            .id("picker-list")
            .role(Role::List)
            .aria_label(REGION_LIST);
        self.attach_list_wheel(list, cx)
            .test_support()
            .into_any_element()
    }

    /// Draw one file or folder row.
    fn entry_row(&self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let Some(entry) = self.model.entries.get(index) else {
            return div().into_any_element();
        };
        let marked = self.model.marks.contains(&entry.at);
        let current = self.model.cursor == index;
        let active = current && self.model.focus == PickerFocus::List;
        let style = &self.surfaces.entries;
        let name_colour = if entry.hidden {
            style.hidden_fg
        } else {
            style.fg
        };
        let icon_colour = self.icon_colour(style, entry_icon_token(entry));
        let target = PickerTarget::Row { index };
        let surface = PickerHover::Row(index);
        let mut row = with_font(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(style.shape.item_gap)
                .w_full()
                .h(style.shape.row_height)
                .px(style.shape.item_padding_x)
                .py(style.shape.item_padding_y)
                .text_color(name_colour)
                .border_l(style.border.focus_width)
                .rounded(style.radius)
                .border_color(self.marker_fill_for(style, active))
                .child(
                    div()
                        .flex_shrink_0()
                        .w(style.shape.icon_width)
                        .text_color(icon_colour)
                        .child(entry_icon(entry)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(ZERO_MIN)
                        .overflow_hidden()
                        .child(entry.display_name()),
                ),
            style,
        );
        if let Some(fill) = self.row_fill(index, marked) {
            row = row.bg(fill);
        }
        let row = row
            .id(("picker-row", index))
            .role(Role::ListItem)
            .aria_label(entry_row_label(entry, marked, current))
            .aria_selected(marked)
            .aria_position_in_set(index + 1)
            .aria_size_of_set(self.model.entries.len());
        let row = wire_control(row, self.control(target, surface), cx);
        let row = self.attach_list_wheel(row, cx);
        row.test_support().into_any_element()
    }

    /// Draw the empty list area (R-235, C-46).
    fn list_empty(&self, cx: &mut Context<Self>) -> AnyElement {
        let message = if self.model.entries.is_empty() {
            self.bundle.message("picker-empty")
        } else {
            String::new()
        };
        let style = &self.surfaces.entries;
        let mut empty = with_font(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_h(style.shape.min_height)
                .px(style.shape.padding_x)
                .py(style.shape.padding_y)
                .bg(style.bg)
                .text_color(style.fg)
                .opacity(style.opacity)
                .child(message),
            style,
        );
        if let Some(fill) = self.hover_fill(&PickerHover::ListEmpty) {
            empty = empty.bg(fill);
        }
        let empty = empty.id("picker-list-empty");
        let empty = wire_control(
            empty,
            self.control(PickerTarget::ListEmpty, PickerHover::ListEmpty),
            cx,
        );
        let empty = self.attach_list_wheel(empty, cx);
        empty.test_support().into_any_element()
    }

    /// Draw the choices controls (R-235).
    fn choices_section(&self, cx: &mut Context<Self>) -> AnyElement {
        if self.model.choices.is_empty() {
            return div().into_any_element();
        }
        let style = &self.surfaces.choices;
        let mut section = with_shadow(
            with_font(
                div()
                    .flex()
                    .flex_col()
                    .gap(style.shape.item_gap)
                    .bg(style.bg)
                    .border(style.border.width)
                    .rounded(style.radius)
                    .border_color(self.focus_border(style, PickerFocus::Choices))
                    .text_color(style.fg)
                    .opacity(style.opacity)
                    .child(
                        div()
                            .px(style.shape.padding_x)
                            .child(self.bundle.message("picker-choices")),
                    ),
                style,
            ),
            style,
        );
        for index in 0..self.model.choices.len() {
            section = section.child(self.choice_control(index, cx));
            if self.choice_open == Some(index) {
                section = section.child(self.choice_options(index, cx));
            }
        }
        let section = section
            .id("picker-choices")
            .role(Role::Group)
            .aria_label(REGION_CHOICES);
        section.test_support().into_any_element()
    }

    /// Draw one bool check box or combo choice control.
    fn choice_control(&self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let Some(choice) = self.model.choices.get(index) else {
            return div().into_any_element();
        };
        let target = PickerTarget::Choice { index };
        let surface = PickerHover::Choice(index);
        let style = &self.surfaces.choices;
        let mut control = with_font(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(style.shape.gap)
                .px(style.shape.padding_x)
                .py(style.shape.padding_y)
                .border(style.border.width)
                .rounded(style.radius)
                .border_color(style.border.color)
                .text_color(style.fg)
                .opacity(style.opacity),
            style,
        )
        .id(("picker-choice", index))
        .aria_label(choice_control_label(choice));
        let visible = match &choice.kind {
            ChoiceKind::Bool => {
                let state = if choice.checked() {
                    self.bundle.message("picker-checked")
                } else {
                    self.bundle.message("picker-unchecked")
                };
                control = control
                    .role(Role::CheckBox)
                    .aria_toggled(if choice.checked() {
                        Toggled::True
                    } else {
                        Toggled::False
                    });
                format!("{} {}", choice.label, state)
            }
            ChoiceKind::List(_) => {
                control = control
                    .role(Role::ComboBox)
                    .aria_expanded(self.choice_open == Some(index));
                format!("{}: {}", choice.label, choice.state_word())
            }
        };
        control = control.child(visible);
        let control = wire_control(control, self.control(target, surface), cx);
        control.test_support().into_any_element()
    }

    /// Draw the options of one combo choice.
    fn choice_options(&self, choice_index: usize, cx: &mut Context<Self>) -> AnyElement {
        let Some(choice) = self.model.choices.get(choice_index) else {
            return div().into_any_element();
        };
        let options = choice.options().to_vec();
        let style = &self.surfaces.choices;
        let mut column = with_font(
            div()
                .flex()
                .flex_col()
                .gap(style.shape.option_gap)
                .bg(style.bg)
                .text_color(style.fg)
                .opacity(style.opacity),
            style,
        );
        for (option_index, (value, label)) in options.iter().enumerate() {
            let surface = PickerHover::ChoiceOption {
                choice: choice_index,
                value: value.clone(),
            };
            let mut option = with_font(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .px(style.shape.option_padding_x)
                    .py(style.shape.option_padding_y)
                    .rounded(style.radius)
                    .child(label.clone()),
                style,
            );
            if let Some(fill) = self.hover_fill(&surface) {
                option = option.bg(fill);
            }
            let option = option
                .id((
                    "picker-choice-option",
                    choice_index * bower_core::MAX_LIST_ITEMS + option_index,
                ))
                .role(Role::ListBoxOption)
                .aria_label(label.clone())
                .aria_selected(choice.value == *value);
            let target = PickerTarget::ChoiceOption {
                choice: choice_index,
                value: value.clone(),
            };
            let option = attach_left(option, target, cx);
            let option = attach_right(
                option,
                PickerTarget::Choice {
                    index: choice_index,
                },
                cx,
            );
            let option = attach_hover(option, surface, cx);
            column = column.child(option.test_support());
        }
        column.into_any_element()
    }

    /// Draw the save name row and field in Save mode (R-229, R-235).
    fn save_name_section(&self, cx: &mut Context<Self>) -> AnyElement {
        if !matches!(self.model.request.mode, PickerMode::Save { .. }) {
            return div().into_any_element();
        }
        let style = &self.surfaces.save;
        let mut field = with_font(
            div()
                .flex()
                .flex_row()
                .items_center()
                .px(style.shape.control_padding_x)
                .py(style.shape.control_padding_y)
                .border(style.border.width)
                .rounded(style.radius)
                .border_color(self.focus_border(style, PickerFocus::SaveName))
                .text_color(style.fg)
                .opacity(style.opacity)
                .child(self.model.save_name.clone()),
            style,
        );
        if self.text_focus() == Some(PickerFocus::SaveName) {
            field = field.child(caret_mark(style));
        }
        let field = field
            .id("picker-save-name")
            .role(Role::TextInput)
            .aria_label(self.model.save_name_field_label())
            .aria_value(self.model.save_name.clone());
        let field = wire_control(
            field,
            self.control(PickerTarget::SaveName, PickerHover::SaveName),
            cx,
        );
        let row = with_shadow(
            with_font(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(style.shape.gap)
                    .px(style.shape.padding_x)
                    .py(style.shape.padding_y)
                    .bg(style.bg)
                    .text_color(style.fg)
                    .opacity(style.opacity)
                    .child(
                        div()
                            .flex_shrink_0()
                            .child(self.bundle.message("picker-save-name")),
                    )
                    .child(field.test_support()),
                style,
            ),
            style,
        );
        row.into_any_element()
    }

    /// Draw the New Folder field and button in save modes (R-234).
    fn new_folder_section(&self, cx: &mut Context<Self>) -> AnyElement {
        if !self.model.is_save_mode() {
            return div().into_any_element();
        }
        let style = &self.surfaces.new_folder;
        let mut row = with_shadow(
            with_font(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(style.shape.gap)
                    .px(style.shape.padding_x)
                    .py(style.shape.padding_y)
                    .bg(style.bg)
                    .text_color(style.fg)
                    .opacity(style.opacity),
                style,
            ),
            style,
        );
        if let Some(text) = self.model.new_folder.clone() {
            row = row.child(self.new_folder_field(text, cx));
        }
        let button = with_font(
            div()
                .px(style.shape.button_padding_x)
                .py(style.shape.button_padding_y)
                .border(style.border.width)
                .rounded(style.radius)
                .border_color(self.focus_border(style, PickerFocus::NewFolder))
                .text_color(style.fg)
                .opacity(style.opacity)
                .child(self.bundle.message("picker-new-folder")),
            style,
        );
        let button = button
            .id("picker-new-folder-button")
            .role(Role::Button)
            .aria_label(new_folder_button_label());
        let button = wire_control(
            button,
            self.control(PickerTarget::NewFolderButton, PickerHover::NewFolderButton),
            cx,
        );
        row.child(button.test_support()).into_any_element()
    }

    /// Draw the New Folder text field.
    fn new_folder_field(&self, text: String, cx: &mut Context<Self>) -> AnyElement {
        let style = &self.surfaces.new_folder;
        let mut field = with_font(
            div()
                .flex()
                .flex_row()
                .items_center()
                .flex_1()
                .px(style.shape.control_padding_x)
                .py(style.shape.control_padding_y)
                .border(style.border.width)
                .rounded(style.radius)
                .border_color(self.focus_border(style, PickerFocus::NewFolder))
                .text_color(style.fg)
                .opacity(style.opacity)
                .child(text.clone()),
            style,
        );
        if self.text_focus() == Some(PickerFocus::NewFolder) {
            field = field.child(caret_mark(style));
        }
        let field = field
            .id("picker-new-folder")
            .role(Role::TextInput)
            .aria_label(self.model.new_folder_control_label())
            .aria_value(text);
        let field = wire_control(
            field,
            self.control(PickerTarget::NewFolderField, PickerHover::NewFolderField),
            cx,
        );
        field.test_support().into_any_element()
    }

    /// Draw the main column beside the places.
    fn main_column(&self, cx: &mut Context<Self>) -> AnyElement {
        let style = &self.surfaces.window;
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w(ZERO_MIN)
            .child(self.path_row(cx))
            .child(self.error_row(cx))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h(ZERO_MIN)
                    .gap(style.shape.gap)
                    .px(style.shape.padding_x)
                    .py(style.shape.padding_y)
                    .child(self.filter_section(cx))
                    .child(self.list_section(cx))
                    .child(self.choices_section(cx))
                    .child(self.save_name_section(cx))
                    .child(self.new_folder_section(cx))
                    .child(self.overwrite_row(cx)),
            )
            .into_any_element()
    }

    /// Draw the body with places and main column.
    fn body(&self, first_place: usize, cx: &mut Context<Self>) -> AnyElement {
        div()
            .flex()
            .flex_row()
            .flex_1()
            .min_h(ZERO_MIN)
            .child(self.places_column(first_place, cx))
            .child(self.main_column(cx))
            .into_any_element()
    }

    /// Draw the Cancel and Accept buttons (R-229, R-235).
    fn dialog_row(&self, cx: &mut Context<Self>) -> AnyElement {
        let style = &self.surfaces.dialog;
        let cancel = with_font(
            div()
                .px(style.shape.button_padding_x)
                .py(style.shape.button_padding_y)
                .border(style.border.width)
                .rounded(style.radius)
                .border_color(self.focus_border(style, PickerFocus::Cancel))
                .text_color(style.fg)
                .opacity(style.opacity)
                .child(self.bundle.message("picker-cancel")),
            style,
        );
        let cancel = cancel
            .id("picker-cancel")
            .role(Role::Button)
            .aria_label(cancel_button_label());
        let cancel = wire_control(
            cancel,
            self.control(PickerTarget::CancelButton, PickerHover::Cancel),
            cx,
        );
        let cancel = cancel.test_support();

        let accept = with_font(
            div()
                .px(style.shape.button_padding_x)
                .py(style.shape.button_padding_y)
                .border(style.border.width)
                .rounded(style.radius)
                .border_color(self.focus_border(style, PickerFocus::Accept))
                .text_color(style.fg)
                .opacity(style.opacity)
                .child(self.accept_text()),
            style,
        );
        let accept = accept
            .id("picker-accept")
            .role(Role::Button)
            .aria_label(self.model.accept_button_label());
        let accept = wire_control(
            accept,
            self.control(PickerTarget::AcceptButton, PickerHover::Accept),
            cx,
        );
        let accept = accept.test_support();

        with_shadow(
            with_font(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_end()
                    .gap(style.shape.gap)
                    .px(style.shape.padding_x)
                    .py(style.shape.padding_y)
                    .bg(style.bg)
                    .border_t(style.border.width)
                    .border_color(style.border.color)
                    .text_color(style.fg)
                    .opacity(style.opacity)
                    .child(cancel)
                    .child(accept),
                style,
            ),
            style,
        )
        .into_any_element()
    }
}

/// Apply the body font size, family, and weight of one surface.
fn with_font(mut element: Div, style: &ResolvedSurface) -> Div {
    element = element.text_size(px(style.font.size));
    if let Some(family) = &style.font.family {
        element = element.font_family(family.clone());
    }
    if let Some(weight) = style.font.weight {
        element = element.font_weight(weight.into());
    }
    element
}

/// Apply the shadow of one surface when the resolved shadow draws a box.
fn with_shadow(mut element: Div, style: &ResolvedSurface) -> Div {
    if !style.shadow.boxes.is_empty() {
        element = element.shadow(style.shadow.boxes.clone());
    }
    element
}

/// The visible caret box of one focused text field.
fn caret_mark(style: &ResolvedSurface) -> Div {
    div()
        .w(style.caret.width)
        .h(style.caret.height)
        .bg(style.caret.color)
}

/// Attach the left click path and its hover event to one element.
fn attach_left(
    element: Stateful<Div>,
    target: PickerTarget,
    cx: &mut Context<PickerView>,
) -> Stateful<Div> {
    let context: &Context<PickerView> = cx;
    element.on_click(
        context.listener(move |view, event: &ClickEvent, window, cx| {
            cx.stop_propagation();
            let gesture = if event.click_count() >= 2 {
                PointerGesture::Double
            } else {
                let modifiers = event.modifiers();
                PointerGesture::Left {
                    ctrl: modifiers.control,
                    shift: modifiers.shift,
                }
            };
            view.pointer(target.clone(), gesture, window, cx);
        }),
    )
}

/// Attach the right click path that opens no menu (NG-52).
fn attach_right(
    element: Stateful<Div>,
    target: PickerTarget,
    cx: &mut Context<PickerView>,
) -> Stateful<Div> {
    let context: &Context<PickerView> = cx;
    element.on_mouse_down(
        MouseButton::Right,
        context.listener(move |view, _: &MouseDownEvent, window, cx| {
            cx.stop_propagation();
            view.pointer(target.clone(), PointerGesture::Right, window, cx);
        }),
    )
}

/// Attach the hover event of one surface.
fn attach_hover(
    element: Stateful<Div>,
    surface: PickerHover,
    cx: &mut Context<PickerView>,
) -> Stateful<Div> {
    let context: &Context<PickerView> = cx;
    element.on_hover(context.listener(move |view, hovered: &bool, _window, cx| {
        view.hovered(surface.clone(), *hovered);
        cx.notify();
    }))
}

/// Attach the hover fill, left and right clicks, and hover state.
fn wire_control(
    mut element: Stateful<Div>,
    control: PickerControl,
    cx: &mut Context<PickerView>,
) -> Stateful<Div> {
    if let Some(fill) = control.fill {
        element = element.bg(fill);
    }
    let element = attach_left(element, control.target.clone(), cx);
    let element = attach_right(element, control.target, cx);
    attach_hover(element, control.surface, cx)
}

impl Render for PickerView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.root_focus.is_none() {
            let handle = cx.focus_handle();
            handle.focus(window, cx);
            self.root_focus = Some(handle);
        }
        if self.model.busy && !self.walk_scheduled && !self.model.is_closed() {
            self.walk_scheduled = true;
            let entity = cx.entity();
            window.on_next_frame(move |window, cx| walk_io(entity, window, cx));
        }
        self.refresh_surfaces();
        let first_place = self.place_first();
        let keys = cx.listener(|view, event: &KeyDownEvent, window, cx| {
            view.handle_key_down(event, window, cx);
        });
        let style = &self.surfaces.window;
        let mut root = with_shadow(
            with_font(
                div()
                    .flex()
                    .flex_col()
                    .size_full()
                    .bg(style.bg)
                    .text_color(style.fg)
                    .opacity(style.opacity),
                style,
            ),
            style,
        );
        root = root
            .child(self.body(first_place, cx))
            .child(self.dialog_row(cx));
        if let Some(handle) = &self.root_focus {
            root = root.track_focus(handle);
        }
        let focus_next = cx.listener(|view, _: &PickerFocusNext, window, cx| {
            view.perform(PickerAction::FocusNext, window, cx);
        });
        let focus_prev = cx.listener(|view, _: &PickerFocusPrev, window, cx| {
            view.perform(PickerAction::FocusPrev, window, cx);
        });
        root.key_context(PICKER_KEY_CONTEXT)
            .on_key_down(keys)
            .on_action(focus_next)
            .on_action(focus_prev)
    }
}

/// The theme icon token of one picker entry.
fn entry_icon_token(entry: &PickerEntry) -> &'static str {
    if entry.kind == Kind::Symlink && entry.link_to.is_none() {
        return "broken";
    }
    match entry.kind {
        Kind::Dir => "dir",
        Kind::File => "file",
        Kind::Symlink => "symlink",
        Kind::Fifo => "fifo",
        Kind::Socket => "socket",
        Kind::Char => "char",
        Kind::Block => "block",
    }
}

/// The glyph of one picker entry.
fn entry_icon(entry: &PickerEntry) -> IconName {
    match entry.kind {
        Kind::Dir => IconName::Folder,
        Kind::Symlink => IconName::Link,
        Kind::Fifo | Kind::Socket | Kind::Char | Kind::Block => IconName::Cpu,
        Kind::File => crate::icons::file_name_icon(&entry.name.to_string_lossy()),
    }
}

/// Poll the io worker on the next frame and schedule another frame while busy.
fn walk_io(entity: Entity<PickerView>, window: &mut Window, cx: &mut crate::gpui_prelude::App) {
    let (busy, closed) = entity.update(cx, |view, cx| {
        view.tick_io();
        cx.notify();
        (
            view.model.busy && !view.model.is_closed(),
            view.model.is_closed(),
        )
    });
    if closed {
        window.remove_window();
    }
    if busy {
        window.on_next_frame(move |window, cx| walk_io(entity, window, cx));
    } else {
        entity.update(cx, |view, _| {
            view.walk_scheduled = false;
        });
    }
}

/// The typed character of one key press, when it holds one character.
fn typed_char(key: &str, event: &KeyDownEvent) -> Option<String> {
    event
        .keystroke
        .key_char
        .clone()
        .filter(|text| text.chars().count() == 1)
        .or_else(|| {
            (key.chars().count() == 1 && !key.chars().next().is_some_and(char::is_control))
                .then(|| key.to_string())
        })
}

/// The app name of one key press, with the shifted letter rule of the root.
fn key_of_event(event: &KeyDownEvent) -> (String, bool) {
    let keystroke = &event.keystroke;
    let typed = keystroke
        .key_char
        .clone()
        .filter(|text| text.chars().count() == 1);
    match typed {
        Some(text) if text == " " && !keystroke.modifiers.control && !keystroke.modifiers.alt => {
            ("Space".to_string(), false)
        }
        Some(text) if !keystroke.modifiers.control && !keystroke.modifiers.alt => (text, false),
        _ => crate::root::key_name(&keystroke.key, keystroke.modifiers.shift),
    }
}

/// The row step of one wheel delta (R-236, C-46).
fn wheel_rows(delta: ScrollDelta) -> i32 {
    let rows = match delta {
        ScrollDelta::Lines(point) => point.y.round(),
        ScrollDelta::Pixels(point) => (point.y.as_f32() / 20.0).round(),
    };
    -(rows as i32)
}
