//! The bulk rename modal state, inline transforms, and the `$EDITOR` rename
//! worker (R-7, A-3, A-7, AG-1, N-2, C-2).
//!
//! The modal holds a `RenameForm` and the transform fields. The editor worker
//! writes the selected names into a PID-scoped manifest through `Storage`,
//! waits for the editor on a background thread, reads the manifest back, and
//! sends the planned rename to the window.

use std::ops::Range;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use bower_core::{Plan, Priority, ProcessSpec};
use bower_fs::Storage;
use bower_shared::{Location, Scheme};

use crate::gpui_prelude::ScrollDelta;
use crate::input::edit_text;
use crate::rename::{RenameForm, RenameRow};
use crate::surface::{SectionId, resolve_section};

use super::Root;
use super::events::ExternalEvent;

/// The number of rename rows that the modal window draws.
pub(super) const BULK_RENAME_WINDOW: usize = 8;

/// The byte cap of one edited editor manifest.
const MAX_EDITOR_MANIFEST_BYTES: u64 = 1024 * 1024;

/// The process-wide counter that keeps one manifest per launch.
static MANIFEST_SEQUENCE: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// The focused control of the bulk rename modal.
pub(super) enum BulkRenameField {
    /// The rename row list.
    Rows,
    /// The find text of the replace transform.
    Find,
    /// The replacement text of the replace transform.
    Replace,
    /// The template text of the counter transform.
    Template,
}

impl BulkRenameField {
    /// The next field in the Tab cycle.
    fn next(self) -> Self {
        match self {
            BulkRenameField::Rows => BulkRenameField::Find,
            BulkRenameField::Find => BulkRenameField::Replace,
            BulkRenameField::Replace => BulkRenameField::Template,
            BulkRenameField::Template => BulkRenameField::Rows,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// The active transform of the bulk rename form.
pub(super) enum BulkRenameMode {
    /// Literal or regex-style find/replace.
    Replace,
    /// Counter template with `{n}`, `{stem}`, and `{ext}`.
    Template,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// One pointer target of the bulk rename modal.
pub(super) enum BulkRenameControl {
    /// One rename row.
    Row(usize),
    /// The find field.
    Find,
    /// The replace field.
    Replace,
    /// The template field.
    Template,
    /// The literal/regex toggle.
    Regex,
    /// The Apply button.
    Apply,
    /// The Open in `$EDITOR` button.
    Editor,
    /// The Cancel button.
    Cancel,
}

/// The live state of the bulk rename modal (R-7).
pub(super) struct BulkRenameState {
    pub(super) form: RenameForm,
    pub(super) field: BulkRenameField,
    pub(super) mode: BulkRenameMode,
    /// The rows that an inline name edit overrides.
    manual: Vec<Option<String>>,
    pub(super) find: String,
    pub(super) replace: String,
    pub(super) template: String,
    pub(super) regex: bool,
    pub(super) field_cursor: usize,
    /// The inline name edit of the cursor row, when active.
    pub(super) edit: Option<String>,
    pub(super) edit_cursor: usize,
    /// The first drawn rename row.
    pub(super) first: usize,
    pub(super) hover: Option<BulkRenameControl>,
}

impl BulkRenameState {
    /// One modal state over the staged rows.
    pub(super) fn new(rows: Vec<RenameRow>) -> Self {
        let manual = vec![None; rows.len()];
        Self {
            form: RenameForm::new(rows),
            field: BulkRenameField::Rows,
            mode: BulkRenameMode::Replace,
            manual,
            find: String::new(),
            replace: String::new(),
            template: String::new(),
            regex: false,
            field_cursor: 0,
            edit: None,
            edit_cursor: 0,
            first: 0,
            hover: None,
        }
    }

    /// Recompute every staged name from the old names and the active
    /// transform, then re-apply the inline edits.
    pub(super) fn recompute(&mut self) {
        self.form.cancel();
        match self.mode {
            BulkRenameMode::Replace => {
                self.form
                    .apply_replace(&self.find, &self.replace, self.regex)
            }
            BulkRenameMode::Template => self.form.apply_template(&self.template),
        }
        for (index, row) in self.form.rows.iter_mut().enumerate() {
            if let Some(text) = self.manual.get(index).and_then(|value| value.as_ref()) {
                row.new = text.clone();
            }
        }
    }

    /// Focus one transform field and move its caret to the end.
    pub(super) fn focus_field(&mut self, field: BulkRenameField) {
        self.field = field;
        self.edit = None;
        match field {
            BulkRenameField::Find | BulkRenameField::Replace => {
                self.mode = BulkRenameMode::Replace;
            }
            BulkRenameField::Template => self.mode = BulkRenameMode::Template,
            BulkRenameField::Rows => {}
        }
        self.field_cursor = self.field_text_chars();
    }

    /// The text of the focused transform field.
    pub(super) fn field_text(&self) -> Option<&str> {
        match self.field {
            BulkRenameField::Find => Some(&self.find),
            BulkRenameField::Replace => Some(&self.replace),
            BulkRenameField::Template => Some(&self.template),
            BulkRenameField::Rows => None,
        }
    }

    /// The caret position of the focused transform field.
    pub(super) fn field_cursor_position(&self, focused: bool) -> usize {
        if focused {
            self.field_cursor
        } else {
            self.field_text_chars()
        }
    }

    /// The character count of the focused transform field.
    fn field_text_chars(&self) -> usize {
        self.field_text()
            .map(|text| text.chars().count())
            .unwrap_or(0)
    }

    /// Store the text and caret of the focused transform field, then
    /// recompute the live preview.
    pub(super) fn set_field_text(&mut self, text: String, cursor: usize) {
        match self.field {
            BulkRenameField::Find => self.find = text,
            BulkRenameField::Replace => self.replace = text,
            BulkRenameField::Template => self.template = text,
            BulkRenameField::Rows => return,
        }
        self.field_cursor = cursor;
        self.recompute();
    }

    /// Start inline editing of the cursor row's new name.
    pub(super) fn begin_inline_edit(&mut self) {
        let Some(row) = self.form.rows.get(self.form.cursor) else {
            return;
        };
        self.edit = Some(row.new.clone());
        self.edit_cursor = self.edit.as_deref().unwrap_or("").chars().count();
    }

    /// Commit the inline edit into the cursor row.
    pub(super) fn commit_inline_edit(&mut self) {
        let Some(text) = self.edit.take() else {
            return;
        };
        let Some(row) = self.form.rows.get_mut(self.form.cursor) else {
            return;
        };
        let new = if text.is_empty() {
            row.old.clone()
        } else {
            text
        };
        row.new = new.clone();
        if let Some(slot) = self.manual.get_mut(self.form.cursor) {
            *slot = Some(new);
        }
    }

    /// Drop the inline edit without changing the row.
    pub(super) fn cancel_inline_edit(&mut self) {
        self.edit = None;
    }

    /// True while the inline row edit is active.
    pub(super) fn editing(&self) -> bool {
        self.edit.is_some()
    }

    /// The drawn rename rows of the visible window.
    pub(super) fn visible_rows(&self) -> Range<usize> {
        let len = self.form.rows.len();
        let start = self.first.min(len);
        let end = start.saturating_add(BULK_RENAME_WINDOW).min(len);
        start..end
    }

    /// Move the row cursor and keep it inside the visible window.
    pub(super) fn follow_cursor(&mut self) {
        let len = self.form.rows.len();
        if len == 0 {
            self.form.cursor = 0;
            self.first = 0;
            return;
        }
        let cursor = self.form.cursor.min(len - 1);
        self.form.cursor = cursor;
        if cursor < self.first {
            self.first = cursor;
        } else if cursor >= self.first.saturating_add(BULK_RENAME_WINDOW) {
            self.first = cursor + 1 - BULK_RENAME_WINDOW;
        }
        self.first = self.first.min(len.saturating_sub(BULK_RENAME_WINDOW));
    }

    /// Move the visible rename rows by `delta` rows.
    pub(super) fn scroll(&mut self, delta: i32) -> bool {
        let before = self.first;
        let max_first = self.form.rows.len().saturating_sub(BULK_RENAME_WINDOW);
        let next = if delta >= 0 {
            self.first.saturating_add(delta as usize)
        } else {
            self.first.saturating_sub(delta.unsigned_abs() as usize)
        };
        self.first = next.min(max_first);
        self.first != before
    }
}

impl Root {
    /// Open the bulk rename modal over the item list (R-7).
    pub(super) fn open_bulk_rename(&mut self) -> bool {
        let local_pane = self
            .state
            .active_tab()
            .and_then(|tab| tab.focused())
            .is_some_and(|pane| matches!(pane.at.scheme, Scheme::Local));
        if !local_pane {
            self.notify_error("bulk rename works on local panes only");
            return false;
        }
        let items = bower_core::item_list(&self.state);
        if items.is_empty() {
            self.notify_error("the pane holds no entry to act on");
            return false;
        }
        let mut rows = Vec::new();
        for from in items {
            let Some(name) = from
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
            else {
                continue;
            };
            rows.push(RenameRow {
                from,
                old: name.clone(),
                new: name,
            });
        }
        if rows.is_empty() {
            self.notify_error("the pane holds no entry to act on");
            return false;
        }
        self.clear_overlays();
        self.bulk_rename = Some(BulkRenameState::new(rows));
        self.overlay = self.derive_overlay();
        self.stale = true;
        true
    }

    /// Route one key to the open bulk rename modal (R-7).
    pub(super) fn bulk_rename_key(&mut self, key: &str) -> Option<bool> {
        let editing = self.bulk_rename.as_ref()?.editing();
        if editing {
            return Some(self.bulk_rename_edit_key(key));
        }
        let field = self.bulk_rename.as_ref()?.field;
        match key {
            "Esc" => {
                self.cancel_bulk_rename();
                Some(true)
            }
            "Tab" => {
                if let Some(state) = self.bulk_rename.as_mut() {
                    let next = state.field.next();
                    state.focus_field(next);
                }
                Some(true)
            }
            "Enter" => {
                self.apply_bulk_rename();
                Some(true)
            }
            "Up" if field == BulkRenameField::Rows => {
                if let Some(state) = self.bulk_rename.as_mut() {
                    state.form.up();
                    state.follow_cursor();
                }
                Some(true)
            }
            "Down" if field == BulkRenameField::Rows => {
                if let Some(state) = self.bulk_rename.as_mut() {
                    state.form.down();
                    state.follow_cursor();
                }
                Some(true)
            }
            key if field == BulkRenameField::Rows && key.eq_ignore_ascii_case("f2") => {
                if let Some(state) = self.bulk_rename.as_mut() {
                    state.begin_inline_edit();
                }
                Some(true)
            }
            _ => {
                if field != BulkRenameField::Rows {
                    self.bulk_rename_field_key(key);
                }
                Some(true)
            }
        }
    }

    /// Apply one editing key to the inline row name field.
    fn bulk_rename_edit_key(&mut self, key: &str) -> bool {
        match key {
            "Esc" => {
                if let Some(state) = self.bulk_rename.as_mut() {
                    state.cancel_inline_edit();
                }
                return true;
            }
            "Enter" => {
                if let Some(state) = self.bulk_rename.as_mut() {
                    state.commit_inline_edit();
                }
                return true;
            }
            _ => {}
        }
        let Some(state) = self.bulk_rename.as_mut() else {
            return true;
        };
        let text = state.edit.clone().unwrap_or_default();
        let key = if key == "Space" || key == " " {
            " "
        } else {
            key
        };
        if let Some((next, cursor)) = edit_text(&text, state.edit_cursor, key) {
            state.edit = Some(next);
            state.edit_cursor = cursor;
        }
        true
    }

    /// Apply one editing key to the focused transform field.
    fn bulk_rename_field_key(&mut self, key: &str) {
        let Some(state) = self.bulk_rename.as_mut() else {
            return;
        };
        let Some(text) = state.field_text().map(str::to_string) else {
            return;
        };
        let key = if key == "Space" || key == " " {
            " "
        } else {
            key
        };
        let Some((next, cursor)) = edit_text(&text, state.field_cursor, key) else {
            return;
        };
        state.set_field_text(next, cursor);
    }

    /// Handle a modifier shortcut of the bulk rename modal (R-7).
    pub(super) fn bulk_rename_control_combo(&mut self, key: &str, ctrl: bool, alt: bool) -> bool {
        if !ctrl || alt {
            return false;
        }
        match key.to_ascii_lowercase().as_str() {
            "e" => {
                self.open_bulk_rename_editor();
                true
            }
            "r" => {
                self.toggle_bulk_rename_regex();
                true
            }
            _ => false,
        }
    }

    /// Run one bulk rename control from a pointer click (R-7, N-3).
    pub(super) fn click_bulk_rename_control(&mut self, control: BulkRenameControl) {
        match control {
            BulkRenameControl::Row(index) => {
                if let Some(state) = self.bulk_rename.as_mut() {
                    let last = state.form.rows.len().saturating_sub(1);
                    state.form.cursor = index.min(last);
                    state.focus_field(BulkRenameField::Rows);
                    state.follow_cursor();
                }
            }
            BulkRenameControl::Find => self.focus_bulk_rename_field(BulkRenameField::Find),
            BulkRenameControl::Replace => self.focus_bulk_rename_field(BulkRenameField::Replace),
            BulkRenameControl::Template => self.focus_bulk_rename_field(BulkRenameField::Template),
            BulkRenameControl::Regex => self.toggle_bulk_rename_regex(),
            BulkRenameControl::Apply => {
                let _ = self.apply_bulk_rename();
            }
            BulkRenameControl::Editor => self.open_bulk_rename_editor(),
            BulkRenameControl::Cancel => self.cancel_bulk_rename(),
        }
    }

    /// Select one rename row; a double click focuses its inline name edit.
    pub(super) fn click_bulk_rename_row(&mut self, index: usize, double: bool) {
        let Some(state) = self.bulk_rename.as_mut() else {
            return;
        };
        let last = state.form.rows.len().saturating_sub(1);
        state.form.cursor = index.min(last);
        state.focus_field(BulkRenameField::Rows);
        state.follow_cursor();
        if double {
            state.begin_inline_edit();
        }
    }

    /// Set one focused transform field from a pointer click.
    fn focus_bulk_rename_field(&mut self, field: BulkRenameField) {
        if let Some(state) = self.bulk_rename.as_mut() {
            state.focus_field(field);
        }
    }

    /// Set the bulk rename control under the pointer (N-3).
    pub(super) fn hover_bulk_rename_control(&mut self, control: BulkRenameControl, hovered: bool) {
        let Some(state) = self.bulk_rename.as_mut() else {
            return;
        };
        if hovered {
            state.hover = Some(control);
        } else if state.hover == Some(control) {
            state.hover = None;
        }
    }

    /// Toggle the literal/regex replace mode and refresh the preview.
    fn toggle_bulk_rename_regex(&mut self) {
        if let Some(state) = self.bulk_rename.as_mut() {
            state.regex = !state.regex;
            state.recompute();
        }
    }

    /// Move the visible rename rows by one wheel event.
    pub(super) fn scroll_bulk_rename_wheel(&mut self, delta: ScrollDelta) -> bool {
        let pane_style = resolve_section(&self.theme, SectionId::MainPane);
        let steps = super::list::wheel_row_steps(delta, crate::pane::row_height(&pane_style));
        let changed = if let Some(state) = self.bulk_rename.as_mut() {
            state.scroll(steps)
        } else {
            false
        };
        if changed {
            self.stale = true;
        }
        changed
    }

    /// Submit the staged form as one undoable move plan (R-7).
    pub(super) fn apply_bulk_rename(&mut self) -> bool {
        let Some(state) = self.bulk_rename.as_ref() else {
            return false;
        };
        if state.form.has_collisions() {
            self.notify_error("the bulk rename holds a name collision");
            return false;
        }
        let Some(plan) = state.form.plan() else {
            self.notify_info("the bulk rename changes no name");
            return false;
        };
        self.bulk_rename = None;
        self.state.marks.clear();
        self.mark_anchor = None;
        self.tasks.submit(plan, Priority::User);
        self.stale = true;
        self.overlay = self.derive_overlay();
        true
    }

    /// Close the modal and drop every staged change (R-7).
    pub(super) fn cancel_bulk_rename(&mut self) {
        if let Some(state) = self.bulk_rename.as_mut() {
            state.form.cancel();
        }
        self.bulk_rename = None;
        self.overlay = self.derive_overlay();
        self.stale = true;
        let _ = self.run_command(bower_core::CommandId("input:cancel"), None);
    }

    /// Open the editor session for the staged rows (R-7).
    fn open_bulk_rename_editor(&mut self) {
        let Some(sources) = self.bulk_rename.as_ref().map(|state| {
            state
                .form
                .rows
                .iter()
                .map(|row| row.from.clone())
                .collect::<Vec<_>>()
        }) else {
            return;
        };
        if self.start_editor_rename(&sources) {
            self.bulk_rename = None;
            self.overlay = self.derive_overlay();
            self.stale = true;
        }
    }

    /// Write the manifest, launch the editor worker, and return when the
    /// launch started (R-7, A-7, N-2, C-2).
    pub(super) fn start_editor_rename(&mut self, sources: &[Location]) -> bool {
        let local_pane = self
            .state
            .active_tab()
            .and_then(|tab| tab.focused())
            .is_some_and(|pane| matches!(pane.at.scheme, Scheme::Local));
        if !local_pane || sources.iter().any(|at| !matches!(at.scheme, Scheme::Local)) {
            self.notify_error("editor rename works on local panes only");
            return false;
        }
        if sources.is_empty() {
            self.notify_error("the pane holds no entry to act on");
            return false;
        }
        let manifest = match write_editor_manifest(self.storage.as_ref(), sources) {
            Ok(location) => location,
            Err(message) => {
                self.notify_error(message);
                return false;
            }
        };
        let editor = editor_command();
        let spec = match bower_core::editor_launch_spec(
            &editor,
            &self.terminal_template,
            &manifest.path,
            bower_fs::program_on_path,
        ) {
            Ok(spec) => spec,
            Err(error) => {
                let _ = self.storage.remove(&manifest);
                self.notify_error(error.to_string());
                return false;
            }
        };
        let Some(events) = self.watch_events.clone() else {
            let _ = self.storage.remove(&manifest);
            self.notify_error("the window holds no event channel");
            return false;
        };
        let storage = Arc::clone(&self.storage);
        let worker_manifest = manifest.clone();
        let worker_sources = sources.to_vec();
        let built = std::thread::Builder::new()
            .name("bower-editor-rename".to_string())
            .spawn(move || {
                let result =
                    run_editor_session(&spec, &worker_manifest, &worker_sources, storage.as_ref());
                let _ = storage.remove(&worker_manifest);
                let _ = events.send(ExternalEvent::EditorRenameReady(result));
            });
        if let Err(error) = built {
            let _ = self.storage.remove(&manifest);
            self.notify_error(format!("the editor worker starts no thread: {error}"));
            return false;
        }
        true
    }

    /// Submit or reject the plan of one finished editor session (R-7, AG-1).
    pub(super) fn handle_editor_rename_ready(&mut self, result: std::result::Result<Plan, String>) {
        match result {
            Ok(plan) => {
                if plan.is_empty() {
                    self.notify_info("the editor changes no name");
                    self.stale = true;
                    return;
                }
                self.state.marks.clear();
                self.mark_anchor = None;
                self.tasks.submit(plan, Priority::User);
                self.stale = true;
            }
            Err(message) => self.notify_error(message),
        }
    }
}

/// The editor command from `$VISUAL` and `$EDITOR`.
fn editor_command() -> String {
    for name in ["VISUAL", "EDITOR"] {
        if let Ok(value) = std::env::var(name) {
            let trimmed = value.trim();
            if !trimmed.is_empty() {
                return trimmed.to_string();
            }
        }
    }
    String::new()
}

/// The PID-scoped temp manifest location of one editor launch (C-2).
pub(super) fn editor_manifest_path() -> PathBuf {
    let sequence = MANIFEST_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    bower_core::preview::runtime_dir().join(format!("editor-rename-{sequence}.txt"))
}

/// Make the PID-scoped runtime folder when it does not exist yet.
fn ensure_editor_runtime(storage: &dyn Storage) -> std::result::Result<(), String> {
    let root = Location::new_local(bower_core::preview::runtime_root_dir());
    if storage.stat(&root).is_err() {
        storage
            .create_dir(&root)
            .map_err(|error| error.to_string())?;
    }
    let dir = Location::new_local(bower_core::preview::runtime_dir());
    if storage.stat(&dir).is_err() {
        storage
            .create_dir(&dir)
            .map_err(|error| error.to_string())?;
    }
    Ok(())
}

/// Write one selected filename per line into a PID-scoped manifest (C-2).
pub(super) fn write_editor_manifest(
    storage: &dyn Storage,
    sources: &[Location],
) -> std::result::Result<Location, String> {
    ensure_editor_runtime(storage)?;
    let mut text = String::new();
    for source in sources {
        let Some(name) = source.file_name() else {
            return Err("the entry holds no name".to_string());
        };
        text.push_str(&name.to_string_lossy());
        text.push('\n');
    }
    let at = Location::new_local(editor_manifest_path());
    storage
        .write(&at, text.as_bytes())
        .map_err(|error| error.to_string())?;
    Ok(at)
}

/// Build the rename plan from the edited manifest bytes (R-7, A-3, AG-1).
pub(super) fn editor_plan_from_manifest(
    sources: &[Location],
    bytes: &[u8],
    exists: impl Fn(&Location) -> bool,
) -> std::result::Result<Plan, String> {
    let text = std::str::from_utf8(bytes)
        .map_err(|_| "the editor manifest is not UTF-8 text".to_string())?;
    let names: Vec<String> = text
        .lines()
        .map(|line| line.strip_suffix('\r').unwrap_or(line).to_string())
        .collect();
    bower_core::plan_editor_rename(sources, &names, exists).map_err(|error| error.message)
}

/// Wait for one editor process and read back the edited manifest.
fn run_editor_session(
    spec: &ProcessSpec,
    manifest: &Location,
    sources: &[Location],
    storage: &dyn Storage,
) -> std::result::Result<Plan, String> {
    let status = Command::new(&spec.program)
        .args(&spec.args)
        .current_dir(&spec.cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|error| format!("the editor starts no process: {error}"))?;
    if !status.success() {
        return Err(format!("the editor exits with status {status}"));
    }
    let bytes = storage
        .read_prefix(manifest, MAX_EDITOR_MANIFEST_BYTES)
        .map_err(|error| error.to_string())?;
    editor_plan_from_manifest(sources, &bytes, |at| storage.stat(at).is_ok())
}
