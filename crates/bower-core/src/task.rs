//! The task engine (design section 3.5, R-30).
//!
//! `TaskEngine` runs each plan on a worker thread. A worker reads the cancel
//! token before each item. A `TaskView` copy tells the task panel what the
//! worker does. The engine holds no file system call of its own: each file
//! call passes the `Storage` seam (N-3, C-8).

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::os::unix::ffi::OsStrExt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

use bower_fs::storage::{BatchItem, BatchOp};
use bower_fs::undo::{
    Journal, JournalItem, JournalKind, JournalRecord, JournalState, NewRecord, SchemeTag,
    WireLocation,
};
use bower_fs::{Progress, ProgressMsg, Storage, folder_size, sha256_stream};
pub(crate) use bower_shared::time::mtime_ns;
use bower_shared::{BowerError, CancelToken, ErrorKind, Location, Result, Scheme, SshSession};

use crate::notifier::{Notice, NoticeKind};
use crate::plan::{self, ConflictPolicy, Plan, PlanItem, PlanKind};

/// The id of one task. The engine gives each new task the next number.
pub type TaskId = u64;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
/// The priority of one task (D-5).
///
/// A `User` task runs before a `Background` task.
pub enum Priority {
    User,
    Background,
}

#[derive(Clone, Debug, PartialEq, Eq)]
/// The state of one task.
pub enum TaskState {
    Running,
    Done,
    Cancelled,
    Failed(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
/// One row of the task panel.
pub struct TaskView {
    pub id: TaskId,
    pub kind: PlanKind,
    pub done: u64,
    pub total: Option<u64>,
    pub state: TaskState,
}

/// The work of one task job (N-16).
enum Work {
    /// One plan over items.
    Plan(Plan),
    /// One blocking call that answers one notice text (N-16).
    Blocking {
        /// The stable name of the call for a failed worker message.
        label: &'static str,
        work: Box<dyn FnOnce() -> bower_shared::Result<String> + Send>,
    },
}

/// One item list for a worker.
struct Job {
    id: TaskId,
    work: Work,
    token: CancelToken,
    /// True when the plan appends a journal record (R-128).
    record: bool,
    /// The storage of a retry task. `None` uses the engine storage.
    storage: Option<Arc<dyn Storage>>,
}

/// One plan submission to the task engine.
struct SubmitPlan {
    plan: Plan,
    priority: Priority,
    record: bool,
    storage: Option<Arc<dyn Storage>>,
}

/// One task in the table.
struct Entry {
    view: TaskView,
    token: CancelToken,
    /// True when the plan appends a journal record (R-128).
    record: bool,
    /// The SSH session ids of the plan paths (R-5, D-13).
    sessions: Vec<SshSession>,
    /// The failed and unstarted items of a denied task (R-102, D-111).
    failed_items: Vec<PlanItem>,
}

/// The queue of waiting jobs. A user job leaves the queue first.
#[derive(Default)]
struct Queue {
    user: VecDeque<Job>,
    background: VecDeque<Job>,
}

impl Queue {
    /// Add one job behind the jobs of its priority.
    fn push(&mut self, priority: Priority, job: Job) {
        match priority {
            Priority::User => self.user.push_back(job),
            Priority::Background => self.background.push_back(job),
        }
    }
}

/// The part that the engine and the workers share.
struct Shared {
    storage: Arc<dyn Storage>,
    tasks: Mutex<BTreeMap<TaskId, Entry>>,
    queue: Mutex<Queue>,
    wake: Condvar,
    /// The undo journal (R-128, R-142). Empty until the app gives one.
    journal: Mutex<Option<Journal>>,
    /// The highest record id that a running plan reserved (R-141).
    reserved: Mutex<u64>,
    /// The last SHA-256 digest of each checksum location (R-117).
    checksums: Mutex<HashMap<Location, String>>,
    /// The last folder size of each location (R-126).
    folder_sizes: Mutex<HashMap<Location, u64>>,
    /// One-shot notices of completed trash tasks (R-115).
    notices: Mutex<Vec<Notice>>,
}

#[derive(Clone)]
/// The engine that runs the plans (design section 3.5, R-30).
///
/// The engine holds `workers.max(1)` threads. Each thread takes one job from
/// the queue and runs it. A clone shares the workers, the queue, and the
/// journal.
pub struct TaskEngine {
    shared: Arc<Shared>,
    next: Arc<AtomicU64>,
}

impl TaskEngine {
    /// Start `workers.max(1)` worker threads over `storage`.
    pub fn new(workers: usize, storage: Arc<dyn Storage>) -> Self {
        let shared = Arc::new(Shared {
            storage,
            tasks: Mutex::new(BTreeMap::new()),
            queue: Mutex::new(Queue::default()),
            wake: Condvar::new(),
            journal: Mutex::new(None),
            reserved: Mutex::new(0),
            checksums: Mutex::new(HashMap::new()),
            folder_sizes: Mutex::new(HashMap::new()),
            notices: Mutex::new(Vec::new()),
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
            next: Arc::new(AtomicU64::new(1)),
        }
    }

    /// Add one plan to the queue and return its id.
    ///
    /// The view starts with `TaskState::Running` and `done` at zero. A worker
    /// fills `total` from the plan. A plan that the journal covers appends one
    /// record when it ends (R-128, R-142).
    pub fn submit(&self, plan: Plan, priority: Priority) -> TaskId {
        self.submit_inner(plan, priority, true)
    }

    /// Add one undo or redo plan to the queue and return its id.
    ///
    /// The step moves an existing record, so the plan appends no record
    /// (R-129).
    pub fn submit_step(&self, plan: Plan, priority: Priority) -> TaskId {
        self.submit_inner(plan, priority, false)
    }

    /// Add one undo or redo plan that runs on `storage` (R-128).
    ///
    /// The step moves an existing record, so the plan appends no record.
    pub fn submit_step_with_storage(
        &self,
        plan: Plan,
        priority: Priority,
        storage: Arc<dyn Storage>,
    ) -> TaskId {
        self.submit_with_storage(SubmitPlan {
            plan,
            priority,
            record: false,
            storage: Some(storage),
        })
    }

    /// Add one blocking call to the queue and return its id (N-16).
    ///
    /// An existing worker runs `work`. A done call sets the task to `Done`
    /// and pushes the returned text as an info notice. A failed call sets the
    /// task to `Failed` and pushes the error text as an error notice. The
    /// call returns at once, so the caller waits for nothing.
    pub fn submit_blocking(
        &self,
        label: &'static str,
        priority: Priority,
        work: Box<dyn FnOnce() -> bower_shared::Result<String> + Send>,
    ) -> TaskId {
        // A TaskView names a PlanKind. A blocking call runs no plan, so the
        // row takes the first kind and tells its state through the notice.
        let (id, token) = self.start_task(PlanKind::Copy, false, Vec::new());
        let job = Job {
            id,
            token,
            work: Work::Blocking { label, work },
            record: false,
            storage: None,
        };
        self.shared.enqueue(priority, job);
        id
    }

    /// Insert one running task and give its id and cancel token.
    fn start_task(
        &self,
        kind: PlanKind,
        record: bool,
        sessions: Vec<SshSession>,
    ) -> (TaskId, CancelToken) {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let token = CancelToken::new();
        let view = TaskView {
            id,
            kind,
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
                    record,
                    sessions,
                    failed_items: Vec::new(),
                },
            );
        }
        (id, token)
    }

    /// Add one plan to the queue and give its id.
    fn submit_inner(&self, plan: Plan, priority: Priority, record: bool) -> TaskId {
        self.submit_with_storage(SubmitPlan {
            plan,
            priority,
            record,
            storage: None,
        })
    }

    /// Add one plan with an optional storage for its items.
    fn submit_with_storage(&self, submit: SubmitPlan) -> TaskId {
        let SubmitPlan {
            plan,
            priority,
            record,
            storage,
        } = submit;
        let sessions = plan.ssh_sessions();
        let (id, token) = self.start_task(plan.kind, record, sessions);
        self.shared.clear_results(&plan);
        let job = Job {
            id,
            work: Work::Plan(plan),
            token,
            record,
            storage,
        };
        self.shared.enqueue(priority, job);
        id
    }

    /// Give the engine the undo journal (R-128).
    ///
    /// The app loads the journal once at start and gives the engine that one
    /// handle, so every record write runs in one place.
    pub fn attach_journal(self, journal: Journal) -> Self {
        *lock(&self.shared.journal) = Some(journal);
        self
    }

    /// Run `step` with the undo journal (R-128, D-91).
    ///
    /// The call holds the journal lock, so a worker append never races a
    /// `set_state` rewrite. A `None` result means that the app holds no
    /// journal.
    pub fn with_journal<R>(&self, step: impl FnOnce(&mut Journal) -> R) -> Option<R> {
        let mut slot = lock(&self.shared.journal);
        slot.as_mut().map(step)
    }

    /// The journal records, from the oldest kept one to the newest (R-129).
    ///
    /// `None` means that the app holds no journal.
    pub fn journal_records(&self) -> Option<Vec<JournalRecord>> {
        self.with_journal(|journal| journal.records().to_vec())
    }

    /// The completed checksum digests by location (R-117).
    pub fn checksum_results(&self) -> HashMap<Location, String> {
        lock(&self.shared.checksums).clone()
    }

    /// The completed folder sizes by location (R-126).
    pub fn folder_sizes(&self) -> HashMap<Location, u64> {
        lock(&self.shared.folder_sizes).clone()
    }

    /// Drain the one-shot notices of finished trash tasks (R-115).
    ///
    /// The view calls this on each draw, so one notice shows one time.
    pub fn take_notices(&self) -> Vec<Notice> {
        let mut notices = lock(&self.shared.notices);
        std::mem::take(&mut *notices)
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

    /// Cancel every task that uses `session` (R-5, N-1).
    ///
    /// A task that uses another session stays active.
    pub fn cancel_session(&self, session: SshSession) {
        let tasks = lock(&self.shared.tasks);
        for entry in tasks.values() {
            if entry.sessions.contains(&session) {
                entry.token.cancel();
            }
        }
    }

    /// The views of every task, in id order.
    pub fn snapshot(&self) -> Vec<TaskView> {
        let tasks = lock(&self.shared.tasks);
        tasks.values().map(|entry| entry.view.clone()).collect()
    }

    /// The items that a denied task kept for a retry (R-102, D-111).
    ///
    /// The list holds the failed item and every unstarted item. `None` means
    /// that the task is absent or that it kept no items. A retry clears the
    /// list, so the app asks once.
    pub fn failed_items(&self, task_id: TaskId) -> Option<Vec<PlanItem>> {
        let tasks = lock(&self.shared.tasks);
        let entry = tasks.get(&task_id)?;
        if entry.failed_items.is_empty() {
            None
        } else {
            Some(entry.failed_items.clone())
        }
    }

    /// Submit one task for the failed and unstarted items of a denied task
    /// (R-102, D-85, D-111).
    ///
    /// The call clears the kept list, so a second call gives an error. The
    /// new task keeps the original kind and runs only those items through
    /// `elevated`. The call reads no source, so it does not plan again.
    pub fn retry_failed(&self, task_id: TaskId, elevated: &Arc<dyn Storage>) -> Result<TaskId> {
        let (plan, record) = {
            let mut tasks = lock(&self.shared.tasks);
            let entry = tasks
                .get_mut(&task_id)
                .ok_or_else(|| BowerError::new(ErrorKind::NotFound, "the task does not exist"))?;
            if entry.failed_items.is_empty() {
                return Err(BowerError::new(
                    ErrorKind::Conflict,
                    "the task holds no failed items to retry",
                ));
            }
            let items = std::mem::take(&mut entry.failed_items);
            (Plan::retry(entry.view.kind, items), entry.record)
        };
        Ok(self.submit_with_storage(SubmitPlan {
            plan,
            priority: Priority::User,
            record,
            storage: Some(Arc::clone(elevated)),
        }))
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
    /// Drop a result that a new plan replaces (R-117, R-126).
    fn clear_results(&self, plan: &Plan) {
        match plan.kind {
            PlanKind::Checksum => {
                let mut results = lock(&self.checksums);
                for item in &plan.items {
                    results.remove(&item.from);
                }
            }
            PlanKind::FolderSize => {
                let mut results = lock(&self.folder_sizes);
                for item in &plan.items {
                    results.remove(&item.from);
                }
            }
            _ => {}
        }
    }

    /// Store one checksum digest (R-117).
    fn set_checksum(&self, at: &Location, digest: String) {
        lock(&self.checksums).insert(at.clone(), digest);
    }

    /// Store one folder size (R-126).
    fn set_folder_size(&self, at: &Location, size: u64) {
        lock(&self.folder_sizes).insert(at.clone(), size);
    }

    /// Add one notice for the view to drain (R-115).
    fn push_notice(&self, kind: NoticeKind, text: String) {
        lock(&self.notices).push(Notice {
            kind,
            text,
            action: None,
        });
    }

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

    /// The backup directory of one plan (R-141).
    ///
    /// The call reserves the next journal id and makes `undo/backup/<id>/`.
    /// Two plans at once reserve two ids, so they never share a directory.
    /// The record keeps the exact backup path, so a record id that differs
    /// from the reserved id changes no undo step. `Ok(None)` means that the
    /// app holds no journal, so the plan keeps the target in place.
    fn backup_dir(&self) -> Result<Option<Location>> {
        let mut slot = lock(&self.journal);
        let Some(journal) = slot.as_mut() else {
            return Ok(None);
        };
        let id = {
            let mut reserved = lock(&self.reserved);
            let id = journal.next_id().max(*reserved);
            *reserved = id.saturating_add(1);
            id
        };
        journal.create_backup_dir(id)?;
        Ok(Some(Location::new_local(journal.backup_dir(id))))
    }

    /// Keep the failed item and every unstarted item for one retry (R-102).
    fn set_failed_items(&self, id: TaskId, items: Vec<PlanItem>) {
        let mut tasks = lock(&self.tasks);
        if let Some(entry) = tasks.get_mut(&id) {
            entry.failed_items = items;
        }
    }

    /// Append the record of one plan that ended (R-128, R-142).
    ///
    /// A record that does not write leaves the task state alone, because the
    /// operation itself completed.
    fn record(&self, entry: PlanRecord) {
        if entry.items.is_empty() {
            return;
        }
        let Some(kind) = journal_kind(entry.plan.kind) else {
            return;
        };
        let mut slot = lock(&self.journal);
        if let Some(journal) = slot.as_mut() {
            let new = NewRecord {
                kind,
                state: JournalState::Done,
                elevated: entry.elevated,
                partial: entry.partial,
                items: entry.items,
            };
            let _ = journal.append(new);
        }
    }

    /// Record the items that completed before a plan stopped (R-142).
    fn record_partial(&self, plan: &Plan, items: Vec<JournalItem>, elevated: bool) {
        if items.is_empty() {
            return;
        }
        self.record(PlanRecord {
            plan,
            items,
            partial: true,
            elevated,
        });
    }

    /// Push one job onto the queue and wake one worker.
    fn enqueue(&self, priority: Priority, job: Job) {
        {
            let mut queue = lock(&self.queue);
            queue.push(priority, job);
        }
        self.wake.notify_one();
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

/// The journal record of one plan that ended (R-128, R-142).
struct PlanRecord<'a> {
    plan: &'a Plan,
    items: Vec<JournalItem>,
    partial: bool,
    elevated: bool,
}

/// The shared state, task id, and context of one running job.
struct TaskRun<'a> {
    shared: &'a Arc<Shared>,
    id: TaskId,
    token: &'a CancelToken,
    record: bool,
    elevated: bool,
}

impl TaskRun<'_> {
    /// True when the job token asks the worker to stop.
    fn is_cancelled(&self) -> bool {
        self.token.is_cancelled()
    }

    /// Change the view of the running task.
    fn update(&self, change: impl FnOnce(&mut TaskView)) {
        self.shared.update(self.id, change);
    }

    /// Set the state of the running task.
    fn set_state(&self, state: TaskState) {
        self.update(|view| view.state = state);
    }

    /// Set `Failed` with `message`.
    fn fail(&self, message: String) {
        self.update(|view| view.state = TaskState::Failed(message));
    }

    /// Set `Failed` with `message` and push an error notice.
    fn fail_with_notice(&self, message: String) {
        self.fail(message.clone());
        self.shared.push_notice(NoticeKind::Error, message);
    }

    /// A sink that reports progress for this task.
    fn progress(&self, base: u64) -> Progress {
        self.shared.progress(self.id, base)
    }

    /// Record the completed items and set the final state of a stopped plan.
    fn stop_partial(&self, plan: &Plan, items: Vec<JournalItem>, state: TaskState) {
        self.shared.record_partial(plan, items, self.elevated);
        self.set_state(state);
    }

    /// Append the completed journal record of one plan.
    fn record_done(&self, plan: &Plan, items: Vec<JournalItem>) {
        if self.record {
            self.shared.record(PlanRecord {
                plan,
                items,
                partial: false,
                elevated: self.elevated,
            });
        }
    }

    /// One journal item of a plan item that completed.
    fn journal_item(&self, step: &ItemStep, backup: Option<&Location>) -> Option<JournalItem> {
        if !self.record {
            return None;
        }
        journal_item(step, backup)
    }
}

/// One plan item step with its storage, kind, and progress sink.
struct ItemStep<'a> {
    storage: &'a dyn Storage,
    kind: PlanKind,
    item: &'a PlanItem,
    sink: Progress,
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
/// (design section 13). A recorded plan appends one journal record when it
/// ends, and a plan that fails after an item records the items that completed
/// (R-128, R-142).
fn run_job(shared: &Arc<Shared>, job: Job) {
    let Job {
        id,
        work,
        token,
        record,
        storage: job_storage,
    } = job;
    let elevated = job_storage.is_some();
    let run = TaskRun {
        shared,
        id,
        token: &token,
        record,
        elevated,
    };
    let plan = match work {
        Work::Plan(plan) => plan,
        Work::Blocking { label, work } => {
            run_blocking_job(&run, label, work);
            return;
        }
    };
    let storage: Arc<dyn Storage> = match job_storage {
        Some(storage) => storage,
        None => Arc::clone(&shared.storage),
    };
    if matches!(plan.kind, PlanKind::RestoreTrash | PlanKind::EmptyTrash) {
        run_trash_job(&run, &plan, &*storage);
        return;
    }
    if run.is_cancelled() {
        run.set_state(TaskState::Cancelled);
        return;
    }
    if let Some(op) = batch_plan_op(&plan)
        && run_batch(&run, &plan, &*storage, op)
    {
        return;
    }
    run_plan_items(&run, &plan, &*storage);
}

/// The batch operation of one plan when every item keeps both paths (N-15).
///
/// Only a plan with no conflict answer and no replace runs as one batch. A
/// replace needs its backup step (R-141, AG-14).
fn batch_plan_op(plan: &Plan) -> Option<BatchOp> {
    let op = batch_op(plan.kind)?;
    let keep_both = !plan.items.is_empty()
        && plan
            .items
            .iter()
            .all(|item| item.policy == ConflictPolicy::KeepBoth);
    keep_both.then_some(op)
}

/// Run one whole path plan through the batch seam when the storage supports it.
///
/// `false` means that the storage holds no batch call, so the plan falls back
/// to one call per item (N-15).
fn run_batch(run: &TaskRun, plan: &Plan, storage: &dyn Storage, op: BatchOp) -> bool {
    let items: Vec<BatchItem> = plan
        .items
        .iter()
        .map(|item| BatchItem {
            from: item.from.clone(),
            to: match op {
                BatchOp::Trash => None,
                BatchOp::Copy | BatchOp::Move => Some(item.to.clone()),
            },
        })
        .collect();
    let sink = run.progress(0);
    match storage.run_batch(op, &items, sink) {
        Ok(count) => {
            run.update(|view| {
                view.done = count;
                view.total = Some(count);
                view.state = TaskState::Done;
            });
            true
        }
        Err(error) if error.kind == ErrorKind::NotSupported => false,
        Err(error) => {
            if error.kind == ErrorKind::Denied {
                run.shared.set_failed_items(run.id, plan.items.clone());
            }
            run.fail(error.message);
            true
        }
    }
}

/// Run every item of one plan through the storage seam.
///
/// A cancelled item or a failed item records the items that completed, so the
/// journal keeps a partial record (R-128, R-142).
fn run_plan_items(run: &TaskRun, plan: &Plan, storage: &dyn Storage) {
    let total = total_of(storage, plan);
    run.update(|view| view.total = Some(total));
    if let Some(target) = shared_compress_target(plan) {
        run_compress_plan(run, plan, storage, &target);
        return;
    }
    let mut completed = Vec::new();
    // The backup directory of the plan, made on the first replaced target
    // (R-141).
    let mut backup_dir: Option<Location> = None;
    for (index, item) in plan.items.iter().enumerate() {
        if run.is_cancelled() {
            run.stop_partial(plan, completed, TaskState::Cancelled);
            return;
        }
        let base = run.shared.done_of(run.id);
        let step = ItemStep {
            storage,
            kind: plan.kind,
            item,
            sink: run.progress(base),
        };
        let outcome = match run_item_step(run, &step, &mut backup_dir) {
            Ok(outcome) => outcome,
            Err(_payload) => {
                run.stop_partial(plan, completed, TaskState::Failed(WORKER_PANIC.to_string()));
                return;
            }
        };
        match outcome {
            Ok(backup) => {
                completed.extend(run.journal_item(&step, backup.as_ref()));
            }
            Err(error) if error.kind == ErrorKind::Cancelled => {
                run.stop_partial(plan, completed, TaskState::Cancelled);
                return;
            }
            Err(error) => {
                if error.kind == ErrorKind::Denied {
                    run.shared
                        .set_failed_items(run.id, plan.items[index..].to_vec());
                }
                run.stop_partial(plan, completed, TaskState::Failed(error.message));
                return;
            }
        }
    }
    run.record_done(plan, completed);
    run.set_state(TaskState::Done);
}

/// The one archive target that every item of a compress plan writes.
///
/// `None` means that the plan is no compress plan, is empty, or holds
/// distinct targets. Such a plan keeps one call for each item.
fn shared_compress_target(plan: &Plan) -> Option<Location> {
    if plan.kind != PlanKind::Compress {
        return None;
    }
    let first = plan.items.first()?;
    if !plan.items.iter().all(|item| item.to == first.to) {
        return None;
    }
    Some(first.to.clone())
}

/// Compress every source of one plan into its shared archive in one call.
///
/// The task records one journal item for each source. A cancel before the
/// call, an error, or a panic stops the task with no completed item
/// (R-128, R-195).
fn run_compress_plan(run: &TaskRun, plan: &Plan, storage: &dyn Storage, target: &Location) {
    if run.is_cancelled() {
        run.stop_partial(plan, Vec::new(), TaskState::Cancelled);
        return;
    }
    if let Some(error) = plan.items.iter().find_map(ask_conflict) {
        run.stop_partial(plan, Vec::new(), TaskState::Failed(error.message));
        return;
    }
    let sources: Vec<Location> = plan.items.iter().map(|item| item.from.clone()).collect();
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        bower_fs::archive::compress_with(target, &sources, run.progress(0), run.token)
    }));
    let count = match outcome {
        Ok(Ok(count)) => count,
        Ok(Err(error)) if error.kind == ErrorKind::Cancelled => {
            run.stop_partial(plan, Vec::new(), TaskState::Cancelled);
            return;
        }
        Ok(Err(error)) => {
            if error.kind == ErrorKind::Denied {
                run.shared.set_failed_items(run.id, plan.items.clone());
            }
            run.stop_partial(plan, Vec::new(), TaskState::Failed(error.message));
            return;
        }
        Err(_payload) => {
            run.stop_partial(
                plan,
                Vec::new(),
                TaskState::Failed(WORKER_PANIC.to_string()),
            );
            return;
        }
    };
    report_archive(run.progress(0), count);
    record_compress_done(run, plan, storage);
}

/// Record each source of one finished compress plan and mark it done.
fn record_compress_done(run: &TaskRun, plan: &Plan, storage: &dyn Storage) {
    let sink = run.progress(0);
    let completed: Vec<JournalItem> = plan
        .items
        .iter()
        .filter_map(|item| {
            let step = ItemStep {
                storage,
                kind: plan.kind,
                item,
                sink: sink.clone(),
            };
            run.journal_item(&step, None)
        })
        .collect();
    run.record_done(plan, completed);
    run.set_state(TaskState::Done);
}

/// Run one item step inside `catch_unwind`.
fn run_item_step(
    run: &TaskRun,
    step: &ItemStep,
    backup_dir: &mut Option<Location>,
) -> std::thread::Result<Result<Option<Location>>> {
    if let Some(error) = ask_conflict(step.item) {
        return Ok(Err(error));
    }
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let backup = if run.record {
            backup_of_item(run, step, backup_dir)?
        } else {
            None
        };
        run_item(run, step, step.sink.clone())?;
        Ok(backup)
    }))
}

/// Run one blocking call and push its text as a notice (N-16).
///
/// A done call sets the task to `Done` and pushes an info notice. A failed
/// call sets the task to `Failed` and pushes an error notice. A panic fails
/// the task and leaves the worker alive.
fn run_blocking_job(
    run: &TaskRun,
    label: &'static str,
    work: Box<dyn FnOnce() -> bower_shared::Result<String> + Send>,
) {
    if run.is_cancelled() {
        run.set_state(TaskState::Cancelled);
        return;
    }
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work));
    finish_blocking(run, label, outcome);
}

/// Apply the result of one blocking call and push its notice (N-16).
fn finish_blocking(
    run: &TaskRun,
    label: &'static str,
    outcome: std::thread::Result<bower_shared::Result<String>>,
) {
    match outcome {
        Ok(Ok(text)) => {
            run.set_state(TaskState::Done);
            if !text.is_empty() {
                run.shared.push_notice(NoticeKind::Info, text);
            }
        }
        Ok(Err(error)) => run.fail_with_notice(error.message),
        Err(_payload) => run.fail_with_notice(format!("{label}: {WORKER_PANIC}")),
    }
}

/// Run one trash restore or empty plan in one storage call (R-115).
///
/// The call names every mark in one `restore_trash` call, so a bad mark
/// keeps the whole set in the trash. A completed call pushes one notice with
/// the count. A failed call pushes one error notice. Neither call appends a
/// journal record (R-130, NG-16).
fn run_trash_job(run: &TaskRun, plan: &Plan, storage: &dyn Storage) {
    if run.is_cancelled() {
        run.set_state(TaskState::Cancelled);
        return;
    }
    let result = match plan.kind {
        PlanKind::RestoreTrash => {
            let marks: Vec<Location> = plan.items.iter().map(|item| item.from.clone()).collect();
            storage.restore_trash(&marks)
        }
        PlanKind::EmptyTrash => storage.empty_trash(),
        _ => return,
    };
    finish_trash(run, plan.kind, result);
}

/// Apply the result of one trash call and push its notice (R-115).
fn finish_trash(run: &TaskRun, kind: PlanKind, result: Result<usize>) {
    match result {
        Ok(count) => {
            let done = count as u64;
            run.update(|view| {
                view.done = done;
                view.total = Some(done);
                view.state = TaskState::Done;
            });
            let text = match kind {
                PlanKind::RestoreTrash => format!("restored {count} trash items"),
                _ => format!("removed {count} trash items"),
            };
            run.shared.push_notice(NoticeKind::Info, text);
        }
        Err(error) => run.fail_with_notice(error.message),
    }
}

/// The backup of one replaced target (R-141).
///
/// The plan makes its backup directory on the first target that the plan
/// replaces, so a plan with no replaced target leaves no directory. A failed
/// backup gives the error, so the item stops before the write.
fn backup_of_item(
    run: &TaskRun,
    step: &ItemStep,
    backup_dir: &mut Option<Location>,
) -> Result<Option<Location>> {
    if !needs_backup(step.kind, step.item) || step.storage.stat(&step.item.to).is_err() {
        return Ok(None);
    }
    if backup_dir.is_none() {
        let Some(dir) = run.shared.backup_dir()? else {
            return Ok(None);
        };
        *backup_dir = Some(dir);
    }
    let Some(dir) = backup_dir.as_ref() else {
        return Ok(None);
    };
    plan::backup_target(step.storage, step.kind, step.item, dir)
}

/// True when one plan item replaces an existing target (R-141).
///
/// An item with an SSH path keeps no undo backup (D-11).
fn needs_backup(kind: PlanKind, item: &PlanItem) -> bool {
    matches!(kind, PlanKind::Copy | PlanKind::Move)
        && item.policy == ConflictPolicy::Replace
        && item.from != item.to
        && !item.touches_ssh()
}

/// One journal item of a plan item that completed (R-128, R-141, R-142).
///
/// The record keeps the scheme and the container of each path (D-117). A
/// remote path gives no journal item, because the journal holds no alias. The
/// size and the mtime belong to the path that the undo checks (D-99).
fn journal_item(step: &ItemStep, backup: Option<&Location>) -> Option<JournalItem> {
    if step.item.touches_ssh()
        || matches!(
            step.kind,
            PlanKind::Checksum
                | PlanKind::FolderSize
                | PlanKind::RestoreTrash
                | PlanKind::EmptyTrash
        )
    {
        return None;
    }
    let from = wire_of(&step.item.from)?;
    let (to, checked) = match step.kind {
        PlanKind::Trash | PlanKind::Delete => (None, None),
        _ => (Some(wire_of(&step.item.to)?), Some(&step.item.to)),
    };
    let (size, mtime_ns) = checked
        .and_then(|at| step.storage.stat(at).ok())
        .map(|entry| (entry.size, mtime_ns(&entry)))
        .unwrap_or((0, 0));
    Some(JournalItem {
        from,
        to,
        backup: backup.and_then(wire_of),
        size,
        mtime_ns,
        inode: 0,
        old: None,
        new: None,
    })
}

/// The journal form of one location (D-117).
pub(crate) fn wire_of(at: &Location) -> Option<WireLocation> {
    let (scheme, container) = match &at.scheme {
        Scheme::Local => (SchemeTag::Local, None),
        Scheme::Archive { container } => (
            SchemeTag::Archive,
            Some(container.as_os_str().as_bytes().to_vec()),
        ),
        Scheme::Ssh { .. } => return None,
    };
    Some(WireLocation {
        scheme,
        container,
        path: at.path.as_os_str().as_bytes().to_vec(),
    })
}

/// The journal kind of one plan, or `None` when the plan records nothing.
///
/// A delete plan comes from an undo step only, so it records no new operation
/// (R-128).
fn journal_kind(kind: PlanKind) -> Option<JournalKind> {
    match kind {
        PlanKind::Copy => Some(JournalKind::Copy),
        PlanKind::Move => Some(JournalKind::Move),
        PlanKind::Trash => Some(JournalKind::Trash),
        PlanKind::Extract => Some(JournalKind::Extract),
        PlanKind::Compress => Some(JournalKind::Compress),
        PlanKind::Delete
        | PlanKind::Checksum
        | PlanKind::FolderSize
        | PlanKind::RestoreTrash
        | PlanKind::EmptyTrash => None,
    }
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

/// The batch operation of one plan kind (N-15).
fn batch_op(kind: PlanKind) -> Option<BatchOp> {
    match kind {
        PlanKind::Copy => Some(BatchOp::Copy),
        PlanKind::Move => Some(BatchOp::Move),
        PlanKind::Trash => Some(BatchOp::Trash),
        _ => None,
    }
}

/// The error of an item that still holds the unresolved `Ask` policy (R-4).
fn ask_conflict(item: &PlanItem) -> Option<BowerError> {
    (item.policy == ConflictPolicy::Ask).then(|| {
        BowerError::at(
            ErrorKind::Conflict,
            "the item holds an unresolved conflict policy",
            item.to.clone(),
        )
    })
}

/// Run one item through the storage seam.
fn run_item(run: &TaskRun, step: &ItemStep, sink: Progress) -> Result<()> {
    match step.kind {
        PlanKind::Copy => step
            .storage
            .copy(&step.item.from, &step.item.to, sink, run.token),
        PlanKind::Move => move_item(step.storage, step.item, sink, run.token),
        PlanKind::Trash => step.storage.trash(&step.item.from),
        PlanKind::Delete => step.storage.remove(&step.item.from),
        PlanKind::Extract => {
            let count = bower_fs::archive::extract_with(
                &step.item.from,
                &step.item.to,
                bower_fs::archive::ARCHIVE_EXTRACT_MAX_BYTES,
                sink.clone(),
                run.token,
            )?;
            report_archive(sink, count);
            Ok(())
        }
        PlanKind::Compress => {
            let count = bower_fs::archive::compress_with(
                &step.item.to,
                std::slice::from_ref(&step.item.from),
                sink.clone(),
                run.token,
            )?;
            report_archive(sink, count);
            Ok(())
        }
        PlanKind::Checksum => {
            let digest = sha256_stream(step.storage, &step.item.from, |done| {
                sink.send(ProgressMsg::Bytes(done));
            })?;
            run.shared.set_checksum(&step.item.from, digest);
            Ok(())
        }
        PlanKind::FolderSize => {
            let size = folder_size(step.storage, &step.item.from)?;
            run.shared.set_folder_size(&step.item.from, size);
            Ok(())
        }
        PlanKind::RestoreTrash | PlanKind::EmptyTrash => Err(BowerError::new(
            ErrorKind::NotSupported,
            "the trash call runs one time for the whole plan",
        )),
    }
}

/// Report the entry count of one archive step and its end.
fn report_archive(sink: Progress, count: usize) {
    sink.send(ProgressMsg::Bytes(count as u64));
    sink.send(ProgressMsg::Done);
}

/// Move one item, and copy it across a device boundary.
///
/// Only a rename that fails with `ErrorKind::CrossDevice` reports a pair of
/// devices (R-3). The fallback copies the bytes in chunks and then removes
/// the source.
fn move_item(
    storage: &dyn Storage,
    item: &PlanItem,
    sink: Progress,
    cancel: &CancelToken,
) -> Result<()> {
    match storage.rename(&item.from, &item.to) {
        Ok(()) => Ok(()),
        Err(error) if error.kind == ErrorKind::CrossDevice => {
            storage.copy(&item.from, &item.to, sink, cancel)?;
            storage.remove(&item.from)
        }
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;
    use std::ops::Range;
    use std::os::unix::ffi::OsStringExt;
    use std::path::{Path, PathBuf};
    use std::time::Duration;

    use bower_fs::{BoxReader, Local, Mount, Progress, Storage, WatchSink, WatcherHandle};
    use bower_shared::{Entry, Listing, Location, Result, Scheme, SshSession};

    use super::*;
    use crate::plan::{ConflictPolicy, backup_target};

    /// The timeout of one test wait.
    const TIMEOUT: Duration = Duration::from_secs(30);

    /// The size of the large test file.
    const MIB: u64 = 1024 * 1024;

    /// Forward the common `Storage` methods of a test wrapper to its field.
    macro_rules! delegate_storage {
        ($inner:ident) => {
            fn read_dir(&self, at: &Location) -> Result<Listing> {
                self.$inner.read_dir(at)
            }

            fn stat(&self, at: &Location) -> Result<Entry> {
                self.$inner.stat(at)
            }

            fn read_prefix(&self, at: &Location, max: u64) -> Result<Vec<u8>> {
                self.$inner.read_prefix(at, max)
            }

            fn read(&self, at: &Location, range: Range<u64>) -> Result<BoxReader> {
                self.$inner.read(at, range)
            }

            fn write(&self, at: &Location, data: &[u8]) -> Result<()> {
                self.$inner.write(at, data)
            }

            fn create_dir(&self, at: &Location) -> Result<()> {
                self.$inner.create_dir(at)
            }

            fn create_file(&self, at: &Location) -> Result<()> {
                self.$inner.create_file(at)
            }

            fn remove(&self, at: &Location) -> Result<()> {
                self.$inner.remove(at)
            }

            fn trash(&self, at: &Location) -> Result<()> {
                self.$inner.trash(at)
            }

            fn symlink(&self, target: &Location, at: &Location) -> Result<()> {
                self.$inner.symlink(target, at)
            }

            fn hard_link(&self, from: &Location, to: &Location) -> Result<()> {
                self.$inner.hard_link(from, to)
            }

            fn free_space(&self, at: &Location) -> Result<Option<u64>> {
                self.$inner.free_space(at)
            }

            fn mounts(&self) -> Result<Vec<Mount>> {
                self.$inner.mounts()
            }

            fn watch(&self, at: &Location, sink: WatchSink) -> Result<WatcherHandle> {
                self.$inner.watch(at, sink)
            }
        };
    }

    /// Forward the `rename` method of a test wrapper to its field.
    macro_rules! delegate_rename {
        ($inner:ident) => {
            fn rename(&self, from: &Location, to: &Location) -> Result<()> {
                self.$inner.rename(from, to)
            }
        };
    }

    /// Forward the `copy` method of a test wrapper to its field.
    #[rustfmt::skip]
    macro_rules! delegate_copy {
        ($inner:ident) => {
            fn copy(&self, from: &Location, to: &Location, watch: Progress, cancel: &CancelToken) -> Result<()> {
                self.$inner.copy(from, to, watch, cancel)
            }
        };
    }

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

    #[test]
    fn an_extract_plan_writes_the_archive_entries() {
        let dir = tempfile::tempdir().expect("the test directory");
        let storage = local_storage();
        let engine = TaskEngine::new(1, Arc::clone(&storage));
        let archive = Location::new_local(dir.path().join("one.zip"));
        let mut sources = Vec::new();
        for (name, bytes) in [("one.txt", b"alpha".as_slice()), ("two.txt", b"beta")] {
            let path = dir.path().join(name);
            storage
                .write(&Location::new_local(&path), bytes)
                .expect("write the fixture file");
            sources.push(Location::new_local(path));
        }
        bower_fs::archive::compress(&archive, &sources).expect("make the zip fixture");
        let target = Location::new_local(dir.path().join("out"));
        let id = engine.submit(
            one_item(PlanKind::Extract, archive, target.clone()),
            Priority::User,
        );
        let view = engine.wait(id, TIMEOUT).expect("the task ends");
        assert_eq!(view.state, TaskState::Done);
        assert_eq!(view.done, 2, "the task reports the entry count");
        assert_eq!(
            storage
                .read_prefix(&target.join("one.txt"), 64)
                .expect("the first entry"),
            b"alpha"
        );
        assert_eq!(
            storage
                .read_prefix(&target.join("two.txt"), 64)
                .expect("the second entry"),
            b"beta"
        );
    }

    #[test]
    fn a_damaged_archive_extract_fails_with_the_parse_message() {
        let dir = tempfile::tempdir().expect("the test directory");
        let storage = local_storage();
        let archive = Location::new_local(dir.path().join("bad.zip"));
        storage
            .write(&archive, b"not a zip")
            .expect("write the damaged archive");
        let expected = bower_fs::archive::list(&archive).expect_err("the list call fails");
        assert_eq!(expected.kind, ErrorKind::Parse);
        let target = Location::new_local(dir.path().join("out"));
        let engine = TaskEngine::new(1, Arc::clone(&storage));
        let id = engine.submit(one_item(PlanKind::Extract, archive, target), Priority::User);
        let view = engine.wait(id, TIMEOUT).expect("the task ends");
        match view.state {
            TaskState::Failed(message) => assert_eq!(message, expected.message),
            other => panic!("the task reached {other:?}"),
        }
    }

    #[test]
    fn a_multi_source_compress_plan_writes_one_archive_with_every_entry() {
        let dir = tempfile::tempdir().expect("the test directory");
        let home = tempfile::tempdir().expect("the state home");
        let storage = local_storage();
        let engine = engine_with_journal(&storage, home.path());
        let first = Location::new_local(dir.path().join("one.txt"));
        let second = Location::new_local(dir.path().join("two.txt"));
        storage
            .write(&first, b"alpha")
            .expect("write the first source");
        storage
            .write(&second, b"beta")
            .expect("write the second source");
        let archive = Location::new_local(dir.path().join("bundle.zip"));
        let plan = Plan {
            kind: PlanKind::Compress,
            items: vec![
                PlanItem {
                    from: first.clone(),
                    to: archive.clone(),
                    policy: ConflictPolicy::Replace,
                },
                PlanItem {
                    from: second.clone(),
                    to: archive.clone(),
                    policy: ConflictPolicy::Replace,
                },
            ],
            total_bytes: None,
        };
        let id = engine.submit(plan, Priority::User);
        let view = engine.wait(id, TIMEOUT).expect("the compress task ends");
        assert_eq!(view.state, TaskState::Done);
        assert_eq!(view.done, 2, "the task reports the entry count");
        assert_eq!(view.total, Some(9), "the task reports the source bytes");
        assert_eq!(
            bower_fs::archive::list(&archive).expect("the archive lists"),
            vec!["one.txt".to_string(), "two.txt".to_string()]
        );
        let out = Location::new_local(dir.path().join("out"));
        bower_fs::archive::extract(&archive, &out).expect("the archive extracts");
        assert_eq!(
            storage.read_prefix(&out.join("one.txt"), 64).expect("one"),
            b"alpha"
        );
        assert_eq!(
            storage.read_prefix(&out.join("two.txt"), 64).expect("two"),
            b"beta"
        );
        let records = engine.journal_records().expect("the journal records");
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].kind, JournalKind::Compress);
        assert_eq!(records[0].items.len(), 2);
        assert_eq!(records[0].items[0].from, wire_of(&first).expect("local"));
        assert_eq!(records[0].items[1].from, wire_of(&second).expect("local"));
        for item in &records[0].items {
            assert_eq!(item.to, wire_of(&archive), "every entry names the archive");
        }
    }

    #[test]
    fn a_compress_plan_with_distinct_targets_keeps_one_call_for_each_item() {
        let dir = tempfile::tempdir().expect("the test directory");
        let storage = local_storage();
        let engine = TaskEngine::new(1, Arc::clone(&storage));
        let first = Location::new_local(dir.path().join("one.txt"));
        let second = Location::new_local(dir.path().join("two.txt"));
        storage
            .write(&first, b"alpha")
            .expect("write the first source");
        storage
            .write(&second, b"beta")
            .expect("write the second source");
        let first_archive = Location::new_local(dir.path().join("one.zip"));
        let second_archive = Location::new_local(dir.path().join("two.zip"));
        let plan = Plan {
            kind: PlanKind::Compress,
            items: vec![
                PlanItem {
                    from: first,
                    to: first_archive.clone(),
                    policy: ConflictPolicy::Replace,
                },
                PlanItem {
                    from: second,
                    to: second_archive.clone(),
                    policy: ConflictPolicy::Replace,
                },
            ],
            total_bytes: None,
        };
        let id = engine.submit(plan, Priority::User);
        let view = engine.wait(id, TIMEOUT).expect("the compress task ends");
        assert_eq!(view.state, TaskState::Done);
        assert_eq!(
            bower_fs::archive::list(&first_archive).expect("the first archive lists"),
            vec!["one.txt".to_string()]
        );
        assert_eq!(
            bower_fs::archive::list(&second_archive).expect("the second archive lists"),
            vec!["two.txt".to_string()]
        );
    }

    #[test]
    fn a_denied_compress_plan_keeps_every_item_for_a_retry() {
        let dir = tempfile::tempdir().expect("the test directory");
        let storage = local_storage();
        let engine = TaskEngine::new(1, Arc::clone(&storage));
        let archive = Location::new_local(dir.path().join("out.zip"));
        let plan = Plan {
            kind: PlanKind::Compress,
            items: vec![PlanItem {
                from: Location::new_local("/"),
                to: archive.clone(),
                policy: ConflictPolicy::Replace,
            }],
            total_bytes: None,
        };
        let id = engine.submit(plan.clone(), Priority::User);
        let view = engine.wait(id, TIMEOUT).expect("the compress task ends");
        assert!(matches!(view.state, TaskState::Failed(_)));
        let kept = engine.failed_items(id).expect("the failed items");
        assert_eq!(kept, plan.items);
        assert!(storage.stat(&archive).is_err());
    }

    #[test]
    fn a_cancelled_multi_source_compress_plan_creates_no_archive() {
        let dir = tempfile::tempdir().expect("the test directory");
        let storage = local_storage();
        let first = Location::new_local(dir.path().join("one.txt"));
        let second = Location::new_local(dir.path().join("two.txt"));
        storage
            .write(&first, b"alpha")
            .expect("write the first source");
        storage
            .write(&second, b"beta")
            .expect("write the second source");
        let archive = Location::new_local(dir.path().join("bundle.zip"));
        let engine = TaskEngine::new(1, Arc::clone(&storage));
        let entered = Arc::new((Mutex::new(false), Condvar::new()));
        let release = Arc::new((Mutex::new(false), Condvar::new()));
        let worker_entered = Arc::clone(&entered);
        let worker_release = Arc::clone(&release);
        let blocker = engine.submit_blocking(
            "block",
            Priority::User,
            Box::new(move || {
                *lock(&worker_entered.0) = true;
                worker_entered.1.notify_all();
                let mut done = lock(&worker_release.0);
                while !*done {
                    done = worker_release
                        .1
                        .wait(done)
                        .unwrap_or_else(|error| error.into_inner());
                }
                Ok(String::new())
            }),
        );
        {
            let mut started = lock(&entered.0);
            while !*started {
                started = entered
                    .1
                    .wait(started)
                    .unwrap_or_else(|error| error.into_inner());
            }
        }
        let plan = Plan {
            kind: PlanKind::Compress,
            items: vec![
                PlanItem {
                    from: first,
                    to: archive.clone(),
                    policy: ConflictPolicy::Replace,
                },
                PlanItem {
                    from: second,
                    to: archive.clone(),
                    policy: ConflictPolicy::Replace,
                },
            ],
            total_bytes: None,
        };
        let id = engine.submit(plan, Priority::User);
        engine.cancel(id);
        *lock(&release.0) = true;
        release.1.notify_all();
        let view = engine.wait(id, TIMEOUT).expect("the compress task ends");
        assert_eq!(view.state, TaskState::Cancelled);
        assert!(storage.stat(&archive).is_err());
        let blocker_view = engine.wait(blocker, TIMEOUT).expect("the blocker ends");
        assert_eq!(blocker_view.state, TaskState::Done);
    }

    /// One storage over `Local` whose `rename` answers a chosen error kind.
    struct FaultyRenameStorage {
        inner: Local,
        error: ErrorKind,
    }

    impl FaultyRenameStorage {
        fn new(error: ErrorKind) -> Self {
            Self {
                inner: Local::new(),
                error,
            }
        }
    }

    impl Storage for FaultyRenameStorage {
        delegate_storage!(inner);
        delegate_copy!(inner);

        fn rename(&self, _from: &Location, _to: &Location) -> Result<()> {
            Err(BowerError::new(self.error, "the test rename fails"))
        }
    }

    /// One source and target pair over a storage whose rename fails.
    fn faulty_pair(
        error: ErrorKind,
        data: &[u8],
    ) -> (tempfile::TempDir, FaultyRenameStorage, PlanItem) {
        let dir = tempfile::tempdir().expect("the test directory");
        let storage = FaultyRenameStorage::new(error);
        let from = Location::new_local(dir.path().join("source.bin"));
        let to = Location::new_local(dir.path().join("target.bin"));
        storage.write(&from, data).expect("write the source");
        let item = PlanItem {
            from,
            to,
            policy: ConflictPolicy::Replace,
        };
        (dir, storage, item)
    }

    #[test]
    fn a_cross_device_backup_copies_and_removes_the_target() {
        let dir = tempfile::tempdir().expect("the test directory");
        let storage = FaultyRenameStorage::new(ErrorKind::CrossDevice);
        let from = Location::new_local(dir.path().join("source.bin"));
        let to = Location::new_local(dir.path().join("target.bin"));
        let backup_dir = Location::new_local(dir.path().join("backup"));
        storage.write(&from, b"source").expect("write the source");
        storage.write(&to, b"target").expect("write the target");
        storage
            .create_dir(&backup_dir)
            .expect("make the backup directory");
        let item = PlanItem {
            from,
            to: to.clone(),
            policy: ConflictPolicy::Replace,
        };

        let backup = backup_target(&storage, PlanKind::Copy, &item, &backup_dir)
            .expect("the backup")
            .expect("one backup path");
        assert_eq!(backup, backup_dir.join("target.bin"));
        assert_eq!(
            storage.read_prefix(&backup, 64).expect("the backup bytes"),
            b"target"
        );
        assert!(storage.stat(&to).is_err(), "the target left the way");
    }

    #[test]
    fn a_move_rejects_a_generic_io_error_without_deleting_the_source() {
        let (_dir, storage, item) = faulty_pair(ErrorKind::Io, b"moved");

        let error = move_item(&storage, &item, Progress::none(), &CancelToken::new())
            .expect_err("a generic io error stops the move");
        assert_eq!(error.kind, ErrorKind::Io);
        assert_eq!(
            storage
                .read_prefix(&item.from, 64)
                .expect("the source stays"),
            b"moved"
        );
        assert!(storage.stat(&item.to).is_err(), "the target did not appear");
    }

    #[test]
    fn a_cross_device_move_copies_and_removes_the_source() {
        let (_dir, storage, item) = faulty_pair(ErrorKind::CrossDevice, b"moved");

        move_item(&storage, &item, Progress::none(), &CancelToken::new())
            .expect("the cross-device fallback moves the file");
        assert!(storage.stat(&item.from).is_err(), "the source left the way");
        assert_eq!(
            storage.read_prefix(&item.to, 64).expect("the target bytes"),
            b"moved"
        );
    }

    #[test]
    fn a_task_rejects_an_unresolved_ask_policy_without_overwriting_the_target() {
        let dir = tempfile::tempdir().expect("the test directory");
        let storage = local_storage();
        let from = Location::new_local(dir.path().join("source.bin"));
        let to = Location::new_local(dir.path().join("target.bin"));
        storage.write(&from, b"new").expect("write the source");
        storage.write(&to, b"old").expect("write the target");
        let plan = Plan {
            kind: PlanKind::Copy,
            items: vec![PlanItem {
                from: from.clone(),
                to: to.clone(),
                policy: ConflictPolicy::Ask,
            }],
            total_bytes: None,
        };
        let engine = TaskEngine::new(1, Arc::clone(&storage));

        let id = engine.submit(plan, Priority::User);
        let view = engine.wait(id, TIMEOUT).expect("the task ends");
        assert!(matches!(view.state, TaskState::Failed(_)));
        assert_eq!(
            storage.read_prefix(&to, 64).expect("the target bytes"),
            b"old"
        );
        assert_eq!(
            storage.read_prefix(&from, 64).expect("the source bytes"),
            b"new"
        );
    }

    /// One engine with the undo journal of a temp state home (R-128).
    fn engine_with_journal(storage: &Arc<dyn Storage>, home: &Path) -> TaskEngine {
        let journal = Journal::load(Some(home.to_path_buf())).expect("the journal");
        TaskEngine::new(1, Arc::clone(storage)).attach_journal(journal)
    }

    /// One storage over `Local` that can deny one copy source and logs copies
    /// (R-102).
    struct RetryStorage {
        inner: Local,
        deny: Option<&'static str>,
        copies: Mutex<Vec<String>>,
        copy_calls: Mutex<usize>,
        batches: Mutex<Vec<(BatchOp, usize)>>,
        support_batch: bool,
    }

    impl RetryStorage {
        fn new(deny: Option<&'static str>) -> Self {
            Self {
                inner: Local::new(),
                deny,
                copies: Mutex::new(Vec::new()),
                copy_calls: Mutex::new(0),
                batches: Mutex::new(Vec::new()),
                support_batch: false,
            }
        }

        fn with_batch(mut self) -> Self {
            self.support_batch = true;
            self
        }

        fn copied(&self) -> Vec<String> {
            lock(&self.copies).clone()
        }

        fn copy_calls(&self) -> usize {
            *lock(&self.copy_calls)
        }

        fn batches(&self) -> Vec<(BatchOp, usize)> {
            lock(&self.batches).clone()
        }
    }

    impl Storage for RetryStorage {
        delegate_storage!(inner);
        delegate_rename!(inner);

        fn copy(
            &self,
            from: &Location,
            to: &Location,
            watch: Progress,
            cancel: &CancelToken,
        ) -> Result<()> {
            let name = from
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            if self.deny == Some(name.as_str()) {
                return Err(BowerError::new(ErrorKind::Denied, "the item is denied"));
            }
            *lock(&self.copy_calls) += 1;
            lock(&self.copies).push(name);
            self.inner.copy(from, to, watch, cancel)
        }

        fn run_batch(&self, op: BatchOp, items: &[BatchItem], _watch: Progress) -> Result<u64> {
            lock(&self.batches).push((op, items.len()));
            if !self.support_batch {
                return Err(BowerError::new(
                    ErrorKind::NotSupported,
                    "the storage holds no batch call",
                ));
            }
            for item in items {
                match op {
                    BatchOp::Copy => {
                        let to = item.to.as_ref().ok_or_else(|| {
                            BowerError::new(ErrorKind::Parse, "the batch copy needs a target")
                        })?;
                        self.inner
                            .copy(&item.from, to, Progress::none(), &CancelToken::new())?;
                    }
                    BatchOp::Move => {
                        let to = item.to.as_ref().ok_or_else(|| {
                            BowerError::new(ErrorKind::Parse, "the batch move needs a target")
                        })?;
                        self.inner.rename(&item.from, to)?;
                    }
                    BatchOp::Trash => self.inner.trash(&item.from)?,
                }
            }
            Ok(items.len() as u64)
        }
    }

    /// One target location of the four-item retry plan.
    fn retry_target(dir: &Path, index: usize) -> Location {
        Location::new_local(dir.join(format!("target-{index}.bin")))
    }

    /// One engine with a journal, a four-item copy plan, and a storage that
    /// denies `source-2.bin` (R-102).
    fn retry_fixture() -> (
        tempfile::TempDir,
        tempfile::TempDir,
        Arc<RetryStorage>,
        TaskEngine,
        TaskId,
    ) {
        let dir = tempfile::tempdir().expect("the test directory");
        let home = tempfile::tempdir().expect("the state home");
        let storage = Arc::new(RetryStorage::new(Some("source-2.bin")));
        let storage_dyn: Arc<dyn Storage> = storage.clone();
        let engine = engine_with_journal(&storage_dyn, home.path());
        let id = engine.submit(many_items(dir.path(), 4), Priority::User);
        let view = engine.wait(id, TIMEOUT).expect("the denied task ends");
        assert!(
            matches!(view.state, TaskState::Failed(_)),
            "the task reached {:?}",
            view.state
        );
        (dir, home, storage, engine, id)
    }

    #[test]
    fn retry_a_denied_item_stops_the_plan_and_keeps_the_remaining_items() {
        let (dir, _home, storage, engine, id) = retry_fixture();
        assert_eq!(storage.copied(), vec!["source-0.bin", "source-1.bin"]);
        assert!(
            storage.stat(&retry_target(dir.path(), 0)).is_ok(),
            "the first item ran"
        );
        assert!(
            storage.stat(&retry_target(dir.path(), 1)).is_ok(),
            "the second item ran"
        );
        assert!(
            storage.stat(&retry_target(dir.path(), 2)).is_err(),
            "the denied item did not run"
        );
        assert!(
            storage.stat(&retry_target(dir.path(), 3)).is_err(),
            "the plan stopped before the last item"
        );

        let kept = engine.failed_items(id).expect("the kept items");
        assert_eq!(kept.len(), 2);
        assert_eq!(
            kept[0].from,
            Location::new_local(dir.path().join("source-2.bin"))
        );
        assert_eq!(
            kept[1].from,
            Location::new_local(dir.path().join("source-3.bin"))
        );

        let records = engine.journal_records().expect("the journal records");
        assert_eq!(records.len(), 1);
        assert!(records[0].partial, "the record is partial");
        assert!(!records[0].elevated, "the first run is not elevated");
        assert_eq!(records[0].items.len(), 2);
    }

    #[test]
    fn retry_runs_only_the_kept_items_through_the_given_storage() {
        let (dir, _home, storage, engine, id) = retry_fixture();
        let elevated = Arc::new(RetryStorage::new(None));
        let elevated_dyn: Arc<dyn Storage> = elevated.clone();

        let retry_id = engine
            .retry_failed(id, &elevated_dyn)
            .expect("the retry task");
        let view = engine.wait(retry_id, TIMEOUT).expect("the retry task ends");
        assert_eq!(view.state, TaskState::Done);
        assert_eq!(view.kind, PlanKind::Copy);
        assert_eq!(elevated.copied(), vec!["source-2.bin", "source-3.bin"]);
        assert_eq!(storage.copied(), vec!["source-0.bin", "source-1.bin"]);
        for index in 0..4 {
            assert!(
                elevated.stat(&retry_target(dir.path(), index)).is_ok(),
                "target {index} exists"
            );
        }
        assert!(
            engine.failed_items(id).is_none(),
            "the retry consumed the kept items"
        );
        let conflict = engine
            .retry_failed(id, &elevated_dyn)
            .expect_err("a second retry is rejected");
        assert_eq!(conflict.kind, ErrorKind::Conflict);
        let missing = engine
            .retry_failed(9_999, &elevated_dyn)
            .expect_err("an unknown task is rejected");
        assert_eq!(missing.kind, ErrorKind::NotFound);

        let records = engine.journal_records().expect("the journal records");
        assert_eq!(records.len(), 2);
        assert!(records[0].partial, "the first record is partial");
        assert_eq!(records[0].items.len(), 2);
        assert!(!records[1].partial, "the retry record is full");
        assert!(records[1].elevated, "the retry record is elevated");
        assert_eq!(records[1].items.len(), 2);
    }

    /// One three-item copy plan that keeps both paths for each item.
    fn keep_both_plan(dir: &Path) -> Plan {
        let mut plan = many_items(dir, 3);
        for item in &mut plan.items {
            item.policy = ConflictPolicy::KeepBoth;
        }
        plan
    }

    /// One engine over a `RetryStorage` with one three-item `KeepBoth` plan.
    fn batch_fixture(
        use_batch: bool,
    ) -> (tempfile::TempDir, Arc<RetryStorage>, TaskEngine, TaskId) {
        let dir = tempfile::tempdir().expect("the test directory");
        let storage = if use_batch {
            RetryStorage::new(None).with_batch()
        } else {
            RetryStorage::new(None)
        };
        let storage = Arc::new(storage);
        let storage_dyn: Arc<dyn Storage> = storage.clone();
        let engine = TaskEngine::new(1, storage_dyn);
        let id = engine.submit(keep_both_plan(dir.path()), Priority::User);
        (dir, storage, engine, id)
    }

    #[test]
    fn a_plan_runs_one_batch_call_when_the_storage_supports_it() {
        let (dir, storage, engine, id) = batch_fixture(true);

        let view = engine.wait(id, TIMEOUT).expect("the task ends");
        assert_eq!(view.state, TaskState::Done);
        assert_eq!(view.done, 3);
        assert_eq!(storage.batches(), vec![(BatchOp::Copy, 3)]);
        assert_eq!(storage.copy_calls(), 0);
        for index in 0..3 {
            let to = Location::new_local(dir.path().join(format!("target-{index}.bin")));
            assert!(storage.stat(&to).is_ok(), "target {index} exists");
        }
    }

    #[test]
    fn a_plan_falls_back_to_per_item_calls_when_a_batch_is_not_supported() {
        let (_dir, storage, engine, id) = batch_fixture(false);

        let view = engine.wait(id, TIMEOUT).expect("the task ends");
        assert_eq!(view.state, TaskState::Done);
        assert_eq!(storage.batches(), vec![(BatchOp::Copy, 3)]);
        assert_eq!(storage.copy_calls(), 3);
        assert_eq!(
            storage.copied(),
            vec!["source-0.bin", "source-1.bin", "source-2.bin"]
        );
    }

    #[test]
    fn a_replace_plan_skips_the_batch_path() {
        let dir = tempfile::tempdir().expect("the test directory");
        let storage = Arc::new(RetryStorage::new(None).with_batch());
        let storage_dyn: Arc<dyn Storage> = storage.clone();
        let engine = TaskEngine::new(1, storage_dyn);
        let id = engine.submit(many_items(dir.path(), 2), Priority::User);

        let view = engine.wait(id, TIMEOUT).expect("the task ends");
        assert_eq!(view.state, TaskState::Done);
        assert!(storage.batches().is_empty(), "a replace runs per item");
        assert_eq!(storage.copy_calls(), 2);
    }

    #[test]
    fn a_step_with_a_storage_runs_there_and_appends_no_record() {
        let dir = tempfile::tempdir().expect("the test directory");
        let home = tempfile::tempdir().expect("the state home");
        let base = Arc::new(RetryStorage::new(None));
        let base_dyn: Arc<dyn Storage> = base.clone();
        let engine = engine_with_journal(&base_dyn, home.path());
        let other = Arc::new(RetryStorage::new(None));
        let other_dyn: Arc<dyn Storage> = other.clone();
        let from = Location::new_local(dir.path().join("source.bin"));
        let to = Location::new_local(dir.path().join("target.bin"));
        base.write(&from, b"tiny").expect("write the test source");

        let id = engine.submit_step_with_storage(
            one_item(PlanKind::Copy, from, to),
            Priority::User,
            other_dyn,
        );
        let view = engine.wait(id, TIMEOUT).expect("the step ends");
        assert_eq!(view.state, TaskState::Done);
        assert_eq!(other.copied(), vec!["source.bin"]);
        assert!(base.copied().is_empty(), "the base storage stays unused");
        let records = engine.journal_records().expect("the journal records");
        assert!(records.is_empty(), "the step appends no record");
    }

    #[test]
    fn a_replace_moves_the_old_target_into_the_journal_backup() {
        let dir = tempfile::tempdir().expect("the test directory");
        let home = tempfile::tempdir().expect("the state home");
        let storage = local_storage();
        let engine = engine_with_journal(&storage, home.path());
        let from = Location::new_local(dir.path().join("source.bin"));
        let to = Location::new_local(dir.path().join("target.bin"));
        storage.write(&from, b"new").expect("write the source");
        storage.write(&to, b"old").expect("write the target");

        let id = engine.submit(one_item(PlanKind::Copy, from, to), Priority::User);
        let view = engine.wait(id, TIMEOUT).expect("the copy task ends");
        assert_eq!(view.state, TaskState::Done);

        let records = engine.journal_records().expect("the journal records");
        assert_eq!(records.len(), 1);
        assert!(!records[0].partial);
        assert_eq!(records[0].kind, JournalKind::Copy);
        let backup = records[0].items[0]
            .backup
            .as_ref()
            .expect("the record holds a backup path");
        let at = Location::new_local(PathBuf::from(OsString::from_vec(backup.path.clone())));
        assert_eq!(
            storage.read_prefix(&at, 64).expect("the backup bytes"),
            b"old"
        );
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
        delegate_storage!(inner);
        delegate_rename!(inner);

        fn copy(
            &self,
            _from: &Location,
            _to: &Location,
            _watch: Progress,
            _cancel: &CancelToken,
        ) -> Result<()> {
            panic!("the test storage panics");
        }
    }

    #[test]
    fn a_blocking_job_returns_at_once_and_pushes_its_notice() {
        let engine = TaskEngine::new(1, local_storage());
        let entered = Arc::new((Mutex::new(false), Condvar::new()));
        let release = Arc::new((Mutex::new(false), Condvar::new()));
        let worker_entered = Arc::clone(&entered);
        let worker_release = Arc::clone(&release);
        let id = engine.submit_blocking(
            "test",
            Priority::User,
            Box::new(move || {
                *lock(&worker_entered.0) = true;
                worker_entered.1.notify_all();
                let mut done = lock(&worker_release.0);
                while !*done {
                    done = worker_release
                        .1
                        .wait(done)
                        .unwrap_or_else(|error| error.into_inner());
                }
                Ok("the call completes".to_string())
            }),
        );
        {
            let mut started = lock(&entered.0);
            while !*started {
                started = entered
                    .1
                    .wait(started)
                    .unwrap_or_else(|error| error.into_inner());
            }
        }
        assert_eq!(engine.snapshot()[0].state, TaskState::Running);
        *lock(&release.0) = true;
        release.1.notify_all();
        let view = engine.wait(id, TIMEOUT).expect("the call ends");
        assert_eq!(view.state, TaskState::Done);
        let notices = engine.take_notices();
        assert_eq!(notices.len(), 1);
        assert_eq!(notices[0].kind, NoticeKind::Info);
        assert_eq!(notices[0].text, "the call completes");
    }

    #[test]
    fn a_failed_blocking_job_pushes_an_error_notice() {
        let engine = TaskEngine::new(1, local_storage());
        let id = engine.submit_blocking(
            "test",
            Priority::User,
            Box::new(|| Err(BowerError::new(ErrorKind::Denied, "no rights"))),
        );
        let view = engine.wait(id, TIMEOUT).expect("the call ends");
        assert_eq!(view.state, TaskState::Failed("no rights".to_string()));
        let notices = engine.take_notices();
        assert_eq!(notices.len(), 1);
        assert_eq!(notices[0].kind, NoticeKind::Error);
        assert_eq!(notices[0].text, "no rights");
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

    /// One SSH location with the given destination and session.
    fn ssh_location(destination: &str, session: SshSession, path: PathBuf) -> Location {
        Location::from_parts(
            Scheme::Ssh {
                destination: destination.to_string(),
                session,
            },
            path,
        )
    }

    #[test]
    fn ssh_task_remote_replace_leaves_no_backup_and_no_record() {
        let dir = tempfile::tempdir().expect("the test directory");
        let home = tempfile::tempdir().expect("the state home");
        let storage = local_storage();
        let engine = engine_with_journal(&storage, home.path());
        let from = Location::new_local(dir.path().join("source.bin"));
        let to = ssh_location("box", SshSession(4), dir.path().join("target.bin"));
        storage.write(&from, b"new").expect("write the source");
        storage.write(&to, b"old").expect("write the target");

        let id = engine.submit(one_item(PlanKind::Copy, from, to.clone()), Priority::User);
        let view = engine.wait(id, TIMEOUT).expect("the copy task ends");
        assert_eq!(view.state, TaskState::Done);
        assert_eq!(
            storage.read_prefix(&to, 64).expect("the copied bytes"),
            b"new"
        );
        let records = engine.journal_records().expect("the journal records");
        assert!(records.is_empty(), "the SSH item appends no record");
        let backup_root = Location::new_local(
            bower_fs::undo::undo_dir(Some(home.path().to_path_buf())).join("backup"),
        );
        assert!(
            storage.stat(&backup_root).is_err(),
            "the SSH target leaves no backup file"
        );
    }

    #[test]
    fn ssh_task_remote_source_replace_leaves_no_backup_and_no_record() {
        let dir = tempfile::tempdir().expect("the test directory");
        let home = tempfile::tempdir().expect("the state home");
        let storage = local_storage();
        let engine = engine_with_journal(&storage, home.path());
        let from = ssh_location("box", SshSession(5), dir.path().join("source.bin"));
        let to = Location::new_local(dir.path().join("target.bin"));
        storage.write(&from, b"new").expect("write the source");
        storage.write(&to, b"old").expect("write the target");

        let id = engine.submit(one_item(PlanKind::Copy, from, to.clone()), Priority::User);
        let view = engine.wait(id, TIMEOUT).expect("the copy task ends");
        assert_eq!(view.state, TaskState::Done);
        assert_eq!(
            storage.read_prefix(&to, 64).expect("the copied bytes"),
            b"new"
        );
        let records = engine.journal_records().expect("the journal records");
        assert!(records.is_empty(), "the SSH item appends no record");
        let backup_root = Location::new_local(
            bower_fs::undo::undo_dir(Some(home.path().to_path_buf())).join("backup"),
        );
        assert!(
            storage.stat(&backup_root).is_err(),
            "the SSH source leaves no backup file"
        );
    }

    #[test]
    fn ssh_task_mixed_plan_records_only_the_local_item() {
        let dir = tempfile::tempdir().expect("the test directory");
        let home = tempfile::tempdir().expect("the state home");
        let storage = local_storage();
        let engine = engine_with_journal(&storage, home.path());
        let local_from = Location::new_local(dir.path().join("local-source.bin"));
        let local_to = Location::new_local(dir.path().join("local-target.bin"));
        let remote_from = ssh_location("box", SshSession(2), dir.path().join("remote-source.bin"));
        let remote_to = ssh_location("box", SshSession(2), dir.path().join("remote-target.bin"));
        storage
            .write(&local_from, b"local new")
            .expect("write local source");
        storage
            .write(&local_to, b"local old")
            .expect("write local target");
        storage
            .write(&remote_from, b"remote new")
            .expect("write remote source");
        storage
            .write(&remote_to, b"remote old")
            .expect("write remote target");
        let plan = Plan {
            kind: PlanKind::Copy,
            items: vec![
                PlanItem {
                    from: local_from.clone(),
                    to: local_to.clone(),
                    policy: ConflictPolicy::Replace,
                },
                PlanItem {
                    from: remote_from,
                    to: remote_to.clone(),
                    policy: ConflictPolicy::Replace,
                },
            ],
            total_bytes: None,
        };

        let id = engine.submit(plan, Priority::User);
        let view = engine.wait(id, TIMEOUT).expect("the copy task ends");
        assert_eq!(view.state, TaskState::Done);
        let records = engine.journal_records().expect("the journal records");
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].items.len(), 1);
        assert_eq!(
            records[0].items[0].from,
            wire_of(&local_from).expect("local")
        );
        let backup = records[0].items[0]
            .backup
            .as_ref()
            .expect("the local backup path");
        let backup_at = Location::new_local(PathBuf::from(OsString::from_vec(backup.path.clone())));
        assert_eq!(
            storage
                .read_prefix(&backup_at, 64)
                .expect("the backup bytes"),
            b"local old"
        );
        assert_eq!(
            storage
                .read_prefix(&remote_to, 64)
                .expect("the remote bytes"),
            b"remote new"
        );
    }

    /// One storage that holds each copy until the test cancels or releases it.
    struct HoldStorage {
        inner: Local,
        entered: Mutex<usize>,
        entered_wake: Condvar,
        release: Mutex<bool>,
        release_wake: Condvar,
        tokens: Mutex<Vec<(SshSession, CancelToken)>>,
    }

    impl HoldStorage {
        fn new() -> Self {
            Self {
                inner: Local::new(),
                entered: Mutex::new(0),
                entered_wake: Condvar::new(),
                release: Mutex::new(false),
                release_wake: Condvar::new(),
                tokens: Mutex::new(Vec::new()),
            }
        }

        fn wait_entered(&self, count: usize) {
            let mut entered = lock(&self.entered);
            while *entered < count {
                entered = self
                    .entered_wake
                    .wait(entered)
                    .unwrap_or_else(|error| error.into_inner());
            }
        }

        fn release(&self) {
            *lock(&self.release) = true;
            self.release_wake.notify_all();
        }
    }

    impl Storage for HoldStorage {
        delegate_storage!(inner);
        delegate_rename!(inner);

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
            lock(&self.tokens).push((session, cancel.clone()));
            {
                let mut entered = lock(&self.entered);
                *entered += 1;
                self.entered_wake.notify_all();
            }
            let mut release = lock(&self.release);
            while !*release && !cancel.is_cancelled() {
                let (guard, _) = self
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
    }

    #[test]
    fn ssh_task_cancel_session_cancels_matching_copies_and_keeps_others() {
        let dir = tempfile::tempdir().expect("the test directory");
        let hold = Arc::new(HoldStorage::new());
        let storage: Arc<dyn Storage> = hold.clone();
        let engine = TaskEngine::new(3, Arc::clone(&storage));
        let remote_source = ssh_location("box", SshSession(4), dir.path().join("source.bin"));
        let local_target = Location::new_local(dir.path().join("target.bin"));
        let local_source = Location::new_local(dir.path().join("source2.bin"));
        let remote_target = ssh_location("box", SshSession(4), dir.path().join("target2.bin"));
        let other_source = Location::new_local(dir.path().join("source3.bin"));
        let other_target = ssh_location("box", SshSession(5), dir.path().join("target3.bin"));
        storage
            .write(&remote_source, b"four")
            .expect("write source one");
        storage
            .write(&local_source, b"four")
            .expect("write source two");
        storage
            .write(&other_source, b"five")
            .expect("write source three");

        let from_remote = engine.submit(
            one_item(PlanKind::Copy, remote_source, local_target.clone()),
            Priority::User,
        );
        let to_remote = engine.submit(
            one_item(PlanKind::Copy, local_source, remote_target),
            Priority::User,
        );
        let other = engine.submit(
            one_item(PlanKind::Copy, other_source, other_target.clone()),
            Priority::User,
        );
        hold.wait_entered(3);
        engine.cancel_session(SshSession(4));
        hold.release();

        let from_remote_view = engine
            .wait(from_remote, TIMEOUT)
            .expect("the first copy task ends");
        let to_remote_view = engine
            .wait(to_remote, TIMEOUT)
            .expect("the second copy task ends");
        let other_view = engine.wait(other, TIMEOUT).expect("the other task ends");
        assert_eq!(from_remote_view.state, TaskState::Cancelled);
        assert_eq!(to_remote_view.state, TaskState::Cancelled);
        assert_eq!(other_view.state, TaskState::Done);
        assert!(
            storage.stat(&local_target).is_err(),
            "the cancelled copy wrote no local target"
        );
        assert!(
            storage.stat(&other_target).is_ok(),
            "the other session copy finished"
        );
    }
}
