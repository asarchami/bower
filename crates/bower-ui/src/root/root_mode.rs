//! Root-mode probe, local background reads, retry confirm row, and navigation.

use std::collections::HashMap;
use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::SystemTime;

use bower_core::{Answer, CommandId, Outcome, Pane, TaskId, TaskState};
use bower_fs::{DiskSpace, ElevatedRouter, Storage};
use bower_shared::{Entry, Kind, Listing, Location, PaneId, Scheme};

/// The Trash metadata of one listing (R-9).
type TrashMeta = HashMap<Location, (Option<Location>, Option<SystemTime>)>;

use crate::gpui_prelude::{App, Entity, Window};

use super::Root;
use super::model::{focus_pane, pane_mut_by_id};
use super::preview::lock_value;

/// The one confirm row of a denied task (R-102).
const RETRY_PROMPT: &str =
    "The task failed on a denied item. Retry the failed items with elevated rights?";

/// The internal command id of the retry confirm row (R-102).
pub(super) const RETRY_COMMAND: bower_core::CommandId = bower_core::CommandId("task:retry-failed");

/// The most symlink hops that an entry read follows (R-9).
const MAX_SYMLINK_HOPS: usize = 16;

/// One probe result from the worker (R-103, R-104, N-16).
pub(super) struct RootProbe {
    generation: u64,
    pane: PaneId,
    result: std::result::Result<(), String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// The history step of one background read (R-10).
pub(super) enum RootHistory {
    Back,
    Forward,
}

/// The action to run when a symlink resolves to a file (R-8, R-9).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum EntryFallback {
    Enter,
    Preview,
}

/// One symlink entry whose target kind the worker resolves (R-9).
#[derive(Clone, Debug)]
struct SymlinkRead {
    at: Location,
    fallback: EntryFallback,
}

/// One local or root-mode read request for the worker (R-8, R-104).
pub(super) struct LocalReadRequest {
    pane: PaneId,
    to: Location,
    history: Option<RootHistory>,
    select_name: Option<OsString>,
    refresh: bool,
    symlink: Option<SymlinkRead>,
    trash: bool,
}

/// One listing result from the background read worker (R-8, R-104, D-4).
pub(super) struct RootRead {
    generation: u64,
    pane: PaneId,
    to: Location,
    listing: std::result::Result<Listing, String>,
    history: Option<RootHistory>,
    disk_space: Option<DiskSpace>,
    select_name: Option<OsString>,
    refresh: bool,
    fallback: Option<EntryFallback>,
    trash_meta: Option<TrashMeta>,
}

/// The move or refresh target of one pane listing read (R-8).
struct ListingSelect {
    refresh: bool,
    to: Location,
    history: Option<RootHistory>,
    name: Option<OsString>,
}

/// Apply one listing to one pane and keep the Miller trail (R-4, R-8).
fn arrange_pane_listing(pane: &mut Pane, listing: Listing, select: ListingSelect) {
    let ListingSelect {
        refresh,
        to,
        history,
        name,
    } = select;
    if refresh {
        pane.full = Arc::clone(&listing.entries);
        pane.listing = listing;
        pane.resort();
        super::list::select_pane_name(pane, name.as_deref());
        pane.clamp_cursor();
        return;
    }
    super::list::prepare_columns_trail(pane, &to);
    match history {
        Some(step) => move_with_history(pane, step, to, listing),
        None => pane.move_to(to, listing),
    }
    super::list::select_pane_name(pane, name.as_deref());
}

/// One successful local listing for a pane (R-8, R-104).
struct LocalListing {
    pane: PaneId,
    to: Location,
    history: Option<RootHistory>,
    listing: Listing,
    disk_space: Option<DiskSpace>,
    select_name: Option<OsString>,
    refresh: bool,
    trash_meta: Option<TrashMeta>,
}

impl Root {
    /// Sync the sidebar view from the app state (R-12, R-14, R-16).
    ///
    /// The call keeps the scroll handle, updates the active location and
    /// ready remote sessions, and scrolls to a moved keyboard cursor.
    pub(super) fn sync_sidebar_view(&mut self, focused: bool) {
        let cursor_changed = self.sidebar.state.cursor != self.state.sidebar.cursor;
        self.sidebar.state = self.state.sidebar.clone();
        self.sidebar.focused = focused;
        self.sidebar.theme = self.theme.clone();
        self.sidebar.active_location = focus_pane(&self.state).map(|pane| pane.at.clone());
        self.sidebar.connected_destinations = self
            .state
            .active_tab()
            .map(|tab| {
                tab.ssh_sessions
                    .values()
                    .filter(|entry| entry.state == bower_core::SshState::Ready)
                    .map(|entry| entry.destination.clone())
                    .collect()
            })
            .unwrap_or_default();
        self.sidebar.highlight = None;
        self.sidebar.heading_highlight = None;
        self.sidebar.reorder_target = None;
        self.prune_sidebar_hover();
        if cursor_changed {
            self.sidebar.scroll_to_cursor();
        }
    }

    /// True while a probe, a local read, a desktop-app lookup, or a property
    /// metadata worker waits (N-16, R-8, R-6, R-7).
    pub(super) fn background_pending(&self) -> bool {
        self.probe_pending
            || self.read_pending
            || self.io_pending
            || self.open_with_pending
            || self.property_meta_pending
    }

    /// Send one `Probe` request on a worker (R-103, D-112, N-16).
    ///
    /// A zero exit sets the flag when the worker reports back. A failure
    /// leaves the flag false and shows one message (R-104).
    pub(super) fn start_elevation_probe(&mut self) {
        if !self.state.config.elevation_enabled {
            return;
        }
        if self.probe_pending {
            return;
        }
        let Some(pane) = focus_pane(&self.state) else {
            return;
        };
        if pane.root || !matches!(pane.at.scheme, Scheme::Local) {
            return;
        }
        let pane_id = pane.id;
        self.probe_generation += 1;
        let generation = self.probe_generation;
        let slot = Arc::clone(&self.probe_slot);
        let elevated = Arc::clone(&self.probe_storage);
        *lock_value(&self.probe_slot) = None;
        self.probe_pending = true;
        let built = std::thread::Builder::new()
            .name("bower-root-probe".to_string())
            .spawn(move || {
                let result = elevated.probe().map_err(|error| error.to_string());
                *lock_value(&slot) = Some(RootProbe {
                    generation,
                    pane: pane_id,
                    result,
                });
            });
        if let Err(error) = built {
            self.probe_pending = false;
            self.notify_error(format!("the root probe starts no worker: {error}"));
        }
    }

    /// Queue one local or root-mode read on a worker (R-8, R-104, D-4).
    ///
    /// A refresh waits behind the running read. A navigation replaces any
    /// queued refresh and invalidates every older reply.
    pub(super) fn start_local_read(&mut self, request: LocalReadRequest) {
        if request.refresh && self.read_pending {
            self.pending_reads.push(request);
            return;
        }
        if !request.refresh {
            self.pending_reads.clear();
        }
        self.begin_local_read(request);
    }

    /// Spawn the worker of one local read (R-8, R-104, N-16).
    fn begin_local_read(&mut self, request: LocalReadRequest) {
        let LocalReadRequest {
            pane: pane_id,
            to,
            history,
            select_name,
            refresh,
            symlink,
            trash,
        } = request;
        let root_mode = pane_by_id(&self.state, pane_id).is_some_and(|pane| pane.root);
        let storage: Arc<dyn Storage> = if root_mode {
            Arc::new(ElevatedRouter::new(
                Arc::clone(&self.storage),
                Arc::clone(&self.elevated),
            ))
        } else {
            Arc::clone(&self.storage)
        };
        self.read_generation += 1;
        let generation = self.read_generation;
        let slot = Arc::clone(&self.read_slot);
        *lock_value(&self.read_slot) = None;
        self.read_pending = true;
        let built = std::thread::Builder::new()
            .name("bower-pane-read".to_string())
            .spawn(move || {
                let (listing, disk_space, fallback, trash_meta) = match symlink {
                    Some(entry) => match resolve_symlink_kind(storage.as_ref(), &entry.at) {
                        Ok(Kind::Dir) => {
                            let (listing, space, fallback) = read_local(storage.as_ref(), &to);
                            (listing, space, fallback, None)
                        }
                        Ok(_) => (Err(String::new()), None, Some(entry.fallback), None),
                        Err(message) => (Err(message), None, None, None),
                    },
                    None if trash => read_trash_local(storage.as_ref(), &to),
                    None => {
                        let (listing, space, fallback) = read_local(storage.as_ref(), &to);
                        (listing, space, fallback, None)
                    }
                };
                let mut slot = lock_value(&slot);
                if slot
                    .as_ref()
                    .is_none_or(|current| current.generation <= generation)
                {
                    *slot = Some(RootRead {
                        generation,
                        pane: pane_id,
                        to,
                        listing,
                        history,
                        disk_space,
                        select_name,
                        refresh,
                        fallback,
                        trash_meta,
                    });
                }
            });
        if let Err(error) = built {
            self.read_pending = false;
            self.notify_error(format!("the pane read starts no worker: {error}"));
        }
    }

    /// Start the next queued refresh once the running read ended (R-8).
    fn start_pending_read(&mut self) {
        while !self.read_pending && !self.pending_reads.is_empty() {
            let request = self.pending_reads.remove(0);
            if request.refresh
                && pane_by_id(&self.state, request.pane).is_none_or(|pane| pane.at != request.to)
            {
                continue;
            }
            self.begin_local_read(request);
        }
    }
}

impl Root {
    /// Drop a pending probe or read after the root flag clears (R-103).
    pub(super) fn cancel_root_background(&mut self) {
        self.probe_generation += 1;
        self.probe_pending = false;
        *lock_value(&self.probe_slot) = None;
        self.read_generation += 1;
        self.read_pending = false;
        self.pending_reads.clear();
        *lock_value(&self.read_slot) = None;
    }

    /// Apply the results of the probe and local read workers (R-103, R-104,
    /// R-8, D-4).
    ///
    /// The call runs from the frame loop and from tests, so a slow read never
    /// blocks the UI (N-16).
    pub fn poll_root_mode(&mut self) {
        let probe = lock_value(&self.probe_slot).take();
        if let Some(done) = probe
            && done.generation == self.probe_generation
        {
            self.probe_pending = false;
            match done.result {
                Ok(()) => {
                    if let Some(pane) = pane_mut_by_id(&mut self.state, done.pane)
                        && matches!(pane.at.scheme, Scheme::Local)
                    {
                        pane.root = true;
                        self.stale = true;
                    }
                }
                Err(message) => {
                    if let Some(pane) = pane_mut_by_id(&mut self.state, done.pane) {
                        pane.root = false;
                    }
                    self.notify_error(format!("root mode stays off: {message}"));
                }
            }
        }
        let read = lock_value(&self.read_slot).take();
        if let Some(done) = read
            && done.generation == self.read_generation
        {
            self.read_pending = false;
            self.apply_root_read(done);
            self.start_pending_read();
        }
        self.poll_open_with();
        self.poll_property_metadata();
        self.poll_ssh_io();
        self.prompt_retry_row();
        self.overlay = self.derive_overlay();
    }
}

impl Root {
    /// Apply one finished local or root-mode read (R-8, R-104, D-4).
    fn apply_root_read(&mut self, done: RootRead) {
        let RootRead {
            pane,
            to,
            listing,
            history,
            disk_space,
            select_name,
            refresh,
            fallback,
            trash_meta,
            ..
        } = done;
        if let Some(fallback) = fallback {
            self.apply_entry_fallback(pane, to, fallback);
            return;
        }
        match listing {
            Ok(listing) => self.apply_local_listing(LocalListing {
                pane,
                to,
                history,
                listing,
                disk_space,
                select_name,
                refresh,
                trash_meta,
            }),
            Err(message) => {
                let root_mode = pane_by_id(&self.state, pane).is_some_and(|pane| pane.root);
                if refresh && !root_mode {
                    self.pane_watchers.remove(&to);
                    self.sync_pane_watchers();
                }
                if root_mode {
                    self.notify_error(format!("root mode read fails: {message}"));
                } else {
                    self.notify_error(message);
                }
            }
        }
    }

    /// Apply one successful local listing to its pane (R-8, R-104, D-4).
    fn apply_local_listing(&mut self, done: LocalListing) {
        let LocalListing {
            pane: pane_id,
            to,
            history,
            listing,
            disk_space,
            select_name,
            refresh,
            trash_meta,
        } = done;
        let Some(pane) = pane_mut_by_id(&mut self.state, pane_id) else {
            return;
        };
        let select = ListingSelect {
            refresh,
            to,
            history,
            name: select_name,
        };
        arrange_pane_listing(pane, listing, select);
        if let Some(meta) = trash_meta {
            self.state.trash_meta = meta;
        }
        if let Some(space) = disk_space {
            self.state.disk_space.insert(pane_id, space);
        } else {
            self.state.disk_space.remove(&pane_id);
        }
        if !refresh {
            self.focus_pane_synced(pane_id);
        }
        self.sync_pane_watchers();
        self.stale = true;
    }

    /// Run the open action of a symlink that resolved to a file (R-8, R-9).
    fn apply_entry_fallback(&mut self, pane_id: PaneId, at: Location, fallback: EntryFallback) {
        if pane_by_id(&self.state, pane_id).is_none() {
            return;
        }
        match fallback {
            EntryFallback::Enter => {
                self.focus_pane_synced(pane_id);
                self.run_core_command(CommandId("pane:enter"));
            }
            EntryFallback::Preview => self.preview_resolved_file(pane_id, &at),
        }
    }

    /// Preview one symlink that resolved to a file (R-8, R-9).
    fn preview_resolved_file(&mut self, pane_id: PaneId, at: &Location) {
        let root_mode = pane_by_id(&self.state, pane_id).is_some_and(|pane| pane.root);
        if root_mode && bower_core::preview::is_archive(at) {
            self.notify_error("root mode refuses an archive preview");
            return;
        }
        if !self.preview.enabled {
            self.notify_error("the preview is disabled");
            return;
        }
        if root_mode && !user_can_read(self.storage.as_ref(), at) {
            self.notify_error("root mode refuses a preview of an entry that the user cannot read");
            return;
        }
        let spec = bower_core::preview::preview_spec(&self.preview, at);
        self.start_request(spec);
        self.stale = true;
    }
}

impl Root {
    /// Show one retry confirm row for a denied task (R-102, D-111).
    pub(super) fn prompt_retry_row(&mut self) {
        if !self.state.config.elevation_enabled {
            return;
        }
        if retry_blocked(self) {
            return;
        }
        let Some(task_id) = retry_candidate(self) else {
            return;
        };
        self.retry_seen.insert(task_id);
        self.retry_task = Some(task_id);
        self.input = Some(bower_core::InputSpec::confirm(RETRY_PROMPT, false));
        self.input_text = "no".to_string();
        self.input_cursor = 0;
        self.input_origin = Some(RETRY_COMMAND);
        self.overlay = self.derive_overlay();
    }

    /// Answer the retry confirm row (R-102, D-111).
    ///
    /// A yes sends only the failed and unstarted items through the elevated
    /// storage. Any other text closes the row and asks no second time.
    pub(super) fn retry_answer(&mut self, answer: Option<&Answer>) -> Outcome {
        let Some(task_id) = self.retry_task.take() else {
            return Outcome::rejected("the retry confirm row holds no task");
        };
        let yes = answer.is_some_and(|answer| answer.text.trim().eq_ignore_ascii_case("yes"));
        if !yes {
            return Outcome::Handled;
        }
        match self.tasks.retry_failed(task_id, &self.elevated) {
            Ok(_) => {
                self.notify_info("the failed items run with elevated rights");
                Outcome::Handled
            }
            Err(error) => Outcome::rejected(error.to_string()),
        }
    }
}

impl Root {
    /// Move one local or root-mode pane without a read on the UI thread
    /// (R-8, R-104, D-4).
    pub(super) fn async_local_navigation(&mut self, id: CommandId) -> Option<Outcome> {
        let pane = focus_pane(&self.state)?;
        if !pane.root && !self.async_local_reads {
            return None;
        }
        let pane = pane.clone();
        match id.as_str() {
            "pane:enter" | "preview:open" => self.entry_navigation(&pane, id.as_str()),
            "pane:parent" => self.parent_navigation(&pane),
            "pane:history-back" => self.history_navigation(&pane, RootHistory::Back),
            "pane:history-forward" => self.history_navigation(&pane, RootHistory::Forward),
            "sidebar:goto" => self.sidebar_navigation(&pane),
            "trash:browse" => self.trash_navigation(&pane),
            "archive:browse" => self.archive_navigation(&pane),
            _ => None,
        }
    }

    /// Start one navigation read when the target can move off the UI thread
    /// (R-8).
    pub(super) fn start_local_navigation(
        &mut self,
        to: Location,
        select_name: Option<OsString>,
    ) -> bool {
        let Some(pane) = focus_pane(&self.state) else {
            return false;
        };
        if !self.intercepts(pane, &to) {
            return false;
        }
        let pane_id = pane.id;
        self.start_navigation(pane_id, to, None, select_name);
        true
    }

    /// Start one navigation read for one pane without a focus change (R-4,
    /// R-8).
    pub(super) fn start_pane_navigation(
        &mut self,
        pane_id: PaneId,
        to: Location,
        select_name: Option<OsString>,
    ) -> bool {
        let Some(pane) = pane_by_id(&self.state, pane_id) else {
            return false;
        };
        if !self.intercepts(pane, &to) {
            return false;
        }
        self.start_navigation(pane_id, to, None, select_name);
        true
    }

    /// Start one refresh read of a visible local or root-mode pane (R-8).
    pub(super) fn start_local_refresh(&mut self, pane_id: PaneId) -> bool {
        let Some(pane) = pane_by_id(&self.state, pane_id) else {
            return false;
        };
        if !pane.root && !self.async_local_reads {
            return false;
        }
        let to = pane.at.clone();
        let select_name = pane.current().map(|entry| entry.name.clone());
        self.start_local_read(LocalReadRequest {
            pane: pane_id,
            to,
            history: None,
            select_name,
            refresh: true,
            symlink: None,
            trash: false,
        });
        true
    }

    /// True when one target uses the queued read path (R-8).
    fn intercepts(&self, pane: &Pane, target: &Location) -> bool {
        pane.root
            || (self.async_local_reads
                && matches!(target.scheme, Scheme::Local | Scheme::Archive { .. }))
    }

    /// Start one navigation read without history mutation (R-8).
    fn start_navigation(
        &mut self,
        pane: PaneId,
        to: Location,
        history: Option<RootHistory>,
        select_name: Option<OsString>,
    ) {
        self.start_local_read(LocalReadRequest {
            pane,
            to,
            history,
            select_name,
            refresh: false,
            symlink: None,
            trash: false,
        });
    }

    /// Handle `pane:enter` and `preview:open` off the UI thread (R-8, R-9).
    fn entry_navigation(&mut self, pane: &Pane, command: &str) -> Option<Outcome> {
        let entry = pane.current()?.clone();
        let at = pane.at.join(&entry.name);
        match entry.kind {
            Kind::Dir => {
                if !self.intercepts(pane, &at) {
                    return None;
                }
                self.start_navigation(pane.id, at, None, None);
                Some(Outcome::Handled)
            }
            Kind::Symlink => {
                if !self.intercepts(pane, &at) {
                    return None;
                }
                if command == "preview:open" && pane.root && bower_core::preview::is_archive(&at) {
                    return None;
                }
                let fallback = if command == "pane:enter" {
                    EntryFallback::Enter
                } else {
                    EntryFallback::Preview
                };
                self.start_local_read(LocalReadRequest {
                    pane: pane.id,
                    to: at.clone(),
                    history: None,
                    select_name: None,
                    refresh: false,
                    symlink: Some(SymlinkRead { at, fallback }),
                    trash: false,
                });
                Some(Outcome::Handled)
            }
            Kind::File => {
                if command == "preview:open"
                    && !matches!(pane.at.scheme, Scheme::Archive { .. })
                    && bower_core::preview::is_archive(&at)
                {
                    if pane.root {
                        return None;
                    }
                    let target = bower_core::preview::archive_root(&at);
                    if !self.intercepts(pane, &target) {
                        return None;
                    }
                    self.start_navigation(pane.id, target, None, None);
                    return Some(Outcome::Handled);
                }
                None
            }
            _ => None,
        }
    }

    /// Handle `pane:parent` including the archive container return (R-8,
    /// R-123).
    fn parent_navigation(&mut self, pane: &Pane) -> Option<Outcome> {
        if let Scheme::Archive { container } = &pane.at.scheme
            && pane.at.is_root()
        {
            let folder = container
                .parent()
                .filter(|parent| !parent.as_os_str().is_empty())
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("/"));
            let to = Location::from_parts(Scheme::Local, folder);
            if !self.intercepts(pane, &to) {
                return None;
            }
            let select = container.file_name().map(|name| name.to_os_string());
            self.start_navigation(pane.id, to, None, select);
            return Some(Outcome::Handled);
        }
        let Some(parent) = pane.at.parent() else {
            return Some(Outcome::rejected("the pane is at the root"));
        };
        if !self.intercepts(pane, &parent) {
            return None;
        }
        self.start_navigation(pane.id, parent, None, None);
        Some(Outcome::Handled)
    }

    /// Handle one history step without mutating history before the read
    /// succeeds (R-8, R-10).
    fn history_navigation(&mut self, pane: &Pane, history: RootHistory) -> Option<Outcome> {
        let (target, reject) = match history {
            RootHistory::Back => (
                pane.history.back.last().cloned(),
                "the history holds no earlier place",
            ),
            RootHistory::Forward => (
                pane.history.forward.last().cloned(),
                "the history holds no later place",
            ),
        };
        let Some(target) = target else {
            return Some(Outcome::rejected(reject));
        };
        if !self.intercepts(pane, &target) {
            return None;
        }
        self.start_transition(pane.id, target, history);
        Some(Outcome::Handled)
    }

    /// Start one history navigation read (R-8, R-10).
    fn start_transition(&mut self, pane: PaneId, to: Location, history: RootHistory) {
        self.start_navigation(pane, to, Some(history), None);
    }

    /// Handle `sidebar:goto` off the UI thread when the place is local (R-8).
    fn sidebar_navigation(&mut self, pane: &Pane) -> Option<Outcome> {
        let Some(place) = self.state.sidebar.current().cloned() else {
            return Some(Outcome::rejected("the sidebar holds no row"));
        };
        match place.kind {
            bower_core::PlaceKind::FavoriteFilesMore => None,
            bower_core::PlaceKind::FavoriteFile => {
                let parent = place.at.parent()?;
                if matches!(parent.scheme, Scheme::Ssh { .. }) {
                    return None;
                }
                let name = place.at.file_name().map(|name| name.to_os_string())?;
                if !self.intercepts(pane, &parent) {
                    return None;
                }
                self.start_local_read(LocalReadRequest {
                    pane: pane.id,
                    to: parent,
                    history: None,
                    select_name: Some(name),
                    refresh: false,
                    symlink: None,
                    trash: false,
                });
                Some(Outcome::Handled)
            }
            bower_core::PlaceKind::Fixed
            | bower_core::PlaceKind::Device
            | bower_core::PlaceKind::Server
            | bower_core::PlaceKind::Favorite => {
                if matches!(place.at.scheme, Scheme::Ssh { .. }) && !pane.root {
                    return None;
                }
                if !self.intercepts(pane, &place.at) {
                    return None;
                }
                self.start_navigation(pane.id, place.at, None, None);
                Some(Outcome::Handled)
            }
        }
    }

    /// Handle `trash:browse` off the UI thread (R-8, R-9).
    fn trash_navigation(&mut self, pane: &Pane) -> Option<Outcome> {
        let Some(at) = trash_files_dir() else {
            return Some(Outcome::rejected("the trash folder does not exist"));
        };
        if !self.intercepts(pane, &at) {
            return None;
        }
        self.start_local_read(LocalReadRequest {
            pane: pane.id,
            to: at,
            history: None,
            select_name: None,
            refresh: false,
            symlink: None,
            trash: true,
        });
        Some(Outcome::Handled)
    }

    /// Handle `archive:browse` off the UI thread (R-8, R-121).
    fn archive_navigation(&mut self, pane: &Pane) -> Option<Outcome> {
        let entry = pane.current()?.clone();
        if entry.kind != Kind::File {
            return None;
        }
        let at = pane.at.join(&entry.name);
        if matches!(pane.at.scheme, Scheme::Archive { .. }) || !bower_core::preview::is_archive(&at)
        {
            return None;
        }
        let target = bower_core::preview::archive_root(&at);
        if !self.intercepts(pane, &target) {
            return None;
        }
        self.start_navigation(pane.id, target, None, None);
        Some(Outcome::Handled)
    }
}

/// Read one local listing and its disk space on the worker (R-8, R-4).
fn read_local(
    storage: &dyn Storage,
    to: &Location,
) -> (
    std::result::Result<Listing, String>,
    Option<DiskSpace>,
    Option<EntryFallback>,
) {
    let listing = storage.read_dir(to).map_err(|error| error.to_string());
    let disk_space = storage.disk_space(to).ok().flatten();
    (listing, disk_space, None)
}

/// Read one Trash folder listing and its metadata on the worker (R-9).
fn read_trash_local(
    storage: &dyn Storage,
    at: &Location,
) -> (
    std::result::Result<Listing, String>,
    Option<DiskSpace>,
    Option<EntryFallback>,
    Option<TrashMeta>,
) {
    let disk_space = storage.disk_space(at).ok().flatten();
    let listing = match storage.read_dir(at) {
        Ok(listing) => listing,
        Err(error) => return (Err(error.to_string()), disk_space, None, None),
    };
    let items = storage.trash_items().unwrap_or_default();
    let mut meta = HashMap::new();
    let mut entries: Vec<Entry> = listing.entries.iter().cloned().collect();
    for item in items {
        let path = item.path.clone();
        let deleted_at = item.deleted_at;
        meta.insert(path.clone(), (item.original, deleted_at));
        if entries.iter().any(|entry| at.join(&entry.name) == path) {
            continue;
        }
        let mut entry = Entry::file(trash_entry_name(at, &path));
        entry.modified = deleted_at;
        entries.push(entry);
    }
    let mut listing = listing;
    listing.entries = entries.into();
    (Ok(listing), disk_space, None, Some(meta))
}

/// The entry name of one Trash item in its pane (R-9).
fn trash_entry_name(at: &Location, path: &Location) -> OsString {
    let relative = path
        .path
        .strip_prefix(&at.path)
        .unwrap_or(path.path.as_path());
    relative.as_os_str().to_os_string()
}

/// Resolve one symlink chain on the worker (R-8, R-9).
fn resolve_symlink_kind(storage: &dyn Storage, at: &Location) -> std::result::Result<Kind, String> {
    let missing = || "the symlink target is missing or loops".to_string();
    let mut current = at.clone();
    let mut hops = 0;
    loop {
        let entry = storage.stat(&current).map_err(|_| missing())?;
        if entry.kind != Kind::Symlink {
            return Ok(entry.kind);
        }
        let Some(link_to) = entry.link_to else {
            return Err(missing());
        };
        hops += 1;
        if hops > MAX_SYMLINK_HOPS {
            return Err(missing());
        }
        current = link_to;
    }
}

/// True when the user storage can read `at` (R-139, D-119).
fn user_can_read(storage: &dyn Storage, at: &Location) -> bool {
    match storage.stat(at) {
        Ok(entry) => match entry.kind {
            Kind::Dir => storage.read_dir(at).is_ok_and(|listing| listing.readable),
            Kind::File => storage.read_prefix(at, 0).is_ok(),
            _ => true,
        },
        Err(_) => false,
    }
}

/// The trash `files` folder of the user (R-115).
fn trash_files_dir() -> Option<Location> {
    let xdg = std::env::var_os("XDG_DATA_HOME");
    let home = std::env::var_os("HOME");
    let base = match xdg.filter(|value| !value.is_empty()) {
        Some(value) => PathBuf::from(value).join("Trash"),
        None => PathBuf::from(home.filter(|value| !value.is_empty())?)
            .join(".local")
            .join("share")
            .join("Trash"),
    };
    Some(Location::new_local(base.join("files")))
}

/// One pane by its id across every tab.
fn pane_by_id(state: &bower_core::AppState, id: PaneId) -> Option<&Pane> {
    state
        .tabs
        .iter()
        .flat_map(|tab| tab.panes.values())
        .find(|pane| pane.id == id)
}

/// Move one pane and update its history step (R-104, R-10).
fn move_with_history(pane: &mut Pane, history: RootHistory, to: Location, listing: Listing) {
    let current = pane.at.clone();
    match history {
        RootHistory::Back => {
            let _ = pane.history.back(current);
        }
        RootHistory::Forward => {
            let _ = pane.history.forward(current);
        }
    }
    let history = std::mem::take(&mut pane.history);
    pane.move_to(to, listing);
    pane.history = history;
}

/// True while an open row or overlay keeps the retry row closed (R-102).
fn retry_blocked(root: &Root) -> bool {
    root.input.is_some()
        || root.retry_task.is_some()
        || root.state.palette_open
        || root.state.menu_open
        || root.state.undo_history_open
        || root.state.properties_open
        || !root.state.checksums.is_empty()
}

/// The first failed task that the retry row asks about (R-102).
fn retry_candidate(root: &Root) -> Option<TaskId> {
    root.tasks
        .snapshot()
        .into_iter()
        .find(|view| {
            matches!(&view.state, TaskState::Failed(_))
                && !root.retry_seen.contains(&view.id)
                && root.tasks.failed_items(view.id).is_some()
        })
        .map(|view| view.id)
}

/// Poll the background read workers on each frame while one runs (R-103,
/// R-104, R-8, N-16).
pub(super) fn walk_root_mode(entity: Entity<Root>, window: &mut Window, cx: &mut App) {
    entity.update(cx, |root, cx| {
        root.poll_root_mode();
        if root.needs_rebuild() {
            root.rebuild_views(window, cx);
        }
        cx.notify();
    });
    if entity.read(cx).background_pending() {
        window.on_next_frame(move |window, cx| walk_root_mode(entity, window, cx));
    }
}
