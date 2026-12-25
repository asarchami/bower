//! The window SSH worker, reply polling, connection state, and Retry (D-14).
//!
//! One slot and one generation cover the SSH jobs of the window, like the
//! root-mode read slot. Commands submit work through [`RootIo`], and a worker
//! thread runs the blocking storage call. The view polls the slot each frame.

use std::collections::HashSet;
use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

use bower_core::{
    CommandId, FocusId, IoJob, IoReply, IoSubmit, Pane, PlanKind, Priority, SshState, Tab,
};
use bower_shared::{Location, PaneId, Scheme, SshSession, TabId};

use super::Root;
use super::model::{
    focus_pane, palette_context_of, pane_header_line, pane_header_text, ssh_retry_state,
};
use super::preview::lock_value;

/// The notice of a remote reply that no longer matches a waiting job (R-15).
const STALE_REPLY_NOTICE: &str = "the stale remote reply is dropped";

/// The tag of one waiting SSH job: tab, pane, session, and generation.
pub(super) type IoTag = (TabId, PaneId, SshSession, u64);

/// One reply in the window slot with its slot generation.
pub(super) struct IoSlotEntry {
    pub(super) generation: u64,
    pub(super) reply: IoReply,
}

/// The submit of one window command run over the shared SSH slot.
pub(super) struct RootIo {
    slot: Arc<Mutex<Option<IoSlotEntry>>>,
    generation: AtomicU64,
    submitted: AtomicBool,
    last_tag: Mutex<Option<IoTag>>,
    in_flight: Arc<Mutex<HashSet<(TabId, PaneId)>>>,
    stale: Arc<AtomicBool>,
    block_pane: bool,
}

impl RootIo {
    /// Build one submit over the slot of the root.
    pub(super) fn new(
        slot: Arc<Mutex<Option<IoSlotEntry>>>,
        generation: u64,
        in_flight: Arc<Mutex<HashSet<(TabId, PaneId)>>>,
        stale: Arc<AtomicBool>,
        block_pane: bool,
    ) -> Self {
        Self {
            slot,
            generation: AtomicU64::new(generation),
            submitted: AtomicBool::new(false),
            last_tag: Mutex::new(None),
            in_flight,
            stale,
            block_pane,
        }
    }

    /// The slot generation of the last submitted job.
    pub(super) fn generation(&self) -> u64 {
        self.generation.load(Ordering::SeqCst)
    }

    /// True when this run submitted a job.
    pub(super) fn submitted(&self) -> bool {
        self.submitted.load(Ordering::SeqCst)
    }

    /// The tag of the last submitted job.
    pub(super) fn last_tag(&self) -> Option<IoTag> {
        *lock_value(&self.last_tag)
    }
}

impl IoSubmit for RootIo {
    fn submit(&self, job: IoJob) {
        let IoJob {
            tab,
            pane,
            session,
            generation: job_generation,
            work,
        } = job;
        let key = (tab, pane);
        let block_pane = self.block_pane;
        if block_pane {
            let mut in_flight = lock_value(&self.in_flight);
            if !in_flight.insert(key) {
                // One open per pane runs at a time.
                return;
            }
        }
        let generation = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
        *lock_value(&self.last_tag) = Some((tab, pane, session, job_generation));
        self.submitted.store(true, Ordering::SeqCst);
        {
            let mut slot = lock_value(&self.slot);
            if slot.is_some() {
                self.stale.store(true, Ordering::SeqCst);
            }
            *slot = None;
        }
        let slot = Arc::clone(&self.slot);
        let in_flight = Arc::clone(&self.in_flight);
        let stale = Arc::clone(&self.stale);
        let spawned = thread::Builder::new()
            .name("bower-ssh-io".to_string())
            .spawn(move || {
                let reply = (work)();
                if block_pane {
                    lock_value(&in_flight).remove(&key);
                }
                let mut guard = lock_value(&slot);
                if guard
                    .as_ref()
                    .is_none_or(|current| current.generation <= generation)
                {
                    if guard
                        .as_ref()
                        .is_some_and(|current| current.generation < generation)
                    {
                        stale.store(true, Ordering::SeqCst);
                    }
                    *guard = Some(IoSlotEntry { generation, reply });
                } else {
                    stale.store(true, Ordering::SeqCst);
                }
            });
        if let Err(error) = spawned {
            if block_pane {
                lock_value(&self.in_flight).remove(&key);
            }
            let reply = IoReply::Error {
                tab,
                pane,
                session,
                message: format!("the ssh worker starts no thread: {error}"),
                generation: job_generation,
            };
            let mut guard = lock_value(&self.slot);
            if guard
                .as_ref()
                .is_none_or(|current| current.generation <= generation)
            {
                *guard = Some(IoSlotEntry { generation, reply });
            }
        }
    }
}

impl Root {
    /// Build the submit adapter of one command run over the root slot.
    pub(super) fn io_adapter(&self) -> RootIo {
        RootIo::new(
            Arc::clone(&self.io_slot),
            self.io_generation,
            Arc::clone(&self.io_in_flight),
            Arc::clone(&self.io_stale),
            true,
        )
    }

    /// Build the submit adapter of one owner name lookup (R-12, D-9).
    ///
    /// The lookup leaves the pane in-flight gate free, so a reconnect read
    /// can start while a lookup waits.
    pub(super) fn property_io_adapter(&self) -> RootIo {
        RootIo::new(
            Arc::clone(&self.io_slot),
            self.io_generation,
            Arc::clone(&self.io_in_flight),
            Arc::clone(&self.io_stale),
            false,
        )
    }

    /// Take the generation, pending flag, and tag of a command run.
    pub(super) fn absorb_io(&mut self, io: &RootIo) {
        if io.submitted() {
            self.io_generation = io.generation();
            self.io_pending = true;
            self.io_tag = io.last_tag();
        }
    }
}

impl Root {
    /// Start one remote directory read on the SSH worker.
    pub(super) fn submit_remote_listing_job(
        &mut self,
        tab: TabId,
        pane: PaneId,
        session: SshSession,
        generation: u64,
        at: Location,
        select: Option<OsString>,
    ) -> bool {
        let storage = Arc::clone(&self.storage);
        let read_at = at.clone();
        let work = Box::new(move || match storage.read_dir(&read_at) {
            Ok(listing) => {
                let at = listing.at.clone();
                IoReply::Listing {
                    tab,
                    pane,
                    session,
                    at,
                    listing,
                    generation,
                }
            }
            Err(error) => IoReply::Error {
                tab,
                pane,
                session,
                message: error.message,
                generation,
            },
        });
        let io = self.io_adapter();
        io.submit(IoJob {
            tab,
            pane,
            session,
            generation,
            work,
        });
        let submitted = io.submitted();
        if submitted && select.is_some() {
            self.io_select = select.map(|name| (pane, name));
        }
        self.absorb_io(&io);
        submitted
    }

    /// Bind one remote place to the active tab and submit its read (R-11).
    pub(super) fn submit_remote_open(&mut self, to: &Location, select: Option<OsString>) -> bool {
        let bound = bower_core::rebind(&mut self.state, to);
        let Scheme::Ssh { session, .. } = &bound.scheme else {
            return false;
        };
        let session = *session;
        let Some(tab) = self.state.active_tab() else {
            return false;
        };
        let tab_id = tab.id;
        let pane_id = tab.focus;
        let Some(pane) = tab.panes.get(&pane_id) else {
            return false;
        };
        let generation = pane.listing.generation;
        let submitted =
            self.submit_remote_listing_job(tab_id, pane_id, session, generation, bound, select);
        if submitted {
            self.state.focus = FocusId::Pane(pane_id);
            self.sidebar.focused = false;
            self.stale = true;
        }
        submitted
    }
}

impl Root {
    /// Poll the SSH worker slot and apply the matching reply (R-15, N-1).
    pub fn poll_ssh_io(&mut self) {
        if self.io_stale.swap(false, Ordering::SeqCst) {
            self.notify_error(STALE_REPLY_NOTICE);
        }
        let Some(done) = lock_value(&self.io_slot).take() else {
            return;
        };
        if done.generation != self.io_generation {
            self.notify_error(STALE_REPLY_NOTICE);
            return;
        }
        self.io_pending = false;
        let applied = self.apply_io_reply(done.reply);
        self.io_tag = None;
        if !applied {
            self.notify_error(STALE_REPLY_NOTICE);
        }
        self.overlay = self.derive_overlay();
    }

    /// Apply one reply after its tab, pane, session, and generation match.
    fn apply_io_reply(&mut self, reply: IoReply) -> bool {
        let (tab_id, pane_id, session, generation) = reply.tag();
        if self.io_tag != Some((tab_id, pane_id, session, generation)) {
            return false;
        }
        let Some(tab) = self.state.tabs.iter().find(|tab| tab.id == tab_id) else {
            return false;
        };
        let Some(pane) = tab.panes.get(&pane_id) else {
            return false;
        };
        let Some(entry) = tab.ssh_sessions.get(&session) else {
            return false;
        };
        if pane.listing.generation != generation {
            return false;
        }
        if let Scheme::Ssh {
            session: pane_session,
            ..
        } = &pane.at.scheme
            && *pane_session != session
        {
            return false;
        }
        if let IoReply::Listing { at, .. } = &reply {
            let Scheme::Ssh {
                destination,
                session: reply_session,
            } = &at.scheme
            else {
                return false;
            };
            if *reply_session != session || *destination != entry.destination {
                return false;
            }
            if matches!(pane.at.scheme, Scheme::Archive { .. }) {
                return false;
            }
        }
        match reply {
            IoReply::Listing { at, listing, .. } => {
                let selected = self
                    .io_select
                    .take()
                    .filter(|(target, _)| *target == pane_id)
                    .map(|(_, name)| name);
                let Some(tab) = self.state.tabs.iter_mut().find(|tab| tab.id == tab_id) else {
                    return false;
                };
                if let Some(entry) = tab.ssh_sessions.get_mut(&session) {
                    entry.state = SshState::Ready;
                }
                let Some(pane) = tab.panes.get_mut(&pane_id) else {
                    return false;
                };
                if pane.at == at {
                    pane.full = Arc::clone(&listing.entries);
                    pane.listing = listing;
                    pane.resort();
                    pane.clamp_cursor();
                } else {
                    pane.move_to(at, listing);
                }
                if let Some(name) = selected
                    && let Some(index) = pane
                        .listing
                        .entries
                        .iter()
                        .position(|entry| entry.name == name)
                {
                    pane.cursor = index;
                }
                self.palette_context = palette_context_of(&self.state);
                self.stale = true;
                true
            }
            IoReply::Plan { plan, .. } => {
                let dropped = match plan.kind {
                    PlanKind::Delete | PlanKind::Trash => plan
                        .items
                        .iter()
                        .map(|item| item.from.clone())
                        .collect::<Vec<_>>(),
                    _ => Vec::new(),
                };
                if self
                    .io_select
                    .as_ref()
                    .is_some_and(|(target, _)| *target == pane_id)
                {
                    self.io_select = None;
                }
                if let Some(tab) = self.state.tabs.iter_mut().find(|tab| tab.id == tab_id)
                    && let Some(entry) = tab.ssh_sessions.get_mut(&session)
                    && entry.state == SshState::Connecting
                {
                    entry.state = SshState::Ready;
                }
                self.tasks.submit(plan, Priority::User);
                for from in dropped {
                    self.state.marks.remove(&from);
                }
                self.stale = true;
                true
            }
            IoReply::Error { message, .. } => {
                if self
                    .io_select
                    .as_ref()
                    .is_some_and(|(target, _)| *target == pane_id)
                {
                    self.io_select = None;
                }
                if let Some(tab) = self.state.tabs.iter_mut().find(|tab| tab.id == tab_id)
                    && let Some(entry) = tab.ssh_sessions.get_mut(&session)
                {
                    entry.state = SshState::Failed(message.clone());
                }
                self.notify_error(format!("the ssh connection fails: {message}"));
                self.palette_context = palette_context_of(&self.state);
                self.stale = true;
                true
            }
            IoReply::Owners { names, .. } => {
                self.property_names.entry(session).or_default().merge(names);
                self.refresh_properties_panel();
                self.stale = true;
                true
            }
        }
    }
}

impl Root {
    /// Cancel the tasks of the focused lost SSH session before reconnect
    /// (R-15).
    pub(super) fn cancel_reconnect_tasks(&mut self) {
        let Some(pane) = focus_pane(&self.state) else {
            return;
        };
        let Scheme::Ssh { session, .. } = &pane.at.scheme else {
            return;
        };
        let session = *session;
        let lost = self
            .state
            .active_tab()
            .and_then(|tab| tab.ssh_sessions.get(&session))
            .is_some_and(|entry| !matches!(entry.state, SshState::Ready));
        if lost {
            self.tasks.cancel_session(session);
            self.clear_property_names(session);
        }
    }

    /// Cancel the session tasks and reconnect one lost pane (R-15).
    pub fn retry_pane(&mut self, pane_id: PaneId) -> bool {
        let Some(tab_index) = self
            .state
            .tabs
            .iter()
            .position(|tab| tab.panes.contains_key(&pane_id))
        else {
            return false;
        };
        let session = {
            let Some(pane) = self.state.tabs[tab_index].panes.get(&pane_id) else {
                return false;
            };
            let Scheme::Ssh { session, .. } = &pane.at.scheme else {
                return false;
            };
            *session
        };
        let lost = self.state.tabs[tab_index]
            .ssh_sessions
            .get(&session)
            .is_some_and(|entry| ssh_retry_state(&entry.state));
        if !lost {
            return false;
        }
        self.state.active = tab_index;
        self.state.tabs[tab_index].focus = pane_id;
        self.state.focus = FocusId::Pane(pane_id);
        self.sidebar.focused = false;
        self.pane_retry_hover = None;
        self.tasks.cancel_session(session);
        self.run_command(CommandId("ssh:reconnect"), None)
    }

    /// Run the Retry button of one lost pane (R-15).
    pub fn click_pane_retry(&mut self, pane_id: PaneId) -> bool {
        self.retry_pane(pane_id)
    }

    /// Set the Retry button under the pointer (R-15).
    pub fn hover_pane_retry(&mut self, pane_id: PaneId, hovered: bool) {
        if hovered {
            self.pane_retry_hover = Some(pane_id);
        } else if self.pane_retry_hover == Some(pane_id) {
            self.pane_retry_hover = None;
        }
    }

    /// True when the Retry button of one pane is under the pointer.
    pub(super) fn retry_hovered(&self, pane_id: PaneId) -> bool {
        self.pane_retry_hover == Some(pane_id)
    }
}

impl Root {
    /// The header text and Retry flag of one pane (R-15, R-125).
    pub(super) fn ssh_header_state(&self, tab: &Tab, pane: &Pane) -> Option<(String, bool)> {
        if let Scheme::Ssh { session, .. } = &pane.at.scheme {
            let state = tab.ssh_sessions.get(session).map(|entry| &entry.state);
            let text = pane_header_line(&pane.at, pane.root, state)?;
            return Some((text, state.is_some_and(ssh_retry_state)));
        }
        if self.io_pending
            && let Some((tab_id, pane_id, session, _)) = self.io_tag
            && tab_id == tab.id
            && pane_id == pane.id
            && let Some(entry) = tab.ssh_sessions.get(&session)
        {
            let at = Location::from_parts(
                Scheme::Ssh {
                    destination: entry.destination.clone(),
                    session,
                },
                PathBuf::from("/"),
            );
            let text = pane_header_line(&at, pane.root, Some(&entry.state))?;
            return Some((text, ssh_retry_state(&entry.state)));
        }
        pane_header_text(Some(&pane.at), pane.root).map(|text| (text, false))
    }

    /// The header text of one pane of the active tab (R-15, R-125).
    pub fn pane_header_line_for(&self, pane_id: PaneId) -> Option<String> {
        let tab = self.state.active_tab()?;
        let pane = tab.panes.get(&pane_id)?;
        self.ssh_header_state(tab, pane).map(|(text, _)| text)
    }

    /// True when one pane of the active tab shows the lost state (R-15).
    pub fn pane_retry_visible(&self, pane_id: PaneId) -> bool {
        let Some(tab) = self.state.active_tab() else {
            return false;
        };
        let Some(pane) = tab.panes.get(&pane_id) else {
            return false;
        };
        self.ssh_header_state(tab, pane)
            .is_some_and(|(_, retry)| retry)
    }
}
