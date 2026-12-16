//! Selection sync, list rebuild, pane list, and view rebuild.

use bower_config::{LineMode, Theme};
use bower_core::{AppState, CommandId, FocusId, Pane, PlaceKind};
use bower_shared::Location;

use crate::gpui_prelude::component::IndexPath;
use crate::gpui_prelude::component::list::ListState;
use crate::gpui_prelude::{App, Context, Entity, ScrollStrategy, Window};
use crate::menu::{self, MenuTarget};
use crate::pane::{PaneDelegate, PaneView};
use crate::sidebar::SidebarView;
use crate::tabbar::{TabBar, chips};

use super::Root;
use super::model::{
    focus_pane, focus_pane_mut, other_leaf, palette_context_of, revision_of, row_count, row_source,
};

impl Root {
    /// The left press on one sidebar row (R-8, R-173, D-168).
    ///
    /// The press names the sidebar as the region and the row as the cursor.
    /// The same press opens the place in the focused pane, and the row stays
    /// selected.
    pub fn click_sidebar(&mut self, index: usize) {
        if index >= self.state.sidebar.places.len() {
            return;
        }
        self.state.focus = FocusId::Sidebar;
        self.state.sidebar.cursor = index;
        self.sidebar.focused = true;
        self.stale = true;
        self.open_place(index);
    }

    /// The right press on one sidebar row (R-174).
    ///
    /// The press selects and focuses the row without opening it, then opens
    /// the row menu at the pointer.
    pub fn right_click_sidebar(&mut self, index: usize, at: (f32, f32)) {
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
        self.state.menu_open = true;
        self.state.menu_cursor = 0;
        self.menu_first = 0;
        self.menu_hover = None;
        self.menu_target = target;
        self.menu_anchor = Some(at);
        self.stale = true;
        self.overlay = self.derive_overlay();
    }

    /// The left press on one tab chip (R-178).
    ///
    /// The press selects the tab through `tab:select`.
    pub fn click_tab(&mut self, index: usize) {
        self.select_tab(index);
    }

    /// The middle press on one tab chip (R-178).
    ///
    /// `tab:close` acts on the active tab, so the press selects the chip first.
    pub fn middle_click_tab(&mut self, index: usize) {
        if index >= self.state.tabs.len() {
            return;
        }
        self.select_tab(index);
        self.run_command(CommandId("tab:close"), None);
    }

    /// The right press on one tab chip (R-178).
    ///
    /// The press selects the chip, then opens the tab-chip menu at the
    /// pointer.
    pub fn right_click_tab(&mut self, index: usize, at: (f32, f32)) {
        if index >= self.state.tabs.len() {
            return;
        }
        self.select_tab(index);
        self.open_menu(MenuTarget::TabChip(index), at);
    }

    /// The right press on the empty tab bar (R-178).
    pub fn right_click_tab_bar(&mut self, at: (f32, f32)) {
        self.open_menu(MenuTarget::TabBar, at);
    }

    /// Put one tab index in the state and run `tab:select` (R-178, N-34).
    fn select_tab(&mut self, index: usize) {
        if index >= self.state.tabs.len() {
            return;
        }
        self.state.tab_select = index;
        self.stale = true;
        self.run_command(CommandId("tab:select"), None);
    }

    /// The press on one row of the pane list (R-72, D-47).
    ///
    /// The press names the pane as the region and the row as the app cursor.
    /// True means the state changed.
    pub fn click_row(&mut self, index: usize) -> bool {
        let Some(id) = focus_pane(&self.state).map(|pane| pane.id) else {
            return false;
        };
        let focus_moved = self.state.focus != FocusId::Pane(id);
        let Some(pane) = focus_pane_mut(&mut self.state) else {
            return false;
        };
        if pane.listing.entries.is_empty() {
            return false;
        }
        let cursor = index.min(pane.listing.entries.len() - 1);
        let row_moved = pane.cursor != cursor;
        pane.cursor = cursor;
        self.state.focus = FocusId::Pane(id);
        self.sidebar.focused = false;
        self.stale = true;
        row_moved || focus_moved
    }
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
            PlaceKind::Fixed | PlaceKind::Favorite => self.open_folder_place(place.at),
        }
    }

    /// Open one folder place in the focused pane (R-8).
    ///
    /// The call reads the folder through the storage seam, so a missing
    /// directory gives one notice and no move.
    fn open_folder_place(&mut self, to: Location) {
        if focus_pane(&self.state).is_some_and(|pane| pane.root) {
            self.start_root_read(to, None);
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
        let Some(place) = self.state.sidebar.favorite_files.get(index).cloned() else {
            return;
        };
        self.state.favorite_files_open = false;
        self.stale = true;
        self.open_file_favorite(&place.at);
        self.overlay = self.derive_overlay();
    }

    /// Open the parent folder of one file favorite and put the cursor on the
    /// file (R-163).
    fn open_file_favorite(&mut self, at: &Location) {
        let Some(parent) = at.parent() else {
            self.notify_error("the favorite file holds no parent");
            return;
        };
        let name = at.file_name().map(|name| name.to_os_string());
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
    /// D-47).
    ///
    /// The kit sets its own selection on a press and on an arrow key. The
    /// root moves the app cursor and the focus when that selection differs
    /// from the app cursor. True means the state changed.
    pub(super) fn sync_list_selection(&mut self, cx: &App) -> bool {
        let Some(list) = &self.list else {
            return false;
        };
        let Some(index) = list.read(cx).selected_index().map(|path| path.row) else {
            return false;
        };
        let unread = match focus_pane(&self.state) {
            Some(pane) => pane.cursor != index,
            None => return false,
        };
        if !unread {
            return false;
        }
        self.click_row(index)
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
        let spec = PaneListSpec {
            state: &self.state,
            pane: &focus,
            linemode,
            focused,
            theme: &theme,
        };
        self.list = Some(Self::pane_list(existing, spec, window, cx));
        // The second pane of a split draws beside the focused pane (R-11).
        self.rebuild_second_list(&focus, window, cx);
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
        let spec = PaneListSpec {
            state: &self.state,
            pane: &pane,
            linemode,
            focused: false,
            theme: &theme,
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
        let PaneListSpec {
            state,
            pane,
            linemode,
            focused,
            theme,
        } = spec;
        let cursor = pane.cursor;
        let source = row_source(state, pane, linemode);
        if let Some(list) = existing {
            list.update(cx, |state, cx| {
                state.delegate_mut().source = source;
                // The focus tint belongs to the delegate, so a region move
                // must swap it too (D-55).
                state.delegate_mut().focused = focused;
                // The kit paints `list_active` through its selected index, so an
                // unfocused pane holds no selection and shows the quiet tint (D-57).
                let selection = focused.then(|| IndexPath::new(cursor));
                state.set_selected_index(selection, window, cx);
                state.scroll_to_item(IndexPath::new(cursor), ScrollStrategy::Nearest, window, cx);
                // A delegate swap changes the row count, so the list itself
                // must repaint. Without this call the old rows stay (D-54).
                cx.notify();
            });
            return list;
        }
        let list = PaneView {
            rows: source,
            theme: theme.clone(),
            focused,
        }
        .state(window, cx);
        list.update(cx, |state, cx| {
            // The kit paints `list_active` through its selected index, so an
            // unfocused pane holds no selection and shows the quiet tint (D-57).
            let selection = focused.then(|| IndexPath::new(cursor));
            state.set_selected_index(selection, window, cx);
            state.scroll_to_item(IndexPath::new(cursor), ScrollStrategy::Nearest, window, cx);
        });
        list
    }

    /// Rebuild the sidebar, the tab bar, and the pane list from the state
    /// (design sections 5, 6, and 7).
    pub fn rebuild_views(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // A page step moves half a viewport, as vim does (R-3).
        let height = window.viewport_size().height.as_f32();
        let half = (height / crate::pane::ROW_HEIGHT / 2.0) as usize;
        self.state.page_rows = half.max(1);
        // The palette reads the place of the focused pane on this frame (N-23).
        self.palette_context = palette_context_of(&self.state);
        self.refresh_overlays();
        let focused = self.state.focus == FocusId::Sidebar && self.window_active;
        self.sidebar = SidebarView::new(self.state.sidebar.clone(), focused, self.theme.clone());
        self.tabbar = TabBar::new(
            chips(&self.state.tabs, self.state.active, &[]),
            self.theme.clone(),
        );
        self.rebuild_list(window, cx);
        self.built = true;
    }
}

/// The facts of one pane list draw (design section 5).
struct PaneListSpec<'a> {
    state: &'a AppState,
    pane: &'a Pane,
    linemode: LineMode,
    focused: bool,
    theme: &'a Theme,
}
