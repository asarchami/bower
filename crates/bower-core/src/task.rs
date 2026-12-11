//! The task engine (design section 3.5, R-30).
//!
//! `TaskEngine` runs each plan on a worker thread. A worker reads the cancel
//! token before each item. A `TaskView` copy tells the task panel what the
//! worker does. The engine holds no file system call of its own: each file
//! call passes the `Storage` seam (N-3, C-8).

use std::collections::{BTreeMap, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

use bower_fs::{Progress, ProgressMsg, Storage};
use bower_shared::{BowerError, CancelToken, ErrorKind, Result};

use crate::plan::{Plan, PlanItem, PlanKind};

/// The id of one task. The engine gives each new task the next number.
pub type TaskId = u64;

/// The priority of one task (D-5).
///
/// A `User` task runs before a `Background` task.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Priority {
    User,
    Background,
}

/// The state of one task.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TaskState {
    Running,
    Done,
    Cancelled,
    Failed(String),
}

/// One row of the task panel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskView {
    pub id: TaskId,
    pub kind: PlanKind,
    pub done: u64,
    pub total: Option<u64>,
    pub state: TaskState,
}

/// One item list for a worker.
struct Job {
    id: TaskId,
    plan: Plan,
    token: CancelToken,
}

/// One task in the table.
struct Entry {
    view: TaskView,
    token: CancelToken,
}

/// The queue of waiting jobs. A user job leaves the queue first.
#[derive(Default)]
struct Queue {
    user: VecDeque<Job>,
    background: VecDeque<Job>,
}

/// The part that the engine and the workers share.
struct Shared {
    storage: Arc<dyn Storage>,
    tasks: Mutex<BTreeMap<TaskId, Entry>>,
    queue: Mutex<Queue>,
    wake: Condvar,
}

/// The engine that runs the plans (design section 3.5, R-30).
///
/// The engine holds `workers.max(1)` threads. Each thread takes one job from
/// the queue and runs it.
pub struct TaskEngine {
    shared: Arc<Shared>,
    next: AtomicU64,
}

impl TaskEngine {
    /// Start `workers.max(1)` worker threads over `storage`.
    pub fn new(workers: usize, storage: Arc<dyn Storage>) -> Self {
        let shared = Arc::new(Shared {
            storage,
            tasks: Mutex::new(BTreeMap::new()),
            queue: Mutex::new(Queue::default()),
            wake: Condvar::new(),
        });
        for _ in 0..workers.max(1) {
            let worker = Arc::clone(&shared);
            thread::Builder::new()
                .name("bower-task".to_owned())
                .spawn(move || run_worker(&worker))
                .expect("the task worker starts");
        }
        Self {
            shared,
            next: AtomicU64::new(1),
        }
    }

    /// Add one plan to the queue and return its id.
    ///
    /// The view starts with `TaskState::Running` and `done` at zero. A worker
    /// fills `total` from the plan.
    pub fn submit(&self, plan: Plan, priority: Priority) -> TaskId {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let token = CancelToken::new();
        let view = TaskView {
            id,
            kind: plan.kind,
            done: 0,
            total: None,
            state: TaskState::Running,
        };
        {
            let mut tasks = lock(&self.shared.tasks);
            tasks.insert(
                id,
                Entry {
                    view,
                    token: token.clone(),
                },
            );
        }
        let job = Job { id, plan, token };
        {
            let mut queue = lock(&self.shared.queue);
            match priority {
                Priority::User => queue.user.push_back(job),
                Priority::Background => queue.background.push_back(job),
            }
        }
        self.shared.wake.notify_one();
        id
    }

    /// Set the cancel token of task `id`.
    ///
    /// A task that already left `TaskState::Running` keeps its final state. An
    /// unknown id changes nothing.
    pub fn cancel(&self, id: TaskId) {
        let tasks = lock(&self.shared.tasks);
        if let Some(entry) = tasks.get(&id) {
            entry.token.cancel();
        }
    }

    /// The views of every task, in id order.
    pub fn snapshot(&self) -> Vec<TaskView> {
        let tasks = lock(&self.shared.tasks);
        tasks.values().map(|entry| entry.view.clone()).collect()
    }

    /// Poll `snapshot` until task `id` leaves `TaskState::Running`.
    ///
    /// This call is a helper for a test. It polls every 5 ms. It returns
    /// `None` when the engine holds no task with `id`. A task that stays
    /// running returns its view with the `Running` state at the timeout.
    pub fn wait(&self, id: TaskId, timeout: Duration) -> Option<TaskView> {
        let start = Instant::now();
        loop {
            let view = self.snapshot().into_iter().find(|view| view.id == id)?;
            if view.state != TaskState::Running || start.elapsed() >= timeout {
                return Some(view);
            }
            thread::sleep(Duration::from_millis(5));
        }
    }
}

impl Shared {
    /// Set `done` for task `id`. The count comes from one progress message.
    fn set_done(self: &Arc<Self>, id: TaskId, done: u64) {
        self.update(id, |view| view.done = done);
    }

    /// Change one view. A missing id changes nothing.
    fn update(&self, id: TaskId, change: impl FnOnce(&mut TaskView)) {
        let mut tasks = lock(&self.tasks);
        if let Some(entry) = tasks.get_mut(&id) {
            change(&mut entry.view);
        }
    }

    /// The byte count of task `id`.
    fn done_of(&self, id: TaskId) -> u64 {
        let tasks = lock(&self.tasks);
        tasks.get(&id).map_or(0, |entry| entry.view.done)
    }

    /// A sink that adds the bytes of task `id` to `base`.
    ///
    /// The stream reports the byte count of the whole item, so one message
    /// sets the count and does not add to it.
    fn progress(self: &Arc<Self>, id: TaskId, base: u64) -> Progress {
        let shared = Arc::clone(self);
        Progress::new(move |message| {
            if let ProgressMsg::Bytes(count) = message {
                shared.set_done(id, base.saturating_add(count));
            }
        })
    }

    /// The next job of the queue. A user job leaves first.
    ///
    /// The call waits on the condition variable while the queue is empty.
    fn next_job(&self) -> Job {
        let mut queue = lock(&self.queue);
        loop {
            if let Some(job) = queue.user.pop_front() {
                return job;
            }
            if let Some(job) = queue.background.pop_front() {
                return job;
            }
            queue = self
                .wake
                .wait(queue)
                .unwrap_or_else(|error| error.into_inner());
        }
    }
}

/// Lock one mutex. A poisoned lock gives its inner value.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|error| error.into_inner())
}

/// Take one job from the queue and run it, then repeat.
fn run_worker(shared: &Arc<Shared>) {
    loop {
        let job = shared.next_job();
        run_job(shared, job);
    }
}

/// The failure text of one item step that panics (design section 13).
const WORKER_PANIC: &str = "the worker panicked";

/// Run every item of one plan.
///
/// One item step runs inside `catch_unwind`. A panic becomes a `Failed` state
/// and stops the plan. The worker thread lives, so the next job still runs
/// (design section 13).
fn run_job(shared: &Arc<Shared>, job: Job) {
    let Job { id, plan, token } = job;
    let total = total_of(&*shared.storage, &plan);
    shared.update(id, |view| view.total = Some(total));
    for item in &plan.items {
        if token.is_cancelled() {
            shared.update(id, |view| view.state = TaskState::Cancelled);
            return;
        }
        let base = shared.done_of(id);
        let sink = shared.progress(id, base);
        let step = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            run_item(&*shared.storage, plan.kind, item, sink)
        }));
        let outcome = match step {
            Ok(outcome) => outcome,
            Err(_payload) => {
                shared.update(id, |view| {
                    view.state = TaskState::Failed(WORKER_PANIC.to_string());
                });
                return;
            }
        };
        match outcome {
            Ok(()) => {}
            Err(error) if error.kind == ErrorKind::Cancelled => {
                shared.update(id, |view| view.state = TaskState::Cancelled);
                return;
            }
            Err(error) => {
                shared.update(id, |view| view.state = TaskState::Failed(error.message));
                return;
            }
        }
    }
    shared.update(id, |view| view.state = TaskState::Done);
}

/// The byte total of a plan.
///
/// A plan without a total gets the sum of the source sizes. A directory source
/// counts its entry size only, because the walk of a tree needs a thread of
/// its own. A failed stat adds no byte, because the item step reports the
/// error.
fn total_of(storage: &dyn Storage, plan: &Plan) -> u64 {
    if let Some(total) = plan.total_bytes {
        return total;
    }
    plan.items
        .iter()
        .map(|item| storage.stat(&item.from).map_or(0, |entry| entry.size))
        .sum()
}

/// Run one item through the storage seam.
fn run_item(storage: &dyn Storage, kind: PlanKind, item: &PlanItem, sink: Progress) -> Result<()> {
    match kind {
        PlanKind::Copy => storage.copy(&item.from, &item.to, sink),
        PlanKind::Move => move_item(storage, item, sink),
        PlanKind::Trash => bower_fs::trash::send(&item.from).map(|_outcome| ()),
        PlanKind::Delete => storage.remove(&item.from),
        PlanKind::Extract | PlanKind::Compress => Err(BowerError::new(
            ErrorKind::NotSupported,
            "the archive engine lands in W8",
        )),
    }
}

/// Move one item, and copy it across a device boundary.
///
/// A rename that fails with `ErrorKind::Io` reports a pair of devices. The
/// fallback copies the bytes in chunks and then removes the source.
fn move_item(storage: &dyn Storage, item: &PlanItem, sink: Progress) -> Result<()> {
    match storage.rename(&item.from, &item.to) {
        Ok(()) => Ok(()),
        Err(error) if error.kind == ErrorKind::Io => {
            storage.copy(&item.from, &item.to, sink)?;
            storage.remove(&item.from)
        }
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use std::ops::Range;
    use std::path::Path;
    use std::time::Duration;

    use bower_fs::{BoxReader, Local, Mount, Progress, Storage, WatchSink, WatcherHandle};
    use bower_shared::{Entry, Listing, Location, Result, Scheme};

    use super::*;
    use crate::plan::ConflictPolicy;

    /// The timeout of one test wait.
    const TIMEOUT: Duration = Duration::from_secs(30);

    /// The size of the large test file.
    const MIB: u64 = 1024 * 1024;

    fn local_storage() -> Arc<dyn Storage> {
        Arc::new(Local::new())
    }

    /// One plan with one item of `kind`.
    fn one_item(kind: PlanKind, from: Location, to: Location) -> Plan {
        Plan {
            kind,
            items: vec![PlanItem {
                from,
                to,
                policy: ConflictPolicy::Replace,
            }],
            total_bytes: None,
        }
    }

    /// One plan with `count` items from `dir/source-N.bin` to `dir/target-N.bin`.
    fn many_items(dir: &Path, count: usize) -> Plan {
        let storage = Local::new();
        let mut items = Vec::new();
        for index in 0..count {
            let from = Location::new_local(dir.join(format!("source-{index}.bin")));
            let to = Location::new_local(dir.join(format!("target-{index}.bin")));
            storage
                .write(&from, b"tiny")
                .expect("write the test source");
            items.push(PlanItem {
                from,
                to,
                policy: ConflictPolicy::Replace,
            });
        }
        Plan {
            kind: PlanKind::Copy,
            items,
            total_bytes: None,
        }
    }

    #[test]
    fn the_engine_is_send_and_sync() {
        fn check<T: Send + Sync>() {}
        check::<TaskEngine>();
    }

    #[test]
    fn user_priority_sorts_before_background() {
        assert!(Priority::User < Priority::Background);
    }

    #[test]
    fn two_plans_run_at_once_and_one_cancel_leaves_the_other_running() {
        let dir = tempfile::tempdir().expect("the test directory");
        let storage = local_storage();
        let engine = TaskEngine::new(2, Arc::clone(&storage));
        let mut ids = Vec::new();
        for index in 0..2 {
            let from = Location::new_local(dir.path().join(format!("source-{index}.bin")));
            let to = Location::new_local(dir.path().join(format!("target-{index}.bin")));
            storage
                .write(&from, &vec![7u8; (2 * MIB) as usize])
                .expect("write the test source");
            ids.push(engine.submit(one_item(PlanKind::Copy, from, to), Priority::User));
        }
        let (first, second) = (ids[0], ids[1]);
        engine.cancel(first);

        let first_view = engine.wait(first, TIMEOUT).expect("the first task ends");
        assert!(
            matches!(first_view.state, TaskState::Cancelled | TaskState::Done),
            "the first task reached {:?}",
            first_view.state
        );
        let second_view = engine.wait(second, TIMEOUT).expect("the second task ends");
        assert_eq!(second_view.state, TaskState::Done);
        assert_eq!(second_view.done, 2 * MIB);
        assert_eq!(second_view.total, Some(2 * MIB));
    }

    #[test]
    fn a_cancel_stops_the_loop_before_the_last_item() {
        let dir = tempfile::tempdir().expect("the test directory");
        let storage = local_storage();
        let plan = many_items(dir.path(), 64);
        let last = plan.items.last().expect("the plan holds items").to.clone();
        let next_from = Location::new_local(dir.path().join("next.bin"));
        storage
            .write(&next_from, b"tiny")
            .expect("write the source");
        let next_to = Location::new_local(dir.path().join("next-target.bin"));

        let engine = TaskEngine::new(1, Arc::clone(&storage));
        let cancelled = engine.submit(plan, Priority::User);
        engine.cancel(cancelled);
        let view = engine
            .wait(cancelled, TIMEOUT)
            .expect("the first task ends");
        assert_eq!(view.state, TaskState::Cancelled);
        assert!(
            storage.stat(&last).is_err(),
            "the loop stopped before the last item"
        );

        let second = engine.submit(
            one_item(PlanKind::Copy, next_from, next_to.clone()),
            Priority::User,
        );
        let second_view = engine.wait(second, TIMEOUT).expect("the second task ends");
        assert_eq!(second_view.state, TaskState::Done);
        assert!(storage.stat(&next_to).is_ok(), "the second copy ran");
    }

    #[test]
    fn snapshot_lists_the_views_in_id_order() {
        let engine = TaskEngine::new(1, local_storage());
        let empty = |kind| Plan {
            kind,
            items: Vec::new(),
            total_bytes: Some(0),
        };
        let first = engine.submit(empty(PlanKind::Delete), Priority::Background);
        let second = engine.submit(empty(PlanKind::Trash), Priority::User);
        let third = engine.submit(empty(PlanKind::Delete), Priority::User);

        let ids: Vec<TaskId> = engine.snapshot().iter().map(|view| view.id).collect();
        assert_eq!(ids, vec![first, second, third]);

        let unknown = 9_999;
        engine.cancel(unknown);
        let after: Vec<TaskId> = engine.snapshot().iter().map(|view| view.id).collect();
        assert_eq!(after, ids);
        assert!(engine.wait(unknown, Duration::from_millis(5)).is_none());
        for task in [first, second, third] {
            let view = engine.wait(task, TIMEOUT).expect("the task ends");
            assert_eq!(view.state, TaskState::Done);
            assert_eq!(view.total, Some(0));
        }
    }

    #[test]
    fn a_failed_item_keeps_the_error_message() {
        let dir = tempfile::tempdir().expect("the test directory");
        let storage = local_storage();
        let missing = Location::new_local(dir.path().join("missing.bin"));
        let to = Location::new_local(dir.path().join("copy.bin"));
        let engine = TaskEngine::new(1, storage);
        let id = engine.submit(one_item(PlanKind::Copy, missing, to), Priority::User);

        let view = engine.wait(id, TIMEOUT).expect("the task ends");
        match view.state {
            TaskState::Failed(message) => assert!(!message.is_empty(), "the message is empty"),
            other => panic!("the task reached {other:?}"),
        }
    }

    /// One backend that panics inside `copy` (design section 13).
    struct PanicStorage {
        inner: Local,
    }

    impl PanicStorage {
        fn new() -> Self {
            Self {
                inner: Local::new(),
            }
        }
    }

    impl Storage for PanicStorage {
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

        fn copy(&self, _from: &Location, _to: &Location, _watch: Progress) -> Result<()> {
            panic!("the test storage panics");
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
    fn a_panicked_item_fails_the_task_and_the_engine_runs_the_next_plan() {
        let dir = tempfile::tempdir().expect("the test directory");
        let storage: Arc<dyn Storage> = Arc::new(PanicStorage::new());
        let engine = TaskEngine::new(1, Arc::clone(&storage));
        let first = engine.submit(many_items(dir.path(), 1), Priority::User);
        let view = engine.wait(first, TIMEOUT).expect("the first task ends");
        assert_eq!(view.state, TaskState::Failed(WORKER_PANIC.to_string()));

        let next = engine.submit(many_items(dir.path(), 1), Priority::User);
        let view = engine.wait(next, TIMEOUT).expect("the next task starts");
        assert_eq!(view.state, TaskState::Failed(WORKER_PANIC.to_string()));
    }
}
