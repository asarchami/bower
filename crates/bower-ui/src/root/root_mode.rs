//! Root-mode probe, root-mode read, retry confirm row, and root navigation.

use std::sync::Arc;

use bower_core::{Answer, FocusId, Outcome, Pane, TaskId, TaskState};
use bower_fs::{ElevatedRouter, Storage};
use bower_shared::{Kind, Listing, Location, PaneId, Scheme};

use crate::gpui_prelude::{App, Entity, Window};

use super::Root;
use super::model::{focus_pane, pane_mut_by_id};
use super::preview::lock_value;

/// The one confirm row of a denied task (R-102).
const RETRY_PROMPT: &str =
    "The task failed on a denied item. Retry the failed items with elevated rights?";

/// The internal command id of the retry confirm row (R-102).
pub(super) const RETRY_COMMAND: bower_core::CommandId = bower_core::CommandId("task:retry-failed");

/// One probe result from the worker (R-103, R-104, N-16).
pub(super) struct RootProbe {
    generation: u64,
    pane: PaneId,
    result: std::result::Result<(), String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// The history step of one root-mode read (R-10).
pub(super) enum RootHistory {
    Back,
    Forward,
}

/// One listing result from the root-mode worker (R-104, D-121).
pub(super) struct RootRead {
    generation: u64,
    pane: PaneId,
    to: Location,
    listing: std::result::Result<Listing, String>,
    history: Option<RootHistory>,
}

/// One successful root-mode listing for a pane (R-104).
struct RootListing {
    pane: PaneId,
    to: Location,
    history: Option<RootHistory>,
    listing: Listing,
}

/// The action of one root-mode navigation command (R-104).
enum RootNav {
    Read(Location, Option<RootHistory>),
    Reject(&'static str),
}

impl Root {
    /// True while a probe or a root-mode read waits on a worker (N-16).
    pub(super) fn background_pending(&self) -> bool {
        self.probe_pending || self.read_pending || self.io_pending
    }

    /// Send one `Probe` request on a worker (R-103, D-112, N-16).
    ///
    /// A zero exit sets the flag when the worker reports back. A failure
    /// leaves the flag false and shows one message (R-104).
    pub(super) fn start_elevation_probe(&mut self) {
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

    /// Read one root-mode directory through `ElevatedRouter` on a worker
    /// (R-104, D-121, N-16).
    pub(super) fn start_root_read(&mut self, to: Location, history: Option<RootHistory>) {
        let Some(pane) = focus_pane(&self.state) else {
            return;
        };
        if !pane.root {
            return;
        }
        let pane_id = pane.id;
        self.read_generation += 1;
        let generation = self.read_generation;
        let slot = Arc::clone(&self.read_slot);
        let storage: Arc<dyn Storage> = Arc::new(ElevatedRouter::new(
            Arc::clone(&self.storage),
            Arc::clone(&self.elevated),
        ));
        *lock_value(&self.read_slot) = None;
        self.read_pending = true;
        let built = std::thread::Builder::new()
            .name("bower-root-read".to_string())
            .spawn(move || {
                let listing = storage.read_dir(&to).map_err(|error| error.to_string());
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
                    });
                }
            });
        if let Err(error) = built {
            self.read_pending = false;
            self.notify_error(format!("the root read starts no worker: {error}"));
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
        *lock_value(&self.read_slot) = None;
    }

    /// Apply the results of the probe and root-mode read workers (R-103,
    /// R-104, D-121).
    ///
    /// The call runs from the frame loop and from tests, so a slow `pkexec`
    /// wait never blocks the UI (N-16).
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
        }
        self.poll_ssh_io();
        self.prompt_retry_row();
        self.overlay = self.derive_overlay();
    }
}

impl Root {
    /// Move the pane of one finished root-mode read (R-104).
    fn apply_root_read(&mut self, done: RootRead) {
        let RootRead {
            pane,
            to,
            listing,
            history,
            ..
        } = done;
        match listing {
            Ok(listing) => self.apply_root_listing(RootListing {
                pane,
                to,
                history,
                listing,
            }),
            Err(message) => self.notify_error(format!("root mode read fails: {message}")),
        }
    }

    /// Apply one successful root-mode listing to its pane (R-104).
    fn apply_root_listing(&mut self, done: RootListing) {
        let RootListing {
            pane: pane_id,
            to,
            history,
            listing,
        } = done;
        let Some(pane) = pane_mut_by_id(&mut self.state, pane_id) else {
            return;
        };
        match history {
            Some(step) => move_with_history(pane, step, to, listing),
            None => pane.move_to(to, listing),
        }
        self.state.focus = FocusId::Pane(pane_id);
        self.sidebar.focused = false;
        self.stale = true;
    }
}

impl Root {
    /// Show one retry confirm row for a denied task (R-102, D-111).
    pub(super) fn prompt_retry_row(&mut self) {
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
    /// Move one root-mode pane without a read on the UI thread (R-104,
    /// D-121).
    pub(super) fn root_mode_navigation(&mut self, id: bower_core::CommandId) -> Option<Outcome> {
        let pane = focus_pane(&self.state)?;
        if !pane.root {
            return None;
        }
        let action = match id.as_str() {
            "pane:enter" | "preview:open" => root_entry_action(pane)?,
            "pane:parent" => root_parent_action(pane),
            "pane:history-back" => root_history_action(pane, RootHistory::Back),
            "pane:history-forward" => root_history_action(pane, RootHistory::Forward),
            "sidebar:goto" => root_sidebar_action(&self.state),
            _ => return None,
        };
        match action {
            RootNav::Read(to, history) => {
                self.start_root_read(to, history);
                Some(Outcome::Handled)
            }
            RootNav::Reject(reason) => Some(Outcome::rejected(reason)),
        }
    }
}

/// The entry or preview action of one root-mode pane (R-104).
fn root_entry_action(pane: &Pane) -> Option<RootNav> {
    match pane.current() {
        Some(entry) if matches!(entry.kind, Kind::Dir | Kind::Symlink) => {
            Some(RootNav::Read(pane.at.join(&entry.name), None))
        }
        _ => None,
    }
}

/// The parent action of one root-mode pane (R-104).
fn root_parent_action(pane: &Pane) -> RootNav {
    match pane.at.parent() {
        Some(parent) => RootNav::Read(parent, None),
        None => RootNav::Reject("the pane is at the root"),
    }
}

/// One history action of a root-mode pane (R-104).
fn root_history_action(pane: &Pane, history: RootHistory) -> RootNav {
    let (to, reject) = match history {
        RootHistory::Back => (
            pane.history.back.last().cloned(),
            "the history holds no earlier place",
        ),
        RootHistory::Forward => (
            pane.history.forward.last().cloned(),
            "the history holds no later place",
        ),
    };
    match to {
        Some(to) => RootNav::Read(to, Some(history)),
        None => RootNav::Reject(reject),
    }
}

/// The sidebar action of one root-mode pane (R-104).
fn root_sidebar_action(state: &bower_core::AppState) -> RootNav {
    match state.sidebar.current() {
        Some(place) => RootNav::Read(place.at.clone(), None),
        None => RootNav::Reject("the sidebar holds no row"),
    }
}

/// Move one pane and update its history step (R-104).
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

/// Poll the root-mode workers on each frame while one runs (R-103, R-104,
/// N-16).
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
