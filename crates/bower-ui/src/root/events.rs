//! External events from the single-instance socket and the desktop services
//! (R-2, N-2, A-10, D-6).
//!
//! The binary sends each request on one channel. The root drains that channel
//! on a window-scoped poll loop, opens tabs or the properties overlay, and
//! raises the window.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::sync::mpsc::TryRecvError;

use bower_core::state::PROPERTIES_CAP;
use bower_core::{AppState, FocusId, Pane, Tab};
use bower_shared::{Listing, Location, PaneId, TabId};

use crate::gpui_prelude::{Context, Window};

use super::Root;

/// One external request for the running window (R-2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExternalEvent {
    /// Open one tab for each path.
    OpenPaths(Vec<PathBuf>),
    /// Open the properties overlay for the paths.
    ShowProperties(Vec<PathBuf>),
    /// Raise the window without a path change.
    Activate,
}

/// The next free tab id: one more than the highest id in the list.
fn next_tab_id(state: &AppState) -> TabId {
    TabId(max_id(state.tabs.iter().map(|tab| tab.id.0)) + 1)
}

/// The next free pane id: one more than the highest pane id in the list.
fn next_pane_id(state: &AppState) -> PaneId {
    let ids = state
        .tabs
        .iter()
        .flat_map(|tab| tab.panes.keys())
        .map(|id| id.0);
    PaneId(max_id(ids) + 1)
}

/// The largest id of one iterator, or zero when it is empty.
fn max_id(ids: impl Iterator<Item = u64>) -> u64 {
    ids.max().unwrap_or(0)
}

/// The index of one file name in a listing, or zero.
fn cursor_of_name(listing: &Listing, name: Option<&OsStr>) -> usize {
    name.and_then(|name| {
        listing
            .entries
            .iter()
            .position(|entry| entry.name.as_os_str() == name)
    })
    .unwrap_or(0)
}

impl Root {
    /// Handle one external event, then rebuild the views and raise the window
    /// (R-2, AG-2).
    pub(super) fn handle_external_event(
        &mut self,
        event: ExternalEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            ExternalEvent::OpenPaths(paths) => self.open_paths(&paths),
            ExternalEvent::ShowProperties(paths) => self.show_properties(&paths),
            ExternalEvent::Activate => {}
        }
        self.rebuild_views(window, cx);
        window.activate_window();
        cx.notify();
    }

    /// Drain the pending external events and answer true while the channel
    /// stays connected (R-2, N-2, A-10).
    pub(super) fn poll_external_events(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let mut events = Vec::new();
        let mut disconnected = false;
        if let Some(receiver) = &self.events {
            loop {
                match receiver.try_recv() {
                    Ok(event) => events.push(event),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        disconnected = true;
                        break;
                    }
                }
            }
        }
        for event in events {
            self.handle_external_event(event, window, cx);
        }
        if disconnected {
            self.events = None;
            self.events_poll_active = false;
            return false;
        }
        self.events.is_some()
    }

    /// Resolve one path into its tab directory and optional cursor name.
    fn resolve_path(&self, path: &Path) -> (Location, Option<OsString>) {
        let at = Location::new_local(path);
        if self
            .storage
            .stat(&at)
            .is_ok_and(|entry| entry.kind.is_dir())
        {
            return (at, None);
        }
        let parent = at.parent().unwrap_or_else(|| at.clone());
        let cursor = at.file_name().map(OsStr::to_os_string);
        (parent, cursor)
    }

    /// Open the paths, or focus one matching tab for a single path.
    fn open_paths(&mut self, paths: &[PathBuf]) {
        let reuse_existing = paths.len() == 1;
        for path in paths {
            let (dir, cursor) = self.resolve_path(path);
            if reuse_existing && self.focus_existing_dir(&dir, cursor.as_deref()) {
                continue;
            }
            self.open_path_tab(dir, cursor.as_deref());
        }
    }

    /// Load one directory and append a tab at it.
    pub(super) fn open_path_tab(&mut self, dir: Location, cursor: Option<&OsStr>) {
        let listing = match self.storage.read_dir(&dir) {
            Ok(listing) => listing,
            Err(error) => {
                self.notify_error(error.to_string());
                return;
            }
        };
        self.push_tab(listing, cursor);
    }

    /// Append one tab with its listing and optional cursor name.
    fn push_tab(&mut self, listing: Listing, cursor: Option<&OsStr>) {
        let tab_id = next_tab_id(&self.state);
        let pane_id = next_pane_id(&self.state);
        let mut pane = Pane::new(pane_id, listing);
        pane.cursor = cursor_of_name(&pane.listing, cursor);
        let focus = pane.id;
        self.state.tabs.push(Tab::new(tab_id, pane));
        self.state.active = self.state.tabs.len() - 1;
        self.state.focus = FocusId::Pane(focus);
        self.sidebar.focused = false;
        self.stale = true;
    }

    /// Focus an open tab that already shows the directory (R-2).
    fn focus_existing_dir(&mut self, dir: &Location, cursor: Option<&OsStr>) -> bool {
        let Some((index, pane_id)) = self.state.tabs.iter().enumerate().find_map(|(index, tab)| {
            tab.panes
                .values()
                .find(|pane| pane.at == *dir)
                .map(|pane| (index, pane.id))
        }) else {
            return false;
        };
        self.state.active = index;
        if let Some(tab) = self.state.tabs.get_mut(index) {
            tab.focus = pane_id;
            if let Some(pane) = tab.panes.get_mut(&pane_id) {
                if cursor.is_some() {
                    pane.cursor = cursor_of_name(&pane.listing, cursor);
                }
                pane.clamp_cursor();
            }
        }
        self.state.focus = FocusId::Pane(pane_id);
        self.sidebar.focused = false;
        self.stale = true;
        true
    }

    /// Load the parent directory of the first path when no tab shows it, then
    /// open the properties overlay with full cached metadata (R-2).
    fn show_properties(&mut self, paths: &[PathBuf]) {
        let Some(first) = paths.first() else {
            return;
        };
        let at = Location::new_local(first);
        if let Some(parent) = at.parent() {
            let open = self
                .state
                .tabs
                .iter()
                .any(|tab| tab.panes.values().any(|pane| pane.at == parent));
            if !open {
                self.open_path_tab(parent, at.file_name());
            }
        }
        let items: Vec<Location> = paths.iter().map(Location::new_local).collect();
        let rest = items.len().saturating_sub(PROPERTIES_CAP);
        self.clear_overlays();
        self.state.properties = items.into_iter().take(PROPERTIES_CAP).collect();
        self.state.properties_rest = rest;
        self.state.properties_open = true;
    }
}
