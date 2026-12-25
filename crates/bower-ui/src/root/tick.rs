//! Task polling, pane reload, and undo walk.

use std::sync::Arc;
use std::time::Duration;

use bower_core::TaskState;
use bower_shared::Scheme;

use super::Root;

/// The time before an `Info` or `Task` notice leaves the list (R-41).
const NOTICE_TTL: Duration = Duration::from_secs(4);

impl Root {
    /// True while the task engine holds a running task (R-102, R-126).
    pub fn tasks_running(&self) -> bool {
        self.tasks
            .snapshot()
            .iter()
            .any(|view| view.state == TaskState::Running)
    }

    /// True while the task tick must run (R-102, R-126, R-41).
    ///
    /// A running task needs a poll, and a notice needs a check for the end of
    /// its time.
    pub(super) fn task_tick_active(&self) -> bool {
        self.tasks_running()
            || !self.notifier.is_empty()
            || self.tasks.snapshot().iter().any(|view| {
                view.state == TaskState::Done && !self.reloaded_tasks.contains(&view.id)
            })
    }
}

impl Root {
    /// Run one task poll tick and refresh the overlays and status fields
    /// (R-102, R-126, R-129).
    pub fn tick_tasks(&mut self) {
        self.poll_ssh_io();
        self.step_undo_walk();
        self.reload_done_panes();
        self.tick_search();
        self.refresh_overlays();
        self.notifier.expire(NOTICE_TTL);
        self.task_walk = true;
    }

    /// Read the panes of the active tab again when a task reaches `Done`
    /// (R-27, R-110).
    ///
    /// The set keeps the task id, so one task reads the panes one time.
    fn reload_done_panes(&mut self) {
        let mut changed = false;
        for view in self.tasks.snapshot() {
            if view.state == TaskState::Done && self.reloaded_tasks.insert(view.id) {
                changed = true;
            }
        }
        if changed {
            self.reload_panes();
        }
    }
}

impl Root {
    /// Read each pane of the active tab again (R-27, R-110).
    ///
    /// A task that writes can change the rows of a directory. The read
    /// replaces the listing and clamps the cursor to the new rows.
    pub(super) fn reload_panes(&mut self) {
        let storage = Arc::clone(&self.storage);
        let async_local = self.async_local_reads;
        let mut remote = Vec::new();
        let mut local_async = Vec::new();
        let mut local_sync = Vec::new();
        let Some(tab) = self.state.active_tab() else {
            return;
        };
        let tab_id = tab.id;
        for pane in tab.panes.values() {
            match &pane.at.scheme {
                Scheme::Ssh { session, .. } => remote.push((
                    tab_id,
                    pane.id,
                    *session,
                    pane.at.clone(),
                    pane.listing.generation,
                )),
                _ => {
                    if pane.root || async_local {
                        local_async.push(pane.id);
                    } else {
                        local_sync.push((pane.id, pane.at.clone()));
                    }
                }
            }
        }
        let mut changed = false;
        for pane_id in local_async {
            if self.start_local_refresh(pane_id) {
                changed = true;
            }
        }
        for (pane_id, at) in local_sync {
            let Ok(listing) = storage.read_dir(&at) else {
                continue;
            };
            let Some(pane) = self
                .state
                .active_tab_mut()
                .and_then(|tab| tab.panes.get_mut(&pane_id))
            else {
                continue;
            };
            pane.full = Arc::clone(&listing.entries);
            pane.listing = listing;
            pane.resort();
            pane.clamp_cursor();
            changed = true;
        }
        for (tab_id, pane_id, session, at, generation) in remote {
            if self.submit_remote_listing_job(tab_id, pane_id, session, generation, at, None) {
                changed = true;
            }
        }
        if changed {
            self.stale = true;
        }
    }
}

impl Root {
    /// Start the next step of the open history walk after its task ends
    /// (R-129).
    ///
    /// A running task keeps the walk. A failed or cancelled task clears the
    /// walk.
    fn step_undo_walk(&mut self) {
        if self.state.pending_undo_walk.is_empty() {
            self.state.pending_undo_task = None;
            return;
        }
        if let Some(task) = self.state.pending_undo_task {
            let Some(view) = self
                .tasks
                .snapshot()
                .into_iter()
                .find(|view| view.id == task)
            else {
                self.state.pending_undo_walk.clear();
                self.state.pending_undo_redo = false;
                self.state.pending_undo_task = None;
                return;
            };
            match view.state {
                TaskState::Running => return,
                TaskState::Done => self.state.pending_undo_task = None,
                TaskState::Cancelled | TaskState::Failed(_) => {
                    self.state.pending_undo_walk.clear();
                    self.state.pending_undo_redo = false;
                    self.state.pending_undo_task = None;
                    return;
                }
            }
        }
        let id = if self.state.pending_undo_redo {
            bower_core::CommandId("file:redo")
        } else {
            bower_core::CommandId("file:undo")
        };
        self.run_command(id, None);
    }
}
