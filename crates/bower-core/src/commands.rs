//! The first commands of the registry (design section 9.1, D-29).
//!
//! A command holds no state. It changes the app state through `CmdCtx`.

use crate::task::TaskState;
use crate::{CmdCtx, Command, CommandId, Group, Outcome, Sequence};

/// Collapse or restore the preview panel (R-9).
///
/// The default chord `Ctrl+p` lives in `keymap.toml` and in design section
/// 9.1. `default_keys` is empty until the keymap loader reads the table in W6.
#[derive(Clone, Copy, Debug, Default)]
pub struct TogglePreview;

impl Command for TogglePreview {
    fn id(&self) -> CommandId {
        CommandId("preview:toggle")
    }

    fn title(&self) -> &'static str {
        "Toggle preview"
    }

    fn group(&self) -> Group {
        Group::View
    }

    fn default_keys(&self) -> &'static [Sequence] {
        &[]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        cx.state.preview.toggle();
        Outcome::Handled
    }
}

/// Show or hide the task list panel (R-30).
///
/// The default chord `?` lives in `keymap.toml` and in design section 9.1.
#[derive(Clone, Copy, Debug, Default)]
pub struct TaskList;

impl Command for TaskList {
    fn id(&self) -> CommandId {
        CommandId("task:list")
    }

    fn title(&self) -> &'static str {
        "Task list"
    }

    fn group(&self) -> Group {
        Group::App
    }

    fn default_keys(&self) -> &'static [Sequence] {
        &[]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        cx.state.tasks_open = !cx.state.tasks_open;
        Outcome::Handled
    }
}

/// Cancel the task under the task cursor (R-30).
///
/// The default chord `d` lives in `keymap.toml` and in design section 9.1.
#[derive(Clone, Copy, Debug, Default)]
pub struct TaskCancel;

impl Command for TaskCancel {
    fn id(&self) -> CommandId {
        CommandId("task:cancel")
    }

    fn title(&self) -> &'static str {
        "Cancel a task"
    }

    fn group(&self) -> Group {
        Group::App
    }

    fn default_keys(&self) -> &'static [Sequence] {
        &[]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        let views = cx.tasks.snapshot();
        let Some(view) = views.get(cx.state.task_cursor) else {
            return Outcome::rejected("the task list holds no task at the cursor");
        };
        if view.state != TaskState::Running {
            return Outcome::rejected("the task is not running");
        }
        cx.tasks.cancel(view.id);
        Outcome::Handled
    }
}

/// The commands that wave 4 ships.
///
/// The full registry table of design section 9.1 joins here in W6.
pub fn task_commands() -> Vec<Box<dyn Command>> {
    vec![Box::new(TaskList), Box::new(TaskCancel)]
}

/// The commands that wave 3 ships.
///
/// The full registry table of design section 9.1 joins here in W6.
pub fn preview_commands() -> Vec<Box<dyn Command>> {
    vec![Box::new(TogglePreview)]
}

#[cfg(test)]
mod tests {
    use std::ops::Range;
    use std::path::Path;
    use std::sync::{Arc, Condvar, Mutex};
    use std::time::Duration;

    use bower_fs::{BoxReader, Local, Mount, Progress, Storage, WatchSink, WatcherHandle};
    use bower_shared::{Entry, Listing, Location, PaneId, Result, Scheme, TabId};

    use super::*;
    use crate::FocusId;
    use crate::layout::{Pane, Tab};
    use crate::plan::{ConflictPolicy, Plan, PlanItem, PlanKind};
    use crate::state::AppState;
    use crate::task::{Priority, TaskEngine};

    /// The size of the test file.
    const MIB: u64 = 1024 * 1024;

    /// The timeout of one test wait.
    const TIMEOUT: Duration = Duration::from_secs(30);

    fn state() -> AppState {
        let at = Location::new_local("/tmp");
        let pane = Pane::new(PaneId(1), Listing::empty(at, 0));
        AppState::new(Tab::new(TabId(1), pane))
    }

    /// One plan with one copy from `dir/from` to `dir/to`.
    fn one_copy(dir: &Path, from: &str, to: &str) -> Plan {
        Plan {
            kind: PlanKind::Copy,
            items: vec![PlanItem {
                from: Location::new_local(dir.join(from)),
                to: Location::new_local(dir.join(to)),
                policy: ConflictPolicy::Replace,
            }],
            total_bytes: None,
        }
    }

    /// One backend that holds each copy until the test releases it.
    ///
    /// The holder makes the cancel test free of a timing race.
    struct GateStorage {
        inner: Local,
        entered: Mutex<bool>,
        entered_wake: Condvar,
        release: Mutex<bool>,
        release_wake: Condvar,
    }

    impl GateStorage {
        fn new() -> Self {
            Self {
                inner: Local::new(),
                entered: Mutex::new(false),
                entered_wake: Condvar::new(),
                release: Mutex::new(false),
                release_wake: Condvar::new(),
            }
        }

        /// Wait until a worker starts the first copy.
        fn wait_entered(&self) {
            let mut entered = self.entered.lock().expect("the entered lock");
            while !*entered {
                entered = self.entered_wake.wait(entered).expect("the entered wait");
            }
        }

        /// Let the held copy continue.
        fn release(&self) {
            let mut release = self.release.lock().expect("the release lock");
            *release = true;
            self.release_wake.notify_all();
        }
    }

    impl Storage for GateStorage {
        fn scheme(&self) -> Scheme {
            self.inner.scheme()
        }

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

        fn copy(&self, from: &Location, to: &Location, watch: Progress) -> Result<()> {
            {
                let mut entered = self.entered.lock().expect("the entered lock");
                *entered = true;
                self.entered_wake.notify_all();
            }
            let mut release = self.release.lock().expect("the release lock");
            while !*release {
                release = self.release_wake.wait(release).expect("the release wait");
            }
            drop(release);
            self.inner.copy(from, to, watch)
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
    }

    #[test]
    fn the_command_holds_its_id_and_group() {
        let command = TogglePreview;
        assert_eq!(command.id().as_str(), "preview:toggle");
        assert_eq!(command.id().area(), "preview");
        assert_eq!(command.title(), "Toggle preview");
        assert_eq!(command.group(), Group::View);
        assert!(command.default_keys().is_empty());
    }

    #[test]
    fn the_task_commands_hold_their_ids_and_groups() {
        let commands = task_commands();
        assert_eq!(commands.len(), 2);
        assert_eq!(commands[0].id().as_str(), "task:list");
        assert_eq!(commands[0].title(), "Task list");
        assert_eq!(commands[0].group(), Group::App);
        assert_eq!(commands[1].id().as_str(), "task:cancel");
        assert_eq!(commands[1].title(), "Cancel a task");
        assert_eq!(commands[1].group(), Group::App);
        assert!(commands[1].default_keys().is_empty());
    }

    #[test]
    fn the_command_flips_the_panel_and_keeps_the_width() {
        let storage: Arc<dyn Storage> = Arc::new(Local);
        let tasks = TaskEngine::new(1, Arc::clone(&storage));
        let mut state = state();
        state.preview.width = 0.24;
        {
            let mut cx = CmdCtx {
                state: &mut state,
                storage: &storage,
                tasks: &tasks,
                target: FocusId::Preview,
            };
            assert_eq!(TogglePreview.run(&mut cx), Outcome::Handled);
        }
        assert!(state.preview.collapsed);
        assert_eq!(state.preview.width, 0.24);
        {
            let mut cx = CmdCtx {
                state: &mut state,
                storage: &storage,
                tasks: &tasks,
                target: FocusId::Preview,
            };
            assert_eq!(TogglePreview.run(&mut cx), Outcome::Handled);
        }
        assert!(!state.preview.collapsed);
        assert_eq!(state.preview.width, 0.24);
    }

    #[test]
    fn the_list_holds_one_command() {
        let commands = preview_commands();
        assert_eq!(commands.len(), 1);
        assert_eq!(commands[0].id().as_str(), "preview:toggle");
    }

    #[test]
    fn the_task_list_flips_the_open_flag_twice() {
        let storage: Arc<dyn Storage> = Arc::new(Local);
        let tasks = TaskEngine::new(1, Arc::clone(&storage));
        let mut state = state();
        assert!(!state.tasks_open);
        for open in [true, false] {
            let mut cx = CmdCtx {
                state: &mut state,
                storage: &storage,
                tasks: &tasks,
                target: FocusId::Sidebar,
            };
            assert_eq!(TaskList.run(&mut cx), Outcome::Handled);
            assert_eq!(state.tasks_open, open);
        }
    }

    #[test]
    fn a_cancel_on_an_empty_engine_is_rejected() {
        let storage: Arc<dyn Storage> = Arc::new(Local);
        let tasks = TaskEngine::new(1, Arc::clone(&storage));
        let mut state = state();
        let mut cx = CmdCtx {
            state: &mut state,
            storage: &storage,
            tasks: &tasks,
            target: FocusId::Sidebar,
        };
        assert_eq!(
            TaskCancel.run(&mut cx),
            Outcome::rejected("the task list holds no task at the cursor")
        );
    }

    #[test]
    fn a_cancel_on_a_running_task_cancels_it() {
        let dir = tempfile::tempdir().expect("the test directory");
        let gate = Arc::new(GateStorage::new());
        let storage: Arc<dyn Storage> = gate.clone();
        storage
            .write(
                &Location::new_local(dir.path().join("source.bin")),
                &vec![7u8; MIB as usize],
            )
            .expect("write the test source");
        let tasks = TaskEngine::new(1, Arc::clone(&storage));
        // A first copy holds the only worker, so the target task waits.
        let blocker = tasks.submit(
            one_copy(dir.path(), "source.bin", "blocker.bin"),
            Priority::User,
        );
        gate.wait_entered();
        let id = tasks.submit(
            one_copy(dir.path(), "source.bin", "target.bin"),
            Priority::User,
        );
        assert!(blocker < id);
        let mut state = state();
        state.task_cursor = 1;
        {
            let mut cx = CmdCtx {
                state: &mut state,
                storage: &storage,
                tasks: &tasks,
                target: FocusId::Sidebar,
            };
            assert_eq!(TaskCancel.run(&mut cx), Outcome::Handled);
        }
        gate.release();
        let view = tasks.wait(id, TIMEOUT).expect("the target task ends");
        assert_eq!(view.state, TaskState::Cancelled);
    }
}
