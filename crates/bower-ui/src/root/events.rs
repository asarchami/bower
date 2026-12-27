//! External events from the single-instance socket and the desktop services
//! (R-2, N-2, A-10, D-6).
//!
//! The binary sends each request on one channel. The root drains that channel
//! on a window-scoped poll loop, opens tabs or the properties overlay, and
//! raises the window.

use std::collections::{HashMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, RecvTimeoutError, TryRecvError};
use std::time::{Duration, Instant};

use bower_core::state::PROPERTIES_CAP;
use bower_core::{AppState, FocusId, Pane, Tab};
use bower_fs::{Mount, WatchEvent, WatchSink};
use bower_shared::{Listing, Location, PaneId, Scheme, TabId};

use crate::gpui_prelude::{App, Context, Entity, Window};

use super::Root;
use super::preview::lock_value;

/// The quiet time before a watched directory reads again (R-1, N-2).
const FS_DEBOUNCE: Duration = Duration::from_millis(150);

/// One external request for the running window (R-2).
#[derive(Clone, Debug)]
pub enum ExternalEvent {
    /// Open one tab for each path.
    OpenPaths(Vec<PathBuf>),
    /// Open the properties overlay for the paths.
    ShowProperties(Vec<PathBuf>),
    /// Raise the window without a path change.
    Activate,
    /// A watched directory changed (R-1).
    FsChanged(Location),
    /// UDisks2 reported a mount change (R-2).
    MountsChanged,
    /// The config files reloaded (R-5).
    ConfigReloaded(Box<bower_config::Loaded>),
    /// The config files failed to reload (R-5, AG-2).
    ConfigReloadFailed(String),
    /// One `$EDITOR` bulk rename session finished (R-7, A-3, AG-1).
    EditorRenameReady(std::result::Result<bower_core::Plan, String>),
}

impl PartialEq for ExternalEvent {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::OpenPaths(left), Self::OpenPaths(right)) => left == right,
            (Self::ShowProperties(left), Self::ShowProperties(right)) => left == right,
            (Self::Activate, Self::Activate) => true,
            (Self::FsChanged(left), Self::FsChanged(right)) => left == right,
            (Self::MountsChanged, Self::MountsChanged) => true,
            (Self::ConfigReloaded(left), Self::ConfigReloaded(right)) => {
                left.config == right.config
                    && left.keymap == right.keymap
                    && left.theme == right.theme
            }
            (Self::ConfigReloadFailed(left), Self::ConfigReloadFailed(right)) => left == right,
            (Self::EditorRenameReady(left), Self::EditorRenameReady(right)) => left == right,
            _ => false,
        }
    }
}

impl Eq for ExternalEvent {}

/// The result of one background mount read (R-2).
pub(super) struct MountRead {
    generation: u64,
    mounts: std::result::Result<Vec<Mount>, String>,
    missing: HashSet<Location>,
    trash_has_items: bool,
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
    /// for the foreground requests (R-2, AG-2).
    pub(super) fn handle_external_event(
        &mut self,
        event: ExternalEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.poll_mount_refresh();
        let raise = matches!(
            &event,
            ExternalEvent::OpenPaths(_)
                | ExternalEvent::ShowProperties(_)
                | ExternalEvent::Activate
                | ExternalEvent::EditorRenameReady(Ok(_))
        );
        match event {
            ExternalEvent::OpenPaths(paths) => self.open_paths(&paths),
            ExternalEvent::ShowProperties(paths) => self.show_properties(&paths),
            ExternalEvent::Activate => {}
            ExternalEvent::FsChanged(dir) => self.handle_fs_changed(&dir),
            ExternalEvent::MountsChanged => self.start_mount_refresh(),
            ExternalEvent::ConfigReloaded(loaded) => self.apply_config_reload(*loaded),
            ExternalEvent::ConfigReloadFailed(message) => self.notify_error(message),
            ExternalEvent::EditorRenameReady(result) => self.handle_editor_rename_ready(result),
        }
        self.sync_pane_watchers();
        self.rebuild_views(window, cx);
        if raise {
            window.activate_window();
        }
        cx.notify();
    }

    /// Drain the pending external events and answer true while a channel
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
        if let Some(receiver) = &self.watch_receiver {
            while let Ok(event) = receiver.try_recv() {
                events.push(event);
            }
        }
        if disconnected {
            self.events = None;
        }
        for event in events {
            self.handle_external_event(event, window, cx);
        }
        let mount_changed = self.poll_mount_refresh();
        if mount_changed && self.needs_rebuild() {
            self.rebuild_views(window, cx);
        }
        let keep = self.events.is_some() || !self.pane_watchers.is_empty();
        if !keep {
            self.events_poll_active = false;
        }
        keep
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
        let defaults = self.state.config.pane_defaults.clone();
        let mut pane = Pane::with_defaults(pane_id, listing, defaults);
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

impl Root {
    /// Apply one reloaded config value without losing the previous valid
    /// state (R-5, AG-2, A-6).
    fn apply_config_reload(&mut self, loaded: bower_config::Loaded) {
        let bower_config::Loaded {
            config,
            keymap,
            theme,
        } = loaded;
        let bindings = match bower_core::build_keymap(
            &keymap,
            &self.dispatcher.registry,
            &config.general.leader,
        ) {
            Ok(bindings) => bindings,
            Err(error) => {
                self.notify_error(format!("the keymap does not load: {error}"));
                return;
            }
        };
        self.theme = theme;
        self.hover_token_set = false;
        self.dispatcher.set_bindings(bindings);
        self.hint_delay = config.general.hint_delay;
        self.hint.delay_ms = self.hint_delay;
        self.hint.refresh(
            &self.dispatcher.bindings,
            &self.dispatcher.registry,
            self.state.tabs.len(),
        );
        self.sidebar_share = config.general.ratio.first().copied().unwrap_or(0.18);
        self.sidebar_default_share = self.sidebar_share;
        self.state.linemode = config.general.linemode;
        self.state.auto_hide_single_tab = config.general.auto_hide_single_tab;
        self.state.config = bower_core::RuntimeConfig::from_config(&config);
        self.opener_rules = config.opener.rules;
        self.terminal_template = config.terminal.command;
        self.shell_template = config.shell.command;
        self.preview = bower_core::PreviewRules::from(&config.preview);
        self.favorite_prompt_dir = config.favorites.prompt_add_dir;
        self.favorite_prompt_file = config.favorites.prompt_add_file;
        self.session_restore = config.session.restore;
        self.search_engine = search_engine(config.search.recursive_engine);
        self.search_max_depth = config.search.max_depth;
        self.search_prewarm = config.search.prewarm;
        self.search_prewarm_root = config.search.prewarm_root;
        self.stale = true;
    }

    /// Reload the visible panes of one changed directory while preserving the
    /// cursor and the marks (R-1, R-8).
    fn handle_fs_changed(&mut self, dir: &Location) {
        let storage = Arc::clone(&self.storage);
        let pane_ids: Vec<(PaneId, bool)> = self
            .state
            .active_tab()
            .map(|tab| {
                tab.panes
                    .values()
                    .filter(|pane| pane.at == *dir)
                    .map(|pane| (pane.id, pane.root))
                    .collect()
            })
            .unwrap_or_default();
        let mut changed = false;
        let mut failed = false;
        let mut error_text = None;
        for (pane_id, root) in pane_ids {
            if self.async_local_reads || root {
                if self.start_local_refresh(pane_id) {
                    changed = true;
                }
                continue;
            }
            let Some(pane) = self
                .state
                .active_tab_mut()
                .and_then(|tab| tab.panes.get_mut(&pane_id))
            else {
                continue;
            };
            let current = pane.current().map(|entry| entry.name.clone());
            match storage.read_dir(dir) {
                Ok(listing) => {
                    pane.full = Arc::clone(&listing.entries);
                    pane.listing = listing;
                    pane.resort();
                    if let Some(name) = current
                        && let Some(index) = pane
                            .listing
                            .entries
                            .iter()
                            .position(|entry| entry.name == name)
                    {
                        pane.cursor = index;
                    }
                    pane.clamp_cursor();
                    changed = true;
                }
                Err(error) => {
                    failed = true;
                    error_text = Some(format!("cannot read {dir}: {error}"));
                }
            }
        }
        if let Some(text) = error_text {
            self.notify_error(text);
        }
        if failed {
            self.pane_watchers.remove(dir);
        }
        if changed {
            self.stale = true;
        }
    }

    /// Start one background read of the mount list (R-2, R-4, R-17).
    fn start_mount_refresh(&mut self) {
        if self.mount_pending {
            return;
        }
        self.mount_generation += 1;
        let generation = self.mount_generation;
        let slot = Arc::clone(&self.mount_slot);
        let storage = Arc::clone(&self.storage);
        let favorite_locations: Vec<Location> = self
            .state
            .sidebar
            .places
            .iter()
            .filter(|place| {
                matches!(
                    place.kind,
                    bower_core::PlaceKind::Favorite | bower_core::PlaceKind::FavoriteFile
                )
            })
            .filter(|place| matches!(place.at.scheme, Scheme::Local))
            .map(|place| place.at.clone())
            .collect();
        let trash = self.fixed_folders.trash.clone();
        *lock_value(&self.mount_slot) = None;
        self.mount_pending = true;
        let built = std::thread::Builder::new()
            .name("bower-mounts-read".to_string())
            .spawn(move || {
                let mounts = storage.mounts().map_err(|error| error.to_string());
                let (missing, trash_has_items) = match &mounts {
                    Ok(_) => {
                        let missing = favorite_locations
                            .into_iter()
                            .filter(|at| storage.stat(at).is_err())
                            .collect();
                        let trash_has_items = trash.as_ref().is_some_and(|trash| {
                            storage
                                .read_dir(trash)
                                .is_ok_and(|listing| !listing.entries.is_empty())
                        });
                        (missing, trash_has_items)
                    }
                    Err(_) => (HashSet::new(), false),
                };
                *lock_value(&slot) = Some(MountRead {
                    generation,
                    mounts,
                    missing,
                    trash_has_items,
                });
            });
        if let Err(error) = built {
            self.mount_pending = false;
            self.notify_error(format!("the mount read starts no worker: {error}"));
        }
    }

    /// Apply the result of the one running mount read (R-2, AG-1).
    pub(super) fn poll_mount_refresh(&mut self) -> bool {
        let done = lock_value(&self.mount_slot).take();
        let Some(done) = done else {
            return false;
        };
        if done.generation != self.mount_generation {
            return false;
        }
        self.mount_pending = false;
        let MountRead {
            generation: _,
            mounts,
            missing,
            trash_has_items,
        } = done;
        match mounts {
            Ok(mounts) => {
                let storage = Arc::clone(&self.storage);
                let exists =
                    move |at: &Location| storage.stat(at).is_ok_and(|entry| entry.kind.is_dir());
                let folders = self.fixed_folders.clone();
                bower_core::sidebar::load_into(
                    &mut self.state.sidebar,
                    &folders,
                    &mounts,
                    &self.sidebar_order,
                    exists,
                );
                self.state.sidebar.missing_places = missing;
                self.state.sidebar.trash_has_items = trash_has_items;
                self.stale = true;
                true
            }
            Err(message) => {
                self.notify_error(format!("the mount list does not refresh: {message}"));
                false
            }
        }
    }
}

impl Root {
    /// Keep one live watch for each visible local pane directory (R-1).
    pub(super) fn sync_pane_watchers(&mut self) {
        let desired: Vec<Location> = self
            .state
            .active_tab()
            .map(|tab| {
                tab.panes
                    .values()
                    .filter(|pane| matches!(pane.at.scheme, Scheme::Local))
                    .map(|pane| pane.at.clone())
                    .collect()
            })
            .unwrap_or_default();
        self.pane_watchers.retain(|at, _| desired.contains(at));
        for dir in desired {
            if self.pane_watchers.contains_key(&dir) {
                continue;
            }
            let Some(signal_tx) = self.ensure_fs_debouncer() else {
                break;
            };
            let watched = dir.clone();
            let sink = WatchSink::new(move |_event: WatchEvent| {
                let _ = signal_tx.send(watched.clone());
            });
            if let Ok(handle) = self.storage.watch(&dir, sink) {
                self.pane_watchers.insert(dir, handle);
            }
        }
    }

    /// Start the one debounce thread of the directory watches on first use
    /// (R-1).
    fn ensure_fs_debouncer(&mut self) -> Option<mpsc::Sender<Location>> {
        if let Some(sender) = &self.fs_signal_tx {
            return Some(sender.clone());
        }
        let events = self.watch_events.as_ref()?.clone();
        let (sender, receiver) = mpsc::channel::<Location>();
        let built = std::thread::Builder::new()
            .name("bower-fs-debounce".to_string())
            .spawn(move || debounce_fs_events(receiver, events));
        match built {
            Ok(_) => {
                self.fs_signal_tx = Some(sender.clone());
                Some(sender)
            }
            Err(_) => None,
        }
    }
}

/// Coalesce one burst of directory changes per path (R-1, N-2).
fn debounce_fs_events(receiver: mpsc::Receiver<Location>, events: mpsc::Sender<ExternalEvent>) {
    let mut pending: HashMap<Location, Instant> = HashMap::new();
    loop {
        let now = Instant::now();
        let due: Vec<Location> = pending
            .iter()
            .filter(|(_, at)| now.saturating_duration_since(**at) >= FS_DEBOUNCE)
            .map(|(dir, _)| dir.clone())
            .collect();
        for dir in due {
            pending.remove(&dir);
            if events.send(ExternalEvent::FsChanged(dir)).is_err() {
                return;
            }
        }
        let timeout = pending
            .values()
            .map(|at| (*at + FS_DEBOUNCE).saturating_duration_since(Instant::now()))
            .min()
            .unwrap_or(Duration::from_secs(60));
        match receiver.recv_timeout(timeout) {
            Ok(dir) => {
                pending.insert(dir, Instant::now());
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
}

/// Poll the one running mount read on each frame (R-2).
pub(super) fn walk_mount_refresh(entity: Entity<Root>, window: &mut Window, cx: &mut App) {
    entity.update(cx, |root, cx| {
        root.poll_mount_refresh();
        if root.needs_rebuild() {
            root.rebuild_views(window, cx);
        }
        cx.notify();
    });
    if entity.read(cx).mount_pending {
        window.on_next_frame(move |window, cx| walk_mount_refresh(entity, window, cx));
    }
}

/// Map the config search engine onto the file system runner engine (R-210).
fn search_engine(engine: bower_config::SearchEngine) -> bower_fs::Engine {
    match engine {
        bower_config::SearchEngine::Auto => bower_fs::Engine::Auto,
        bower_config::SearchEngine::Fd => bower_fs::Engine::Fd,
        bower_config::SearchEngine::Rg => bower_fs::Engine::Rg,
        bower_config::SearchEngine::Walk => bower_fs::Engine::Walk,
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use bower_config::{DetailsColumn, Keymap, Theme, ViewMode};
    use bower_core::{AppState, Pane, Tab};
    use bower_shared::{Listing, PaneId, TabId};

    use crate::root::test_root;

    use super::*;

    #[test]
    fn config_reload_updates_auto_hide_without_overwriting_pane_modes() {
        let at = Location::new_local("/tmp/one");
        let state = AppState::new(Tab::new(
            TabId(1),
            Pane::new(PaneId(1), Listing::empty(at, 0)),
        ));
        let mut root = test_root(state);
        let pane = root
            .state
            .active_tab_mut()
            .and_then(Tab::focused_mut)
            .expect("the focused pane");
        pane.view_mode = ViewMode::Icons;
        pane.details_columns = vec![DetailsColumn::Size];
        assert!(!root.state.auto_hide_single_tab);
        let config_text = "[general]\nauto_hide_single_tab = true\nview_mode = \"columns\"\ndetails_columns = [\"type\"]\n";
        let config = bower_config::Config::from_text(Path::new("/tmp/config.toml"), config_text)
            .expect("the test config parses");
        let keymap = Keymap::from_text(
            Path::new("/tmp/keymap.toml"),
            bower_config::defaults::KEYMAP_TEXT,
        )
        .expect("the test keymap parses");
        root.apply_config_reload(bower_config::Loaded {
            config,
            keymap,
            theme: Theme::default(),
        });
        assert!(root.state.auto_hide_single_tab);
        assert!(root.state.config.auto_hide_single_tab);
        assert_eq!(root.state.config.pane_defaults.view_mode, ViewMode::Columns);
        assert_eq!(
            root.state.config.pane_defaults.details_columns,
            vec![DetailsColumn::Type]
        );
        let pane = root
            .state
            .active_tab()
            .and_then(Tab::focused)
            .expect("the focused pane");
        assert_eq!(pane.view_mode, ViewMode::Icons);
        assert_eq!(pane.details_columns, vec![DetailsColumn::Size]);
    }
}
