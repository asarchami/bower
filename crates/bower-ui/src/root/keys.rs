//! Key entry, overlay dispatch, key maps, and input edit handlers.

use std::sync::Arc;
use std::time::Instant;

use bower_config::ViewMode;
use bower_core::{
    Answer, Axis, Chord, ConflictPolicy, FocusId, Group, IoJob, IoReply, IoSubmit, Mods, section_of,
};
use bower_shared::{Kind, PaneId, PlatformKey, Scheme, SshSession};

use crate::dispatch::Step;
use crate::gpui_prelude::{App, Entity, KeyDownEvent, Window};
use crate::hints::HintPanel;
use crate::input::{edit_text, insert_pasted};
use crate::menu::{self, MenuContext, MenuEntry, MenuPanel, MenuRow, MenuTarget};
use crate::palette;
use crate::properties::{ChecksumPanel, PropertiesPanel};
use crate::surface;

use super::Overlay;
use super::Root;
use super::search::SearchOpenTarget;

/// The horizontal origin of a keyboard-opened sidebar menu (R-10, D-174).
const SIDEBAR_MENU_X: f32 = 24.0;
/// The vertical origin of the first visible sidebar row (R-10, D-174).
const SIDEBAR_MENU_TOP: f32 = 96.0;

/// One key press with its modifiers (design section 3.7).
pub(super) struct KeyPress<'a> {
    pub(super) key: &'a str,
    pub(super) ctrl: bool,
    pub(super) shift: bool,
    pub(super) alt: bool,
}

/// The app names of the named platform keys (design section 3.7).
const NAMED_KEYS: &[(&str, &str)] = &[
    ("period", "."),
    ("comma", ","),
    ("slash", "/"),
    ("minus", "-"),
    ("equal", "="),
    ("bracketleft", "["),
    ("bracketright", "]"),
    ("backslash", "\\"),
    ("semicolon", ";"),
    ("apostrophe", "'"),
    ("grave", "`"),
    ("escape", "Esc"),
    ("space", "Space"),
    ("enter", "Enter"),
    ("tab", "Tab"),
    ("backspace", "Backspace"),
    ("delete", "Delete"),
    ("insert", "Insert"),
    ("home", "Home"),
    ("end", "End"),
    ("pageup", "PageUp"),
    ("page_up", "PageUp"),
    ("pagedown", "PageDown"),
    ("page_down", "PageDown"),
    ("up", "Up"),
    ("down", "Down"),
    ("left", "Left"),
    ("right", "Right"),
];

impl Root {
    /// Walk one key through the keymap and run the command that the key names.
    ///
    /// The answer is true when the key reached a command or a waiting prefix.
    /// The caller redraws the frame either way (design section 9, R-42).
    pub fn on_key(&mut self, key: &str, ctrl: bool, shift: bool, alt: bool) -> bool {
        let press = KeyPress {
            key,
            ctrl,
            shift,
            alt,
        };
        self.on_key_press(press)
    }

    /// Walk one parsed key press through the preview, the overlays, and the
    /// keymap (design section 9, R-42).
    pub(super) fn on_key_press(&mut self, press: KeyPress<'_>) -> bool {
        let now = Instant::now();
        self.note_search_activity(now);
        self.poll_path_completion();
        let handled = self.on_key_press_inner(press);
        self.record_frecency_visits();
        self.sync_prewarm_change(now);
        handled
    }

    /// Run one parsed key press after the idle activity hook (R-217).
    fn on_key_press_inner(&mut self, press: KeyPress<'_>) -> bool {
        if self.pre_key_press(&press) {
            return true;
        }
        if self.modal_combo_press(&press) {
            return true;
        }
        if let Some(taken) = self.overlay_key(press.key, press.ctrl, press.alt) {
            return taken;
        }
        if self.focus_line_key(&press) {
            return true;
        }
        if clear_marks_key(self, &press) {
            return true;
        }
        let Some((step, key_digit)) = press_chord(self, &press) else {
            return false;
        };
        apply_step(self, step, key_digit)
    }

    /// Route one key to the active mode before the overlays (R-217).
    fn pre_key_press(&mut self, press: &KeyPress<'_>) -> bool {
        if search_key(self, press) {
            return true;
        }
        if self.path_bar_press(press) {
            return true;
        }
        if self.cancel_drag_press(press) {
            return true;
        }
        close_preview_key(self, press)
    }

    /// Cancel the active drag on Esc (R-186).
    fn cancel_drag_press(&mut self, press: &KeyPress<'_>) -> bool {
        if press.key != "Esc" || press.ctrl || press.alt {
            return false;
        }
        if self.drag.is_none() && self.sidebar_reorder.is_none() {
            return false;
        }
        self.cancel_drag();
        self.cancel_sidebar_reorder();
        true
    }

    /// Route one modal combo key before the overlay fallback (R-7, R-70).
    fn modal_combo_press(&mut self, press: &KeyPress<'_>) -> bool {
        if self.overlay == Overlay::BulkRename
            && self.bulk_rename_control_combo(press.key, press.ctrl, press.alt)
        {
            return true;
        }
        self.input_paste_press(press)
    }

    /// Paste into an open text input row on Ctrl+V (R-70).
    fn input_paste_press(&mut self, press: &KeyPress<'_>) -> bool {
        if self.overlay != Overlay::Input || !press.ctrl || press.alt {
            return false;
        }
        if !matches!(press.key, "v" | "V") || self.input.as_ref().is_none_or(|spec| spec.confirm) {
            return false;
        }
        self.input_key("Paste").unwrap_or(true)
    }

    /// Start the hint timer for the pending prefix (R-67, D-60).
    fn start_hint(&mut self, now: Instant) {
        if self.dispatcher.pending.is_empty() {
            return;
        }
        self.hint = HintPanel::new(
            self.dispatcher.section,
            self.dispatcher.pending.clone(),
            self.hint_delay,
        );
        self.hint.refresh(
            &self.dispatcher.bindings,
            &self.dispatcher.registry,
            self.state.tabs.len(),
        );
        self.hint_start = Some(now);
        self.overlay = self.derive_overlay();
    }

    /// Drop the hint timer and the panel (R-69).
    fn clear_hint(&mut self) {
        self.hint_start = None;
        self.hint = HintPanel::new(self.dispatcher.section, Vec::new(), self.hint_delay);
        self.overlay = self.derive_overlay();
    }

    /// Add the time since the prefix press to the hint panel (N-11).
    pub fn tick_hint(&mut self, now: Instant) {
        let Some(start) = self.hint_start else {
            return;
        };
        self.hint.elapsed_ms = now.saturating_duration_since(start).as_millis() as u64;
        self.overlay = self.derive_overlay();
    }

    /// True while the frame walk must run again (D-60).
    pub fn hint_walking(&self) -> bool {
        self.hint_start.is_some()
            && !self.hint.is_open()
            && self.hint.elapsed_ms < self.hint_delay.saturating_add(250)
    }
}

impl Root {
    /// Give one key to the open overlay. `None` means the keymap takes it.
    fn overlay_key(&mut self, key: &str, ctrl: bool, alt: bool) -> Option<bool> {
        if ctrl || alt {
            // A chord with a modifier stays with the keymap, so the chord that
            // opened an overlay closes it again (R-83).
            return None;
        }
        self.overlay_panel_key(key)
    }

    /// Close the top overlay from a backdrop press (R-179, D-170).
    ///
    /// Both search surfaces close through `close_search`, so the pane path,
    /// cursor, and marks stay (R-202, R-214, R-215).
    pub(super) fn close_top_overlay(&mut self) {
        let now = Instant::now();
        self.note_search_activity(now);
        if matches!(
            self.overlay,
            Overlay::CurrentSearch | Overlay::RecursiveSearch
        ) {
            self.close_search();
        } else {
            let _ = self.overlay_panel_key("Esc");
        }
        self.sync_prewarm_change(now);
    }

    /// Give one unmodified key to the open overlay (R-83).
    fn overlay_panel_key(&mut self, key: &str) -> Option<bool> {
        match self.overlay {
            Overlay::None => self.nav_menu_key(key),
            Overlay::Palette => self.palette_key(key),
            Overlay::FavoriteFiles => self.favorite_files_key(key),
            Overlay::Tasks => self.task_key(key),
            Overlay::History => self.history_key(key),
            Overlay::Properties => self.properties_key(key),
            Overlay::Checksum => self.checksum_key(key),
            _ => self.overlay_panel_key_more(key),
        }
    }

    /// Give one unmodified key to the remaining open overlays (R-83).
    fn overlay_panel_key_more(&mut self, key: &str) -> Option<bool> {
        match self.overlay {
            Overlay::Menu => self.menu_key(key),
            Overlay::Hints => self.hint_key(key),
            Overlay::Input => self.input_key(key),
            Overlay::Frecency => self.frecency_key(key),
            Overlay::Conflict => self.conflict_key(key),
            Overlay::BulkRename => self.bulk_rename_key(key),
            Overlay::ViewSettings => self.view_settings_key(key),
            Overlay::OpenWith => self.open_with_key(key),
            _ => None,
        }
    }
}

impl Root {
    /// The key path of the open conflict modal (R-6, D-3).
    pub(super) fn conflict_key(&mut self, key: &str) -> Option<bool> {
        if key == "Esc" {
            self.cancel_conflict();
            return Some(true);
        }
        match key.to_ascii_lowercase().as_str() {
            "a" => self.toggle_conflict_apply_all(),
            "r" => self.submit_conflict_policy(ConflictPolicy::Replace),
            "k" => self.submit_conflict_policy(ConflictPolicy::KeepBoth),
            "s" => self.submit_conflict_policy(ConflictPolicy::Skip),
            _ => {}
        }
        Some(true)
    }
}

impl Root {
    /// The key path of the view-settings popover (R-2, R-3, R-13).
    fn view_settings_key(&mut self, key: &str) -> Option<bool> {
        let count = self.view_settings_rows().len();
        match key {
            "Esc" => {
                let _ = self.close_view_settings();
                Some(true)
            }
            "j" | "Down" => {
                self.move_view_settings_cursor(1, count);
                Some(true)
            }
            "k" | "Up" => {
                self.move_view_settings_cursor(-1, count);
                Some(true)
            }
            "Enter" => {
                let index = self.view_settings.as_ref().map_or(0, |state| state.cursor);
                self.activate_view_settings_row(index);
                Some(true)
            }
            _ => None,
        }
    }

    /// Move the view-settings cursor inside the row range.
    fn move_view_settings_cursor(&mut self, delta: isize, count: usize) {
        let Some(state) = self.view_settings.as_mut() else {
            return;
        };
        if count == 0 {
            state.cursor = 0;
            return;
        }
        state.cursor = (state.cursor as isize + delta).clamp(0, (count - 1) as isize) as usize;
    }

    /// The key path of the open `Open with` chooser (R-6).
    fn open_with_key(&mut self, key: &str) -> Option<bool> {
        match key {
            "Esc" => {
                let _ = self.close_open_with();
                Some(true)
            }
            "j" | "Down" => {
                self.move_open_with_cursor(1);
                Some(true)
            }
            "k" | "Up" => {
                self.move_open_with_cursor(-1);
                Some(true)
            }
            "Enter" => {
                let Some(state) = self.open_with.as_ref() else {
                    return Some(true);
                };
                let index = state.cursor.min(state.item_count().saturating_sub(1));
                if index == state.custom_row() {
                    let _ = self.choose_open_with_custom();
                } else {
                    let _ = self.choose_open_with_app(index);
                }
                Some(true)
            }
            _ => None,
        }
    }

    /// Move the `Open with` chooser cursor inside the row range.
    fn move_open_with_cursor(&mut self, delta: isize) {
        let Some(state) = self.open_with.as_mut() else {
            return;
        };
        let count = state.item_count();
        if count == 0 {
            state.cursor = 0;
            return;
        }
        state.cursor = (state.cursor as isize + delta).clamp(0, (count - 1) as isize) as usize;
    }

    /// Route one key to the focused breadcrumb or pane view mode.
    fn focus_line_key(&mut self, press: &KeyPress<'_>) -> bool {
        if self.breadcrumb_key(press) {
            return true;
        }
        self.pane_view_key(press)
    }

    /// Route one key to the active editable path bar (R-1).
    fn path_bar_press(&mut self, press: &KeyPress<'_>) -> bool {
        if !self.path_bar.active || press.ctrl || press.alt {
            return false;
        }
        let breadcrumb_escape =
            press.key == "Esc" && matches!(self.state.focus, FocusId::Breadcrumb(_));
        if breadcrumb_escape {
            return false;
        }
        self.path_bar_key(press.key)
    }

    /// The key path of the focused breadcrumb line (R-12).
    fn breadcrumb_key(&mut self, press: &KeyPress<'_>) -> bool {
        let FocusId::Breadcrumb(pane_id) = self.state.focus else {
            return false;
        };
        if press.ctrl || press.alt {
            return self.breadcrumb_chord(pane_id, press);
        }
        if self.path_bar.active {
            return self.breadcrumb_path_bar_key(pane_id, press.key);
        }
        match press.key {
            "h" | "Left" => self.step_breadcrumb_cursor(pane_id, -1),
            "l" | "Right" => self.step_breadcrumb_cursor(pane_id, 1),
            "Enter" => self.activate_breadcrumb_cursor(pane_id),
            "Esc" => {
                self.state.focus = FocusId::Pane(pane_id);
                self.stale = true;
                true
            }
            _ => false,
        }
    }

    /// Handle one modified breadcrumb key (R-12).
    fn breadcrumb_chord(&mut self, pane_id: PaneId, press: &KeyPress<'_>) -> bool {
        if !press.ctrl || press.alt || press.key != "j" {
            return false;
        }
        if self.path_bar.active {
            self.cancel_path_bar();
        }
        self.state.focus = FocusId::Pane(pane_id);
        self.stale = true;
        true
    }

    /// Exit the path bar back to the breadcrumb line (R-12).
    fn breadcrumb_path_bar_key(&mut self, pane_id: PaneId, key: &str) -> bool {
        if key != "Esc" {
            return false;
        }
        self.cancel_path_bar();
        self.state.focus = FocusId::Breadcrumb(pane_id);
        self.stale = true;
        true
    }

    /// Select the current breadcrumb segment when focus enters the line.
    fn sync_breadcrumb_cursor_after_focus(&mut self, before: FocusId) {
        if matches!(before, FocusId::Breadcrumb(_)) {
            return;
        }
        let FocusId::Breadcrumb(pane_id) = self.state.focus else {
            return;
        };
        let last = self.breadcrumb_segments(pane_id).len().saturating_sub(1);
        if let Some(pane) = self
            .state
            .active_tab_mut()
            .and_then(|tab| tab.panes.get_mut(&pane_id))
        {
            pane.breadcrumb_cursor = last;
        }
    }

    /// Move the breadcrumb cursor by one item and clamp it.
    fn step_breadcrumb_cursor(&mut self, pane_id: PaneId, delta: isize) -> bool {
        let count = self.breadcrumb_item_count(pane_id);
        if count == 0 {
            return true;
        }
        if let Some(pane) = self
            .state
            .active_tab_mut()
            .and_then(|tab| tab.panes.get_mut(&pane_id))
        {
            let next =
                (pane.breadcrumb_cursor as isize + delta).clamp(0, (count - 1) as isize) as usize;
            if pane.breadcrumb_cursor != next {
                pane.breadcrumb_cursor = next;
                self.stale = true;
            }
        }
        true
    }

    /// Activate the breadcrumb item under the cursor.
    fn activate_breadcrumb_cursor(&mut self, pane_id: PaneId) -> bool {
        let count = self.breadcrumb_item_count(pane_id);
        if count == 0 {
            return true;
        }
        let index = self
            .state
            .active_tab()
            .and_then(|tab| tab.panes.get(&pane_id))
            .map_or(0, |pane| pane.breadcrumb_cursor.min(count - 1));
        let _ = self.activate_breadcrumb_item(pane_id, index);
        if self.path_bar.active {
            self.state.focus = FocusId::Breadcrumb(pane_id);
        }
        self.stale = true;
        true
    }

    /// Route `h`/`l`/`j`/`k` inside the active pane view mode (R-2, R-4).
    fn pane_view_key(&mut self, press: &KeyPress<'_>) -> bool {
        if press.ctrl || press.alt {
            return false;
        }
        let FocusId::Pane(pane_id) = self.state.focus else {
            return false;
        };
        let Some(pane) = self
            .state
            .active_tab()
            .and_then(|tab| tab.panes.get(&pane_id))
        else {
            return false;
        };
        let mode = pane.view_mode;
        let cursor = pane.cursor;
        let len = pane.listing.entries.len();
        let trail_len = pane.columns_trail.len();
        match mode {
            ViewMode::Icons => self.icons_view_key(pane_id, press.key, cursor, len),
            ViewMode::Columns => self.columns_view_key(pane_id, press.key, cursor, trail_len),
            ViewMode::Details => false,
        }
    }

    /// Move one icon-grid cursor step (R-2, C-2).
    fn icons_view_key(&mut self, pane_id: PaneId, key: &str, cursor: usize, len: usize) -> bool {
        let next = match key {
            "h" | "Left" => crate::pane::grid_step_horizontal(cursor, len, -1),
            "l" | "Right" => crate::pane::grid_step_horizontal(cursor, len, 1),
            "j" | "Down" => {
                let cols = self.icons_grid_columns(pane_id);
                crate::pane::grid_step_vertical(cursor, len, cols, 1)
            }
            "k" | "Up" => {
                let cols = self.icons_grid_columns(pane_id);
                crate::pane::grid_step_vertical(cursor, len, cols, -1)
            }
            _ => return false,
        };
        if let Some(pane) = self
            .state
            .active_tab_mut()
            .and_then(|tab| tab.panes.get_mut(&pane_id))
        {
            pane.cursor = next;
        }
        self.stale = true;
        true
    }

    /// The icon-grid column count of one pane (R-2).
    fn icons_grid_columns(&self, pane_id: PaneId) -> usize {
        let surface = surface::resolve(&self.theme, "pane");
        let width = self
            .pane_content_bounds(pane_id)
            .map_or(0.0, |bounds| bounds.2);
        crate::pane::grid_columns_for_surface(width, &surface)
    }

    /// Route one Miller column navigation key (R-4).
    fn columns_view_key(
        &mut self,
        pane_id: PaneId,
        key: &str,
        cursor: usize,
        trail_len: usize,
    ) -> bool {
        match key {
            "h" | "Left" => {
                let _ = self.navigate_column_parent(pane_id);
                self.stale = true;
                true
            }
            "l" | "Right" | "Enter" => {
                let _ = self.activate_column_entry(pane_id, trail_len, cursor);
                self.stale = true;
                true
            }
            _ => false,
        }
    }
}

impl Root {
    /// The key path of the open palette (R-42, R-83, R-84).
    fn palette_key(&mut self, key: &str) -> Option<bool> {
        match key {
            "Esc" => {
                self.state.palette_open = false;
                self.overlay = self.derive_overlay();
                Some(true)
            }
            "Down" => {
                self.palette.down();
                self.state.palette_cursor = self.palette.cursor;
                Some(true)
            }
            "Up" => {
                self.palette.up();
                self.state.palette_cursor = self.palette.cursor;
                Some(true)
            }
            "Backspace" => {
                self.state.palette_query.pop();
                self.refresh_overlays();
                Some(true)
            }
            "Enter" => {
                self.run_palette_row();
                Some(true)
            }
            other if other.chars().count() == 1 => {
                self.state.palette_query.push_str(other);
                self.refresh_overlays();
                Some(true)
            }
            _ => None,
        }
    }

    /// The key path of the open context menu (R-40, R-143, R-192).
    fn menu_key(&mut self, key: &str) -> Option<bool> {
        let mut panel = self.menu_panel();
        match key {
            "Esc" => {
                self.close_menu();
                Some(true)
            }
            "j" | "Down" => {
                panel.down();
                self.sync_menu_panel(panel);
                Some(true)
            }
            "k" | "Up" => {
                panel.up();
                self.sync_menu_panel(panel);
                Some(true)
            }
            "Enter" => {
                self.run_menu_row();
                Some(true)
            }
            _ => None,
        }
    }

    /// Run one menu entry from a pointer click, like `Enter` (R-179, R-181).
    pub(super) fn click_menu_row(&mut self, entry: usize) {
        let now = Instant::now();
        self.note_search_activity(now);
        let last = self.menu_entries().len().saturating_sub(1);
        self.state.menu_cursor = entry.min(last);
        self.run_menu_row();
        self.sync_prewarm_change(now);
    }

    /// Run the command of the context menu cursor row (R-40, R-143, R-181).
    fn run_menu_row(&mut self) {
        let id = self
            .menu_panel()
            .selected()
            .map(|row| bower_core::CommandId(row.id));
        self.clear_overlays();
        let Some(id) = id else {
            self.overlay = self.derive_overlay();
            return;
        };
        self.stale = true;
        if !self.run_nav_ux_command(id, None) {
            self.run_command(id, None);
        }
        self.overlay = self.derive_overlay();
    }

    /// The context that the context menu filters on (R-40, D-183).
    fn menu_context(&self, target: MenuTarget) -> MenuContext {
        let tab = self.state.active_tab();
        let has_second_pane = tab.is_some_and(|tab| tab.panes.len() >= 2);
        let place = self.state.sidebar.current();
        let (is_favorite, is_trash_place, is_mount_place) = match target {
            MenuTarget::SidebarFixed => {
                let is_trash = place.is_some_and(|place| {
                    place.icon.as_str() == "trash" || place.name.eq_ignore_ascii_case("trash")
                });
                (false, is_trash, false)
            }
            MenuTarget::SidebarDevice => (false, false, true),
            MenuTarget::SidebarServer => (false, false, false),
            MenuTarget::SidebarFolder | MenuTarget::SidebarFile => (true, false, false),
            _ => (false, false, false),
        };
        let pane = tab.and_then(|tab| tab.focused());
        let remote_lost = pane.is_some_and(|pane| match &pane.at.scheme {
            bower_shared::Scheme::Ssh { session, .. } => tab
                .and_then(|tab| tab.ssh_sessions.get(session))
                .is_some_and(|entry| super::model::ssh_retry_state(&entry.state)),
            _ => false,
        });
        let entry = pane.and_then(|pane| pane.listing.entries.get(pane.cursor));
        let at = pane
            .zip(entry)
            .map(|(pane, entry)| pane.at.join(&entry.name));
        let cursor_kind = match target {
            MenuTarget::SidebarFile => Kind::File,
            MenuTarget::SidebarFixed
            | MenuTarget::SidebarDevice
            | MenuTarget::SidebarServer
            | MenuTarget::SidebarFolder
            | MenuTarget::SidebarMore => Kind::Dir,
            MenuTarget::PaneFile | MenuTarget::PaneArchive | MenuTarget::PaneExecutable => {
                Kind::File
            }
            MenuTarget::PaneFolder => Kind::Dir,
            MenuTarget::PaneEmpty | MenuTarget::TabChip(_) | MenuTarget::TabBar => {
                entry.map(|entry| entry.kind).unwrap_or(Kind::File)
            }
        };
        let is_archive = matches!(target, MenuTarget::PaneArchive)
            || (entry.is_some_and(|entry| entry.kind == Kind::File)
                && at.as_ref().is_some_and(|at| {
                    !matches!(at.scheme, bower_shared::Scheme::Ssh { .. })
                        && bower_core::preview::is_archive(at)
                }));
        let is_executable = matches!(target, MenuTarget::PaneExecutable)
            || entry.is_some_and(|entry| {
                entry.kind == Kind::File && entry.perms.is_some_and(|perms| perms.mode & 0o111 != 0)
            });
        MenuContext {
            group: Group::File,
            has_selection: !self.state.marks.is_empty(),
            multi_selection: self.state.marks.len() > 1,
            has_second_pane,
            tabs: self.state.tabs.len(),
            is_favorite,
            cursor_kind,
            is_archive,
            is_executable,
            is_trash_place,
            is_mount_place,
            remote_lost,
        }
    }

    /// The target of a keyboard-opened context menu (R-181).
    pub fn keyboard_menu_target(&self) -> MenuTarget {
        match self.state.focus {
            FocusId::Sidebar => {
                menu::target_of_place(&self.state.sidebar, self.state.sidebar.cursor)
            }
            FocusId::Pane(id) | FocusId::Breadcrumb(id) => {
                let entry = self
                    .state
                    .active_tab()
                    .and_then(|tab| tab.panes.get(&id))
                    .and_then(|pane| {
                        pane.listing
                            .entries
                            .get(pane.cursor)
                            .map(|entry| (entry, pane.at.join(&entry.name)))
                    });
                match entry {
                    Some((entry, at)) => super::list::target_of_entry(entry, &at),
                    None => MenuTarget::PaneEmpty,
                }
            }
        }
    }

    /// The row height of one drawn sidebar row (R-10, D-174).
    fn sidebar_row_height(&self) -> f32 {
        let sidebar = surface::resolve(&self.theme, "sidebar");
        if sidebar.shape.row_height.as_f32() > 0.0 {
            sidebar.shape.row_height.as_f32()
        } else {
            crate::pane::row_height(&surface::resolve(&self.theme, "pane"))
        }
    }

    /// The height of one sidebar heading row.
    fn sidebar_heading_height(&self) -> f32 {
        let sidebar = surface::resolve(&self.theme, "sidebar");
        sidebar.heading.size
            + sidebar.heading.margin_top.as_f32()
            + sidebar.heading.padding_top.as_f32()
            + sidebar.heading.border_width.as_f32()
    }

    /// Count the section headings from the first row through the cursor row.
    fn sidebar_headings_through(&self, cursor: usize) -> usize {
        let mut seen: Vec<bower_core::SidebarSection> = Vec::new();
        for (index, place) in self.state.sidebar.places.iter().enumerate() {
            if index > cursor {
                break;
            }
            let section = section_of(place.kind);
            if !seen.contains(&section) {
                seen.push(section);
            }
        }
        seen.len()
    }

    /// A fallback menu position near the focused region (R-10, R-181, D-174).
    ///
    /// The sidebar anchor follows the cursor's visible row, clamped inside the
    /// sidebar viewport when a frame measured it.
    pub fn keyboard_menu_anchor(&self) -> (f32, f32) {
        self.keyboard_menu_geometry().0
    }

    /// The keyboard menu anchor and sidebar card width (R-10, R-181).
    ///
    /// A measured sidebar row gives its left edge, top edge, and width. Before
    /// the first frame the fixed fallback keeps the menu inside the window.
    pub(super) fn keyboard_menu_geometry(&self) -> ((f32, f32), Option<f32>) {
        match self.state.focus {
            FocusId::Sidebar => {
                if let Some((left, top, width, _)) =
                    self.sidebar.row_bounds(self.state.sidebar.cursor)
                {
                    return ((left, top), Some(width));
                }
                let visible = bower_core::sidebar::visible_indices(&self.state.sidebar);
                let row = visible
                    .iter()
                    .position(|index| *index == self.state.sidebar.cursor)
                    .unwrap_or(0);
                let row_height = self.sidebar_row_height();
                let heading_height = self.sidebar_heading_height();
                let headings = self.sidebar_headings_through(self.state.sidebar.cursor);
                let scroll = self.sidebar.scroll_handle.offset().y.as_f32();
                let bounds = self.sidebar.scroll_handle.bounds();
                let measured =
                    bounds.size.width.as_f32() > 0.0 && bounds.size.height.as_f32() > 0.0;
                let left = if measured {
                    bounds.left().as_f32()
                } else {
                    SIDEBAR_MENU_X
                };
                let top = if measured {
                    bounds.top().as_f32()
                } else {
                    SIDEBAR_MENU_TOP
                };
                let mut y =
                    top + row as f32 * row_height + headings as f32 * heading_height + scroll;
                let bottom = bounds.bottom().as_f32();
                let margin = crate::menu::MENU_WINDOW_MARGIN;
                if bottom > 0.0 {
                    y = y.min(bottom - margin);
                }
                let width = measured.then(|| bounds.size.width.as_f32());
                ((left, y.max(margin)), width)
            }
            FocusId::Pane(id) | FocusId::Breadcrumb(id) => self.pane_menu_geometry(id),
        }
    }

    /// The item-anchored context-menu geometry of one pane (R-5).
    fn pane_menu_geometry(&self, id: PaneId) -> ((f32, f32), Option<f32>) {
        let Some(pane) = self.state.active_tab().and_then(|tab| tab.panes.get(&id)) else {
            return ((260.0, 112.0), None);
        };
        let Some(bounds) = self.pane_content_bounds(id) else {
            return ((260.0, 112.0), None);
        };
        let surface = surface::resolve(&self.theme, "pane");
        let grid = match pane.view_mode {
            ViewMode::Icons => crate::pane::grid_columns_for_surface(bounds.2, &surface),
            ViewMode::Columns => pane.columns_trail.len(),
            ViewMode::Details => 0,
        };
        let (scroll_x, scroll_y) = self.pane_scroll.get(&id).copied().unwrap_or((0.0, 0.0));
        let anchor = crate::pane::selected_item_anchor_with(
            &surface,
            pane.view_mode,
            pane.cursor,
            -scroll_y,
            bounds,
            grid,
        );
        let anchor = if pane.view_mode == ViewMode::Columns {
            (anchor.0 + scroll_x, anchor.1)
        } else {
            anchor
        };
        let anchor = match self.window_size_from_sidebar() {
            Some(size) => crate::menu::clamp_menu_origin(anchor, (0.0, 0.0), size),
            None => anchor,
        };
        (anchor, None)
    }

    /// The window size from the measured sidebar scroll bounds.
    fn window_size_from_sidebar(&self) -> Option<(f32, f32)> {
        let bounds = self.sidebar.scroll_handle.bounds();
        let inner_width = bounds.size.width.as_f32();
        let inner_height = bounds.size.height.as_f32();
        if inner_width <= 0.0 || inner_height <= 0.0 {
            return None;
        }
        let sidebar = surface::resolve(&self.theme, "sidebar");
        let pad_x = sidebar.shape.padding_x.as_f32();
        let pad_y = sidebar.shape.padding_y.as_f32();
        let share = self.sidebar_share;
        if !share.is_finite() || share <= 0.0 {
            return None;
        }
        let width = (inner_width + 2.0 * pad_x) / share;
        let status = surface::resolve(&self.theme, "status");
        let height = inner_height + 2.0 * pad_y + status.shape.height.as_f32();
        Some((width, height))
    }

    /// The content bounds of one pane: left, top, width, and height.
    pub(super) fn pane_content_bounds(&self, pane_id: PaneId) -> Option<(f32, f32, f32, f32)> {
        let (window_width, window_height) = self.window_size_from_sidebar()?;
        let tab = self.state.active_tab()?;
        if !tab.panes.contains_key(&pane_id) {
            return None;
        }
        let sidebar_width = window_width * self.sidebar_share;
        let gutter = super::drag::RESIZE_GUTTER_WIDTH;
        let main_left = sidebar_width + gutter;
        let main_width = (window_width - main_left).max(0.0);
        let status = surface::resolve(&self.theme, "status");
        let regions_height = (window_height - status.shape.height.as_f32()).max(0.0);
        let line_height = self.theme.text.size * 1.5;
        let body_top = if self.tab_bar_visible() {
            let tabbar = surface::resolve(&self.theme, "tabbar");
            let chip_height = line_height + 2.0 * tabbar.shape.item_padding_y.as_f32();
            tabbar.shape.add_button_size.as_f32().max(chip_height)
                + 2.0 * tabbar.shape.padding_y.as_f32()
        } else {
            0.0
        };
        let body_height = (regions_height - body_top).max(0.0);
        let rect = (main_left, body_top, main_width, body_height);
        let (left, mut top, width, mut height) = self.split_pane_rect(pane_id, rect);
        let header = surface::resolve(&self.theme, "pane_header");
        let header_height = line_height
            + 2.0 * header.shape.item_padding_y.as_f32()
            + 2.0 * header.shape.padding_y.as_f32()
            + header.border.width.as_f32();
        top += header_height;
        height = (height - header_height).max(0.0);
        Some((left, top, width, height))
    }

    /// Split one main-column body rect for one pane (R-11).
    fn split_pane_rect(
        &self,
        pane_id: PaneId,
        (left, top, width, height): (f32, f32, f32, f32),
    ) -> (f32, f32, f32, f32) {
        let Some((axis, ratio)) = super::model::split_plan(&self.state) else {
            return (left, top, width, height);
        };
        let Some(tab) = self.state.active_tab() else {
            return (left, top, width, height);
        };
        let leaves = tab.root.leaves();
        let index = leaves.iter().position(|id| *id == pane_id).unwrap_or(0);
        let gutter = super::drag::RESIZE_GUTTER_WIDTH;
        match axis {
            Axis::Horizontal => {
                let near = width * ratio;
                if index == 0 {
                    (left, top, near, height)
                } else {
                    (
                        left + near + gutter,
                        top,
                        (width - near - gutter).max(0.0),
                        height,
                    )
                }
            }
            Axis::Vertical => {
                let near = height * ratio;
                if index == 0 {
                    (left, top, width, near)
                } else {
                    (
                        left,
                        top + near + gutter,
                        width,
                        (height - near - gutter).max(0.0),
                    )
                }
            }
        }
    }

    /// The target of the open menu, or the keyboard fallback target (R-181).
    fn active_menu_target(&self) -> MenuTarget {
        if self.state.menu_open {
            self.menu_target
        } else {
            self.keyboard_menu_target()
        }
    }

    /// The entries of the open context menu (R-181, R-182, R-192).
    pub fn menu_entries(&self) -> Vec<MenuEntry> {
        let target = self.active_menu_target();
        let context = self.menu_context(target);
        let entries = menu::rows_for_target(
            &self.dispatcher.registry,
            target,
            &context,
            &self.palette_context,
        );
        menu::with_shortcuts(entries, &self.dispatcher.bindings)
    }

    /// The rows of the open context menu, without the separators (R-181).
    pub fn menu_rows(&self) -> Vec<MenuRow> {
        self.menu_entries()
            .into_iter()
            .filter_map(|entry| match entry {
                MenuEntry::Row(row) => Some(row),
                MenuEntry::Separator => None,
            })
            .collect()
    }

    /// The context-menu panel with the stored cursor and window (R-192).
    pub fn menu_panel(&self) -> MenuPanel {
        let mut panel = MenuPanel::new(self.menu_entries());
        let last = panel.rows.len().saturating_sub(1);
        panel.cursor = self.state.menu_cursor.min(last);
        let last_first = panel.rows.len().saturating_sub(menu::MENU_WINDOW_ROWS);
        panel.first = self.menu_first.min(last_first);
        panel.follow();
        panel
    }

    /// Store one moved menu panel in the state (R-192).
    fn sync_menu_panel(&mut self, panel: MenuPanel) {
        self.state.menu_cursor = panel.cursor;
        self.menu_first = panel.first;
        self.menu_hover = None;
    }

    /// Point the menu at a row under the pointer (R-183, D-175).
    pub(super) fn hover_menu_row(&mut self, entry: usize, hovered: bool) {
        if hovered {
            let mut panel = self.menu_panel();
            panel.hover(entry);
            self.sync_menu_panel(panel);
            self.menu_hover = Some(entry);
        } else if self.menu_hover == Some(entry) {
            self.menu_hover = None;
        }
    }

    /// Point the palette at a row under the pointer (R-14).
    pub(super) fn hover_palette_row(&mut self, index: usize, hovered: bool) {
        if hovered {
            self.palette.hover(Some(index));
        } else if self.palette.hover == Some(index) {
            self.palette.hover(None);
        }
    }

    /// The key path of the open task list (R-30, R-83).
    fn task_key(&mut self, key: &str) -> Option<bool> {
        let last = self.task_panel.rows().len().saturating_sub(1);
        match key {
            "Esc" => {
                self.state.tasks_open = false;
                self.overlay = self.derive_overlay();
                Some(true)
            }
            "j" | "Down" => {
                self.state.task_cursor = (self.state.task_cursor + 1).min(last);
                self.refresh_overlays();
                Some(true)
            }
            "k" | "Up" => {
                self.state.task_cursor = self.state.task_cursor.saturating_sub(1);
                self.refresh_overlays();
                Some(true)
            }
            "x" => {
                let id = bower_core::CommandId("task:cancel");
                self.run_command(id, None);
                self.refresh_overlays();
                Some(true)
            }
            _ => None,
        }
    }

    /// Select one task row from a pointer click (R-179).
    pub(super) fn select_task_row(&mut self, index: usize) {
        self.note_search_activity(Instant::now());
        let last = self.task_panel.rows().len().saturating_sub(1);
        self.state.task_cursor = index.min(last);
        self.refresh_overlays();
    }

    /// Cancel the task of one row from its cancel label (R-179).
    pub(super) fn click_task_cancel(&mut self, index: usize) {
        self.note_search_activity(Instant::now());
        self.select_task_row(index);
        let id = bower_core::CommandId("task:cancel");
        self.run_command(id, None);
        self.refresh_overlays();
    }
}

impl Root {
    /// The key path of the open hint panel (R-69, R-83).
    fn hint_key(&mut self, key: &str) -> Option<bool> {
        if key != "Esc" {
            return None;
        }
        self.clear_hint();
        self.dispatcher.reset();
        self.prompt = None;
        Some(true)
    }

    /// The key path of the open undo history (R-129, A-24).
    ///
    /// `Enter` sends the action of the cursor row. `Esc` closes the panel.
    fn history_key(&mut self, key: &str) -> Option<bool> {
        match key {
            "Esc" => {
                self.state.undo_history_open = false;
                self.overlay = self.derive_overlay();
                Some(true)
            }
            "j" | "Down" => {
                self.history.down();
                Some(true)
            }
            "k" | "Up" => {
                self.history.up();
                Some(true)
            }
            "Enter" => {
                self.run_history_row();
                Some(true)
            }
            _ => None,
        }
    }

    /// The key path of the open favorite-file list (R-164, R-165).
    ///
    /// Up and Down move the cursor. Enter opens the parent folder. Esc closes
    /// only the overlay.
    fn favorite_files_key(&mut self, key: &str) -> Option<bool> {
        match key {
            "Esc" => {
                self.state.favorite_files_open = false;
                self.overlay = self.derive_overlay();
                Some(true)
            }
            "Down" => {
                self.favorite_files.down();
                self.state.favorite_files_cursor = self.favorite_files.cursor;
                Some(true)
            }
            "Up" => {
                self.favorite_files.up();
                self.state.favorite_files_cursor = self.favorite_files.cursor;
                Some(true)
            }
            "Enter" => {
                self.open_favorite_file(self.favorite_files.cursor);
                Some(true)
            }
            _ => None,
        }
    }

    /// The key path of the open properties panel (R-114).
    ///
    /// `Esc` and `Enter` close the panel and clear the core flag.
    fn properties_key(&mut self, key: &str) -> Option<bool> {
        match key {
            "Esc" | "Enter" => {
                self.close_properties_panel();
                Some(true)
            }
            "j" | "Down" => {
                self.move_property_selection(1);
                Some(true)
            }
            "k" | "Up" => {
                self.move_property_selection(-1);
                Some(true)
            }
            "y" => {
                self.copy_selected_property();
                Some(true)
            }
            _ => None,
        }
    }

    /// Move the keyboard cursor over the copyable properties fields (R-7).
    fn move_property_selection(&mut self, delta: isize) {
        let labels: Vec<&'static str> = self
            .properties
            .fields
            .iter()
            .filter(|field| field.copyable)
            .map(|field| field.label)
            .collect();
        if labels.is_empty() {
            return;
        }
        let current = self
            .input_hover
            .and_then(|label| labels.iter().position(|item| *item == label));
        let next = match current {
            Some(index) => (index as isize + delta).clamp(0, (labels.len() - 1) as isize) as usize,
            None if delta >= 0 => 0,
            None => labels.len() - 1,
        };
        self.input_hover = Some(labels[next]);
    }

    /// Copy the selected properties field to the clipboard (R-7).
    fn copy_selected_property(&mut self) {
        let Some(label) = self.input_hover else {
            return;
        };
        let Some(value) = self
            .properties
            .fields
            .iter()
            .find(|field| field.label == label && field.copyable)
            .map(|field| field.value.clone())
        else {
            return;
        };
        let _ = self.copy_property_value(label, &value);
    }

    /// The key path of the open checksum panel (R-117).
    ///
    /// `Esc` closes the panel and clears the checksum rows. `y` sends the
    /// whole list to the system clipboard.
    fn checksum_key(&mut self, key: &str) -> Option<bool> {
        match key {
            "Esc" => {
                self.state.checksums.clear();
                self.checksum = ChecksumPanel::default();
                self.overlay = self.derive_overlay();
                Some(true)
            }
            "y" => {
                self.copy_checksums();
                Some(true)
            }
            _ => None,
        }
    }
}

impl Root {
    /// Submit one remote owner name lookup when properties are open (R-12).
    ///
    /// The call reads the cached entries only. A lookup runs one time for
    /// each owner id of a session until reconnect clears the cache.
    pub(super) fn ensure_property_lookup(&mut self) {
        if !self.state.properties_open || self.io_pending || self.state.properties.is_empty() {
            return;
        }
        let items = self.state.properties.clone();
        let Some((at, uids, gids)) = crate::properties::remote_owner_ids(&self.state, &items)
        else {
            return;
        };
        let Scheme::Ssh { session, .. } = &at.scheme else {
            return;
        };
        let session = *session;
        let known = self.property_names.get(&session);
        let requested = self.property_requested.get(&session);
        let mut missing_uids = Vec::new();
        for uid in uids {
            if known.is_some_and(|names| names.users.contains_key(&uid))
                || requested.is_some_and(|ids| ids.0.contains(&uid))
                || missing_uids.contains(&uid)
            {
                continue;
            }
            missing_uids.push(uid);
        }
        let mut missing_gids = Vec::new();
        for gid in gids {
            if known.is_some_and(|names| names.groups.contains_key(&gid))
                || requested.is_some_and(|ids| ids.1.contains(&gid))
                || missing_gids.contains(&gid)
            {
                continue;
            }
            missing_gids.push(gid);
        }
        if missing_uids.is_empty() && missing_gids.is_empty() {
            return;
        }
        let Some((tab_id, pane_id, generation)) = self.state.active_tab().and_then(|tab| {
            tab.panes
                .values()
                .find(|pane| {
                    matches!(
                        &pane.at.scheme,
                        Scheme::Ssh {
                            session: pane_session,
                            ..
                        } if *pane_session == session
                    )
                })
                .map(|pane| (tab.id, pane.id, pane.listing.generation))
        }) else {
            return;
        };
        let storage = self.storage.clone();
        let lookup_at = at.clone();
        let job_uids = missing_uids.clone();
        let job_gids = missing_gids.clone();
        let work = Box::new(move || {
            let names = storage
                .lookup_ids(&lookup_at, &job_uids, &job_gids)
                .unwrap_or_default();
            IoReply::Owners {
                tab: tab_id,
                pane: pane_id,
                session,
                names,
                generation,
            }
        });
        let io = self.property_io_adapter();
        io.submit(IoJob {
            tab: tab_id,
            pane: pane_id,
            session,
            generation,
            work,
        });
        if io.submitted() {
            self.absorb_io(&io);
            let requested = self.property_requested.entry(session).or_default();
            requested.0.extend(missing_uids);
            requested.1.extend(missing_gids);
        }
    }

    /// Rebuild the properties panel with the cached names of its session.
    pub(super) fn refresh_properties_panel(&mut self) {
        let names = crate::properties::properties_session(&self.state)
            .and_then(|session| self.property_names.get(&session).cloned())
            .unwrap_or_default();
        self.properties = PropertiesPanel::with_names(&self.state, &names);
    }

    /// Drop the cached owner names of one session on reconnect (R-12, R-15).
    pub(super) fn clear_property_names(&mut self, session: SshSession) {
        self.property_names.remove(&session);
        self.property_requested.remove(&session);
        if self.state.properties_open {
            self.refresh_properties_panel();
        }
    }
}

impl Root {
    /// Send the checksum list through the clipboard seam (R-117).
    ///
    /// A missing `wl-copy` program shows one error notice.
    fn copy_checksums(&mut self) {
        let clipboard = bower_core::register::WaylandClipboard;
        match self.checksum.copy(&clipboard) {
            Ok(Some(())) => {}
            Ok(None) => self.notify_error("the desktop holds no wl-copy program"),
            Err(error) => self.notify_error(error.to_string()),
        }
    }

    /// Run one history row from a pointer click, like `Enter` (R-179).
    pub(super) fn click_history_row(&mut self, index: usize) {
        let now = Instant::now();
        self.note_search_activity(now);
        let last = self.history.rows.len().saturating_sub(1);
        self.history.cursor = index.min(last);
        self.run_history_row();
        self.sync_prewarm_change(now);
    }

    /// Send the action of the cursor row and stop at the first failed step
    /// (R-129, A-24).
    ///
    /// The walk waits on the task tick between two plan steps. A failed step
    /// clears the rest of the walk.
    fn run_history_row(&mut self) {
        let Some(action) = self.history.action() else {
            return;
        };
        let id = if action.redo {
            bower_core::CommandId("file:redo")
        } else {
            bower_core::CommandId("file:undo")
        };
        self.state.pending_undo_redo = action.redo;
        self.state.pending_undo_walk =
            bower_core::commands::history_walk_ids(&self.state.undo, action.redo, action.steps);
        self.state.pending_undo_task = None;
        if !self.run_step(id) {
            self.state.pending_undo_walk.clear();
            self.state.pending_undo_redo = false;
            self.state.pending_undo_task = None;
        }
        self.refresh_overlays();
    }

    /// Run one palette row from a pointer click, like `Enter` (R-179).
    pub(super) fn click_palette_row(&mut self, index: usize) {
        let now = Instant::now();
        self.note_search_activity(now);
        let last = self.palette.rows.len().saturating_sub(1);
        self.palette.cursor = index.min(last);
        self.palette.follow();
        self.state.palette_cursor = self.palette.cursor;
        self.run_palette_row();
        self.sync_prewarm_change(now);
    }

    /// Run the palette row or the `:` line (R-84).
    fn run_palette_row(&mut self) {
        let query = self.state.palette_query.clone();
        let line = if query.trim_start().starts_with(':') {
            palette::parse_line(&query)
        } else {
            None
        };
        let run = match &line {
            Some((name, arguments)) => {
                if name == "tab:select"
                    && let Some(index) = arguments
                        .first()
                        .and_then(|text| text.parse::<usize>().ok())
                {
                    self.state.tab_select = index.saturating_sub(1);
                }
                self.command_id(name)
            }
            None => self
                .palette
                .selected()
                .map(|row| bower_core::CommandId(row.id)),
        };
        // The palette closes before the command draws its own view (R-83).
        self.state.palette_open = false;
        self.overlay = self.derive_overlay();
        let args = line.as_ref().map(|(_, arguments)| arguments.clone());
        let Some(id) = run else {
            self.notify_error("the command line names no command");
            return;
        };
        self.stale = true;
        if self.run_nav_ux_command(id, args.as_deref()) {
            return;
        }
        match line {
            Some((_, arguments)) if !arguments.is_empty() => {
                let text = arguments.join(" ");
                self.run_with_text(id, &text);
            }
            _ => {
                self.run_command(id, None);
            }
        }
    }
}

impl Root {
    /// The key path of the open input row (R-70, R-83).
    pub(super) fn input_key(&mut self, key: &str) -> Option<bool> {
        if self.input.as_ref().is_some_and(|spec| spec.confirm) {
            self.confirm_input_key(key)
        } else {
            self.text_input_key(key)
        }
    }

    /// The key path of a confirm row (R-70, R-115).
    fn confirm_input_key(&mut self, key: &str) -> Option<bool> {
        match key {
            "Esc" => Some(self.cancel_input()),
            "Enter" => Some(self.submit_enter(true)),
            other if other.chars().count() == 1 => Some(self.submit_confirm(other)),
            _ => None,
        }
    }

    /// The key path of a typed input row (R-70).
    fn text_input_key(&mut self, key: &str) -> Option<bool> {
        if key == "Esc" {
            return Some(self.cancel_input());
        }
        if key == "Enter" {
            return Some(self.submit_enter(false));
        }
        if key == "Paste" {
            self.paste_input();
            return Some(true);
        }
        let (text, cursor) = edit_text(&self.input_text, self.input_cursor, key)?;
        self.input_text = text;
        self.input_cursor = cursor;
        Some(true)
    }

    /// Insert the system clipboard text at the caret (R-70).
    ///
    /// A missing `wl-paste` program or a clipboard error shows one notice.
    /// Line breaks drop, because the input row holds one line.
    fn paste_input(&mut self) {
        let clipboard = Arc::clone(&self.clipboard);
        match clipboard.paste() {
            Ok(Some(text)) => {
                let clean: String = text
                    .chars()
                    .filter(|ch| *ch != '\r' && *ch != '\n')
                    .collect();
                if clean.is_empty() {
                    return;
                }
                let (new_text, cursor) = insert_pasted(&self.input_text, self.input_cursor, &clean);
                self.input_text = new_text;
                self.input_cursor = cursor;
            }
            Ok(None) => self.notify_error("the desktop holds no wl-paste program"),
            Err(error) => self.notify_error(error.to_string()),
        }
    }

    /// Close the input row without an answer (R-70).
    fn cancel_input(&mut self) -> bool {
        self.input = None;
        let origin = self.input_origin.take();
        self.retry_task = None;
        self.input_text.clear();
        self.input_cursor = 0;
        self.input_hover = None;
        self.overlay = self.derive_overlay();
        if origin
            .as_ref()
            .is_some_and(|id| id.as_str() == super::drag::DRAG_DROP_COMMAND)
        {
            self.pending_drop = None;
            return true;
        }
        let id = bower_core::CommandId("input:cancel");
        self.run_command(id, None);
        true
    }

    /// Send the typed text of the input row (R-70).
    fn submit_enter(&mut self, confirm: bool) -> bool {
        let text = std::mem::take(&mut self.input_text);
        let text = if confirm && text.is_empty() {
            "no".to_string()
        } else {
            text
        };
        self.submit_input(text);
        true
    }

    /// Send the first key of a confirm row as its answer (R-70, R-115).
    fn submit_confirm(&mut self, key: &str) -> bool {
        let yes = key.eq_ignore_ascii_case("y");
        self.submit_input(if yes { "yes" } else { "no" }.to_string());
        true
    }

    /// Send one input answer to the command that asked (R-70).
    fn submit_input(&mut self, text: String) {
        let Some(spec) = self.input.take() else {
            return;
        };
        let Some(id) = self.input_origin.take() else {
            return;
        };
        self.input_text.clear();
        self.input_cursor = 0;
        self.input_hover = None;
        self.overlay = self.derive_overlay();
        if id.as_str() == super::drag::DRAG_DROP_COMMAND {
            self.submit_drag_conflict(&text);
            return;
        }
        let answer = Answer::new(spec.prompt, text);
        self.run_command(id, Some(&answer));
    }

    /// The registry id of one command name (R-84).
    fn command_id(&self, name: &str) -> Option<bower_core::CommandId> {
        self.dispatcher
            .registry
            .iter()
            .map(|command| command.id())
            .find(|id| id.as_str() == name)
    }
}

/// Route one key to the open search surface before every other handler
/// (R-202, R-206, R-207, R-208, D-209).
///
/// The open recursive modal consumes every key. The open current dialog
/// consumes every key. An active session consumes only the exact unmodified
/// `n` and `p` keys, and ends on any other key so the normal key path runs
/// (D-199, A-83).
fn search_key(root: &mut Root, press: &KeyPress<'_>) -> bool {
    if root.search_modal_open() {
        recursive_modal_key(root, press);
        return true;
    }
    if root.search_dialog_open() {
        search_dialog_key(root, press);
        return true;
    }
    if root.search_session_active() {
        let plain = !press.ctrl && !press.alt && !press.shift;
        if plain && press.key == "n" {
            root.search_next();
            return true;
        }
        if plain && press.key == "p" {
            root.search_previous();
            return true;
        }
        root.end_search_session();
    }
    false
}

/// Apply one key to the open recursive or content modal (R-208, R-211 to
/// R-215, R-10).
///
/// `Esc` closes the result context menu before the modal. `Ctrl+Enter` opens
/// the selected row in a new tab, `Alt+Enter` opens it in a split, and any
/// other chord changes nothing.
fn recursive_modal_key(root: &mut Root, press: &KeyPress<'_>) {
    if press.key == "Esc" && root.close_search_menu() {
        return;
    }
    let _ = root.close_search_menu();
    if press.ctrl && !press.alt && press.key == "Enter" {
        let _ = root.open_search_target(SearchOpenTarget::NewTab);
        return;
    }
    if press.alt && !press.ctrl && press.key == "Enter" {
        let _ = root.open_search_target(SearchOpenTarget::SplitPane);
        return;
    }
    if press.ctrl || press.alt {
        return;
    }
    match press.key {
        "Esc" => root.close_search(),
        "Enter" => {
            root.open_recursive_selected();
        }
        "Up" => {
            root.recursive_previous();
        }
        "Down" => {
            root.recursive_next();
        }
        "Backspace" => {
            root.pop_recursive_query();
        }
        "Space" | " " => {
            root.push_recursive_query(" ");
        }
        key if key.chars().count() == 1 => {
            root.push_recursive_query(key);
        }
        _ => {}
    }
}

/// Apply one key to the open current dialog (R-202, R-205, R-207).
fn search_dialog_key(root: &mut Root, press: &KeyPress<'_>) {
    if press.ctrl && !press.alt && press.key == "Enter" {
        root.select_all_current();
        return;
    }
    if press.ctrl || press.alt {
        return;
    }
    match press.key {
        "Esc" => root.close_search(),
        "Enter" => {
            root.confirm_current();
        }
        "Backspace" => {
            root.pop_search_query();
        }
        "Space" | " " => {
            root.push_search_query(" ");
        }
        key if key.chars().count() == 1 => {
            root.push_search_query(key);
        }
        _ => {}
    }
}

/// Close the preview child on `Esc` or `q` while the bower window holds the
/// keyboard (R-99).
fn close_preview_key(root: &mut Root, press: &KeyPress<'_>) -> bool {
    if matches!(press.key, "Esc" | "q")
        && !press.ctrl
        && !press.alt
        && let Some(child) = root.preview_child.take()
    {
        child.close();
        return true;
    }
    false
}

/// Clear the mark set and the register on `Esc` with no overlay (R-25, R-109).
fn clear_marks_key(root: &mut Root, press: &KeyPress<'_>) -> bool {
    if press.key == "Esc"
        && !press.ctrl
        && !press.alt
        && (!root.state.marks.is_empty() || !root.state.register.is_empty())
    {
        root.state.marks.clear();
        root.state.register.clear();
        root.mark_anchor = None;
        root.stale = true;
        return true;
    }
    false
}

/// Press one chord on the dispatcher of the focus section (design section 9,
/// D-32).
fn press_chord(root: &mut Root, press: &KeyPress<'_>) -> Option<(Step, Option<u32>)> {
    let Ok(key) = PlatformKey::parse(press.key) else {
        return None;
    };
    let key_digit = key.as_str().chars().last().and_then(|c| c.to_digit(10));
    let chord = Chord {
        mods: Mods {
            ctrl: press.ctrl,
            alt: press.alt,
            shift: press.shift,
            sup: false,
        },
        key,
    };
    root.dispatcher.section = if root.state.focus == FocusId::Sidebar {
        bower_core::Section::Sidebar
    } else {
        bower_core::Section::Mgr
    };
    let step = root.dispatcher.press(chord);
    if std::env::var_os("BOWER_KEY_LOG").is_some() {
        eprintln!("bower step: {step:?}");
    }
    Some((step, key_digit))
}

/// Apply one keymap step to the state and the views (design section 9, R-42).
fn apply_step(root: &mut Root, step: Step, key_digit: Option<u32>) -> bool {
    match step {
        Step::Prefix => {
            root.start_hint(Instant::now());
            true
        }
        Step::Run(id) => {
            root.prompt = None;
            root.clear_hint();
            // A numbered tab chord sets the index first (R-43, R-56).
            if id.as_str() == "tab:select"
                && let Some(digit) = key_digit
            {
                root.state.tab_select = digit.saturating_sub(1) as usize;
            }
            // The keyboard open uses the focused region target and anchor
            // (R-181, D-174).
            if id.as_str() == "input:context-menu" {
                root.open_keyboard_menu();
            }
            if root.run_nav_ux_command(id, None) {
                return true;
            }
            let before = root.state.focus;
            let handled = root.run_command(id, None);
            if id.as_str() == "focus:up" {
                root.sync_breadcrumb_cursor_after_focus(before);
            }
            handled
        }
        Step::Miss => {
            root.clear_hint();
            root.prompt = None;
            false
        }
    }
}

/// Add one frame step to the hint timer, and ask for the next frame while the
/// panel stays closed (D-60, N-11).
pub(super) fn walk_hint(entity: Entity<Root>, window: &mut Window, cx: &mut App) {
    entity.update(cx, |root, cx| {
        root.tick_hint(Instant::now());
        cx.notify();
    });
    if entity.read(cx).hint_walking() {
        window.on_next_frame(move |window, cx| walk_hint(entity, window, cx));
    }
}

/// Read the key name and shift flag of one window key event (design section
/// 3.7, D-51).
///
/// A printable key reads `key_char`, so `.` and `,` reach the keymap. The
/// function falls back to `key_name` for a named key.
pub(super) fn key_of_event(event: &KeyDownEvent) -> (String, bool) {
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
        _ => key_name(&keystroke.key, keystroke.modifiers.shift),
    }
}

/// The app name of one platform key name (design section 3.7).
fn named_key(name: &str) -> &str {
    for &(key, value) in NAMED_KEYS {
        if key == name {
            return value;
        }
    }
    name
}

/// Read one gpui key name as a `PlatformKey` name and a shift flag.
///
/// gpui names the named keys in lower case. It reports a shifted letter as a
/// lower-case letter with the shift flag. `PlatformKey` holds `Esc`, `PageUp`,
/// and an upper-case letter (design section 3.7).
pub fn key_name(key: &str, shift: bool) -> (String, bool) {
    let named = named_key(key);
    let letter = named.chars().count() == 1
        && named
            .chars()
            .next()
            .is_some_and(|first| first.is_ascii_alphabetic());
    if shift && letter {
        (named.to_ascii_uppercase(), false)
    } else {
        (named.to_string(), shift)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bower_core::{AppState, Pane, Tab};
    use bower_fs::{Local, Storage};
    use bower_shared::{Listing, Location, PaneId, TabId};

    use crate::root::test_root;
    use crate::root::test_root_over;

    fn simple_root() -> Root {
        let at = Location::new_local("/tmp/one");
        let listing = Listing::empty(at, 0);
        test_root(AppState::new(Tab::new(
            TabId(1),
            Pane::new(PaneId(1), listing),
        )))
    }

    fn pane(root: &Root) -> &Pane {
        root.state
            .active_tab()
            .and_then(Tab::focused)
            .expect("the focused pane")
    }

    fn pane_mut(root: &mut Root) -> &mut Pane {
        root.state
            .active_tab_mut()
            .and_then(Tab::focused_mut)
            .expect("the focused pane")
    }

    #[test]
    fn ctrl_l_and_ctrl_h_cycle_focus_in_one_pane_mode() {
        let mut root = simple_root();
        root.state.sidebar.collapsed = false;
        root.state.focus = FocusId::Pane(PaneId(1));
        assert!(root.on_key("l", true, false, false));
        assert_eq!(root.state.focus, FocusId::Sidebar);
        assert!(!root.path_bar.active);
        assert!(root.on_key("h", true, false, false));
        assert_eq!(root.state.focus, FocusId::Pane(PaneId(1)));
        assert!(!root.path_bar.active);
    }

    #[test]
    fn ctrl_k_and_ctrl_j_move_between_pane_and_breadcrumb() {
        let mut root = simple_root();
        root.state.focus = FocusId::Pane(PaneId(1));
        assert!(root.on_key("k", true, false, false));
        assert_eq!(root.state.focus, FocusId::Breadcrumb(PaneId(1)));
        let last = root.breadcrumb_segments(PaneId(1)).len() - 1;
        assert_eq!(pane(&root).breadcrumb_cursor, last);
        let count = root.breadcrumb_item_count(PaneId(1));
        assert!(root.on_key("l", false, false, false));
        assert_eq!(pane(&root).breadcrumb_cursor, last + 1);
        assert!(root.on_key("h", false, false, false));
        assert_eq!(pane(&root).breadcrumb_cursor, last);
        for _ in 0..count + 2 {
            assert!(root.on_key("l", false, false, false));
        }
        assert_eq!(pane(&root).breadcrumb_cursor, count - 1);
        for _ in 0..count + 2 {
            assert!(root.on_key("h", false, false, false));
        }
        assert_eq!(pane(&root).breadcrumb_cursor, 0);
        assert!(root.on_key("j", true, false, false));
        assert_eq!(root.state.focus, FocusId::Pane(PaneId(1)));
    }

    #[test]
    fn breadcrumb_enter_navigates_and_esc_exits_path_bar() {
        let dir = tempfile::tempdir().expect("the test directory");
        let storage = Local::new();
        let base = Location::new_local(dir.path());
        let child = base.join("alpha");
        storage.create_dir(&child).unwrap();
        let mut root = test_root_over(&storage, &child);
        root.state.focus = FocusId::Breadcrumb(PaneId(1));
        let segments = root.breadcrumb_segments(PaneId(1));
        let parent = segments.len() - 2;
        pane_mut(&mut root).breadcrumb_cursor = parent;
        assert!(root.on_key("Enter", false, false, false));
        assert_eq!(root.state.focus, FocusId::Pane(PaneId(1)));
        assert_eq!(pane(&root).at, base);

        root.state.focus = FocusId::Breadcrumb(PaneId(1));
        let segments = root.breadcrumb_segments(PaneId(1));
        pane_mut(&mut root).breadcrumb_cursor = segments.len() - 1;
        assert!(root.on_key("Enter", false, false, false));
        assert!(root.path_bar.active);
        assert_eq!(root.state.focus, FocusId::Breadcrumb(PaneId(1)));
        assert!(root.on_key("Esc", false, false, false));
        assert!(!root.path_bar.active);
        assert_eq!(root.state.focus, FocusId::Breadcrumb(PaneId(1)));
        assert!(root.on_key("Esc", false, false, false));
        assert_eq!(root.state.focus, FocusId::Pane(PaneId(1)));

        root.state.focus = FocusId::Breadcrumb(PaneId(1));
        let count = root.breadcrumb_segments(PaneId(1)).len();
        pane_mut(&mut root).breadcrumb_cursor = count + 3;
        assert!(root.on_key("Enter", false, false, false));
        assert_eq!(root.overlay, Overlay::ViewSettings);
        assert!(root.view_settings.as_ref().is_some_and(|state| state.open));
    }

    #[test]
    fn icons_and_columns_view_keys_move_the_cursor() {
        let dir = tempfile::tempdir().expect("the test directory");
        let storage = Local::new();
        let base = Location::new_local(dir.path());
        storage.write(&base.join("a.txt"), b"").unwrap();
        storage.write(&base.join("b.txt"), b"").unwrap();
        storage.write(&base.join("c.txt"), b"").unwrap();
        let child = base.join("sub");
        storage.create_dir(&child).unwrap();
        storage.write(&child.join("in.txt"), b"").unwrap();
        let mut root = test_root_over(&storage, &base);
        pane_mut(&mut root).view_mode = ViewMode::Icons;
        pane_mut(&mut root).cursor = 0;
        assert!(root.on_key("l", false, false, false));
        assert_eq!(pane(&root).cursor, 1);
        assert!(root.on_key("h", false, false, false));
        assert_eq!(pane(&root).cursor, 0);
        assert!(root.on_key("j", false, false, false));
        assert_eq!(pane(&root).cursor, 1);
        assert!(root.on_key("k", false, false, false));
        assert_eq!(pane(&root).cursor, 0);

        pane_mut(&mut root).view_mode = ViewMode::Columns;
        let index = pane(&root)
            .listing
            .entries
            .iter()
            .position(|entry| entry.name_lossy() == "sub")
            .expect("the sub directory");
        pane_mut(&mut root).cursor = index;
        root.state.focus = FocusId::Pane(PaneId(1));
        assert!(root.on_key("Enter", false, false, false));
        assert_eq!(pane(&root).at, child);
        assert!(!pane(&root).columns_trail.is_empty());
        assert!(root.on_key("h", false, false, false));
        assert_eq!(pane(&root).at, base);
    }
}
