//! Current-search state, the filter worker, and the search actions
//! (design sections 3 and 4, R-201 to R-207, N-40).

use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use bower_core::{Axis, FocusId, NameQuery, Pane, Tab, compile_query, search_entries};
use bower_fs::find::ContentMatch;
use bower_shared::{Entry, Listing, Location, PaneId, Scheme, TabId};

use crate::gpui_prelude::{App, Entity, ScrollDelta, Window};
use crate::search::{RECURSIVE_WINDOW, ResultList};
use crate::surface::{SectionId, resolve_section};

use super::Overlay;
use super::Root;
use super::list::wheel_row_steps;
use super::model::pane_mut_by_id;
use super::preview::lock_value;
use super::search_worker::{
    CONTENT_DEBOUNCE, ContentReply, ContentWorkers, OpenReply, SearchWorkers, WorkerReply,
};

/// The idle time before one warm scan starts (R-217, D-211).
const PREWARM_IDLE: Duration = Duration::from_millis(500);

/// The search surface that the next open command starts (R-201, R-208).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchMode {
    /// The top current-directory dialog (R-201).
    Current,
    /// The centered recursive modal (R-208).
    Recursive,
    /// The centered `rg` content search modal (R-10, A-6).
    Content,
}

/// Where one selected search result opens (R-10, N-3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchOpenTarget {
    /// Open in the pane that started the search.
    CurrentPane,
    /// Open in a new tab.
    NewTab,
    /// Open in a new split of the search pane's tab.
    SplitPane,
}

impl SearchOpenTarget {
    /// The visible label of the action (R-10, N-3).
    pub fn label(self) -> &'static str {
        match self {
            SearchOpenTarget::CurrentPane => "Open",
            SearchOpenTarget::NewTab => "Open in new tab",
            SearchOpenTarget::SplitPane => "Open in split",
        }
    }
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
    /// One open action in the search footer (R-10, N-3).
    Open(SearchOpenTarget),
    /// The `Copy path` action in the search footer (R-10, N-3).
    CopyPath,
    /// One search mode button in the modal header (R-10, N-3).
    Mode(SearchMode),
}

/// One row of the search result context menu (R-10, N-3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchMenuAction {
    /// Open the row in the captured pane.
    Open,
    /// Open the row in a new tab.
    OpenInNewTab,
    /// Open the row in a split.
    OpenInSplit,
    /// Put the path text on the clipboard.
    CopyPath,
}

impl SearchMenuAction {
    /// The visible row label (R-10, N-3).
    pub fn label(self) -> &'static str {
        match self {
            SearchMenuAction::Open => "Open",
            SearchMenuAction::OpenInNewTab => "Open in new tab",
            SearchMenuAction::OpenInSplit => "Open in split",
            SearchMenuAction::CopyPath => "Copy path",
        }
    }

    /// The open target that this row runs, or `None` for `Copy path`.
    pub fn target(self) -> Option<SearchOpenTarget> {
        match self {
            SearchMenuAction::Open => Some(SearchOpenTarget::CurrentPane),
            SearchMenuAction::OpenInNewTab => Some(SearchOpenTarget::NewTab),
            SearchMenuAction::OpenInSplit => Some(SearchOpenTarget::SplitPane),
            SearchMenuAction::CopyPath => None,
        }
    }
}

/// One search result context menu with its row, actions, and anchor
/// (R-10, N-3).
#[derive(Clone, Debug, PartialEq)]
pub struct SearchMenu {
    /// The result row that the actions target.
    pub row: usize,
    actions: Vec<SearchMenuAction>,
    /// The action row under the keyboard cursor.
    pub cursor: usize,
    /// The action row under the pointer.
    pub hover: Option<usize>,
    /// The window anchor of the menu.
    pub anchor: (f32, f32),
}

impl SearchMenu {
    /// The actions of the menu in row order.
    pub fn actions(&self) -> &[SearchMenuAction] {
        &self.actions
    }
}

// Test-only override for the `rg` availability check (A-6).
#[cfg(test)]
thread_local! {
    static TEST_RG_MISSING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Set whether the current test thread treats `rg` as missing (A-6).
#[cfg(test)]
pub(super) fn set_test_rg_missing(missing: bool) {
    TEST_RG_MISSING.with(|flag| flag.set(missing));
}

/// True when `rg` can start a content search (R-10, A-6).
fn content_rg_available() -> bool {
    #[cfg(test)]
    if TEST_RG_MISSING.with(|flag| flag.get()) {
        return false;
    }
    bower_fs::program_on_path("rg")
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
    /// The recursive modal state (R-208, W6).
    pub recursive: Option<RecursiveSearch>,
    /// The result context menu of the open modal (R-10, N-3).
    pub menu: Option<SearchMenu>,
    /// The one filter worker of the current dialog (N-40).
    worker: Option<FilterWorker>,
    /// The listing snapshot that the active session reads (R-206).
    session_entries: Option<Arc<[Entry]>>,
}

/// The recursive modal state and its one scan (R-208 to R-213).
pub struct RecursiveSearch {
    /// The pane that the open command captured (A-93).
    pub pane: PaneId,
    /// The directory that the scan starts at (R-210).
    pub root: Location,
    /// The visible result rows (R-214).
    pub list: ResultList,
    /// The open generation of the parent read that runs (R-212).
    pub opening: Option<u64>,
    /// The scan and filter workers, or `None` before the first query.
    pub(super) workers: Option<SearchWorkers>,
    /// The query generation of the rows that the list holds (N-40).
    pub(super) applied_generation: u64,
    /// True when the scan reached its end.
    pub(super) scan_done: bool,
    /// True when the scan reached the row cap.
    pub(super) scan_truncated: bool,
    /// The running content search worker while `SearchMode::Content`
    /// (R-10, A-6, N-2).
    pub(super) content_workers: Option<ContentWorkers>,
    /// The deadline of the debounced content search start (R-10, A-6).
    pub(super) content_due: Option<Instant>,
    /// True when `rg` is missing from `PATH` for this modal (A-6).
    pub(super) content_missing: bool,
}

/// One active or finished warm scan in the one root slot (R-217).
pub struct WarmScan {
    /// The pane that the scan belongs to.
    pub pane: PaneId,
    /// The directory that the scan started at.
    pub root: Location,
    /// True when the scan reached its end.
    pub done: bool,
    /// The scan and filter workers with their raw rows.
    pub(super) workers: SearchWorkers,
    /// True when the scan reached the row cap.
    pub(super) truncated: bool,
}

/// The pane state that one prewarm timer or warm slot belongs to.
#[derive(Clone)]
pub(super) struct PrewarmWatch {
    /// The active tab index at the capture.
    pub(super) tab: usize,
    /// The focused pane at the capture.
    pub(super) pane: PaneId,
    /// The directory of the focused pane at the capture.
    pub(super) at: Location,
    /// True when the focused pane is in root mode at the capture.
    pub(super) root: bool,
    /// The loaded listing of the focused pane at the capture.
    pub(super) listing: Arc<[Entry]>,
    /// The overlay at the capture.
    pub(super) overlay: Overlay,
}

impl PrewarmWatch {
    /// True when both captures name the same pane state.
    pub(super) fn same(&self, other: &Self) -> bool {
        self.tab == other.tab
            && self.pane == other.pane
            && self.at == other.at
            && self.root == other.root
            && self.overlay == other.overlay
            && Arc::ptr_eq(&self.listing, &other.listing)
    }
}

/// The current-search snapshot, the match rows, and the applied generation.
pub struct CurrentSearch {
    /// The loaded visible entries at snapshot time (D-205).
    pub entries: Arc<[Entry]>,
    /// The matching row indexes of the last accepted reply.
    pub rows: Vec<usize>,
    /// The generation of the last accepted reply (N-40).
    pub applied_generation: u64,
    /// The captured pane cursor when the dialog opened (R-218, D-214).
    pub original_cursor: usize,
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
    fn current(
        pane: PaneId,
        entries: Arc<[Entry]>,
        original_cursor: usize,
        worker: FilterWorker,
    ) -> Self {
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
                original_cursor,
            }),
            recursive: None,
            menu: None,
            worker: Some(worker),
            session_entries: None,
        }
    }

    /// Build the recursive modal state over an optional warm scan (R-208,
    /// R-210).
    fn recursive(pane: PaneId, root: Location, warm: Option<WarmScan>) -> Self {
        let mut list = ResultList::new();
        let mut workers = None;
        let mut scan_done = false;
        let mut scan_truncated = false;
        if let Some(warm) = warm {
            list.done = warm.done;
            list.truncated = warm.truncated;
            scan_done = warm.done;
            scan_truncated = warm.truncated;
            workers = Some(warm.workers);
        }
        Self {
            mode: SearchMode::Recursive,
            pane,
            query: String::new(),
            generation: 0,
            hover: None,
            session: None,
            current: None,
            recursive: Some(RecursiveSearch {
                pane,
                root,
                list,
                opening: None,
                workers,
                applied_generation: 0,
                scan_done,
                scan_truncated,
                content_workers: None,
                content_due: None,
                content_missing: false,
            }),
            menu: None,
            worker: None,
            session_entries: None,
        }
    }

    /// Build the content search modal state (R-10, A-6).
    fn content(pane: PaneId, root: Location, missing: bool) -> Self {
        let mut list = ResultList::new();
        list.done = missing;
        Self {
            mode: SearchMode::Content,
            pane,
            query: String::new(),
            generation: 0,
            hover: None,
            session: None,
            current: None,
            recursive: Some(RecursiveSearch {
                pane,
                root,
                list,
                opening: None,
                workers: None,
                applied_generation: 0,
                scan_done: missing,
                scan_truncated: false,
                content_workers: None,
                content_due: None,
                content_missing: missing,
            }),
            menu: None,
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

impl RecursiveSearch {
    /// Apply one scored reply when its generation is the current one (N-40).
    ///
    /// The first reply after a query edit replaces the visible rows and
    /// selects row 0. A later scan chunk appends its rows and keeps the
    /// cursor (R-210, R-211).
    pub(super) fn accept_rows(
        &mut self,
        current_generation: u64,
        reply_generation: u64,
        rows: Vec<Location>,
        replace: bool,
    ) -> bool {
        if reply_generation != current_generation {
            return false;
        }
        let replace = replace || self.applied_generation != reply_generation;
        if replace {
            self.list.replace(rows.into_iter().map(|at| (at, false)));
            self.applied_generation = reply_generation;
            if self.scan_truncated {
                self.list.truncated = true;
            }
        } else {
            self.list.push_batch(rows.into_iter().map(|at| (at, false)));
        }
        self.list.follow_cursor(RECURSIVE_WINDOW);
        true
    }

    /// Apply one content-search chunk when its generation is current
    /// (R-10, A-6).
    pub(super) fn accept_content_matches(
        &mut self,
        current_generation: u64,
        reply_generation: u64,
        matches: Vec<ContentMatch>,
    ) -> bool {
        if reply_generation != current_generation {
            return false;
        }
        if self.applied_generation != reply_generation {
            self.list.replace_content(matches, &self.root.path);
            self.applied_generation = reply_generation;
            if self.scan_truncated {
                self.list.truncated = true;
            }
        } else {
            self.list.push_content_batch(matches, &self.root.path);
        }
        self.list.follow_cursor(RECURSIVE_WINDOW);
        true
    }
}

impl Root {
    /// Run `find:current`, `find:recursive`, or `find:content` before command
    /// dispatch (D-202, R-10).
    pub(super) fn run_search_command(&mut self, id: bower_core::CommandId) -> bool {
        let mode = match id.as_str() {
            "find:current" => SearchMode::Current,
            "find:recursive" => SearchMode::Recursive,
            "find:content" => SearchMode::Content,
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
        let cursor = pane.cursor;
        let pane_root = pane.at.clone();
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
        if mode == SearchMode::Content {
            if is_archive {
                self.notify_error("content search does not run in an archive");
                return false;
            }
            if is_root {
                self.notify_error("content search does not run in root mode");
                return false;
            }
            if !matches!(pane.at.scheme, Scheme::Local) {
                self.notify_error("content search supports a local folder");
                return false;
            }
        }
        self.clear_overlays();
        match mode {
            SearchMode::Current => self.open_current_search(pane_id, entries, cursor),
            SearchMode::Recursive => self.open_recursive_search(pane_id, pane_root),
            SearchMode::Content => self.open_content_search(pane_id, pane_root),
        }
    }

    /// Start the current dialog worker and the empty-query job (R-201, A-85).
    fn open_current_search(
        &mut self,
        pane_id: PaneId,
        entries: Arc<[Entry]>,
        cursor: usize,
    ) -> bool {
        let worker = match FilterWorker::start() {
            Ok(worker) => worker,
            Err(error) => {
                self.notify_error(format!("the search filter starts no worker: {error}"));
                return false;
            }
        };
        self.search = Some(SearchUi::current(pane_id, entries, cursor, worker));
        self.send_current_filter_job();
        self.stale = true;
        self.overlay = self.derive_overlay();
        self.note_search_change(Instant::now());
        true
    }

    /// Attach the warm scan or start the recursive modal state (R-209,
    /// R-210, R-217).
    fn open_recursive_search(&mut self, pane_id: PaneId, root: Location) -> bool {
        let warm = match self.prewarm.take() {
            Some(warm) if warm.pane == pane_id && warm.root == root => Some(warm),
            Some(warm) => {
                warm.workers.cancel();
                None
            }
            None => None,
        };
        self.prewarm_due = None;
        self.prewarm_watch = None;
        self.search = Some(SearchUi::recursive(pane_id, root, warm));
        self.stale = true;
        self.overlay = self.derive_overlay();
        true
    }

    /// Open the content search modal and report missing `rg` (R-10, A-6).
    fn open_content_search(&mut self, pane_id: PaneId, root: Location) -> bool {
        if let Some(warm) = self.prewarm.take() {
            warm.workers.cancel();
        }
        self.prewarm_due = None;
        self.prewarm_watch = None;
        let missing = !content_rg_available();
        self.search = Some(SearchUi::content(pane_id, root, missing));
        if missing {
            self.notify_error("content search needs rg on PATH");
        }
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

    /// The compiled highlight query for one pane while current search reads
    /// its snapshot (R-219, D-213, D-215).
    pub(super) fn pane_search_highlight(&self, pane: &Pane) -> Option<NameQuery> {
        let ui = self.search.as_ref()?;
        if ui.mode != SearchMode::Current || ui.query.is_empty() || ui.pane != pane.id {
            return None;
        }
        let snapshot = match (ui.current.as_ref(), ui.session.as_ref()) {
            (Some(current), _) => &current.entries,
            (None, Some(_)) => ui.session_entries.as_ref()?,
            (None, None) => return None,
        };
        if !Arc::ptr_eq(snapshot, &pane.listing.entries) {
            return None;
        }
        Some(compile_query(&ui.query))
    }

    /// True while a confirmed traversal session is active (R-206).
    pub fn search_session_active(&self) -> bool {
        self.search.as_ref().is_some_and(|ui| ui.session.is_some())
    }

    /// True while the recursive modal is open (R-208, W6).
    pub fn recursive_search_open(&self) -> bool {
        self.search
            .as_ref()
            .is_some_and(|ui| ui.mode == SearchMode::Recursive && ui.recursive.is_some())
    }

    /// True while the content search modal is open (R-10, A-6).
    pub fn content_search_open(&self) -> bool {
        self.search
            .as_ref()
            .is_some_and(|ui| ui.mode == SearchMode::Content && ui.recursive.is_some())
    }

    /// True while either centered search modal is open (R-208, R-10).
    pub fn search_modal_open(&self) -> bool {
        self.recursive_search_open() || self.content_search_open()
    }

    /// Close the open search surface and end its session (R-202, R-206).
    pub fn close_search(&mut self) {
        self.close_search_at(Instant::now());
    }

    /// Close the open search surface at one time (R-213, D-210).
    fn close_search_at(&mut self, now: Instant) {
        self.close_search_with(now, true);
    }

    /// Close the open search surface and cache or cancel recursive work
    /// (R-212, R-213, D-210).
    fn close_search_with(&mut self, now: Instant, keep_cache: bool) {
        let Some(ui) = self.search.take() else {
            return;
        };
        match ui.mode {
            SearchMode::Current => {
                if ui.session.is_none()
                    && let Some(current) = ui.current.as_ref()
                {
                    self.restore_current_cursor(ui.pane, current.original_cursor);
                }
                self.stale = true;
                self.overlay = self.derive_overlay();
                self.note_search_change(now);
            }
            SearchMode::Recursive => {
                self.open_generation = self.open_generation.wrapping_add(1);
                if let Some(recursive) = ui.recursive
                    && let Some(workers) = recursive.workers
                {
                    let cache = keep_cache
                        && recursive.scan_done
                        && self.search_prewarm
                        && self.pane_in_search_root(recursive.pane, &recursive.root);
                    if cache {
                        self.prewarm = Some(WarmScan {
                            pane: recursive.pane,
                            root: recursive.root,
                            done: true,
                            workers,
                            truncated: recursive.scan_truncated,
                        });
                    } else {
                        workers.cancel();
                    }
                }
                self.stale = true;
                self.overlay = self.derive_overlay();
                self.arm_prewarm(now);
            }
            SearchMode::Content => {
                self.open_generation = self.open_generation.wrapping_add(1);
                if let Some(recursive) = ui.recursive
                    && let Some(mut workers) = recursive.content_workers
                {
                    workers.cancel();
                }
                self.stale = true;
                self.overlay = self.derive_overlay();
                self.arm_prewarm(now);
            }
        }
    }

    /// True when the focused pane stays in the scan root (D-210).
    fn pane_in_search_root(&self, pane_id: PaneId, root: &Location) -> bool {
        let Some(tab) = self.state.active_tab() else {
            return false;
        };
        let Some(pane) = tab.panes.get(&pane_id) else {
            return false;
        };
        tab.focused().map(|focused| focused.id) == Some(pane_id)
            && pane.at == *root
            && matches!(pane.at.scheme, Scheme::Local)
            && !pane.root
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
        if self.open_pending.is_some() || self.prewarm_due.is_some() {
            return true;
        }
        if self.prewarm.as_ref().is_some_and(|warm| !warm.done) {
            return true;
        }
        let Some(ui) = self.search.as_ref() else {
            return false;
        };
        if ui.mode == SearchMode::Recursive {
            let Some(recursive) = ui.recursive.as_ref() else {
                return false;
            };
            if recursive.opening.is_some() {
                return true;
            }
            if recursive.workers.is_none() {
                return false;
            }
            return !recursive.scan_done || recursive.applied_generation != ui.generation;
        }
        if ui.mode == SearchMode::Content {
            let Some(recursive) = ui.recursive.as_ref() else {
                return false;
            };
            if recursive.opening.is_some() || recursive.content_due.is_some() {
                return true;
            }
            if recursive
                .content_workers
                .as_ref()
                .is_some_and(ContentWorkers::is_running)
            {
                return true;
            }
            return !recursive.scan_done && !ui.query.is_empty();
        }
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
    /// Poll replies, timers, and open reads without a block (R-203, R-206,
    /// R-212, R-217, N-40, N-44).
    pub fn tick_search(&mut self) {
        self.tick_search_at(Instant::now());
    }

    /// Poll the search work at one time, for deterministic tests (R-217).
    pub fn tick_search_at(&mut self, now: Instant) {
        self.tick_current_search(now);
        self.tick_recursive_search();
        self.tick_content_search(now);
        self.tick_open_reply(now);
        self.tick_prewarm(now);
    }

    /// Poll the current dialog and its traversal session (R-203, R-206).
    fn tick_current_search(&mut self, now: Instant) {
        let Some(ui) = self.search.as_ref() else {
            return;
        };
        if ui.mode != SearchMode::Current {
            return;
        }
        let pane_id = ui.pane;
        let pane_state = self
            .state
            .active_tab()
            .and_then(|tab| tab.panes.get(&pane_id))
            .map(|pane| (Arc::clone(&pane.listing.entries), pane.at.clone()));
        let Some((entries, at)) = pane_state else {
            self.close_search_at(now);
            return;
        };
        let focused = self
            .state
            .active_tab()
            .and_then(|tab| tab.focused())
            .map(|pane| pane.id);
        if self.search_session_active() && focused != Some(pane_id) {
            self.close_search_at(now);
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
                self.close_search_at(now);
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
            self.preview_current_cursor();
            self.stale = true;
            self.overlay = self.derive_overlay();
        }
    }

    /// Move the captured pane cursor to the first match of a non-empty query
    /// (R-218, D-214).
    fn preview_current_cursor(&mut self) {
        let Some((pane_id, row)) = self.search.as_ref().and_then(|ui| {
            if ui.mode != SearchMode::Current || ui.session.is_some() || ui.query.is_empty() {
                return None;
            }
            let current = ui.current.as_ref()?;
            if current.applied_generation != ui.generation {
                return None;
            }
            Some((ui.pane, *current.rows.first()?))
        }) else {
            return;
        };
        let Some(pane) = self
            .state
            .active_tab_mut()
            .and_then(|tab| tab.panes.get_mut(&pane_id))
        else {
            return;
        };
        let cursor = row.min(pane.listing.entries.len().saturating_sub(1));
        pane.cursor = cursor;
    }

    /// Put the captured pane cursor back at the saved row (R-218, D-214).
    fn restore_current_cursor(&mut self, pane_id: PaneId, original_cursor: usize) {
        let Some(pane) = self
            .state
            .active_tab_mut()
            .and_then(|tab| tab.panes.get_mut(&pane_id))
        else {
            return;
        };
        let cursor = pane.listing.clamp_cursor(original_cursor);
        pane.cursor = cursor;
    }

    /// Poll the recursive worker replies and drop stale generations (N-40,
    /// N-41).
    fn tick_recursive_search(&mut self) {
        let replies = match self.search.as_ref() {
            Some(ui) if ui.mode == SearchMode::Recursive => ui
                .recursive
                .as_ref()
                .and_then(|recursive| recursive.workers.as_ref())
                .map(SearchWorkers::take_replies),
            _ => None,
        };
        let Some(replies) = replies else {
            return;
        };
        if replies.is_empty() {
            return;
        }
        let mut changed = false;
        let mut failures = Vec::new();
        for reply in replies {
            let Some(ui) = self.search.as_mut() else {
                break;
            };
            if ui.mode != SearchMode::Recursive {
                break;
            }
            let generation = ui.generation;
            let Some(recursive) = ui.recursive.as_mut() else {
                continue;
            };
            match reply {
                WorkerReply::Rows {
                    generation: reply_generation,
                    rows,
                    replace,
                } => {
                    if recursive.accept_rows(generation, reply_generation, rows, replace) {
                        changed = true;
                    }
                }
                WorkerReply::Done { truncated } => {
                    recursive.scan_done = true;
                    recursive.list.done = true;
                    if truncated {
                        recursive.scan_truncated = true;
                        recursive.list.truncated = true;
                    }
                    changed = true;
                }
                WorkerReply::Failed { message } => {
                    recursive.scan_done = true;
                    recursive.list.done = true;
                    failures.push(message);
                    changed = true;
                }
            }
        }
        if changed {
            self.stale = true;
            self.overlay = self.derive_overlay();
        }
        for message in failures {
            self.notify_error(format!("the recursive scan stops: {message}"));
        }
    }

    /// Poll the content search job, and start one debounced `rg` job when
    /// due (R-10, A-6, N-2).
    fn tick_content_search(&mut self, now: Instant) {
        let mut changed = false;
        let mut due_ready = false;
        let mut replies = Vec::new();
        let mut content_error = None;
        {
            let Some(ui) = self.search.as_mut() else {
                return;
            };
            if ui.mode != SearchMode::Content {
                return;
            }
            let generation = ui.generation;
            let Some(recursive) = ui.recursive.as_mut() else {
                return;
            };
            if let Some(workers) = recursive.content_workers.as_mut() {
                replies = workers.take_replies();
            }
            if let Some(due) = recursive.content_due
                && now >= due
            {
                recursive.content_due = None;
                due_ready = true;
            }
            for reply in replies {
                match reply {
                    ContentReply::Matches {
                        generation: reply_generation,
                        matches,
                    } => {
                        if recursive.accept_content_matches(generation, reply_generation, matches) {
                            changed = true;
                        }
                    }
                    ContentReply::Failed {
                        generation: reply_generation,
                        message,
                    } => {
                        recursive.content_workers = None;
                        if reply_generation == generation {
                            content_error = Some(message);
                        }
                    }
                    ContentReply::Done {
                        generation: reply_generation,
                    } => {
                        recursive.content_workers = None;
                        if reply_generation == generation {
                            if recursive.applied_generation != generation {
                                recursive.applied_generation = generation;
                                recursive
                                    .list
                                    .replace_content(std::iter::empty(), &recursive.root.path);
                            }
                            recursive.scan_done = true;
                            recursive.list.done = true;
                            if recursive.list.truncated {
                                recursive.scan_truncated = true;
                            }
                            changed = true;
                        }
                    }
                }
            }
        }
        if let Some(message) = content_error {
            self.notify_error(format!("content search fails: {message}"));
            changed = true;
        }
        if due_ready && self.start_content_job() {
            changed = true;
        }
        if changed {
            self.stale = true;
            self.overlay = self.derive_overlay();
        }
    }

    /// Start one content search job for the current query (R-10, A-6, N-2).
    fn start_content_job(&mut self) -> bool {
        let Some((root, query, generation)) = self.search.as_ref().and_then(|ui| {
            if ui.mode != SearchMode::Content {
                return None;
            }
            let recursive = ui.recursive.as_ref()?;
            if recursive.content_missing || ui.query.is_empty() {
                return None;
            }
            Some((recursive.root.clone(), ui.query.clone(), ui.generation))
        }) else {
            return false;
        };
        if let Some(ui) = self.search.as_mut()
            && let Some(recursive) = ui.recursive.as_mut()
        {
            if let Some(mut workers) = recursive.content_workers.take() {
                workers.cancel();
            }
            recursive.content_due = None;
            recursive.scan_done = false;
            recursive.scan_truncated = false;
            recursive.list.done = false;
            recursive
                .list
                .replace_content(std::iter::empty(), &root.path);
        }
        match ContentWorkers::start(&root.path, &query, generation) {
            Ok(workers) => {
                if let Some(recursive) = self.search.as_mut().and_then(|ui| ui.recursive.as_mut()) {
                    recursive.content_workers = Some(workers);
                }
                self.stale = true;
                self.overlay = self.derive_overlay();
                true
            }
            Err(message) => {
                if let Some(recursive) = self.search.as_mut().and_then(|ui| ui.recursive.as_mut()) {
                    recursive.content_missing = true;
                    recursive.content_due = None;
                    recursive.applied_generation = generation;
                    recursive.scan_done = true;
                    recursive.list.done = true;
                    recursive
                        .list
                        .replace_content(std::iter::empty(), &root.path);
                }
                self.notify_error(format!("content search needs rg on PATH: {message}"));
                self.stale = true;
                self.overlay = self.derive_overlay();
                true
            }
        }
    }

    /// Apply or drop the one parent listing reply (R-212, R-213, D-212).
    fn tick_open_reply(&mut self, now: Instant) {
        let Some(reply) = lock_value(&self.open_slot).take() else {
            return;
        };
        let OpenReply {
            generation,
            pane,
            file,
            parent,
            listing,
            target,
        } = reply;
        if self.open_pending == Some(generation) {
            self.open_pending = None;
        }
        let active = self.open_generation == generation
            && self.search.as_ref().is_some_and(|ui| {
                matches!(ui.mode, SearchMode::Recursive | SearchMode::Content)
                    && ui
                        .recursive
                        .as_ref()
                        .is_some_and(|recursive| recursive.opening == Some(generation))
            });
        if !active {
            return;
        }
        if let Some(recursive) = self.search.as_mut().and_then(|ui| ui.recursive.as_mut()) {
            recursive.opening = None;
        }
        match listing {
            Ok(listing) => self.apply_open_reply(pane, file, parent, listing, target, now),
            Err(message) => {
                self.notify_error(format!("the result folder reads no listing: {message}"));
                self.stale = true;
            }
        }
    }

    /// Move the captured pane, open a new tab, or split the tab for the
    /// selected result (R-212, R-10).
    fn apply_open_reply(
        &mut self,
        pane_id: PaneId,
        file: Location,
        parent: Location,
        listing: Listing,
        target: SearchOpenTarget,
        now: Instant,
    ) {
        let name = file.file_name().map(|name| name.to_os_string());
        let Some(index) = name
            .as_ref()
            .and_then(|name| listing.entries.iter().position(|entry| &entry.name == name))
        else {
            self.notify_error("the selected file is not in the folder");
            self.stale = true;
            return;
        };
        let cursor_in = |entries: &[Entry]| {
            name.as_ref()
                .and_then(|name| entries.iter().position(|entry| &entry.name == name))
                .unwrap_or_else(|| index.min(entries.len().saturating_sub(1)))
        };
        match target {
            SearchOpenTarget::CurrentPane => {
                let Some(pane) = pane_mut_by_id(&mut self.state, pane_id) else {
                    self.notify_error("the search pane is gone");
                    self.stale = true;
                    return;
                };
                pane.move_to(parent, listing);
                pane.cursor = cursor_in(&pane.listing.entries);
                self.state.focus = FocusId::Pane(pane_id);
                self.sidebar.focused = false;
                self.stale = true;
                self.close_search_with(now, false);
            }
            SearchOpenTarget::NewTab => {
                let tab_id = TabId(
                    self.state
                        .tabs
                        .iter()
                        .map(|tab| tab.id.0)
                        .max()
                        .unwrap_or(0)
                        + 1,
                );
                let new_id = PaneId(
                    self.state
                        .tabs
                        .iter()
                        .flat_map(|tab| tab.panes.keys())
                        .map(|id| id.0)
                        .max()
                        .unwrap_or(0)
                        + 1,
                );
                let defaults = self.state.config.pane_defaults.clone();
                let mut new_pane = Pane::with_defaults(new_id, listing, defaults);
                new_pane.at = parent;
                new_pane.cursor = cursor_in(&new_pane.listing.entries);
                self.state.tabs.push(Tab::new(tab_id, new_pane));
                self.state.active = self.state.tabs.len() - 1;
                self.state.focus = FocusId::Pane(new_id);
                self.sidebar.focused = false;
                self.stale = true;
                self.close_search_with(now, false);
            }
            SearchOpenTarget::SplitPane => {
                let Some(tab_index) = self
                    .state
                    .tabs
                    .iter()
                    .position(|tab| tab.panes.contains_key(&pane_id))
                else {
                    self.notify_error("the search pane is gone");
                    self.stale = true;
                    return;
                };
                let defaults = self.state.config.pane_defaults.clone();
                self.state.active = tab_index;
                let Some(tab) = self.state.tabs.get_mut(tab_index) else {
                    self.notify_error("the search pane is gone");
                    self.stale = true;
                    return;
                };
                if tab.panes.len() >= 2 {
                    self.notify_error("the tab already holds two panes");
                    self.stale = true;
                    return;
                }
                tab.focus = pane_id;
                let new_id = match tab.split(Axis::Horizontal, 0.5) {
                    Ok(id) => id,
                    Err(error) => {
                        self.notify_error(format!("the search result opens no split: {error}"));
                        self.stale = true;
                        return;
                    }
                };
                let Some(new_pane) = tab.panes.get_mut(&new_id) else {
                    self.notify_error("the split pane is gone");
                    self.stale = true;
                    return;
                };
                let mut fresh = Pane::with_defaults(new_id, listing, defaults);
                fresh.at = parent;
                fresh.cursor = cursor_in(&fresh.listing.entries);
                *new_pane = fresh;
                tab.focus = new_id;
                self.state.focus = FocusId::Pane(new_id);
                self.sidebar.focused = false;
                self.stale = true;
                self.close_search_with(now, false);
            }
        }
    }

    /// Arm the idle prewarm timer for the focused pane (R-217).
    pub(super) fn arm_prewarm(&mut self, now: Instant) {
        self.prewarm_watch = self.prewarm_watch_now();
        self.prewarm_due = None;
        if !self.search_prewarm || self.search_modal_open() || self.prewarm.is_some() {
            return;
        }
        if self
            .prewarm_watch
            .as_ref()
            .is_some_and(|watch| self.watch_eligible(watch))
        {
            self.prewarm_due = Some(now + PREWARM_IDLE);
        }
    }

    /// Reset an unfired prewarm deadline after a key or click (R-217).
    pub(super) fn note_search_activity(&mut self, now: Instant) {
        if self.prewarm_due.is_some() {
            self.prewarm_due = Some(now + PREWARM_IDLE);
        }
    }

    /// Cancel the active warm work, drop the slot, and rearm after a change
    /// (R-217, A-90, D-210).
    pub(super) fn note_search_change(&mut self, now: Instant) {
        self.drop_warm_scan();
        self.prewarm_due = None;
        self.arm_prewarm(now);
    }

    /// Cancel and drop the warm slot when the pane state changed (R-217).
    pub(super) fn sync_prewarm_change(&mut self, now: Instant) {
        if self.search_modal_open() {
            self.drop_warm_scan();
            self.prewarm_due = None;
            self.prewarm_watch = None;
            return;
        }
        let current = self.prewarm_watch_now();
        let changed = match (self.prewarm_watch.as_ref(), current.as_ref()) {
            (Some(previous), Some(current)) => !previous.same(current),
            (None, None) => false,
            _ => true,
        };
        if !changed {
            return;
        }
        self.drop_warm_scan();
        self.prewarm_due = None;
        self.prewarm_watch = current;
        if !self.search_prewarm || self.prewarm.is_some() {
            return;
        }
        if self
            .prewarm_watch
            .as_ref()
            .is_some_and(|watch| self.watch_eligible(watch))
        {
            self.prewarm_due = Some(now + PREWARM_IDLE);
        }
    }

    /// Cancel and drop the warm slot (R-217).
    fn drop_warm_scan(&mut self) {
        if let Some(warm) = self.prewarm.take() {
            warm.workers.cancel();
        }
    }

    /// The pane state that the prewarm timer and slot follow (R-217).
    fn prewarm_watch_now(&self) -> Option<PrewarmWatch> {
        let pane = self.state.active_tab()?.focused()?;
        Some(PrewarmWatch {
            tab: self.state.active,
            pane: pane.id,
            at: pane.at.clone(),
            root: pane.root,
            listing: Arc::clone(&pane.listing.entries),
            overlay: self.derive_overlay(),
        })
    }

    /// True when one pane state can start a warm scan (R-217, A-95).
    fn watch_eligible(&self, watch: &PrewarmWatch) -> bool {
        matches!(watch.at.scheme, Scheme::Local)
            && !watch.root
            && !(watch.at.is_root() && !self.search_prewarm_root)
    }

    /// Fire the idle deadline and poll the warm replies (R-217, N-44).
    fn tick_prewarm(&mut self, now: Instant) {
        if !self.search_prewarm {
            self.drop_warm_scan();
            self.prewarm_due = None;
            return;
        }
        if self.search_modal_open() {
            self.drop_warm_scan();
            self.prewarm_due = None;
            self.prewarm_watch = None;
            return;
        }
        let current = self.prewarm_watch_now();
        let changed = match (self.prewarm_watch.as_ref(), current.as_ref()) {
            (Some(previous), Some(current)) => !previous.same(current),
            (None, None) => false,
            _ => true,
        };
        if changed {
            self.drop_warm_scan();
            self.prewarm_due = None;
            self.prewarm_watch = current;
            if self
                .prewarm_watch
                .as_ref()
                .is_some_and(|watch| self.watch_eligible(watch))
            {
                self.prewarm_due = Some(now + PREWARM_IDLE);
            }
            return;
        }
        let mut warm_failed = false;
        let mut warm_changed = false;
        if let Some(warm) = self.prewarm.as_mut() {
            for reply in warm.workers.take_replies() {
                match reply {
                    WorkerReply::Rows { .. } => {}
                    WorkerReply::Done { truncated } => {
                        warm.done = true;
                        warm.truncated = truncated;
                        warm_changed = true;
                    }
                    WorkerReply::Failed { .. } => {
                        warm_failed = true;
                    }
                }
            }
        }
        if warm_failed {
            self.drop_warm_scan();
            return;
        }
        if warm_changed {
            self.stale = true;
        }
        if let Some(due) = self.prewarm_due
            && now >= due
        {
            self.prewarm_due = None;
            let eligible = self
                .prewarm_watch
                .as_ref()
                .is_some_and(|watch| self.watch_eligible(watch));
            if eligible && self.prewarm.is_none() {
                self.start_warm_scan();
            }
        }
    }

    /// Start one warm scan for the captured pane state (R-217).
    fn start_warm_scan(&mut self) {
        let Some(watch) = self.prewarm_watch.clone() else {
            return;
        };
        let root = watch.at.clone();
        match SearchWorkers::start(&root, self.search_engine, self.search_max_depth) {
            Ok(workers) => {
                self.prewarm = Some(WarmScan {
                    pane: watch.pane,
                    root,
                    done: false,
                    workers,
                    truncated: false,
                });
            }
            Err(_error) => {
                self.prewarm = None;
            }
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
        let mut restore = None;
        {
            let Some(ui) = self.search.as_mut() else {
                return false;
            };
            let Some(current) = ui.current.as_mut() else {
                return false;
            };
            let pane_id = ui.pane;
            let original = current.original_cursor;
            ui.query = query;
            ui.generation = ui.generation.wrapping_add(1);
            current.rows.clear();
            if ui.query.is_empty() {
                restore = Some((pane_id, original));
            }
        }
        if let Some((pane_id, original)) = restore {
            self.restore_current_cursor(pane_id, original);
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

impl Root {
    /// Append text to the recursive query and filter again (R-211).
    pub fn push_recursive_query(&mut self, text: &str) -> bool {
        if text.is_empty() {
            return false;
        }
        self.edit_recursive_query(|query| query.push_str(text))
    }

    /// Remove the last character of the recursive query and filter again
    /// (R-211).
    pub fn pop_recursive_query(&mut self) -> bool {
        self.edit_recursive_query(|query| {
            query.pop();
        })
    }

    /// Clear the recursive query and show no rows (R-209, R-211).
    pub fn clear_recursive_query(&mut self) -> bool {
        self.edit_recursive_query(String::clear)
    }

    /// Edit the recursive or content query and bump the generation.
    /// Clear the rows and start one scan or one debounced `rg` job.
    /// The query must be non-empty (R-210, R-211, R-10, A-6, N-40).
    fn edit_recursive_query(&mut self, edit: impl FnOnce(&mut String)) -> bool {
        let (mode, mut query) = {
            let Some(ui) = self.search.as_ref() else {
                return false;
            };
            if !matches!(ui.mode, SearchMode::Recursive | SearchMode::Content)
                || ui.recursive.is_none()
            {
                return false;
            }
            (ui.mode, ui.query.clone())
        };
        let before = query.clone();
        edit(&mut query);
        if query == before {
            return false;
        }
        if mode == SearchMode::Content {
            {
                let Some(ui) = self.search.as_mut() else {
                    return false;
                };
                if ui.mode != SearchMode::Content {
                    return false;
                }
                ui.query = query.clone();
                ui.generation = ui.generation.wrapping_add(1);
                let generation = ui.generation;
                let Some(recursive) = ui.recursive.as_mut() else {
                    return false;
                };
                if let Some(mut workers) = recursive.content_workers.take() {
                    workers.cancel();
                }
                recursive.content_due = None;
                recursive.scan_done = false;
                recursive.scan_truncated = false;
                recursive.list.done = false;
                recursive
                    .list
                    .replace_content(std::iter::empty(), &recursive.root.path);
                if query.is_empty() || recursive.content_missing {
                    recursive.applied_generation = generation;
                    recursive.scan_done = true;
                    recursive.list.done = true;
                } else {
                    recursive.content_due = Some(Instant::now() + CONTENT_DEBOUNCE);
                }
            }
            self.stale = true;
            self.overlay = self.derive_overlay();
            return true;
        }
        let mut start_error = None;
        let mut send_failed = false;
        {
            let Some(ui) = self.search.as_mut() else {
                return false;
            };
            if ui.mode != SearchMode::Recursive {
                return false;
            }
            ui.query = query.clone();
            ui.generation = ui.generation.wrapping_add(1);
            let generation = ui.generation;
            let Some(recursive) = ui.recursive.as_mut() else {
                return false;
            };
            recursive.list.replace(std::iter::empty());
            if recursive.workers.is_none() && !query.is_empty() {
                match SearchWorkers::start(
                    &recursive.root,
                    self.search_engine,
                    self.search_max_depth,
                ) {
                    Ok(workers) => recursive.workers = Some(workers),
                    Err(error) => {
                        recursive.scan_done = true;
                        recursive.list.done = true;
                        start_error = Some(error);
                    }
                }
            }
            if start_error.is_none()
                && let Some(workers) = recursive.workers.as_ref()
                && !workers.send_query(&query, generation)
            {
                recursive.scan_done = true;
                recursive.list.done = true;
                recursive.workers = None;
                send_failed = true;
            }
        }
        if let Some(error) = start_error {
            self.notify_error(format!("the recursive search starts no scan: {error}"));
        } else if send_failed {
            self.notify_error("the recursive search worker stops");
        }
        self.stale = true;
        self.overlay = self.derive_overlay();
        true
    }

    /// Move the recursive selection down one row with wrap (R-211, D-207).
    pub fn recursive_next(&mut self) -> bool {
        self.step_recursive_selection(1)
    }

    /// Move the recursive selection up one row with wrap (R-211, D-207).
    pub fn recursive_previous(&mut self) -> bool {
        self.step_recursive_selection(-1)
    }

    /// Step the recursive selection and keep it inside the visible window
    /// (R-211, D-207).
    fn step_recursive_selection(&mut self, delta: isize) -> bool {
        let changed = {
            let Some(recursive) = self
                .search
                .as_mut()
                .filter(|ui| matches!(ui.mode, SearchMode::Recursive | SearchMode::Content))
                .and_then(|ui| ui.recursive.as_mut())
            else {
                return false;
            };
            if recursive.list.rows.is_empty() {
                return false;
            }
            if delta >= 0 {
                recursive.list.down();
            } else {
                recursive.list.up();
            }
            recursive.list.follow_cursor(RECURSIVE_WINDOW);
            true
        };
        if changed {
            self.stale = true;
        }
        changed
    }

    /// Select one recursive or content result row under the pointer (R-215,
    /// R-10).
    pub fn select_recursive_row(&mut self, index: usize) -> bool {
        let changed = {
            let Some(recursive) = self
                .search
                .as_mut()
                .filter(|ui| matches!(ui.mode, SearchMode::Recursive | SearchMode::Content))
                .and_then(|ui| ui.recursive.as_mut())
            else {
                return false;
            };
            let Some(last) = recursive.list.rows.len().checked_sub(1) else {
                return false;
            };
            recursive.list.cursor = index.min(last);
            recursive.list.follow_cursor(RECURSIVE_WINDOW);
            true
        };
        if changed {
            self.stale = true;
        }
        changed
    }

    /// Open one recursive or content result row under a double click (R-215,
    /// R-10).
    pub fn open_recursive_row(&mut self, index: usize) -> bool {
        if !self.select_recursive_row(index) {
            return false;
        }
        self.open_recursive_selected()
    }

    /// Open the selected recursive result in the captured pane (R-212).
    pub fn open_recursive_selected(&mut self) -> bool {
        self.open_search_target(SearchOpenTarget::CurrentPane)
    }

    /// Open the selected search result in the chosen target (R-212, R-10,
    /// N-3).
    ///
    /// A pending open ignores a second request. The parent read runs on its
    /// own thread, so the UI keeps drawing and taking keys.
    pub fn open_search_target(&mut self, target: SearchOpenTarget) -> bool {
        let Some((pane_id, file, opening)) = self.search.as_ref().and_then(|ui| {
            if !matches!(ui.mode, SearchMode::Recursive | SearchMode::Content) {
                return None;
            }
            let recursive = ui.recursive.as_ref()?;
            let row = recursive.list.selected()?;
            Some((recursive.pane, row.at.clone(), recursive.opening))
        }) else {
            return false;
        };
        if opening.is_some() {
            return false;
        }
        let Some(parent) = file.parent() else {
            self.notify_error("the selected result holds no folder");
            return false;
        };
        self.open_generation = self.open_generation.wrapping_add(1);
        let generation = self.open_generation;
        *lock_value(&self.open_slot) = None;
        self.open_pending = Some(generation);
        if let Some(recursive) = self.search.as_mut().and_then(|ui| ui.recursive.as_mut()) {
            recursive.opening = Some(generation);
        }
        let storage = Arc::clone(&self.storage);
        let slot = Arc::clone(&self.open_slot);
        let reply_parent = parent.clone();
        let built = std::thread::Builder::new()
            .name("bower-search-open".to_string())
            .spawn(move || {
                let listing = storage
                    .read_dir(&reply_parent)
                    .map_err(|error| error.to_string());
                let reply = OpenReply {
                    generation,
                    pane: pane_id,
                    file,
                    parent: reply_parent,
                    listing,
                    target,
                };
                let mut guard = lock_value(&slot);
                if guard
                    .as_ref()
                    .is_none_or(|current| current.generation <= generation)
                {
                    *guard = Some(reply);
                }
            });
        if let Err(error) = built {
            self.open_pending = None;
            if let Some(recursive) = self.search.as_mut().and_then(|ui| ui.recursive.as_mut()) {
                recursive.opening = None;
            }
            self.notify_error(format!("the result open starts no worker: {error}"));
            return false;
        }
        self.stale = true;
        true
    }

    /// Move the recursive or content visible window by `delta` rows
    /// (R-215, D-207, R-10).
    ///
    /// The selection stays unchanged. A positive delta shows later rows.
    pub fn scroll_recursive(&mut self, delta: i32) -> bool {
        let changed = {
            let Some(recursive) = self
                .search
                .as_mut()
                .filter(|ui| matches!(ui.mode, SearchMode::Recursive | SearchMode::Content))
                .and_then(|ui| ui.recursive.as_mut())
            else {
                return false;
            };
            let before = recursive.list.first;
            recursive.list.scroll(delta, RECURSIVE_WINDOW);
            recursive.list.first != before
        };
        if changed {
            self.stale = true;
        }
        changed
    }

    /// Move the recursive visible window by one wheel event (R-215, D-207).
    pub fn scroll_recursive_wheel(&mut self, delta: ScrollDelta) -> bool {
        let pane_style = resolve_section(&self.theme, SectionId::MainPane);
        let steps = wheel_row_steps(delta, crate::pane::row_height(&pane_style));
        self.scroll_recursive(steps)
    }

    /// Set the recursive or content result row under the pointer (R-214,
    /// R-10).
    pub fn hover_recursive_row(&mut self, row: usize, hovered: bool) {
        let Some(ui) = self.search.as_mut() else {
            return;
        };
        if !matches!(ui.mode, SearchMode::Recursive | SearchMode::Content) {
            return;
        }
        let control = SearchHover::Row(row);
        if hovered {
            ui.hover = Some(control);
        } else if ui.hover == Some(control) {
            ui.hover = None;
        }
    }

    /// Switch the open centered modal between name and content mode
    /// (R-10, A-6, N-3).
    pub fn set_search_mode(&mut self, mode: SearchMode) -> bool {
        let now = Instant::now();
        let current = match self.search.as_ref() {
            Some(ui) if ui.mode == mode => return true,
            Some(ui)
                if matches!(ui.mode, SearchMode::Recursive | SearchMode::Content)
                    && matches!(mode, SearchMode::Recursive | SearchMode::Content) =>
            {
                ui.mode
            }
            _ => return false,
        };
        let had_opening = self
            .search
            .as_ref()
            .and_then(|ui| ui.recursive.as_ref())
            .is_some_and(|recursive| recursive.opening.is_some());
        if had_opening {
            self.open_generation = self.open_generation.wrapping_add(1);
            self.open_pending = None;
            *lock_value(&self.open_slot) = None;
        }
        if mode == SearchMode::Content {
            let missing = !content_rg_available();
            let mut notify_missing = false;
            {
                let Some(ui) = self.search.as_mut() else {
                    return false;
                };
                ui.mode = SearchMode::Content;
                ui.menu = None;
                ui.generation = ui.generation.wrapping_add(1);
                let generation = ui.generation;
                let query = ui.query.clone();
                let Some(recursive) = ui.recursive.as_mut() else {
                    return false;
                };
                if let Some(workers) = recursive.workers.take() {
                    workers.cancel();
                }
                if let Some(mut workers) = recursive.content_workers.take() {
                    workers.cancel();
                }
                recursive.opening = None;
                recursive.content_due = None;
                recursive.content_missing = missing;
                recursive.applied_generation = 0;
                recursive.scan_done = false;
                recursive.scan_truncated = false;
                recursive.list.done = false;
                recursive
                    .list
                    .replace_content(std::iter::empty(), &recursive.root.path);
                if missing {
                    recursive.content_missing = true;
                    recursive.applied_generation = generation;
                    recursive.scan_done = true;
                    recursive.list.done = true;
                    notify_missing = true;
                } else if !query.is_empty() {
                    recursive.content_due = Some(now + CONTENT_DEBOUNCE);
                }
            }
            if notify_missing {
                self.notify_error("content search needs rg on PATH");
            }
            self.stale = true;
            self.overlay = self.derive_overlay();
            self.sync_prewarm_change(now);
            return true;
        }
        if current == SearchMode::Content {
            let mut start_error = None;
            let mut send_failed = false;
            {
                let Some(ui) = self.search.as_mut() else {
                    return false;
                };
                ui.mode = SearchMode::Recursive;
                ui.menu = None;
                ui.generation = ui.generation.wrapping_add(1);
                let generation = ui.generation;
                let query = ui.query.clone();
                let Some(recursive) = ui.recursive.as_mut() else {
                    return false;
                };
                if let Some(mut workers) = recursive.content_workers.take() {
                    workers.cancel();
                }
                recursive.content_due = None;
                recursive.content_missing = false;
                recursive.opening = None;
                recursive.applied_generation = 0;
                recursive.scan_done = false;
                recursive.scan_truncated = false;
                recursive.list.done = false;
                recursive.list.replace(std::iter::empty());
                if recursive.workers.is_none() && !query.is_empty() {
                    match SearchWorkers::start(
                        &recursive.root,
                        self.search_engine,
                        self.search_max_depth,
                    ) {
                        Ok(workers) => recursive.workers = Some(workers),
                        Err(error) => {
                            recursive.scan_done = true;
                            recursive.list.done = true;
                            start_error = Some(error);
                        }
                    }
                }
                if start_error.is_none()
                    && let Some(workers) = recursive.workers.as_ref()
                    && !workers.send_query(&query, generation)
                {
                    recursive.scan_done = true;
                    recursive.list.done = true;
                    recursive.workers = None;
                    send_failed = true;
                }
            }
            if let Some(error) = start_error {
                self.notify_error(format!("the recursive search starts no scan: {error}"));
            } else if send_failed {
                self.notify_error("the recursive search worker stops");
            }
            self.stale = true;
            self.overlay = self.derive_overlay();
            self.sync_prewarm_change(now);
            return true;
        }
        false
    }

    /// Open the context menu of one result row (R-10, N-3).
    pub fn right_click_recursive_row(&mut self, index: usize, anchor: (f32, f32)) {
        let Some(ui) = self.search.as_mut() else {
            return;
        };
        if !matches!(ui.mode, SearchMode::Recursive | SearchMode::Content) {
            return;
        }
        let Some(recursive) = ui.recursive.as_ref() else {
            return;
        };
        if index >= recursive.list.rows.len() {
            return;
        }
        ui.menu = Some(SearchMenu {
            row: index,
            actions: vec![
                SearchMenuAction::Open,
                SearchMenuAction::OpenInNewTab,
                SearchMenuAction::OpenInSplit,
                SearchMenuAction::CopyPath,
            ],
            cursor: 0,
            hover: None,
            anchor,
        });
        self.stale = true;
    }

    /// Close the search result context menu (R-10, N-3).
    pub fn close_search_menu(&mut self) -> bool {
        let Some(ui) = self.search.as_mut() else {
            return false;
        };
        if ui.menu.take().is_some() {
            self.stale = true;
            true
        } else {
            false
        }
    }

    /// Set one search menu row hover state (R-10, N-3).
    pub(super) fn hover_search_menu_row(&mut self, index: usize, hovered: bool) {
        let Some(menu) = self.search.as_mut().and_then(|ui| ui.menu.as_mut()) else {
            return;
        };
        if hovered {
            menu.hover = Some(index);
        } else if menu.hover == Some(index) {
            menu.hover = None;
        }
    }

    /// Run one search menu row action (R-10, N-3).
    pub(super) fn click_search_menu_row(&mut self, index: usize) {
        let Some(ui) = self.search.as_mut() else {
            return;
        };
        let Some(menu) = ui.menu.take() else {
            return;
        };
        self.stale = true;
        let Some(action) = menu.actions.get(index).copied() else {
            return;
        };
        match action.target() {
            Some(target) => {
                if self.select_recursive_row(menu.row) {
                    let _ = self.open_search_target(target);
                }
            }
            None => {
                let _ = self.copy_search_row_path(menu.row);
            }
        }
    }

    /// Put the selected search result path on the clipboard (R-10, N-3).
    pub fn copy_search_path(&mut self) -> bool {
        let index = self.search.as_ref().and_then(|ui| {
            if !matches!(ui.mode, SearchMode::Recursive | SearchMode::Content) {
                return None;
            }
            ui.recursive.as_ref().map(|recursive| recursive.list.cursor)
        });
        let Some(index) = index else {
            return false;
        };
        self.copy_search_row_path(index)
    }

    /// Put one search result row path text on the system clipboard
    /// (R-10, N-3).
    fn copy_search_row_path(&mut self, index: usize) -> bool {
        let Some(at) = self.search.as_ref().and_then(|ui| {
            if !matches!(ui.mode, SearchMode::Recursive | SearchMode::Content) {
                return None;
            }
            ui.recursive
                .as_ref()?
                .list
                .rows
                .get(index)
                .map(|row| row.at.clone())
        }) else {
            return false;
        };
        match self.clipboard.copy(&at.to_string()) {
            Ok(Some(())) => true,
            Ok(None) => {
                self.notify_error("the desktop holds no wl-copy program");
                false
            }
            Err(error) => {
                self.notify_error(error.to_string());
                false
            }
        }
    }

    /// Run one footer or header action from its pointer control (R-10, N-3).
    pub(super) fn click_search_modal_action(&mut self, hover: SearchHover) {
        let now = Instant::now();
        self.note_search_activity(now);
        match hover {
            SearchHover::Open(target) => {
                let _ = self.open_search_target(target);
            }
            SearchHover::CopyPath => {
                let _ = self.copy_search_path();
            }
            SearchHover::Mode(mode) => {
                let _ = self.set_search_mode(mode);
            }
            _ => {}
        }
        self.sync_prewarm_change(now);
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
