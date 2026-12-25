//! Tab commands.

use bower_shared::SshSession;

use crate::layout::Tab;
use crate::tabs;
use crate::{CmdCtx, Command, CommandId, Group, Outcome};

use super::common::command_meta;
use super::nav_cmds::read_pane;

#[derive(Clone, Copy, Debug, Default)]
/// Open a tab at the directory of the active pane (R-43).
///
/// The default chord `t` lives in `keymap.toml` and in design section 9.1.
pub struct TabNew;

impl Command for TabNew {
    command_meta!("tab:new", "New tab", Group::Tab, &["t", "Ctrl+w t n"]);

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        let id = tabs::next_id(cx.state);
        let Some(index) = tabs::duplicate(cx.state, id) else {
            return Outcome::rejected("the tab list holds no tab");
        };
        // The new tab reads the directory of the tab that it copies, so it
        // draws real rows (R-95).
        let pane = cx.state.tabs[index].focus;
        read_pane(cx, pane);
        Outcome::Handled
    }
}

#[derive(Clone, Copy, Debug, Default)]
/// Close the active tab (R-43).
///
/// The default chord `q` lives in `keymap.toml` and in design section 9.1.
pub struct TabClose;

impl Command for TabClose {
    command_meta!("tab:close", "Close tab", Group::Tab, &["q", "Ctrl+w t q"]);

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        let active = cx.state.active;
        if active >= cx.state.tabs.len() || cx.state.tabs.len() < 2 {
            return Outcome::rejected("the last tab stays open");
        }
        let sessions = sessions_of_tabs(std::iter::once(&cx.state.tabs[active]));
        close_sessions(cx, &sessions);
        if tabs::close(cx.state, active) {
            Outcome::Handled
        } else {
            Outcome::rejected("the last tab stays open")
        }
    }
}

/// The distinct SSH session ids of `tabs`, in id order.
fn sessions_of_tabs<'a>(tabs: impl Iterator<Item = &'a Tab>) -> Vec<SshSession> {
    let mut sessions = Vec::new();
    for tab in tabs {
        for session in tab.ssh_sessions.keys() {
            if !sessions.contains(session) {
                sessions.push(*session);
            }
        }
    }
    sessions.sort_by_key(|session| session.0);
    sessions
}

/// Cancel the tasks of each session before the storage closes it (R-5, N-1).
fn close_sessions(cx: &mut CmdCtx, sessions: &[SshSession]) {
    for session in sessions {
        cx.tasks.cancel_session(*session);
    }
    for session in sessions {
        cx.storage.close_ssh(*session);
    }
}

#[derive(Clone, Copy, Debug, Default)]
/// Close every tab except the active one (R-94).
pub struct TabCloseOthers;

impl Command for TabCloseOthers {
    command_meta!(
        "tab:close-others",
        "Close other tabs",
        Group::Tab,
        &["Ctrl+w t Q"]
    );

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        let active = cx.state.active;
        if cx.state.tabs.len() < 2 || active >= cx.state.tabs.len() {
            return Outcome::Handled;
        }
        let sessions = sessions_of_tabs(
            cx.state
                .tabs
                .iter()
                .enumerate()
                .filter(|(index, _)| *index != active)
                .map(|(_, tab)| tab),
        );
        close_sessions(cx, &sessions);
        tabs::close_others(cx.state);
        Outcome::Handled
    }
}

#[derive(Clone, Copy, Debug, Default)]
/// Ask for a new title of the active tab (R-43, R-56).
///
/// The default chord `r` lives in `keymap.toml` and in design section 9.1.
pub struct TabRename;

impl Command for TabRename {
    command_meta!("tab:rename", "Rename tab", Group::Tab, &["r", "Ctrl+w t r"]);

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        let title = cx
            .state
            .active_tab()
            .map(|tab| tab.title.clone())
            .unwrap_or_default();
        let name = match cx.ask("Tab name", &title) {
            Ok(name) => name,
            Err(need) => return need,
        };
        let index = cx.state.active;
        if tabs::rename(cx.state, index, &name) {
            Outcome::Handled
        } else {
            Outcome::rejected("the tab is gone")
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
/// Swap the active tab with the next tab (R-43).
///
/// The default chord `x` lives in `keymap.toml` and in design section 9.1.
pub struct TabSwap;

impl Command for TabSwap {
    command_meta!("tab:swap", "Swap tabs", Group::Tab, &["x", "Ctrl+w x"]);

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        let len = cx.state.tabs.len();
        if len < 2 {
            return Outcome::rejected("the tab list holds no second tab");
        }
        let active = cx.state.active;
        let other = (active + 1) % len;
        tabs::swap(cx.state, active, other);
        Outcome::Handled
    }
}

#[derive(Clone, Copy, Debug, Default)]
/// Make the tab after the active tab active (R-43).
///
/// The default chord `]` lives in `keymap.toml` and in design section 9.1.
pub struct TabNext;

impl Command for TabNext {
    command_meta!("tab:next", "Next tab", Group::Tab, &["]", "Ctrl+Shift+L"]);

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        tabs::next(cx.state);
        Outcome::Handled
    }
}

#[derive(Clone, Copy, Debug, Default)]
/// Make the tab before the active tab active (R-43).
///
/// The default chord `[` lives in `keymap.toml` and in design section 9.1.
pub struct TabPrev;

impl Command for TabPrev {
    command_meta!(
        "tab:prev",
        "Previous tab",
        Group::Tab,
        &["[", "Ctrl+Shift+H"]
    );

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        tabs::prev(cx.state);
        Outcome::Handled
    }
}

#[derive(Clone, Copy, Debug, Default)]
/// Make the tab at the select index active (R-43, R-56).
///
/// The default chords `1` to `9` live in `keymap.toml` and in design section
/// 9.1.
pub struct TabSelect;

impl Command for TabSelect {
    command_meta!(
        "tab:select",
        "Select a tab",
        Group::Tab,
        &[
            "1", "2", "3", "4", "5", "6", "7", "8", "9", "Ctrl+1", "Ctrl+2", "Ctrl+3", "Ctrl+4",
            "Ctrl+5", "Ctrl+6", "Ctrl+7", "Ctrl+8", "Ctrl+9",
        ]
    );

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        let index = cx.state.tab_select;
        if tabs::activate(cx.state, index) {
            Outcome::Handled
        } else {
            Outcome::rejected("the tab list holds no tab at the index")
        }
    }
}

#[cfg(test)]
mod tests {
    use std::ops::Range;
    use std::path::{Path, PathBuf};
    use std::sync::{Arc, Condvar, Mutex, MutexGuard};
    use std::time::Duration;

    use bower_fs::{BoxReader, Local, Mount, Progress, Storage, WatchSink, WatcherHandle};
    use bower_shared::{
        BowerError, CancelToken, Entry, ErrorKind, Listing, Location, PaneId, Result, Scheme, TabId,
    };

    use super::*;
    use crate::commands::test_support::TestRun;
    use crate::layout::Pane;
    use crate::plan::{ConflictPolicy, Plan, PlanItem, PlanKind};
    use crate::ssh::{SshSessionEntry, SshState};
    use crate::state::AppState;
    use crate::task::{Priority, TaskEngine, TaskId, TaskState};

    const TIMEOUT: Duration = Duration::from_secs(30);

    fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
        mutex.lock().unwrap_or_else(|error| error.into_inner())
    }

    fn ssh_location(destination: &str, session: SshSession, path: PathBuf) -> Location {
        Location::from_parts(
            Scheme::Ssh {
                destination: destination.to_string(),
                session,
            },
            path,
        )
    }

    fn tab(id: u64, pane: u64, sessions: &[(SshSession, &str)]) -> Tab {
        let mut tab = Tab::new(
            TabId(id),
            Pane::new(PaneId(pane), Listing::empty(Location::new_local("/tmp"), 0)),
        );
        for (session, destination) in sessions {
            tab.ssh_sessions.insert(
                *session,
                SshSessionEntry {
                    destination: (*destination).to_string(),
                    state: SshState::Ready,
                },
            );
        }
        tab
    }

    fn two_tab_state() -> AppState {
        let first = tab(1, 1, &[(SshSession(5), "box"), (SshSession(6), "box")]);
        let second = tab(2, 2, &[(SshSession(7), "other")]);
        let mut state = AppState::new(first);
        state.tabs.push(second);
        state
    }

    struct CloseGate {
        entered: Mutex<usize>,
        entered_wake: Condvar,
        release: Mutex<bool>,
        release_wake: Condvar,
        tokens: Mutex<Vec<(SshSession, CancelToken)>>,
        closed: Mutex<Vec<SshSession>>,
        cancelled_early: Mutex<bool>,
        kept_cancelled: Mutex<bool>,
    }

    struct CloseStorage {
        inner: Local,
        gate: Arc<CloseGate>,
        kept: SshSession,
    }

    impl CloseStorage {
        fn new(kept: SshSession) -> Self {
            Self {
                inner: Local::new(),
                gate: Arc::new(CloseGate {
                    entered: Mutex::new(0),
                    entered_wake: Condvar::new(),
                    release: Mutex::new(false),
                    release_wake: Condvar::new(),
                    tokens: Mutex::new(Vec::new()),
                    closed: Mutex::new(Vec::new()),
                    cancelled_early: Mutex::new(false),
                    kept_cancelled: Mutex::new(false),
                }),
                kept,
            }
        }

        fn wait_entered(&self, count: usize) {
            let mut entered = lock(&self.gate.entered);
            while *entered < count {
                entered = self
                    .gate
                    .entered_wake
                    .wait(entered)
                    .unwrap_or_else(|error| error.into_inner());
            }
        }

        fn release(&self) {
            *lock(&self.gate.release) = true;
            self.gate.release_wake.notify_all();
        }

        fn closed(&self) -> Vec<SshSession> {
            lock(&self.gate.closed).clone()
        }

        fn cancelled_early(&self) -> bool {
            *lock(&self.gate.cancelled_early)
        }

        fn kept_cancelled(&self) -> bool {
            *lock(&self.gate.kept_cancelled)
        }
    }

    impl Storage for CloseStorage {
        fn read_dir(&self, at: &Location) -> Result<Listing> {
            self.inner.read_dir(at)
        }

        fn stat(&self, at: &Location) -> Result<Entry> {
            self.inner.stat(at)
        }

        fn read_prefix(&self, at: &Location, max: u64) -> Result<Vec<u8>> {
            self.inner.read_prefix(at, max)
        }

        fn read(&self, at: &Location, range: Range<u64>) -> Result<BoxReader> {
            self.inner.read(at, range)
        }

        fn write(&self, at: &Location, data: &[u8]) -> Result<()> {
            self.inner.write(at, data)
        }

        fn create_dir(&self, at: &Location) -> Result<()> {
            self.inner.create_dir(at)
        }

        fn create_file(&self, at: &Location) -> Result<()> {
            self.inner.create_file(at)
        }

        fn remove(&self, at: &Location) -> Result<()> {
            self.inner.remove(at)
        }

        fn trash(&self, at: &Location) -> Result<()> {
            self.inner.trash(at)
        }

        fn rename(&self, from: &Location, to: &Location) -> Result<()> {
            self.inner.rename(from, to)
        }

        fn copy(
            &self,
            from: &Location,
            to: &Location,
            watch: Progress,
            cancel: &CancelToken,
        ) -> Result<()> {
            let session = match &to.scheme {
                Scheme::Ssh { session, .. } => *session,
                Scheme::Local | Scheme::Archive { .. } => match &from.scheme {
                    Scheme::Ssh { session, .. } => *session,
                    Scheme::Local | Scheme::Archive { .. } => SshSession(0),
                },
            };
            lock(&self.gate.tokens).push((session, cancel.clone()));
            {
                let mut entered = lock(&self.gate.entered);
                *entered += 1;
                self.gate.entered_wake.notify_all();
            }
            let mut release = lock(&self.gate.release);
            while !*release && !cancel.is_cancelled() {
                let (guard, _) = self
                    .gate
                    .release_wake
                    .wait_timeout(release, Duration::from_millis(2))
                    .unwrap_or_else(|error| error.into_inner());
                release = guard;
            }
            drop(release);
            if cancel.is_cancelled() {
                return Err(BowerError::new(
                    ErrorKind::Cancelled,
                    "the transfer stopped",
                ));
            }
            self.inner.copy(from, to, watch, cancel)
        }

        fn symlink(&self, target: &Location, at: &Location) -> Result<()> {
            self.inner.symlink(target, at)
        }

        fn hard_link(&self, from: &Location, to: &Location) -> Result<()> {
            self.inner.hard_link(from, to)
        }

        fn free_space(&self, at: &Location) -> Result<Option<u64>> {
            self.inner.free_space(at)
        }

        fn mounts(&self) -> Result<Vec<Mount>> {
            self.inner.mounts()
        }

        fn watch(&self, at: &Location, sink: WatchSink) -> Result<WatcherHandle> {
            self.inner.watch(at, sink)
        }

        fn close_ssh(&self, session: SshSession) {
            {
                let tokens = lock(&self.gate.tokens);
                let early = tokens
                    .iter()
                    .any(|(at, token)| *at != self.kept && !token.is_cancelled());
                let kept_cancelled = tokens
                    .iter()
                    .any(|(at, token)| *at == self.kept && token.is_cancelled());
                drop(tokens);
                if early {
                    *lock(&self.gate.cancelled_early) = true;
                }
                if kept_cancelled {
                    *lock(&self.gate.kept_cancelled) = true;
                }
            }
            lock(&self.gate.closed).push(session);
        }
    }

    fn copy_plan(dir: &Path, name: &str, session: SshSession) -> (Location, Plan) {
        let from = Location::new_local(dir.join(format!("{name}-source.bin")));
        let to = ssh_location("box", session, dir.join(format!("{name}-target.bin")));
        (
            from.clone(),
            Plan {
                kind: PlanKind::Copy,
                items: vec![PlanItem {
                    from,
                    to,
                    policy: ConflictPolicy::Replace,
                }],
                total_bytes: None,
            },
        )
    }

    fn close_fixture(
        active: usize,
    ) -> (
        tempfile::TempDir,
        TestRun,
        Arc<CloseStorage>,
        Vec<(TaskId, SshSession)>,
    ) {
        let dir = tempfile::tempdir().expect("the test directory");
        let storage = Arc::new(CloseStorage::new(SshSession(7)));
        let storage_dyn: Arc<dyn Storage> = storage.clone();
        let tasks = TaskEngine::new(3, Arc::clone(&storage_dyn));
        let mut state = two_tab_state();
        state.active = active;
        let run = TestRun::with_parts(state, storage_dyn, tasks);
        let mut ids = Vec::new();
        for (name, session) in [
            ("five", SshSession(5)),
            ("six", SshSession(6)),
            ("seven", SshSession(7)),
        ] {
            let (from, plan) = copy_plan(dir.path(), name, session);
            run.storage.write(&from, b"data").expect("write the source");
            ids.push((run.tasks.submit(plan, Priority::User), session));
        }
        storage.wait_entered(3);
        (dir, run, storage, ids)
    }

    fn assert_close_result(
        storage: &CloseStorage,
        run: &TaskEngine,
        ids: Vec<(TaskId, SshSession)>,
    ) {
        assert_eq!(storage.closed(), vec![SshSession(5), SshSession(6)]);
        assert!(
            !storage.cancelled_early(),
            "all tab tasks cancel before close_ssh"
        );
        assert!(
            !storage.kept_cancelled(),
            "the other tab session stays live"
        );
        for (id, session) in ids {
            let view = run.wait(id, TIMEOUT).expect("the task ends");
            let expected = if session == SshSession(7) {
                TaskState::Done
            } else {
                TaskState::Cancelled
            };
            assert_eq!(view.state, expected, "session {}", session.0);
        }
    }

    #[test]
    fn ssh_task_close_cancels_tab_tasks_before_close_ssh() {
        let (_dir, mut run, storage, ids) = close_fixture(0);
        assert_eq!(run.run(&TabClose), Outcome::Handled);
        storage.release();
        assert_close_result(&storage, &run.tasks, ids);
        assert_eq!(run.state.tabs.len(), 1);
        assert_eq!(run.state.tabs[0].id, TabId(2));
    }

    #[test]
    fn ssh_task_close_others_cancels_closed_tab_tasks_before_close_ssh() {
        let (_dir, mut run, storage, ids) = close_fixture(1);
        assert_eq!(run.run(&TabCloseOthers), Outcome::Handled);
        storage.release();
        assert_close_result(&storage, &run.tasks, ids);
        assert_eq!(run.state.tabs.len(), 1);
        assert_eq!(run.state.tabs[0].id, TabId(2));
    }
}
