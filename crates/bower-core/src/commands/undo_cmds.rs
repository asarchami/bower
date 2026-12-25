//! Undo, redo, history, and metadata undo writers.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use bower_fs::Storage;
use bower_shared::Location;

use crate::plan::{ConflictPolicy, Plan, PlanItem, PlanKind};
use crate::state::AppState;
use crate::task::{Priority, TaskId, TaskState};
use crate::undo::{
    ModeChange, OwnerChange, TimesChange, UndoAction, UndoState, UndoStep, redo_last, undo_last,
};
use crate::{CmdCtx, Command, CommandId, Group, Outcome};

use super::common::{command_meta, write_metadata};
use super::nav_cmds::{ELEVATION_DISABLED, elevated_from_config};

#[derive(Clone, Copy, Debug, Default)]
/// Revert the newest completed operation (R-128).
///
/// The default chord `u` lives in `keymap.toml` and in design section 9.1.
pub struct FileUndo;

impl Command for FileUndo {
    command_meta!("file:undo", "Undo", Group::File, &["u"]);

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        undo_step(cx, false)
    }
}

#[derive(Clone, Copy, Debug, Default)]
/// Apply the newest undone operation again (R-128).
///
/// The default chord `Ctrl+Shift+Z` lives in `keymap.toml` and in design
/// section 9.1.
pub struct FileRedo;

impl Command for FileRedo {
    command_meta!("file:redo", "Redo", Group::File, &["Ctrl+Shift+Z"]);

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        undo_step(cx, true)
    }
}

#[derive(Clone, Copy, Debug, Default)]
/// Open or close the undo history overlay (R-129).
///
/// The default chord `,H` lives in `keymap.toml` and in design section 9.1.
/// The rows stay in `AppState.undo`, and the view draws them (W4-T3).
pub struct UndoHistory;

impl Command for UndoHistory {
    command_meta!("undo:history", "Undo history", Group::File, &[",H"]);

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        if !refresh_undo(cx) {
            return Outcome::rejected("the app holds no undo journal");
        }
        cx.state.undo_history_open = !cx.state.undo_history_open;
        Outcome::Handled
    }
}

/// The ordered record ids of one history walk (R-129).
///
/// An undo walk takes done records from the newest one down. A redo walk
/// takes undone records from the oldest one up. The result holds at most
/// `steps` ids.
pub fn history_walk_ids(state: &UndoState, redo: bool, steps: usize) -> Vec<u64> {
    if redo {
        state.redos.iter().rev().take(steps).copied().collect()
    } else {
        state
            .records
            .iter()
            .rev()
            .filter(|record| record.state == bower_fs::undo::JournalState::Done)
            .take(steps)
            .map(|record| record.id)
            .collect()
    }
}

/// Clear the pending history walk (R-129).
fn clear_undo_walk(state: &mut AppState) {
    state.pending_undo_walk.clear();
    state.pending_undo_redo = false;
    state.pending_undo_task = None;
}

/// Run one undo or redo step, or run the next step of an open history walk
/// (R-128, R-129).
///
/// The call reads the newest record, runs its action, and then moves the
/// record state. A refused step changes no record. A failed walk step clears
/// the walk.
fn undo_step(cx: &mut CmdCtx, redo: bool) -> Outcome {
    undo_step_with_elevated(cx, redo, None)
}

/// Run one undo or redo step with an optional elevated storage (R-128,
/// R-129).
///
/// `elevated_storage` lets a test inject a fake backend. A `None` value builds
/// `ElevatedStorage::new()` only when the record is elevated.
pub(crate) fn undo_step_with_elevated(
    cx: &mut CmdCtx,
    redo: bool,
    elevated_storage: Option<Arc<dyn Storage>>,
) -> Outcome {
    if cx
        .tasks
        .snapshot()
        .iter()
        .any(|view| view.state == TaskState::Running)
    {
        return Outcome::rejected("a task runs, so the journal stays unchanged");
    }
    if !refresh_undo(cx) {
        clear_undo_walk(cx.state);
        return Outcome::rejected("the app holds no undo journal");
    }
    if cx.state.pending_undo_walk.is_empty() {
        let call = UndoCall {
            redo,
            expected: None,
            elevated: elevated_storage.as_ref(),
        };
        return one_undo_step(cx, call).0;
    }
    let walk_redo = cx.state.pending_undo_redo;
    run_undo_walk(cx, walk_redo, elevated_storage)
}

/// Run the next steps of an open history walk (R-129).
fn run_undo_walk(cx: &mut CmdCtx, redo: bool, storage: Option<Arc<dyn Storage>>) -> Outcome {
    loop {
        let Some(expected) = cx.state.pending_undo_walk.first().copied() else {
            clear_undo_walk(cx.state);
            return Outcome::Handled;
        };
        let call = UndoCall {
            redo,
            expected: Some(expected),
            elevated: storage.as_ref(),
        };
        let (outcome, task) = one_undo_step(cx, call);
        if !matches!(outcome, Outcome::Handled) {
            clear_undo_walk(cx.state);
            return outcome;
        }
        cx.state.pending_undo_walk.remove(0);
        if cx.state.pending_undo_walk.is_empty() {
            // The walk is done. A task of the last step may still run.
            cx.state.pending_undo_redo = false;
            cx.state.pending_undo_task = None;
            return Outcome::Handled;
        }
        if let Some(task) = task {
            // A task runs now, so the task tick starts the next step.
            cx.state.pending_undo_task = Some(task);
            return Outcome::Handled;
        }
    }
}

/// One undo or redo step call (R-128, R-129).
#[derive(Clone, Copy)]
struct UndoCall<'a> {
    redo: bool,
    expected: Option<u64>,
    elevated: Option<&'a Arc<dyn Storage>>,
}

/// Run one undo or redo step and answer its outcome and its plan task
/// (R-128, R-129).
///
/// `expected` is the record id of a history walk. A different record stops
/// the walk, because the journal changed during the walk.
fn one_undo_step(cx: &mut CmdCtx, call: UndoCall<'_>) -> (Outcome, Option<TaskId>) {
    let step = match next_undo_step(cx, &call) {
        Ok(step) => step,
        Err(outcome) => return (outcome, None),
    };
    let (outcome, task) = run_undo_action(cx, &call, &step);
    if !matches!(outcome, Outcome::Handled) {
        return (outcome, task);
    }
    (mark_undo_step(cx, step.id, call.redo), task)
}

/// The next record and action of one undo or redo call (R-128, R-129).
fn next_undo_step(cx: &CmdCtx, call: &UndoCall<'_>) -> std::result::Result<UndoStep, Outcome> {
    let step = if call.redo {
        redo_last(&cx.state.undo, &**cx.storage)
    } else {
        undo_last(&cx.state.undo, &**cx.storage)
    };
    let Some(step) = step else {
        let outcome = Outcome::rejected(if call.redo {
            "the journal holds no operation to redo"
        } else {
            "the journal holds no operation to undo"
        });
        return Err(outcome);
    };
    if let Some(expected) = call.expected
        && step.id != expected
    {
        return Err(Outcome::rejected(
            "the journal changed during the history walk",
        ));
    }
    Ok(step)
}

/// Run the action of one undo or redo step (R-128, R-129).
fn run_undo_action(
    cx: &mut CmdCtx,
    call: &UndoCall<'_>,
    step: &UndoStep,
) -> (Outcome, Option<TaskId>) {
    let label = if call.redo { "file:redo" } else { "file:undo" };
    match &step.action {
        UndoAction::Plan(plan) => {
            let storage = match undo_step_storage(cx, call.elevated, step.id) {
                Ok(storage) => storage,
                Err(outcome) => return (outcome, None),
            };
            let task = cx
                .tasks
                .submit_step_with_storage(plan.clone(), Priority::User, storage);
            (Outcome::Handled, Some(task))
        }
        UndoAction::RestoreTrash { items } => {
            // The restore runs on a task, so the pane reload and the notice
            // follow the task path (R-128, N-16).
            let plan = restore_trash_plan(items);
            let storage = match undo_step_storage(cx, call.elevated, step.id) {
                Ok(storage) => storage,
                Err(outcome) => return (outcome, None),
            };
            let task = cx
                .tasks
                .submit_step_with_storage(plan, Priority::User, storage);
            (Outcome::Handled, Some(task))
        }
        UndoAction::SetMode { items } => {
            let storage = match undo_step_storage(cx, call.elevated, step.id) {
                Ok(storage) => storage,
                Err(outcome) => return (outcome, None),
            };
            write_modes(cx, label, items, storage);
            (Outcome::Handled, None)
        }
        UndoAction::SetOwner { items } => {
            let storage = match undo_step_storage(cx, call.elevated, step.id) {
                Ok(storage) => storage,
                Err(outcome) => return (outcome, None),
            };
            write_owners(cx, label, items, storage);
            (Outcome::Handled, None)
        }
        UndoAction::SetTimes { items } => {
            let storage = match undo_step_storage(cx, call.elevated, step.id) {
                Ok(storage) => storage,
                Err(outcome) => return (outcome, None),
            };
            write_times(cx, label, items, storage);
            (Outcome::Handled, None)
        }
        UndoAction::Refused { reason } => (Outcome::rejected(reason.clone()), None),
        UndoAction::None => (
            Outcome::rejected("the record holds no path that the step can act on"),
            None,
        ),
    }
}

/// The restore-trash plan of one undo or redo step (R-128, R-130).
fn restore_trash_plan(items: &[Location]) -> Plan {
    Plan {
        kind: PlanKind::RestoreTrash,
        items: items
            .iter()
            .map(|at| PlanItem {
                from: at.clone(),
                to: at.clone(),
                policy: ConflictPolicy::Replace,
            })
            .collect(),
        total_bytes: None,
    }
}

/// Move the record state of one handled step (R-128).
fn mark_undo_step(cx: &mut CmdCtx, id: u64, redo: bool) -> Outcome {
    let state = &mut *cx.state;
    let moved = cx.tasks.with_journal(|journal| {
        if redo {
            state.undo.mark_done(journal, id)
        } else {
            state.undo.mark_undone(journal, id)
        }
    });
    match moved {
        None => Outcome::rejected("the app holds no undo journal"),
        Some(Ok(())) => Outcome::Handled,
        Some(Err(error)) => Outcome::rejected(error.to_string()),
    }
}

/// The storage of one undo or redo step (R-128, R-139, R-6).
///
/// An elevated record uses the elevated storage. A normal record uses the
/// user storage. An elevated record rejects when the config disables
/// elevation.
fn undo_step_storage(
    cx: &CmdCtx,
    elevated_storage: Option<&Arc<dyn Storage>>,
    id: u64,
) -> std::result::Result<Arc<dyn Storage>, Outcome> {
    let elevated = cx
        .state
        .undo
        .records
        .iter()
        .find(|record| record.id == id)
        .is_some_and(|record| record.elevated);
    if elevated {
        if !cx.state.config.elevation_enabled {
            return Err(Outcome::rejected(ELEVATION_DISABLED));
        }
        match elevated_storage {
            Some(storage) => Ok(Arc::clone(storage)),
            None => Ok(Arc::new(elevated_from_config(&cx.state.config))),
        }
    } else {
        Ok(Arc::clone(cx.storage))
    }
}

/// Refresh the undo view from the engine journal (R-128).
///
/// A record that the view does not hold means that a new operation completed,
/// so the redo stack clears (D-104). The result is false when the app holds no
/// journal.
pub(super) fn refresh_undo(cx: &mut CmdCtx) -> bool {
    let Some(records) = cx.tasks.journal_records() else {
        return false;
    };
    let new_operation = records.iter().any(|record| {
        !cx.state
            .undo
            .records
            .iter()
            .any(|held| held.id == record.id)
    });
    cx.state.undo.records = records;
    if new_operation {
        cx.state.undo.redos.clear();
    }
    true
}

/// Write the modes of one record on a worker (R-137).
///
/// The write runs on a worker, so the UI thread waits for no file call.
fn write_modes(cx: &CmdCtx, label: &'static str, items: &[ModeChange], storage: Arc<dyn Storage>) {
    let items = items.to_vec();
    write_metadata(cx, label, move || {
        for item in &items {
            storage.set_perms(&item.at, item.old)?;
        }
        Ok(String::new())
    });
}

/// Write the owners and groups of one record on a worker (R-137).
///
/// The write runs on a worker, so the UI thread waits for no file call.
fn write_owners(
    cx: &CmdCtx,
    label: &'static str,
    items: &[OwnerChange],
    storage: Arc<dyn Storage>,
) {
    let items = items.to_vec();
    write_metadata(cx, label, move || {
        for item in &items {
            storage.set_owner(&item.at, item.uid, item.gid)?;
        }
        Ok(String::new())
    });
}

/// Write the times of one record on a worker (R-137).
///
/// The write runs on a worker, so the UI thread waits for no file call.
fn write_times(cx: &CmdCtx, label: &'static str, items: &[TimesChange], storage: Arc<dyn Storage>) {
    let items = items.to_vec();
    write_metadata(cx, label, move || {
        for item in &items {
            let atime = time_of(item.atime_ns);
            let mtime = time_of(item.mtime_ns);
            storage.set_times(&item.at, atime, mtime)?;
        }
        Ok(String::new())
    });
}

/// The time of one journal value (R-137).
///
/// A value of zero or less names no time, so the write keeps the time that the
/// entry holds.
fn time_of(ns: i128) -> Option<SystemTime> {
    let ns = u64::try_from(ns).ok()?;
    (ns > 0).then(|| SystemTime::UNIX_EPOCH + Duration::from_nanos(ns))
}
