//! Selection sync, list rebuild, pane list, and view rebuild.

use std::collections::HashMap;

use bower_config::{LineMode, Theme};
use bower_core::{FocusId, Notice, NoticeKind, Pane};
use bower_shared::Location;

use crate::gpui_prelude::component::IndexPath;
use crate::gpui_prelude::component::list::ListState;
use crate::gpui_prelude::{App, Context, Entity, ScrollStrategy, Window};
use crate::pane::{ClipFlag, PaneDelegate, PaneView, RowSource};
use crate::sidebar::SidebarView;
use crate::tabbar::{TabBar, chips};

use super::Root;
use super::model::{
    clip_rows, focus_pane, focus_pane_mut, marked_rows, other_leaf, palette_context_of,
    revision_of, row_count,
};

impl Root {
    /// The press on one sidebar row (R-8, R-72, D-47).
    ///
    /// The press names the sidebar as the region and the row as the cursor. A
    /// press on the row that already holds the cursor opens the place in the
    /// focused pane (R-8).
    pub fn click_sidebar(&mut self, index: usize) {
        if index >= self.state.sidebar.places.len() {
            return;
        }
        let opens = self.state.focus == FocusId::Sidebar && self.state.sidebar.cursor == index;
        self.state.focus = FocusId::Sidebar;
        self.state.sidebar.cursor = index;
        self.sidebar.focused = true;
        self.stale = true;
        if opens {
            self.open_place(index);
        }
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

    /// Open the place of one sidebar row in the focused pane (R-8).
    ///
    /// The call reads the place through the storage seam, so a missing
    /// directory gives one notice and no move.
    fn open_place(&mut self, index: usize) {
        let Some(place) = self.state.sidebar.places.get(index) else {
            return;
        };
        let to = place.at.clone();
        if focus_pane(&self.state).is_some_and(|pane| pane.root) {
            self.start_root_read(to, None);
            return;
        }
        let listing = match self.storage.read_dir(&to) {
            Ok(listing) => listing,
            Err(error) => {
                self.notifier.push(Notice {
                    kind: NoticeKind::Error,
                    text: error.to_string(),
                    action: None,
                });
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

    /// Build the pane list of the focused pane of the active tab (R-4).
    ///
    /// The method clamps the cursor first, so a shorter listing keeps the
    /// cursor inside the rows. The kit then scrolls the list to the cursor
    /// row, so a directory enter shows the new rows.
    pub fn rebuild_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(pane) = focus_pane_mut(&mut self.state) {
            pane.clamp_cursor();
        }
        self.revision = revision_of(&self.state);
        self.rows = row_count(&self.state);
        self.stale = false;
        let linemode = self.state.linemode;
        let theme = self.theme.clone();
        let Some(focus) = focus_pane(&self.state).cloned() else {
            self.list = None;
            self.second = None;
            return;
        };
        let focused = matches!(self.state.focus, FocusId::Pane(_)) && self.window_active;
        let list = Self::pane_list(
            self.list.clone(),
            &focus,
            linemode,
            marked_rows(&self.state, &focus),
            clip_rows(&self.state, &focus),
            self.state.dir_sizes.clone(),
            focused,
            &theme,
            window,
            cx,
        );
        self.list = Some(list);
        // The second pane of a split draws beside the focused pane (R-11).
        let other = self.state.active_tab().and_then(|tab| {
            let id = other_leaf(tab, focus.id)?;
            tab.panes.get(&id).cloned()
        });
        match other {
            Some(pane) => {
                let existing = self
                    .second
                    .as_ref()
                    .filter(|(id, _)| *id == pane.id)
                    .map(|(_, list)| list.clone());
                let list = Self::pane_list(
                    existing,
                    &pane,
                    linemode,
                    marked_rows(&self.state, &pane),
                    clip_rows(&self.state, &pane),
                    self.state.dir_sizes.clone(),
                    false,
                    &theme,
                    window,
                    cx,
                );
                self.second = Some((pane.id, list));
            }
            None => self.second = None,
        }
    }

    /// Build or update the list of one pane (design section 5).
    ///
    /// The entity lives for the window lifetime. A key press swaps the row
    /// source in place. A new entity on each press costs a layout pass, and the
    /// window stops answering.
    fn pane_list(
        existing: Option<Entity<ListState<PaneDelegate>>>,
        pane: &Pane,
        linemode: LineMode,
        marked: Vec<bool>,
        clip: Vec<Option<ClipFlag>>,
        sizes: HashMap<Location, u64>,
        focused: bool,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<ListState<PaneDelegate>> {
        let cursor = pane.cursor;
        let source = RowSource::new(
            pane,
            linemode,
            marked.clone(),
            sizes.clone(),
            pane.at.clone(),
        )
        .with_clip(clip.clone());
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
        let list = PaneView::new(
            pane,
            linemode,
            marked,
            clip,
            sizes,
            pane.at.clone(),
            theme.clone(),
            focused,
        )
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
