//! Current-search state, the filter worker, and the search actions
//! (design sections 3 and 4, R-201 to R-207, N-40).

use std::sync::mpsc;
use std::sync::{Arc, Mutex};

use bower_core::search_entries;
use bower_shared::{Entry, Location, PaneId, Scheme};

use crate::gpui_prelude::{App, Entity, Window};

use super::Root;

/// The search surface that the next open command starts (R-201, R-208).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchMode {
    /// The top current-directory dialog (R-201).
    Current,
    /// The centered recursive modal (R-208).
    Recursive,
}

/// The control or result row under the pointer (R-214).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchHover {
    /// The `OK` button.
    Ok,
    /// The `Select all` button.
    SelectAll,
    /// One result row (R-214).
    Row(usize),
}

/// The open search surface and its one active action (design section 4).
pub struct SearchUi {
    /// The surface that the state serves.
    pub mode: SearchMode,
    /// The pane that the open command captured.
    pub pane: PaneId,
    /// The typed query.
    pub query: String,
    /// The generation of the latest filter job (N-40).
    pub generation: u64,
    /// The control or row under the pointer (R-214).
    pub hover: Option<SearchHover>,
    /// The active traversal session after a confirm (R-206).
    pub session: Option<SearchSession>,
    /// The loaded snapshot and the rows of the last accepted reply.
    pub current: Option<CurrentSearch>,
    /// The one filter worker of the current dialog (N-40).
    worker: Option<FilterWorker>,
    /// The listing snapshot that the active session reads (R-206).
    session_entries: Option<Arc<[Entry]>>,
}

/// The current-search snapshot, the match rows, and the applied generation.
pub struct CurrentSearch {
    /// The loaded visible entries at snapshot time (D-205).
    pub entries: Arc<[Entry]>,
    /// The matching row indexes of the last accepted reply.
    pub rows: Vec<usize>,
    /// The generation of the last accepted reply (N-40).
    pub applied_generation: u64,
}

/// One traversal session after `Enter` or `OK` (R-206).
pub struct SearchSession {
    /// The captured pane.
    pub pane: PaneId,
    /// The directory of the captured pane.
    pub dir: Location,
    /// The row indexes of the confirmed query.
    pub matches: Vec<usize>,
    /// The index inside `matches` that the cursor points at.
    pub position: usize,
}

/// One filter request for the current dialog worker (N-40).
struct FilterJob {
    query: String,
    generation: u64,
    entries: Arc<[Entry]>,
}

/// One filter reply with its generation and matching row indexes (N-40).
struct FilterReply {
    generation: u64,
    rows: Vec<usize>,
}

/// One worker that filters snapshots off the UI thread (N-40).
struct FilterWorker {
    jobs: mpsc::Sender<FilterJob>,
    replies: Mutex<mpsc::Receiver<FilterReply>>,
}

impl FilterWorker {
    /// Start one filter thread for the life of one dialog (N-40).
    fn start() -> std::io::Result<Self> {
        let (jobs, job_rx) = mpsc::channel::<FilterJob>();
        let (reply_tx, reply_rx) = mpsc::channel::<FilterReply>();
        std::thread::Builder::new()
            .name("bower-search-filter".to_string())
            .spawn(move || filter_loop(job_rx, reply_tx))?;
        Ok(Self {
            jobs,
            replies: Mutex::new(reply_rx),
        })
    }

    /// Send one job and answer false when the worker channel closes.
    fn send(&self, job: FilterJob) -> bool {
        self.jobs.send(job).is_ok()
    }

    /// Take every reply that arrived, without a block (N-40).
    fn take_replies(&self) -> Vec<FilterReply> {
        let Ok(receiver) = self.replies.lock() else {
            return Vec::new();
        };
        let mut replies = Vec::new();
        while let Ok(reply) = receiver.try_recv() {
            replies.push(reply);
        }
        replies
    }
}

/// Filter each job with the current query and send one reply (N-40).
fn filter_loop(jobs: mpsc::Receiver<FilterJob>, replies: mpsc::Sender<FilterReply>) {
    while let Ok(job) = jobs.recv() {
        let rows = search_entries(job.entries.as_ref(), &job.query);
        let reply = FilterReply {
            generation: job.generation,
            rows,
        };
        if replies.send(reply).is_err() {
            break;
        }
    }
}

impl SearchUi {
    /// Build the current dialog over one snapshot and worker (R-201).
    fn current(pane: PaneId, entries: Arc<[Entry]>, worker: FilterWorker) -> Self {
        Self {
            mode: SearchMode::Current,
            pane,
            query: String::new(),
            generation: 1,
            hover: None,
            session: None,
            current: Some(CurrentSearch {
                entries,
                rows: Vec::new(),
                applied_generation: 0,
            }),
            worker: Some(worker),
            session_entries: None,
        }
    }

    /// Build the recursive modal state with no scan yet (R-208, W6).
    fn recursive(pane: PaneId) -> Self {
        Self {
            mode: SearchMode::Recursive,
            pane,
            query: String::new(),
            generation: 0,
            hover: None,
            session: None,
            current: None,
            worker: None,
            session_entries: None,
        }
    }

    /// Accept one reply when its generation is the current one (N-40).
    pub(super) fn accept_current_reply(&mut self, generation: u64, rows: Vec<usize>) -> bool {
        if generation != self.generation {
            return false;
        }
        let Some(current) = self.current.as_mut() else {
            return false;
        };
        current.rows = rows;
        current.applied_generation = generation;
        true
    }
}

impl Root {
    /// Run `find:current` or `find:recursive` before command dispatch (D-202).
    pub(super) fn run_search_command(&mut self, id: bower_core::CommandId) -> bool {
        let mode = match id.as_str() {
            "find:current" => SearchMode::Current,
            "find:recursive" => SearchMode::Recursive,
            _ => return false,
        };
        self.open_search(mode);
        true
    }

    /// Open the search surface for the focused pane (R-201, R-209).
    pub fn open_search(&mut self, mode: SearchMode) -> bool {
        let Some(pane) = self.state.active_tab().and_then(|tab| tab.focused()) else {
            self.notify_error("the search needs a focused pane");
            return false;
        };
        let pane_id = pane.id;
        let entries = Arc::clone(&pane.listing.entries);
        let is_archive = matches!(pane.at.scheme, Scheme::Archive { .. });
        let is_root = pane.root;
        if mode == SearchMode::Recursive {
            if is_archive {
                self.notify_error("recursive search does not run in an archive");
                return false;
            }
            if is_root {
                self.notify_error("recursive search does not run in root mode");
                return false;
            }
        }
        self.clear_overlays();
        match mode {
            SearchMode::Current => self.open_current_search(pane_id, entries),
            SearchMode::Recursive => {
                self.search = Some(SearchUi::recursive(pane_id));
                self.stale = true;
                self.overlay = self.derive_overlay();
                true
            }
        }
    }

    /// Start the current dialog worker and the empty-query job (R-201, A-85).
    fn open_current_search(&mut self, pane_id: PaneId, entries: Arc<[Entry]>) -> bool {
        let worker = match FilterWorker::start() {
            Ok(worker) => worker,
            Err(error) => {
                self.notify_error(format!("the search filter starts no worker: {error}"));
                return false;
            }
        };
        self.search = Some(SearchUi::current(pane_id, entries, worker));
        self.send_current_filter_job();
        self.stale = true;
        self.overlay = self.derive_overlay();
        true
    }

    /// Send the query, generation, and snapshot to the filter worker (N-40).
    fn send_current_filter_job(&mut self) {
        let Some(ui) = self.search.as_ref() else {
            return;
        };
        let Some(current) = ui.current.as_ref() else {
            return;
        };
        if ui.session.is_some() {
            return;
        }
        let job = FilterJob {
            query: ui.query.clone(),
            generation: ui.generation,
            entries: Arc::clone(&current.entries),
        };
        let sent = self
            .search
            .as_ref()
            .and_then(|ui| ui.worker.as_ref())
            .is_some_and(|worker| worker.send(job));
        if !sent {
            self.notify_error("the search filter worker stops");
            self.close_search();
        }
    }

    /// True while the current dialog takes keys (R-201, W4).
    pub fn search_dialog_open(&self) -> bool {
        self.search.as_ref().is_some_and(|ui| {
            ui.mode == SearchMode::Current && ui.session.is_none() && ui.current.is_some()
        })
    }

    /// True while a confirmed traversal session is active (R-206).
    pub fn search_session_active(&self) -> bool {
        self.search.as_ref().is_some_and(|ui| ui.session.is_some())
    }

    /// Close the open search surface and end its session (R-202, R-206).
    pub fn close_search(&mut self) {
        if self.search.take().is_some() {
            self.stale = true;
            self.overlay = self.derive_overlay();
        }
    }

    /// End the active traversal session, and answer true when it was active
    /// (R-206, W5).
    pub fn end_search_session(&mut self) -> bool {
        if !self.search_session_active() {
            return false;
        }
        self.close_search();
        true
    }

    /// True while search work waits on a worker or a stale snapshot (N-40).
    pub(super) fn search_walking(&self) -> bool {
        let Some(ui) = self.search.as_ref() else {
            return false;
        };
        let Some(pane) = self
            .state
            .active_tab()
            .and_then(|tab| tab.panes.get(&ui.pane))
        else {
            return true;
        };
        if let Some(session) = ui.session.as_ref() {
            let same_dir = session.dir == pane.at;
            let same_entries = ui
                .session_entries
                .as_ref()
                .is_some_and(|snapshot| Arc::ptr_eq(snapshot, &pane.listing.entries));
            return !same_dir || !same_entries;
        }
        let Some(current) = ui.current.as_ref() else {
            return false;
        };
        !Arc::ptr_eq(&current.entries, &pane.listing.entries)
            || current.applied_generation != ui.generation
    }
}

impl Root {
    /// Poll filter replies and refresh a stale snapshot without a block
    /// (R-203, R-206, N-40).
    pub fn tick_search(&mut self) {
        let Some(ui) = self.search.as_ref() else {
            return;
        };
        let pane_id = ui.pane;
        let pane_state = self
            .state
            .active_tab()
            .and_then(|tab| tab.panes.get(&pane_id))
            .map(|pane| (Arc::clone(&pane.listing.entries), pane.at.clone()));
        let Some((entries, at)) = pane_state else {
            self.close_search();
            return;
        };
        let focused = self
            .state
            .active_tab()
            .and_then(|tab| tab.focused())
            .map(|pane| pane.id);
        if self.search_session_active() && focused != Some(pane_id) {
            self.end_search_session();
            return;
        }
        if let Some(ui) = self.search.as_ref()
            && let Some(session) = ui.session.as_ref()
        {
            let same_dir = session.dir == at;
            let same_entries = ui
                .session_entries
                .as_ref()
                .is_some_and(|snapshot| Arc::ptr_eq(snapshot, &entries));
            if !same_dir || !same_entries {
                self.end_search_session();
                return;
            }
        }
        if self.dialog_snapshot_stale(&entries) {
            self.refresh_current_search(entries);
        }
        self.poll_current_filter();
    }

    /// True when the current dialog holds an older listing snapshot (D-205).
    fn dialog_snapshot_stale(&self, entries: &Arc<[Entry]>) -> bool {
        let Some(ui) = self.search.as_ref() else {
            return false;
        };
        if ui.mode != SearchMode::Current || ui.session.is_some() {
            return false;
        }
        let Some(current) = ui.current.as_ref() else {
            return false;
        };
        !Arc::ptr_eq(&current.entries, entries)
    }

    /// Re-snapshot the listing, bump the generation, and drop old rows
    /// (D-205, A-92).
    fn refresh_current_search(&mut self, entries: Arc<[Entry]>) {
        {
            let Some(ui) = self.search.as_mut() else {
                return;
            };
            if ui.session.is_some() {
                return;
            }
            let Some(current) = ui.current.as_mut() else {
                return;
            };
            if Arc::ptr_eq(&current.entries, &entries) {
                return;
            }
            current.entries = entries;
            current.rows.clear();
            ui.generation = ui.generation.wrapping_add(1);
        }
        self.send_current_filter_job();
        self.stale = true;
        self.overlay = self.derive_overlay();
    }

    /// Take every filter reply and accept only the current generation
    /// (N-40).
    fn poll_current_filter(&mut self) {
        let replies = self
            .search
            .as_ref()
            .and_then(|ui| ui.worker.as_ref())
            .map(FilterWorker::take_replies)
            .unwrap_or_default();
        if replies.is_empty() {
            return;
        }
        let mut changed = false;
        if let Some(ui) = self.search.as_mut() {
            for reply in replies {
                changed |= ui.accept_current_reply(reply.generation, reply.rows);
            }
        }
        if changed {
            self.stale = true;
            self.overlay = self.derive_overlay();
        }
    }
}

impl Root {
    /// Confirm the current query with `Enter` or `OK` (R-205).
    ///
    /// The dialog closes on a match and starts a traversal session. A pending
    /// filter or an empty result leaves every field unchanged.
    pub fn confirm_current(&mut self) -> bool {
        let ready = {
            let Some(ui) = self.search.as_ref() else {
                return false;
            };
            if ui.mode != SearchMode::Current || ui.session.is_some() {
                return false;
            }
            let Some(current) = ui.current.as_ref() else {
                return false;
            };
            if current.applied_generation != ui.generation || current.rows.is_empty() {
                return false;
            }
            let Some(pane) = self
                .state
                .active_tab()
                .and_then(|tab| tab.panes.get(&ui.pane))
            else {
                return false;
            };
            if !Arc::ptr_eq(&current.entries, &pane.listing.entries) {
                return false;
            }
            (
                ui.pane,
                Arc::clone(&current.entries),
                current.rows.clone(),
                pane.at.clone(),
                pane.listing.entries.len(),
            )
        };
        let (pane_id, entries, rows, dir, listing_len) = ready;
        let Some(row) = rows.first().copied() else {
            return false;
        };
        let cursor = row.min(listing_len.saturating_sub(1));
        let Some(pane) = self
            .state
            .active_tab_mut()
            .and_then(|tab| tab.panes.get_mut(&pane_id))
        else {
            return false;
        };
        pane.cursor = cursor;
        let session = SearchSession {
            pane: pane_id,
            dir,
            matches: rows,
            position: 0,
        };
        if let Some(ui) = self.search.as_mut() {
            ui.current = None;
            ui.session = Some(session);
            ui.worker = None;
            ui.session_entries = Some(entries);
            ui.hover = None;
        }
        self.stale = true;
        self.overlay = self.derive_overlay();
        true
    }

    /// Replace the marks with every current match and close the dialog
    /// (R-207).
    ///
    /// The call sets the anchor to the first match, moves the cursor to the
    /// first match, and starts no session. A pending filter or an empty result
    /// leaves every field unchanged.
    pub fn select_all_current(&mut self) -> bool {
        let ready = {
            let Some(ui) = self.search.as_ref() else {
                return false;
            };
            if ui.mode != SearchMode::Current || ui.session.is_some() {
                return false;
            }
            let Some(current) = ui.current.as_ref() else {
                return false;
            };
            if current.applied_generation != ui.generation || current.rows.is_empty() {
                return false;
            }
            let Some(pane) = self
                .state
                .active_tab()
                .and_then(|tab| tab.panes.get(&ui.pane))
            else {
                return false;
            };
            if !Arc::ptr_eq(&current.entries, &pane.listing.entries) {
                return false;
            }
            let locations: Vec<Location> = current
                .rows
                .iter()
                .filter_map(|index| current.entries.get(*index))
                .map(|entry| pane.at.join(&entry.name))
                .collect();
            if locations.is_empty() {
                return false;
            }
            (
                ui.pane,
                current.rows.clone(),
                locations,
                pane.listing.entries.len(),
            )
        };
        let (pane_id, rows, locations, listing_len) = ready;
        let Some(first_row) = rows.first().copied() else {
            return false;
        };
        let Some(first_location) = locations.first().cloned() else {
            return false;
        };
        let cursor = first_row.min(listing_len.saturating_sub(1));
        self.state.marks.clear();
        for at in locations {
            self.state.marks.insert(at);
        }
        self.mark_anchor = Some(first_location);
        if let Some(pane) = self
            .state
            .active_tab_mut()
            .and_then(|tab| tab.panes.get_mut(&pane_id))
        {
            pane.cursor = cursor;
        }
        self.search = None;
        self.stale = true;
        self.overlay = self.derive_overlay();
        true
    }

    /// Append text to the current query and filter again (R-202).
    pub fn push_search_query(&mut self, text: &str) -> bool {
        if text.is_empty() {
            return false;
        }
        self.edit_current_query(|query| query.push_str(text))
    }

    /// Remove the last character of the current query and filter again
    /// (R-202).
    pub fn pop_search_query(&mut self) -> bool {
        self.edit_current_query(|query| {
            query.pop();
        })
    }

    /// Clear the current query and filter again (R-203, A-85).
    pub fn clear_search_query(&mut self) -> bool {
        self.edit_current_query(String::clear)
    }

    /// Edit the current query, bump the generation, and drop old rows
    /// (R-202, N-40).
    fn edit_current_query(&mut self, edit: impl FnOnce(&mut String)) -> bool {
        let mut query = {
            let Some(ui) = self.search.as_ref() else {
                return false;
            };
            if ui.mode != SearchMode::Current || ui.session.is_some() || ui.current.is_none() {
                return false;
            }
            ui.query.clone()
        };
        let before = query.clone();
        edit(&mut query);
        if query == before {
            return false;
        }
        {
            let Some(ui) = self.search.as_mut() else {
                return false;
            };
            let Some(current) = ui.current.as_mut() else {
                return false;
            };
            ui.query = query;
            ui.generation = ui.generation.wrapping_add(1);
            current.rows.clear();
        }
        self.send_current_filter_job();
        self.stale = true;
        self.overlay = self.derive_overlay();
        true
    }
}

impl Root {
    /// Move the cursor to the next session match with wrap (R-206).
    pub fn search_next(&mut self) -> bool {
        self.step_search_session(1)
    }

    /// Move the cursor to the previous session match with wrap (R-206).
    pub fn search_previous(&mut self) -> bool {
        self.step_search_session(-1)
    }

    /// Step the active session by one match position (R-206, D-199).
    fn step_search_session(&mut self, delta: isize) -> bool {
        let (pane_id, dir, matches, position, snapshot) = {
            let Some(ui) = self.search.as_ref() else {
                return false;
            };
            let Some(session) = ui.session.as_ref() else {
                return false;
            };
            (
                ui.pane,
                session.dir.clone(),
                session.matches.clone(),
                session.position,
                ui.session_entries.clone(),
            )
        };
        let pane_state = self
            .state
            .active_tab()
            .and_then(|tab| tab.panes.get(&pane_id))
            .map(|pane| (Arc::clone(&pane.listing.entries), pane.at.clone()));
        let Some((entries, at)) = pane_state else {
            self.end_search_session();
            return false;
        };
        let same_dir = dir == at;
        let same_entries = snapshot
            .as_ref()
            .is_some_and(|snapshot| Arc::ptr_eq(snapshot, &entries));
        if !same_dir || !same_entries {
            self.end_search_session();
            return false;
        }
        let len = matches.len();
        if len == 0 {
            return false;
        }
        let next_position = if delta >= 0 {
            (position + 1) % len
        } else {
            (position + len - 1) % len
        };
        let cursor = matches[next_position].min(entries.len().saturating_sub(1));
        if let Some(session) = self.search.as_mut().and_then(|ui| ui.session.as_mut()) {
            session.position = next_position;
        }
        if let Some(pane) = self
            .state
            .active_tab_mut()
            .and_then(|tab| tab.panes.get_mut(&pane_id))
        {
            pane.cursor = cursor;
        }
        self.stale = true;
        true
    }
}

/// Poll the search workers on each frame while search work runs (N-40).
pub(super) fn walk_search(entity: Entity<Root>, window: &mut Window, cx: &mut App) {
    entity.update(cx, |root, cx| {
        root.tick_search();
        if root.needs_rebuild() {
            root.rebuild_views(window, cx);
        }
        cx.notify();
    });
    if entity.read(cx).search_walking() {
        window.on_next_frame(move |window, cx| walk_search(entity, window, cx));
    }
}
