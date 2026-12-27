//! Selection sync, list rebuild, pane list, and view rebuild.

use std::ffi::OsString;
use std::sync::Arc;
use std::time::Instant;

use bower_config::{DetailsColumn, LineMode, Theme, ViewMode};
use bower_core::{
    AppState, ColumnSlice, CommandId, FocusId, NameQuery, Pane, PlaceKind, SidebarSection,
};
use bower_fs::SortKey;
use bower_shared::{Entry, Kind, Listing, Location, PaneId, Scheme};

use crate::gpui_prelude::component::IndexPath;
use crate::gpui_prelude::component::list::ListState;
use crate::gpui_prelude::{App, Context, Entity, ScrollDelta, ScrollStrategy, Window};
use crate::menu::{self, MenuTarget};
use crate::pane::{PaneDelegate, PanePointerSink, PaneRowClick, PaneView, RowSource};
use crate::surface;
use crate::tabbar::{TabBar, chips};

use super::model::{
    focus_pane, focus_pane_mut, other_leaf, palette_context_of, pane_mut_by_id, revision_of,
    row_count, row_source,
};
use super::preview::lock_value;
use super::{PropertyMetadata, Root, ViewSettingsState};

impl Root {
    /// The left press on one sidebar row (R-8, R-173, D-168).
    ///
    /// The press names the sidebar as the region and the row as the cursor.
    /// The same press opens the place in the focused pane, and the row stays
    /// selected.
    pub fn click_sidebar(&mut self, index: usize) {
        let now = Instant::now();
        self.note_search_activity(now);
        self.end_search_session();
        if index >= self.state.sidebar.places.len() {
            return;
        }
        self.state.focus = FocusId::Sidebar;
        self.state.sidebar.cursor = index;
        self.sidebar.focused = true;
        self.stale = true;
        self.open_place(index);
        self.sync_prewarm_change(now);
    }

    /// Collapse or expand one sidebar section from a pointer heading, saving
    /// the new collapse state (R-15, C-2, D-2).
    pub fn toggle_sidebar_section(&mut self, section: SidebarSection) {
        bower_core::sidebar::toggle_section(&mut self.state.sidebar, section);
        self.persist_sidebar();
        self.stale = true;
    }

    /// The middle press on one sidebar row opens its place in a new tab
    /// (R-11, C-2).
    pub fn middle_click_sidebar(&mut self, index: usize) {
        let now = Instant::now();
        self.note_search_activity(now);
        self.end_search_session();
        if index >= self.state.sidebar.places.len() {
            return;
        }
        self.state.focus = FocusId::Sidebar;
        self.state.sidebar.cursor = index;
        self.sidebar.focused = true;
        self.stale = true;
        self.run_command(CommandId("sidebar:open-in-new-tab"), None);
        self.sidebar.focused = self.state.focus == FocusId::Sidebar;
        self.sync_prewarm_change(now);
    }

    /// The eject control press on one device row unmounts or ejects its mount
    /// (R-13, C-2).
    pub fn eject_sidebar_device(&mut self, index: usize, eject: bool) {
        let now = Instant::now();
        self.note_search_activity(now);
        self.end_search_session();
        if self
            .state
            .sidebar
            .places
            .get(index)
            .is_none_or(|place| place.kind != PlaceKind::Device)
        {
            return;
        }
        self.state.focus = FocusId::Sidebar;
        self.state.sidebar.cursor = index;
        self.sidebar.focused = true;
        self.stale = true;
        let id = if eject {
            CommandId("device:eject")
        } else {
            CommandId("device:unmount")
        };
        self.run_command(id, None);
        self.sync_prewarm_change(now);
    }

    /// Move one sidebar row inside its section and save the new order
    /// (R-7, C-2, D-2).
    pub fn reorder_sidebar(&mut self, from: usize, to: usize) -> bool {
        if !bower_core::sidebar::move_in_section(&mut self.state.sidebar, from, to) {
            return false;
        }
        self.persist_sidebar();
        self.persist_sidebar_rows();
        self.stale = true;
        true
    }

    /// The right press on one sidebar row (R-174).
    ///
    /// The press selects and focuses the row without opening it, then opens
    /// the row menu at the pointer.
    pub fn right_click_sidebar(&mut self, index: usize, at: (f32, f32)) {
        self.note_search_activity(Instant::now());
        self.end_search_session();
        if index >= self.state.sidebar.places.len() {
            return;
        }
        self.state.focus = FocusId::Sidebar;
        self.state.sidebar.cursor = index;
        self.sidebar.focused = true;
        self.stale = true;
        let target = menu::target_of_place(&self.state.sidebar, index);
        self.open_menu(target, at);
    }

    /// Open one context menu at a window pointer position (R-181, D-174).
    pub fn open_menu(&mut self, target: MenuTarget, at: (f32, f32)) {
        self.clear_overlays();
        self.state.menu_open = true;
        self.state.menu_cursor = 0;
        self.menu_first = 0;
        self.menu_hover = None;
        self.menu_target = target;
        self.menu_anchor = Some(at);
        self.stale = true;
        self.overlay = self.derive_overlay();
        self.note_search_change(Instant::now());
    }

    /// Open the context menu from the focused region (R-181, D-174).
    pub fn open_keyboard_menu(&mut self) {
        let target = self.keyboard_menu_target();
        let (at, width) = self.keyboard_menu_geometry();
        self.open_menu(target, at);
        self.menu_keyboard = true;
        self.menu_width = width;
    }

    /// The left press on one tab chip (R-178).
    ///
    /// The press selects the tab through `tab:select`.
    pub fn click_tab(&mut self, index: usize) {
        let now = Instant::now();
        self.note_search_activity(now);
        self.end_search_session();
        self.select_tab(index);
        self.sync_prewarm_change(now);
    }

    /// The middle press on one tab chip (R-178).
    ///
    /// `tab:close` acts on the active tab, so the press selects the chip first.
    pub fn middle_click_tab(&mut self, index: usize) {
        let now = Instant::now();
        self.note_search_activity(now);
        self.end_search_session();
        if index >= self.state.tabs.len() {
            return;
        }
        self.select_tab(index);
        self.run_command(CommandId("tab:close"), None);
        self.sync_prewarm_change(now);
    }

    /// The right press on one tab chip (R-178).
    ///
    /// The press selects the chip, then opens the tab-chip menu at the
    /// pointer.
    pub fn right_click_tab(&mut self, index: usize, at: (f32, f32)) {
        self.note_search_activity(Instant::now());
        self.end_search_session();
        if index >= self.state.tabs.len() {
            return;
        }
        self.select_tab(index);
        self.open_menu(MenuTarget::TabChip(index), at);
    }

    /// The right press on the empty tab bar (R-178).
    pub fn right_click_tab_bar(&mut self, at: (f32, f32)) {
        self.note_search_activity(Instant::now());
        self.end_search_session();
        self.open_menu(MenuTarget::TabBar, at);
    }

    /// Put one tab index in the state and run `tab:select` (R-178, N-34).
    pub(super) fn select_tab(&mut self, index: usize) {
        let now = Instant::now();
        self.note_search_activity(now);
        self.end_search_session();
        if index >= self.state.tabs.len() {
            return;
        }
        self.state.tab_select = index;
        self.stale = true;
        self.run_command(CommandId("tab:select"), None);
        self.sync_prewarm_change(now);
    }

    /// The press on one row of the pane list (R-72, D-47).
    ///
    /// The press names the pane as the region and the row as the app cursor.
    /// True means the state changed.
    pub fn click_row(&mut self, index: usize) -> bool {
        self.note_search_activity(Instant::now());
        self.end_search_session();
        let Some(id) = focus_pane(&self.state).map(|pane| pane.id) else {
            return false;
        };
        self.click_row_in(id, index)
    }

    /// The left click on one row of one pane (R-175).
    ///
    /// The click names the pane as the region, gives the pane the tab focus,
    /// and puts the app cursor on the row. True means the state changed.
    pub fn click_row_in(&mut self, pane_id: PaneId, index: usize) -> bool {
        let now = Instant::now();
        self.note_search_activity(now);
        self.end_search_session();
        let (row_moved, pane_focus_moved) = {
            let Some(tab) = self.state.active_tab_mut() else {
                return false;
            };
            let Some(pane) = tab.panes.get_mut(&pane_id) else {
                return false;
            };
            if pane.listing.entries.is_empty() {
                return false;
            }
            let cursor = index.min(pane.listing.entries.len() - 1);
            let row_moved = pane.cursor != cursor;
            pane.cursor = cursor;
            let pane_focus_moved = tab.focus != pane_id;
            tab.focus = pane_id;
            (row_moved, pane_focus_moved)
        };
        let focus_moved = self.state.focus != FocusId::Pane(pane_id);
        self.state.focus = FocusId::Pane(pane_id);
        self.sidebar.focused = false;
        self.stale = true;
        self.sync_prewarm_change(now);
        row_moved || focus_moved || pane_focus_moved
    }

    /// Give the focus to one pane without moving its cursor (R-176).
    fn focus_pane_region(&mut self, pane_id: PaneId) -> bool {
        let pane_focus_moved = {
            let Some(tab) = self.state.active_tab_mut() else {
                return false;
            };
            if !tab.panes.contains_key(&pane_id) {
                return false;
            }
            let moved = tab.focus != pane_id;
            tab.focus = pane_id;
            moved
        };
        let focus_moved = self.state.focus != FocusId::Pane(pane_id);
        self.state.focus = FocusId::Pane(pane_id);
        self.sidebar.focused = false;
        if pane_focus_moved || focus_moved {
            self.stale = true;
        }
        pane_focus_moved || focus_moved
    }

    /// The action of one pane row left click (R-175, R-185, R-198, R-199,
    /// R-200, AG-30).
    ///
    /// A plain single click sets the range anchor. A plain click on an
    /// unmarked row clears every mark and answers true. A click with no mark
    /// to clear answers false, because the kit selection and
    /// `sync_list_selection` own the selection. A double click runs
    /// `pane:enter` one time. A `Shift` click marks the range from the anchor,
    /// and a `Ctrl` click toggles the mark of the row.
    pub fn pane_row_click(&mut self, pane_id: PaneId, index: usize, action: PaneRowClick) -> bool {
        let now = Instant::now();
        self.note_search_activity(now);
        self.end_search_session();
        let changed = match action {
            PaneRowClick::Selection => self.set_mark_anchor(pane_id, index),
            PaneRowClick::RangeMark => self.range_mark_pane(pane_id, index),
            PaneRowClick::ToggleMark => self.toggle_pane_mark(pane_id, index),
            PaneRowClick::Enter => self.enter_pane_row(pane_id, index),
        };
        if action == PaneRowClick::Enter {
            self.sync_prewarm_change(now);
        }
        changed
    }

    /// Apply one pane row left click and rebuild the views (R-175, R-185,
    /// R-198, R-199, R-200).
    pub fn handle_pane_row_click(
        &mut self,
        pane_id: PaneId,
        index: usize,
        action: PaneRowClick,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.pane_row_click(pane_id, index, action) && self.needs_rebuild() {
            self.rebuild_views(window, cx);
        }
        cx.notify();
    }

    /// Set the range anchor to one pane row (R-198, R-200).
    ///
    /// A plain click on an unmarked row clears every mark and answers true.
    /// A click on a marked row keeps the marks, and an empty mark set keeps
    /// its answer false.
    fn set_mark_anchor(&mut self, pane_id: PaneId, index: usize) -> bool {
        let Some(at) = self.pane_entry_at(pane_id, index) else {
            return false;
        };
        let marked = self.state.marks.contains(&at);
        self.mark_anchor = Some(at);
        if marked || self.state.marks.is_empty() {
            return false;
        }
        self.state.marks.clear();
        self.stale = true;
        true
    }

    /// Mark every row from the anchor to one pane row, inclusive (R-198).
    ///
    /// The anchor is the stored mark anchor when that row is in the pane.
    /// Otherwise the first marked row in the pane is the anchor, and the
    /// cursor is the last fallback. The call keeps the anchor when it comes
    /// from the stored field, and moves it to the range start otherwise.
    fn range_mark_pane(&mut self, pane_id: PaneId, index: usize) -> bool {
        let Some((pane_at, entries, cursor)) = self.pane_rows(pane_id) else {
            return false;
        };
        if index >= entries.len() {
            return false;
        }
        let location_of = |entry: &Entry| pane_at.join(&entry.name);
        let anchor_in_pane = self.mark_anchor.as_ref().and_then(|anchor| {
            entries
                .iter()
                .position(|entry| &location_of(entry) == anchor)
        });
        let anchor_index = anchor_in_pane
            .or_else(|| {
                entries
                    .iter()
                    .position(|entry| self.state.marks.contains(&location_of(entry)))
            })
            .unwrap_or_else(|| cursor.min(entries.len() - 1));
        let start = anchor_index.min(index);
        let end = anchor_index.max(index);
        for entry in &entries[start..=end] {
            self.state.marks.insert(location_of(entry));
        }
        if anchor_in_pane.is_none() {
            self.mark_anchor = Some(location_of(&entries[start]));
        }
        self.click_row_in(pane_id, index);
        self.stale = true;
        true
    }

    /// Toggle the mark of one row and move the cursor to it (R-185, R-199).
    ///
    /// A new mark sets the anchor when the pane holds no anchor. The removal
    /// of the anchor row moves the anchor to the first remaining mark.
    fn toggle_pane_mark(&mut self, pane_id: PaneId, index: usize) -> bool {
        let Some((pane_at, entries, _)) = self.pane_rows(pane_id) else {
            return false;
        };
        let Some(entry) = entries.get(index) else {
            return false;
        };
        let at = pane_at.join(&entry.name);
        self.click_row_in(pane_id, index);
        let marked = self.state.marks.toggle(at.clone());
        if marked {
            let anchor_present = self.mark_anchor.as_ref().is_some_and(|anchor| {
                entries
                    .iter()
                    .any(|entry| &pane_at.join(&entry.name) == anchor)
            });
            if !anchor_present {
                self.mark_anchor = Some(at);
            }
        } else if self.mark_anchor.as_ref() == Some(&at) {
            self.mark_anchor = entries
                .iter()
                .map(|entry| pane_at.join(&entry.name))
                .find(|location| self.state.marks.contains(location));
        }
        self.stale = true;
        true
    }

    /// Run `pane:enter` on one row of one pane (R-175).
    fn enter_pane_row(&mut self, pane_id: PaneId, index: usize) -> bool {
        if self.pane_entry_at(pane_id, index).is_none() {
            return false;
        }
        self.click_row_in(pane_id, index);
        self.run_command(CommandId("pane:enter"), None)
    }

    /// The location of one row of one pane.
    fn pane_entry_at(&self, pane_id: PaneId, index: usize) -> Option<Location> {
        let tab = self.state.active_tab()?;
        let pane = tab.panes.get(&pane_id)?;
        let entry = pane.listing.entries.get(index)?;
        Some(pane.at.join(&entry.name))
    }

    /// The location, rows, and cursor of one pane.
    fn pane_rows(&self, pane_id: PaneId) -> Option<(Location, Arc<[Entry]>, usize)> {
        let tab = self.state.active_tab()?;
        let pane = tab.panes.get(&pane_id)?;
        Some((pane.at.clone(), pane.listing.entries.clone(), pane.cursor))
    }

    /// The right press on one pane row (R-176).
    ///
    /// An unmarked row takes the cursor and the focus first. A marked row
    /// keeps its marks and its cursor, and still opens the row menu. True
    /// means the row exists and the menu opens.
    pub fn right_click_pane_row(&mut self, pane_id: PaneId, index: usize, at: (f32, f32)) -> bool {
        self.note_search_activity(Instant::now());
        self.end_search_session();
        let Some((target, marked)) = self.pane_row_target(pane_id, index) else {
            return false;
        };
        if marked {
            self.focus_pane_region(pane_id);
        } else {
            self.click_row_in(pane_id, index);
        }
        self.open_menu(target, at);
        true
    }

    /// Apply one pane row right click and rebuild the views (R-176).
    pub fn handle_right_click_pane_row(
        &mut self,
        pane_id: PaneId,
        index: usize,
        at: (f32, f32),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.right_click_pane_row(pane_id, index, at) && self.needs_rebuild() {
            self.rebuild_views(window, cx);
        }
        cx.notify();
    }

    /// The target and mark state of one pane row (R-176, R-182).
    fn pane_row_target(&self, pane_id: PaneId, index: usize) -> Option<(MenuTarget, bool)> {
        let tab = self.state.active_tab()?;
        let pane = tab.panes.get(&pane_id)?;
        let entry = pane.listing.entries.get(index)?;
        let at = pane.at.join(&entry.name);
        let target = target_of_entry(entry, &at);
        let marked = self.state.marks.contains(&at);
        Some((target, marked))
    }

    /// The right press on the empty area of one pane (R-176).
    ///
    /// The pane takes the focus without a cursor move, and the background
    /// menu opens at the pointer.
    pub fn right_click_pane_empty(&mut self, pane_id: PaneId, at: (f32, f32)) -> bool {
        self.note_search_activity(Instant::now());
        self.end_search_session();
        let exists = self
            .state
            .active_tab()
            .is_some_and(|tab| tab.panes.contains_key(&pane_id));
        if !exists {
            return false;
        }
        self.focus_pane_region(pane_id);
        self.open_menu(MenuTarget::PaneEmpty, at);
        true
    }

    /// Move the cursor of one pane by one wheel delta (R-177, D-169).
    ///
    /// A wheel line moves the cursor by one row. A pixel delta divides by the
    /// theme row height and rounds. The cursor clamps to the row range. True
    /// means the cursor moved.
    pub fn scroll_pane(&mut self, pane_id: PaneId, delta: ScrollDelta) -> bool {
        let pane_style = surface::resolve(&self.theme, "pane");
        let steps = wheel_row_steps(delta, crate::pane::row_height(&pane_style));
        let Some(tab) = self.state.active_tab_mut() else {
            return false;
        };
        let Some(pane) = tab.panes.get_mut(&pane_id) else {
            return false;
        };
        let old = pane.cursor;
        let next = if steps >= 0 {
            old.saturating_add(steps as usize)
        } else {
            old.saturating_sub(steps.unsigned_abs() as usize)
        };
        let cursor = pane.listing.clamp_cursor(next);
        pane.cursor = cursor;
        if cursor != old {
            self.stale = true;
            true
        } else {
            false
        }
    }
}

/// The cursor row step of one wheel delta (R-177, D-169).
///
/// A positive delta moves the wheel up, so the cursor steps up. A negative
/// delta moves the wheel down, so the cursor steps down.
pub fn wheel_row_steps(delta: ScrollDelta, row_height: f32) -> i32 {
    let rows = match delta {
        ScrollDelta::Lines(point) => point.y.round(),
        ScrollDelta::Pixels(point) => {
            if row_height <= 0.0 {
                return 0;
            }
            (point.y.as_f32() / row_height).round()
        }
    };
    -(rows as i32)
}

/// The context-menu target of one pane row (R-176, R-182).
///
/// A remote file keeps the plain file target. The remote menu offers no
/// archive entry (R-14, NG-2).
pub(super) fn target_of_entry(entry: &Entry, at: &Location) -> MenuTarget {
    if entry.kind == Kind::Dir {
        return MenuTarget::PaneFolder;
    }
    let archive_allowed = !matches!(at.scheme, Scheme::Ssh { .. });
    if entry.kind == Kind::File && archive_allowed && bower_core::preview::is_archive(at) {
        return MenuTarget::PaneArchive;
    }
    if entry.kind == Kind::File && entry.perms.is_some_and(|perms| perms.mode & 0o111 != 0) {
        return MenuTarget::PaneExecutable;
    }
    MenuTarget::PaneFile
}

impl Root {
    /// Open the place of one sidebar row in the focused pane (R-8, R-163,
    /// R-164).
    ///
    /// A folder place reads its directory through the storage seam. A file
    /// favorite reads its parent folder and selects the file. The more row
    /// opens the full favorite-file list overlay.
    fn open_place(&mut self, index: usize) {
        let Some(place) = self.state.sidebar.places.get(index).cloned() else {
            return;
        };
        match place.kind {
            PlaceKind::FavoriteFile => self.open_file_favorite(&place.at),
            PlaceKind::FavoriteFilesMore => {
                self.state.favorite_files_open = true;
                self.state.favorite_files_cursor = 0;
                self.state.palette_open = false;
                self.state.tasks_open = false;
                self.state.undo_history_open = false;
                self.state.properties_open = false;
                self.state.menu_open = false;
                self.overlay = self.derive_overlay();
            }
            PlaceKind::Fixed | PlaceKind::Device | PlaceKind::Server | PlaceKind::Favorite => {
                self.open_folder_place(place.at)
            }
        }
    }

    /// Open one folder place in the focused pane (R-8).
    ///
    /// The call reads the folder through the storage seam, so a missing
    /// directory gives one notice and no move.
    fn open_folder_place(&mut self, to: Location) {
        if self.start_local_navigation(to.clone(), None) {
            return;
        }
        if matches!(to.scheme, Scheme::Ssh { .. }) {
            let _ = self.submit_remote_open(&to, None);
            return;
        }
        let listing = match self.storage.read_dir(&to) {
            Ok(listing) => listing,
            Err(error) => {
                self.notify_error(error.to_string());
                return;
            }
        };
        let Some(pane) = focus_pane_mut(&mut self.state) else {
            return;
        };
        let id = pane.id;
        prepare_columns_trail(pane, &to);
        pane.move_to(to, listing);
        self.state.focus = FocusId::Pane(id);
        self.sidebar.focused = false;
    }

    /// Open one row of the full favorite-file list (R-164, R-165).
    ///
    /// The call reads the file favorite at `index` and closes the overlay. It
    /// then reveals the file in its parent folder. A missing index changes
    /// nothing, so Enter on an empty list does nothing.
    pub fn open_favorite_file(&mut self, index: usize) {
        let now = Instant::now();
        self.note_search_activity(now);
        let Some(place) = self.state.sidebar.favorite_files.get(index).cloned() else {
            return;
        };
        self.state.favorite_files_open = false;
        self.stale = true;
        self.open_file_favorite(&place.at);
        self.overlay = self.derive_overlay();
        self.sync_prewarm_change(now);
    }

    /// Open the parent folder of one file favorite and put the cursor on the
    /// file (R-163).
    fn open_file_favorite(&mut self, at: &Location) {
        let Some(parent) = at.parent() else {
            self.notify_error("the favorite file holds no parent");
            return;
        };
        let name = at.file_name().map(|name| name.to_os_string());
        if matches!(parent.scheme, Scheme::Ssh { .. }) {
            let _ = self.submit_remote_open(&parent, name);
            return;
        }
        if self.start_local_navigation(parent.clone(), name.clone()) {
            return;
        }
        let listing = match self.storage.read_dir(&parent) {
            Ok(listing) => listing,
            Err(error) => {
                self.notify_error(error.to_string());
                return;
            }
        };
        let Some(pane) = focus_pane_mut(&mut self.state) else {
            return;
        };
        let id = pane.id;
        prepare_columns_trail(pane, &parent);
        pane.move_to(parent, listing);
        if let Some(index) = name.and_then(|name| {
            pane.listing
                .entries
                .iter()
                .position(|entry| entry.name == name)
        }) {
            pane.cursor = index;
        }
        self.state.focus = FocusId::Pane(id);
        self.sidebar.focused = false;
    }
}

impl Root {
    /// Read the row selection of the kit and apply it to the state (R-72,
    /// D-47, R-175).
    ///
    /// The kit sets its own selection on a press and on an arrow key. The
    /// root moves the app cursor and the focus when that selection differs
    /// from the app cursor. The second pane of a split uses its own list.
    /// True means the state changed.
    pub(super) fn sync_list_selection(&mut self, cx: &App) -> bool {
        let Some(focused_id) = focus_pane(&self.state).map(|pane| pane.id) else {
            return false;
        };
        if let Some(list) = &self.list
            && let Some(index) = list.read(cx).selected_index().map(|path| path.row)
        {
            let pane = self
                .state
                .active_tab()
                .and_then(|tab| tab.panes.get(&focused_id));
            if pane.is_some_and(|pane| pane.view_mode != ViewMode::Icons)
                && pane.is_some_and(|pane| pane.cursor != index)
            {
                return self.click_row_in(focused_id, index);
            }
        }
        let Some((id, list)) = &self.second else {
            return false;
        };
        let Some(index) = list.read(cx).selected_index().map(|path| path.row) else {
            return false;
        };
        let changed = self
            .state
            .active_tab()
            .and_then(|tab| tab.panes.get(id))
            .is_some_and(|pane| pane.view_mode != ViewMode::Icons && pane.cursor != index);
        if changed {
            return self.click_row_in(*id, index);
        }
        false
    }

    /// Give the keyboard focus to the region under the app focus.
    ///
    /// The pane list holds the gpui focus. A sidebar region blurs it, so
    /// `Enter` reaches the root listener. A pane region gives the focus back.
    pub(super) fn sync_keyboard_focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        // The list keeps no gpui focus. It consumes `Enter` and a typed
        // character, and the root listener then never sees the key. The root
        // element holds the focus, so every chord reaches one place (D-50).
        if let Some(handle) = &self.root_focus {
            window.focus(handle, cx);
        }
    }
}

impl Root {
    /// True when the drawn views no longer match the state (R-4).
    ///
    /// A command run marks the views stale. A state change from another seam
    /// moves the revision or the row count. Both cases rebuild the views.
    pub(super) fn needs_rebuild(&self) -> bool {
        if self.stale
            || self.revision != revision_of(&self.state)
            || self.rows != row_count(&self.state)
        {
            return true;
        }
        let panes = self
            .state
            .active_tab()
            .map(|tab| tab.root.leaves().len())
            .unwrap_or(0);
        let built = (panes > 1) == self.second.is_some();
        !built || (self.list.is_none() && focus_pane(&self.state).is_some())
    }
}

impl Root {
    /// Build the pane list of the focused pane of the active tab (R-4).
    ///
    /// The method clamps the cursor first, so a shorter listing keeps the
    /// cursor inside the rows. The kit then scrolls the list to the cursor
    /// row, so a directory enter shows the new rows.
    pub fn rebuild_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sync_list_facts();
        let linemode = self.state.linemode;
        let theme = self.theme.clone();
        let Some(focus) = focus_pane(&self.state).cloned() else {
            self.list = None;
            self.second = None;
            return;
        };
        let focused = matches!(self.state.focus, FocusId::Pane(_)) && self.window_active;
        let existing = self.list.clone();
        let highlight = self.pane_search_highlight(&focus);
        let spec = PaneListSpec {
            state: &self.state,
            pane: &focus,
            linemode,
            focused,
            theme: &theme,
            highlight,
        };
        self.list = Some(Self::pane_list(existing, spec, window, cx));
        // The second pane of a split draws beside the focused pane (R-11).
        self.rebuild_second_list(&focus, window, cx);
        self.sync_drag_lists(cx);
    }

    /// Clamp the cursor and record the facts of the drawn list (R-4).
    fn sync_list_facts(&mut self) {
        if let Some(pane) = focus_pane_mut(&mut self.state) {
            pane.clamp_cursor();
        }
        self.revision = revision_of(&self.state);
        self.rows = row_count(&self.state);
        self.stale = false;
    }

    /// Build or update the list of the second pane of a split (R-11).
    fn rebuild_second_list(&mut self, focus: &Pane, window: &mut Window, cx: &mut Context<Self>) {
        let linemode = self.state.linemode;
        let theme = self.theme.clone();
        let other = self.state.active_tab().and_then(|tab| {
            let id = other_leaf(tab, focus.id)?;
            tab.panes.get(&id).cloned()
        });
        let Some(pane) = other else {
            self.second = None;
            return;
        };
        let existing = self
            .second
            .as_ref()
            .filter(|(id, _)| *id == pane.id)
            .map(|(_, list)| list.clone());
        let highlight = self.pane_search_highlight(&pane);
        let spec = PaneListSpec {
            state: &self.state,
            pane: &pane,
            linemode,
            focused: false,
            theme: &theme,
            highlight,
        };
        let list = Self::pane_list(existing, spec, window, cx);
        self.second = Some((pane.id, list));
    }

    /// Build or update the list of one pane (design section 5).
    ///
    /// The entity lives for the window lifetime. A key press swaps the row
    /// source in place. A new entity on each press costs a layout pass, and the
    /// window stops answering.
    fn pane_list(
        existing: Option<Entity<ListState<PaneDelegate>>>,
        spec: PaneListSpec<'_>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<ListState<PaneDelegate>> {
        let pane = spec.pane;
        let cursor = pane.cursor;
        let pane_id = pane.id;
        let source = pane_row_source(spec.state, pane, spec.linemode, spec.highlight);
        let pane_style = surface::resolve(spec.theme, "pane");
        let drag_style = surface::resolve(spec.theme, "drag");
        let root = cx.weak_entity();
        let selection_row = pane_selection_row(
            (
                existing.as_ref(),
                cursor,
                pane.view_mode,
                &pane_style,
                window,
            ),
            cx,
        );
        if let Some(list) = existing {
            let update = ListUpdate {
                source,
                pane_style,
                drag_style,
                focused: spec.focused,
                pane_id,
                selection_row,
                root,
            };
            update_existing_list(&list, update, window, cx);
            return list;
        }
        let list = PaneView {
            rows: source,
            surface: pane_style,
            drag: drag_style,
            focused: spec.focused,
        }
        .state(window, cx);
        list.update(cx, |state, cx| {
            state.delegate_mut().pointer = Some(PanePointerSink::new(root, pane_id));
            apply_list_selection(state, (spec.focused, selection_row), window, cx);
        });
        list
    }

    /// Rebuild the sidebar, the tab bar, and the pane list from the state
    /// (design sections 5, 6, and 7).
    pub fn rebuild_views(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // A page step moves half a viewport, as vim does (R-3).
        let height = window.viewport_size().height.as_f32();
        let pane_style = surface::resolve(&self.theme, "pane");
        let half = (height / crate::pane::row_height(&pane_style) / 2.0) as usize;
        self.state.page_rows = half.max(1);
        // The palette reads the place of the focused pane on this frame (N-23).
        self.palette_context = palette_context_of(&self.state);
        self.refresh_overlays();
        self.ensure_property_metadata();
        self.apply_property_mime_to_panel();
        let focused = self.state.focus == FocusId::Sidebar && self.window_active;
        self.sync_sidebar_view(focused);
        self.tabbar = TabBar::new(
            chips(&self.state.tabs, self.state.active, &[]),
            self.theme.clone(),
        );
        self.rebuild_list(window, cx);
        self.built = true;
    }
}

/// The list row that holds one pane cursor (R-2, R-4, D-4).
fn pane_selection_row(
    input: (
        Option<&Entity<ListState<PaneDelegate>>>,
        usize,
        ViewMode,
        &crate::surface::ResolvedSurface,
        &Window,
    ),
    cx: &App,
) -> usize {
    let (existing, cursor, view_mode, style, window) = input;
    let cols = existing
        .map(|list| list.read_with(cx, |state, _| state.delegate().grid_columns()))
        .unwrap_or_else(|| {
            crate::pane::grid_columns_for_surface(window.viewport_size().width.as_f32(), style)
        });
    crate::pane::selection_row(view_mode, cursor, cols)
}

/// One existing list update (R-2 to R-4, D-54).
struct ListUpdate {
    source: RowSource,
    pane_style: crate::surface::ResolvedSurface,
    drag_style: crate::surface::ResolvedSurface,
    focused: bool,
    pane_id: PaneId,
    selection_row: usize,
    root: crate::gpui_prelude::WeakEntity<Root>,
}

/// Update one existing pane list in place (R-2 to R-4, D-54).
fn update_existing_list(
    list: &Entity<ListState<PaneDelegate>>,
    update: ListUpdate,
    window: &mut Window,
    cx: &mut Context<Root>,
) {
    list.update(cx, |state, cx| {
        let delegate = state.delegate_mut();
        delegate.source = update.source;
        delegate.surface = update.pane_style;
        delegate.drag = update.drag_style;
        // The focus tint belongs to the delegate, so a region move
        // must swap it too (D-55).
        delegate.focused = update.focused;
        delegate.pointer = Some(PanePointerSink::new(update.root, update.pane_id));
        apply_list_selection(state, (update.focused, update.selection_row), window, cx);
        // A delegate swap changes the row count, so the list itself
        // must repaint. Without this call the old rows stay (D-54).
        cx.notify();
    });
}

/// Build the row source of one pane with its local account names (R-3).
fn pane_row_source(
    state: &AppState,
    pane: &Pane,
    linemode: LineMode,
    highlight: Option<NameQuery>,
) -> RowSource {
    let source = row_source(state, pane, linemode).with_highlight(highlight);
    if matches!(pane.at.scheme, Scheme::Local) {
        source.with_owner_names(bower_fs::owner_names_for(&pane.listing.entries))
    } else {
        source
    }
}

/// Put the kit selection and scroll on one list row (R-2, R-4, D-57).
fn apply_list_selection(
    state: &mut ListState<PaneDelegate>,
    (focused, selection_row): (bool, usize),
    window: &mut Window,
    cx: &mut Context<ListState<PaneDelegate>>,
) {
    // The kit paints `list_active` through its selected index, so an
    // unfocused pane holds no selection and shows the quiet tint (D-57).
    let selection = focused.then(|| IndexPath::new(selection_row));
    state.set_selected_index(selection, window, cx);
    state.scroll_to_item(
        IndexPath::new(selection_row),
        ScrollStrategy::Nearest,
        window,
        cx,
    );
}

/// The facts of one pane list draw (design section 5).
struct PaneListSpec<'a> {
    state: &'a AppState,
    pane: &'a Pane,
    linemode: LineMode,
    focused: bool,
    theme: &'a Theme,
    highlight: Option<NameQuery>,
}

/// One snapshot of the focused pane before a command run (R-4).
pub(super) struct ColumnsSnapshot {
    pane: PaneId,
    at: Location,
    listing: Listing,
    cursor: usize,
    trail: Vec<ColumnSlice>,
}

/// True when `ancestor` is a strict ancestor of `target` in one scheme.
fn is_strict_ancestor(ancestor: &Location, target: &Location) -> bool {
    ancestor.scheme == target.scheme
        && ancestor.path != target.path
        && target.path.starts_with(&ancestor.path)
}

/// The current column of one Miller trail calculation (R-4).
struct CurrentColumn<'a> {
    at: &'a Location,
    listing: &'a Listing,
    cursor: usize,
}

/// Build the Miller trail from one cached trail and one current column (R-4).
fn columns_trail_after(
    trail: &[ColumnSlice],
    current: CurrentColumn<'_>,
    target: &Location,
) -> Vec<ColumnSlice> {
    let mut out: Vec<ColumnSlice> = trail
        .iter()
        .filter(|slice| is_strict_ancestor(&slice.at, target))
        .cloned()
        .collect();
    if is_strict_ancestor(current.at, target) {
        out.push(ColumnSlice {
            at: current.at.clone(),
            listing: current.listing.clone(),
            cursor: current.cursor,
        });
    }
    out
}

/// Build the Miller trail for one navigation from `pane` to `target` (R-4).
pub(super) fn columns_trail_for(pane: &Pane, target: &Location) -> Vec<ColumnSlice> {
    columns_trail_after(
        &pane.columns_trail,
        CurrentColumn {
            at: &pane.at,
            listing: &pane.listing,
            cursor: pane.cursor,
        },
        target,
    )
}

/// Put the cursor on one named entry of one pane (R-4).
pub(super) fn select_pane_name(pane: &mut Pane, name: Option<&std::ffi::OsStr>) {
    let Some(name) = name else {
        return;
    };
    let Some(index) = pane
        .listing
        .entries
        .iter()
        .position(|entry| entry.name.as_os_str() == name)
    else {
        return;
    };
    pane.cursor = index;
}

/// Build the ancestor columns for a pane that enters Columns view in place (R-4).
fn columns_trail_from_back_stack(pane: &Pane) -> Vec<ColumnSlice> {
    let mut listings: Vec<_> = pane
        .back_stack
        .iter()
        .filter(|listing| is_strict_ancestor(&listing.at, &pane.at))
        .collect();
    listings.sort_by_key(|listing| listing.at.path.components().count());
    let mut trail: Vec<ColumnSlice> = Vec::new();
    for listing in listings {
        if trail.iter().any(|slice| slice.at == listing.at) {
            continue;
        }
        let child = pane
            .at
            .path
            .strip_prefix(&listing.at.path)
            .ok()
            .and_then(|rest| rest.components().next())
            .map(|part| part.as_os_str().to_string_lossy().into_owned());
        let cursor = child
            .and_then(|name| {
                listing
                    .entries
                    .iter()
                    .position(|entry| entry.name_lossy() == name)
            })
            .unwrap_or(0);
        trail.push(ColumnSlice {
            at: listing.at.clone(),
            listing: listing.clone(),
            cursor,
        });
    }
    trail
}

/// Update one pane trail before a direct directory move (R-4).
pub(super) fn prepare_columns_trail(pane: &mut Pane, target: &Location) {
    if pane.view_mode == ViewMode::Columns && pane.at != *target {
        pane.columns_trail = columns_trail_for(pane, target);
    }
}

/// One pane by its id across every tab.
fn pane_ref(state: &AppState, id: PaneId) -> Option<&Pane> {
    state
        .tabs
        .iter()
        .flat_map(|tab| tab.panes.values())
        .find(|pane| pane.id == id)
}

/// The cached entry kind of one property item (R-7).
fn property_entry_kind(state: &AppState, at: &Location) -> Option<Kind> {
    state
        .tabs
        .iter()
        .flat_map(|tab| tab.panes.values())
        .find_map(|pane| {
            pane.full
                .iter()
                .chain(pane.listing.entries.iter())
                .find(|entry| pane.listing.at.join(&entry.name) == *at)
                .map(|entry| entry.kind)
        })
}

/// Detect the MIME type of one property item (R-7, N-1).
fn detect_property_mime(at: &Location) -> Option<(Location, String)> {
    bower_fs::mime::detect_mime(&at.path, false).map(|mime| (at.clone(), mime))
}

/// Compute the folder size of one property item (R-7, N-1).
fn property_folder_size(storage: &dyn bower_fs::Storage, at: &Location) -> Option<(Location, u64)> {
    bower_fs::folder_size(storage, at)
        .ok()
        .map(|size| (at.clone(), size))
}

impl Root {
    /// Focus one pane and keep `Tab::focus` in sync (R-4, C-1).
    pub(super) fn focus_pane_synced(&mut self, pane_id: PaneId) -> bool {
        let Some(tab) = self.state.active_tab_mut() else {
            return false;
        };
        if !tab.panes.contains_key(&pane_id) {
            return false;
        }
        tab.focus = pane_id;
        self.state.focus = FocusId::Pane(pane_id);
        self.sidebar.focused = false;
        true
    }

    /// Update the Miller trail of one pane as if it moves to `target` (R-4).
    pub fn sync_columns_trail(&mut self, pane_id: PaneId, target: &Location) -> bool {
        let Some(pane) = pane_mut_by_id(&mut self.state, pane_id) else {
            return false;
        };
        if pane.view_mode != ViewMode::Columns {
            return false;
        }
        let trail = columns_trail_for(pane, target);
        if pane.columns_trail == trail {
            return false;
        }
        pane.columns_trail = trail;
        self.stale = true;
        true
    }

    /// Snapshot the focused pane before a command run (R-4).
    pub(super) fn columns_snapshot(&self) -> Option<ColumnsSnapshot> {
        let pane = focus_pane(&self.state)?;
        if pane.view_mode != ViewMode::Columns {
            return None;
        }
        Some(ColumnsSnapshot {
            pane: pane.id,
            at: pane.at.clone(),
            listing: pane.listing.clone(),
            cursor: pane.cursor,
            trail: pane.columns_trail.clone(),
        })
    }

    /// Update the Miller trail after a command moved the focused pane (R-4).
    pub(super) fn sync_columns_after_command(&mut self, before: Option<ColumnsSnapshot>) -> bool {
        let Some(before) = before else {
            return false;
        };
        let Some(pane) = pane_mut_by_id(&mut self.state, before.pane) else {
            return false;
        };
        if pane.view_mode != ViewMode::Columns || pane.at == before.at {
            return false;
        }
        let trail = columns_trail_after(
            &before.trail,
            CurrentColumn {
                at: &before.at,
                listing: &before.listing,
                cursor: before.cursor,
            },
            &pane.at,
        );
        if pane.columns_trail == trail {
            return false;
        }
        pane.columns_trail = trail;
        self.stale = true;
        true
    }

    /// Move one pane to one location through the background read path or the
    /// storage seam (R-4, R-8).
    fn navigate_pane_to(
        &mut self,
        pane_id: PaneId,
        to: Location,
        select_name: Option<OsString>,
    ) -> bool {
        if pane_ref(&self.state, pane_id).is_none() || !self.focus_pane_synced(pane_id) {
            self.notify_error("the pane is gone");
            return false;
        }
        if self.start_pane_navigation(pane_id, to.clone(), select_name.clone()) {
            return true;
        }
        if matches!(to.scheme, Scheme::Ssh { .. }) {
            return self.submit_remote_open(&to, select_name);
        }
        let listing = match self.storage.read_dir(&to) {
            Ok(listing) => listing,
            Err(error) => {
                self.notify_error(error.to_string());
                return false;
            }
        };
        let Some(pane) = pane_mut_by_id(&mut self.state, pane_id) else {
            return false;
        };
        prepare_columns_trail(pane, &to);
        pane.move_to(to, listing);
        select_pane_name(pane, select_name.as_deref());
        self.stale = true;
        self.record_frecency_visits();
        true
    }

    /// Open one row of one Miller column (R-4).
    pub fn open_column_entry(&mut self, pane_id: PaneId, column: usize, row: usize) -> bool {
        self.column_entry_action(pane_id, column, row, false)
    }

    /// Activate one row of the active Miller column by keyboard (R-4).
    ///
    /// A file dispatches `pane:enter`, like `Enter` in the Details view.
    pub fn activate_column_entry(&mut self, pane_id: PaneId, column: usize, row: usize) -> bool {
        self.column_entry_action(pane_id, column, row, true)
    }

    /// Apply one Miller column entry press (R-4).
    fn column_entry_action(
        &mut self,
        pane_id: PaneId,
        column: usize,
        row: usize,
        open_file: bool,
    ) -> bool {
        let Some(pane) = pane_ref(&self.state, pane_id) else {
            return false;
        };
        let trail_len = pane.columns_trail.len();
        if column > trail_len {
            return false;
        }
        if column == trail_len {
            let Some(entry) = pane.listing.entries.get(row).cloned() else {
                return false;
            };
            if entry.kind == Kind::Dir {
                if !self.focus_pane_synced(pane_id) {
                    return false;
                }
                self.click_row_in(pane_id, row);
                return self.run_command(CommandId("pane:enter"), None);
            }
            self.click_row_in(pane_id, row);
            if open_file {
                return self.run_command(CommandId("pane:enter"), None);
            }
            return true;
        }
        let slice = pane.columns_trail[column].clone();
        let Some(entry) = slice.listing.entries.get(row).cloned() else {
            return false;
        };
        match entry.kind {
            Kind::Dir => {
                let target = slice.at.join(&entry.name);
                self.navigate_pane_to(pane_id, target, None)
            }
            _ => self.navigate_pane_to(pane_id, slice.at, Some(entry.name)),
        }
    }

    /// Move one Miller pane to its parent column and select the child column
    /// (R-4).
    pub fn navigate_column_parent(&mut self, pane_id: PaneId) -> bool {
        let Some(pane) = pane_ref(&self.state, pane_id) else {
            return false;
        };
        let Some(parent) = pane.at.parent() else {
            return false;
        };
        let select = pane.at.file_name().map(|name| name.to_os_string());
        self.navigate_pane_to(pane_id, parent, select)
    }
}

impl Root {
    /// Open the view-settings popover for one pane (R-2, R-3, R-13).
    pub fn open_view_settings(&mut self, pane_id: PaneId, anchor: (f32, f32)) -> bool {
        if pane_ref(&self.state, pane_id).is_none() {
            return false;
        }
        self.clear_overlays();
        self.view_settings = Some(ViewSettingsState {
            open: true,
            pane: pane_id,
            cursor: 0,
            anchor,
            hover: None,
        });
        self.stale = true;
        self.overlay = self.derive_overlay();
        true
    }

    /// Close the view-settings popover (R-2, R-3, R-13).
    pub fn close_view_settings(&mut self) -> bool {
        let was_open = self.view_settings.take().is_some_and(|state| state.open);
        if was_open {
            self.stale = true;
            self.overlay = self.derive_overlay();
        }
        was_open
    }

    /// Switch one pane to a view mode (R-2).
    pub fn toggle_view_mode(&mut self, pane_id: PaneId, mode: ViewMode) -> bool {
        let Some(pane) = pane_mut_by_id(&mut self.state, pane_id) else {
            return false;
        };
        if pane.view_mode == mode {
            return false;
        }
        pane.view_mode = mode;
        if mode == ViewMode::Columns {
            if pane.columns_trail.is_empty() {
                pane.columns_trail = columns_trail_from_back_stack(pane);
            }
        } else {
            pane.columns_trail.clear();
        }
        self.stale = true;
        true
    }

    /// Toggle one `Details` column and answer its new enabled state (R-3).
    pub fn toggle_details_column(&mut self, pane_id: PaneId, column: DetailsColumn) -> bool {
        let Some(pane) = pane_mut_by_id(&mut self.state, pane_id) else {
            return false;
        };
        let enabled = pane.toggle_details_column(column);
        self.stale = true;
        enabled
    }

    /// Set one sort key, or reverse the sort when the key is active (R-13).
    pub fn toggle_sort_key(&mut self, pane_id: PaneId, key: SortKey) -> bool {
        let Some(pane) = pane_mut_by_id(&mut self.state, pane_id) else {
            return false;
        };
        if pane.sort == key {
            pane.reverse = !pane.reverse;
        } else {
            pane.sort = key;
        }
        pane.resort();
        self.stale = true;
        true
    }

    /// Flip the sort direction of one pane (R-13).
    pub fn toggle_sort_reverse(&mut self, pane_id: PaneId) -> bool {
        let Some(pane) = pane_mut_by_id(&mut self.state, pane_id) else {
            return false;
        };
        pane.reverse = !pane.reverse;
        pane.resort();
        self.stale = true;
        true
    }

    /// Flip the directories-first sort of one pane (R-13).
    pub fn toggle_dirs_first(&mut self, pane_id: PaneId) -> bool {
        let Some(pane) = pane_mut_by_id(&mut self.state, pane_id) else {
            return false;
        };
        pane.sort_options.dirs_first = !pane.sort_options.dirs_first;
        pane.resort();
        self.stale = true;
        true
    }

    /// Flip the hidden-file filter of one pane (R-13).
    pub fn toggle_show_hidden(&mut self, pane_id: PaneId) -> bool {
        let Some(pane) = pane_mut_by_id(&mut self.state, pane_id) else {
            return false;
        };
        pane.show_hidden = !pane.show_hidden;
        pane.resort();
        self.stale = true;
        true
    }
}

impl Root {
    /// The detected MIME type of one properties item (R-7).
    pub fn property_mime_for(&self, at: &Location) -> Option<&str> {
        self.property_mime.get(at).map(String::as_str)
    }

    /// Start the MIME and folder-size workers for the open properties panel
    /// (R-7, N-1).
    pub fn ensure_property_metadata(&mut self) {
        if !self.state.properties_open || self.property_meta_pending {
            return;
        }
        let (mime_targets, size_targets) = self.property_metadata_targets();
        if mime_targets.is_empty() && size_targets.is_empty() {
            return;
        }
        self.start_property_metadata_worker(mime_targets, size_targets);
    }

    /// The property items that still need MIME or folder-size metadata (R-7).
    fn property_metadata_targets(&self) -> (Vec<Location>, Vec<Location>) {
        let mut mimes = Vec::new();
        let mut sizes = Vec::new();
        for at in &self.state.properties {
            let kind = property_entry_kind(&self.state, at);
            let is_dir = kind == Some(Kind::Dir);
            if !is_dir && !self.property_mime.contains_key(at) {
                mimes.push(at.clone());
            }
            if is_dir
                && matches!(at.scheme, Scheme::Local)
                && !self.state.dir_sizes.contains_key(at)
            {
                sizes.push(at.clone());
            }
        }
        (mimes, sizes)
    }

    /// Spawn the one properties metadata worker (R-7, N-1).
    fn start_property_metadata_worker(
        &mut self,
        mime_targets: Vec<Location>,
        size_targets: Vec<Location>,
    ) {
        self.property_meta_generation = self.property_meta_generation.wrapping_add(1);
        let generation = self.property_meta_generation;
        let slot = Arc::clone(&self.property_meta_slot);
        let storage = Arc::clone(&self.storage);
        *lock_value(&self.property_meta_slot) = None;
        self.property_meta_pending = true;
        let built = std::thread::Builder::new()
            .name("bower-property-meta".to_string())
            .spawn(move || {
                let mimes = mime_targets
                    .iter()
                    .filter_map(detect_property_mime)
                    .collect();
                let sizes = size_targets
                    .iter()
                    .filter_map(|at| property_folder_size(storage.as_ref(), at))
                    .collect();
                *lock_value(&slot) = Some(PropertyMetadata {
                    generation,
                    mimes,
                    sizes,
                });
            });
        if let Err(error) = built {
            self.property_meta_pending = false;
            self.notify_error(format!("the property lookup starts no worker: {error}"));
        }
    }

    /// Apply the one finished properties metadata reply (R-7, N-1).
    pub fn poll_property_metadata(&mut self) -> bool {
        let Some(done) = lock_value(&self.property_meta_slot).take() else {
            return false;
        };
        if done.generation != self.property_meta_generation {
            return false;
        }
        self.property_meta_pending = false;
        let mut changed = false;
        for (at, mime) in done.mimes {
            if self.property_mime.insert(at, mime).is_none() {
                changed = true;
            }
        }
        for (at, size) in done.sizes {
            self.state.dir_sizes.insert(at, size);
            changed = true;
        }
        if changed {
            if self.state.properties_open {
                self.refresh_properties_panel();
                self.apply_property_mime_to_panel();
            }
            self.stale = true;
        }
        changed
    }

    /// Copy one properties field value through the clipboard seam (R-7).
    pub fn copy_property_value(&mut self, label: &str, value: &str) -> bool {
        match self.clipboard.copy(value) {
            Ok(Some(())) => true,
            Ok(None) => {
                self.notify_error(format!(
                    "cannot copy {label}: the desktop holds no wl-copy program"
                ));
                false
            }
            Err(error) => {
                self.notify_error(format!("cannot copy {label}: {error}"));
                false
            }
        }
    }

    /// Apply the cached MIME type to the open properties panel (R-7).
    pub(super) fn apply_property_mime_to_panel(&mut self) {
        if self.state.properties.len() != 1 {
            return;
        }
        let at = self.state.properties[0].clone();
        let Some(mime) = self.property_mime.get(&at).cloned() else {
            return;
        };
        for field in &mut self.properties.fields {
            if field.label == "Type" {
                field.value = mime.clone();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use bower_core::{AppState, CommandId, Pane, Tab};
    use bower_fs::{Local, Storage};
    use bower_shared::TabId;

    use crate::root::{test_root_over, wait_until};

    use super::*;

    fn open_pane_mut(root: &mut Root) -> &mut Pane {
        root.state
            .active_tab_mut()
            .and_then(Tab::focused_mut)
            .expect("the focused pane")
    }

    fn trail_locations(pane: &Pane) -> Vec<Location> {
        pane.columns_trail
            .iter()
            .map(|slice| slice.at.clone())
            .collect()
    }

    fn focus_name(root: &mut Root, name: &str) {
        let index = focus_pane(&root.state)
            .expect("the pane")
            .listing
            .entries
            .iter()
            .position(|entry| entry.name_lossy() == name)
            .expect("the named row");
        open_pane_mut(root).cursor = index;
    }

    fn enter_named(root: &mut Root, name: &str) {
        focus_name(root, name);
        assert!(root.run_command(CommandId("pane:enter"), None));
    }

    fn refresh_property_metadata(root: &mut Root) {
        root.refresh_overlays();
        root.ensure_property_metadata();
        assert!(root.property_meta_pending);
        assert!(wait_until(|| {
            root.poll_property_metadata();
            !root.property_meta_pending
        }));
    }

    struct ColumnsFixture {
        _dir: tempfile::TempDir,
        storage: Local,
        base: Location,
        a: Location,
        b: Location,
        other: Location,
    }

    fn columns_fixture() -> ColumnsFixture {
        let dir = tempfile::tempdir().expect("the test directory");
        let storage = Local::new();
        let base = Location::new_local(dir.path());
        let a = base.join("a");
        let b = a.join("b");
        let other = base.join("other");
        storage.create_dir(&a).unwrap();
        storage.create_dir(&b).unwrap();
        storage.create_dir(&other).unwrap();
        storage.write(&b.join("leaf.txt"), b"x").unwrap();
        storage.write(&other.join("note.txt"), b"y").unwrap();
        ColumnsFixture {
            _dir: dir,
            storage,
            base,
            a,
            b,
            other,
        }
    }

    #[test]
    fn view_settings_state_opens_and_closes() {
        let dir = tempfile::tempdir().expect("the test directory");
        let storage = Local::new();
        let at = Location::new_local(dir.path());
        let mut root = test_root_over(&storage, &at);
        assert!(root.open_view_settings(PaneId(1), (12.0, 34.0)));
        let state = root.view_settings.as_ref().expect("the popover");
        assert!(state.open);
        assert_eq!(state.pane, PaneId(1));
        assert_eq!(state.cursor, 0);
        assert_eq!(state.anchor, (12.0, 34.0));
        assert!(root.close_view_settings());
        assert!(root.view_settings.is_none());
        assert!(!root.close_view_settings());
    }

    #[test]
    fn view_settings_toggles_change_one_pane_and_resort_it() {
        let dir = tempfile::tempdir().expect("the test directory");
        let storage = Local::new();
        let at = Location::new_local(dir.path());
        storage.write(&at.join("alpha.txt"), b"a").unwrap();
        storage.write(&at.join(".hidden"), b"hh").unwrap();
        storage.create_dir(&at.join("sub")).unwrap();
        let mut root = test_root_over(&storage, &at);
        assert!(root.toggle_view_mode(PaneId(1), ViewMode::Icons));
        assert_eq!(open_pane_mut(&mut root).view_mode, ViewMode::Icons);
        assert!(!root.toggle_view_mode(PaneId(1), ViewMode::Icons));
        assert!(root.toggle_details_column(PaneId(1), DetailsColumn::Permissions));
        assert_eq!(
            open_pane_mut(&mut root).details_columns,
            vec![
                DetailsColumn::Size,
                DetailsColumn::Modified,
                DetailsColumn::Permissions,
            ]
        );
        assert!(!root.toggle_details_column(PaneId(1), DetailsColumn::Permissions));
        assert_eq!(
            open_pane_mut(&mut root).details_columns,
            vec![DetailsColumn::Size, DetailsColumn::Modified]
        );
        assert!(root.toggle_sort_key(PaneId(1), SortKey::Size));
        assert_eq!(open_pane_mut(&mut root).sort, SortKey::Size);
        assert!(!open_pane_mut(&mut root).reverse);
        assert!(root.toggle_sort_key(PaneId(1), SortKey::Size));
        assert!(open_pane_mut(&mut root).reverse);
        assert!(root.toggle_sort_reverse(PaneId(1)));
        assert!(!open_pane_mut(&mut root).reverse);
        assert!(root.toggle_dirs_first(PaneId(1)));
        assert!(open_pane_mut(&mut root).sort_options.dirs_first);
        assert!(root.toggle_show_hidden(PaneId(1)));
        let pane = open_pane_mut(&mut root);
        assert!(pane.show_hidden);
        assert!(
            pane.listing
                .entries
                .iter()
                .any(|entry| entry.name_lossy() == ".hidden")
        );
    }

    #[test]
    fn switching_a_deep_directory_to_columns_builds_the_ancestor_trail() {
        let fixture = columns_fixture();
        let mut root = test_root_over(&fixture.storage, &fixture.base);
        enter_named(&mut root, "a");
        enter_named(&mut root, "b");
        assert_eq!(open_pane_mut(&mut root).at, fixture.b);
        assert!(root.toggle_view_mode(PaneId(1), ViewMode::Columns));
        let pane = open_pane_mut(&mut root);
        assert_eq!(
            trail_locations(pane),
            vec![fixture.base.clone(), fixture.a.clone()]
        );
        assert_eq!(
            pane.columns_trail[0]
                .listing
                .entries
                .get(pane.columns_trail[0].cursor)
                .map(|entry| entry.name_lossy().into_owned()),
            Some("a".to_string())
        );
    }

    #[test]
    fn columns_trail_tracks_enter_and_parent() {
        let fixture = columns_fixture();
        let mut root = test_root_over(&fixture.storage, &fixture.base);
        open_pane_mut(&mut root).view_mode = ViewMode::Columns;
        enter_named(&mut root, "a");
        let pane = open_pane_mut(&mut root);
        assert_eq!(pane.at, fixture.a);
        assert_eq!(pane.columns_trail.len(), 1);
        assert_eq!(pane.columns_trail[0].at, fixture.base);
        enter_named(&mut root, "b");
        let pane = open_pane_mut(&mut root);
        assert_eq!(pane.at, fixture.b);
        assert_eq!(
            trail_locations(pane),
            vec![fixture.base.clone(), fixture.a.clone()]
        );
        assert!(root.navigate_column_parent(PaneId(1)));
        let pane = open_pane_mut(&mut root);
        assert_eq!(pane.at, fixture.a);
        assert_eq!(
            pane.current().map(|entry| entry.name_lossy().into_owned()),
            Some("b".to_string())
        );
        assert_eq!(pane.columns_trail.len(), 1);
        assert_eq!(pane.columns_trail[0].at, fixture.base);
    }

    #[test]
    fn columns_trail_truncates_on_ancestor_click() {
        let fixture = columns_fixture();
        let mut root = test_root_over(&fixture.storage, &fixture.base);
        open_pane_mut(&mut root).view_mode = ViewMode::Columns;
        enter_named(&mut root, "a");
        enter_named(&mut root, "b");
        let other_row = focus_pane(&root.state).expect("the pane").columns_trail[0]
            .listing
            .entries
            .iter()
            .position(|entry| entry.name_lossy() == "other")
            .expect("the other row in the base column");
        assert!(root.open_column_entry(PaneId(1), 0, other_row));
        let pane = open_pane_mut(&mut root);
        assert_eq!(pane.at, fixture.other);
        assert_eq!(pane.columns_trail.len(), 1);
        assert_eq!(pane.columns_trail[0].at, fixture.base);
        let note_row = pane
            .listing
            .entries
            .iter()
            .position(|entry| entry.name_lossy() == "note.txt")
            .expect("the note row");
        let active_column = pane.columns_trail.len();
        assert!(root.open_column_entry(PaneId(1), active_column, note_row));
        let pane = open_pane_mut(&mut root);
        assert_eq!(pane.at, fixture.other);
        assert_eq!(
            pane.current().map(|entry| entry.name_lossy().into_owned()),
            Some("note.txt".to_string())
        );
        let deeper = fixture.other.join("deeper");
        assert!(root.sync_columns_trail(PaneId(1), &deeper));
        let pane = open_pane_mut(&mut root);
        assert_eq!(pane.columns_trail.len(), 2);
        assert_eq!(pane.columns_trail[1].at, fixture.other);
    }

    #[test]
    fn columns_trail_updates_after_an_async_pane_enter() {
        let dir = tempfile::tempdir().expect("the test directory");
        let storage = Local::new();
        let base = Location::new_local(dir.path());
        let sub = base.join("sub");
        storage.create_dir(&sub).unwrap();
        let listing = storage.read_dir(&base).expect("the directory reads");
        let mut handles = crate::root::test_handles();
        handles.async_local_reads = true;
        let mut root = Root::new(
            AppState::new(Tab::new(TabId(1), Pane::new(PaneId(1), listing))),
            Theme::default(),
            handles,
        );
        open_pane_mut(&mut root).view_mode = ViewMode::Columns;
        enter_named(&mut root, "sub");
        assert!(wait_until(|| {
            root.poll_root_mode();
            focus_pane(&root.state).is_some_and(|pane| pane.at == sub)
        }));
        let pane = focus_pane(&root.state).expect("the pane");
        assert_eq!(pane.columns_trail.len(), 1);
        assert_eq!(pane.columns_trail[0].at, base);
    }

    #[test]
    fn properties_metadata_fills_mime_and_async_folder_size() {
        let dir = tempfile::tempdir().expect("the test directory");
        let storage = Local::new();
        let base = Location::new_local(dir.path());
        let sample = base.join("sample.rs");
        let sub = base.join("sub");
        storage.write(&sample, b"fn main() {}\n").unwrap();
        storage.create_dir(&sub).unwrap();
        storage.write(&sub.join("a.bin"), b"12345").unwrap();
        let mut root = test_root_over(&storage, &base);
        root.state.properties = vec![sample.clone()];
        root.state.properties_open = true;
        refresh_property_metadata(&mut root);
        assert_eq!(root.property_mime_for(&sample), Some("text/rust"));
        let type_field = root
            .properties
            .fields
            .iter()
            .find(|field| field.label == "Type")
            .expect("the Type field");
        assert_eq!(type_field.value, "text/rust");
        root.state.properties = vec![sub.clone()];
        refresh_property_metadata(&mut root);
        assert_eq!(root.state.dir_sizes.get(&sub), Some(&5));
        let size_field = root
            .properties
            .fields
            .iter()
            .find(|field| field.label == "Size")
            .expect("the Size field");
        assert_eq!(size_field.value, "5 B");
    }

    struct RecordingClipboard {
        copied: Mutex<Option<String>>,
    }

    impl bower_core::Clipboard for RecordingClipboard {
        fn copy(&self, text: &str) -> bower_shared::Result<Option<()>> {
            *lock_value(&self.copied) = Some(text.to_string());
            Ok(Some(()))
        }

        fn paste(&self) -> bower_shared::Result<Option<String>> {
            Ok(lock_value(&self.copied).clone())
        }
    }

    #[test]
    fn copy_property_value_uses_the_clipboard_seam() {
        let dir = tempfile::tempdir().expect("the test directory");
        let storage = Local::new();
        let at = Location::new_local(dir.path());
        let mut root = test_root_over(&storage, &at);
        let clipboard = Arc::new(RecordingClipboard {
            copied: Mutex::new(None),
        });
        root.clipboard = clipboard.clone();
        assert!(root.copy_property_value("Type", "text/rust"));
        assert_eq!(
            lock_value(&clipboard.copied).clone(),
            Some("text/rust".to_string())
        );
        assert_eq!(root.notifier.snapshot().len(), 0);
    }
}
