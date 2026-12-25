use super::overlays::live_window;
use super::*;

use std::collections::HashMap;
use std::ops::Range;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, mpsc};

use bower_core::{
    Answer, CommandId, ConflictPolicy, FocusId, PlaceKind, Plan, PlanItem, PlanKind, Priority,
    SshSessionEntry, SshState, TaskState,
};
use bower_fs::{BoxReader, Local, Mount, Progress, Storage, WatchSink, WatcherHandle};
use bower_shared::{
    BowerError, CancelToken, Entry, ErrorKind, Kind, Listing, Location, OwnerNames, PaneId, Scheme,
    SshSession, TabId,
};

use crate::gpui_prelude::test::TestWindowExt;
use crate::gpui_prelude::{AppContext, TestAppContext};

fn lock<T>(slot: &Mutex<T>) -> MutexGuard<'_, T> {
    slot.lock().unwrap_or_else(|error| error.into_inner())
}

/// One channel gate that blocks the first caller.
struct Gate {
    entered: Mutex<Option<mpsc::Sender<()>>>,
    release: Mutex<mpsc::Receiver<()>>,
    armed: AtomicBool,
}

impl Gate {
    fn new() -> (Arc<Self>, mpsc::Receiver<()>, mpsc::Sender<()>) {
        let (entered_tx, entered_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        (
            Arc::new(Self {
                entered: Mutex::new(Some(entered_tx)),
                release: Mutex::new(release_rx),
                armed: AtomicBool::new(true),
            }),
            entered_rx,
            release_tx,
        )
    }

    fn wait(&self) {
        if !self.armed.swap(false, Ordering::SeqCst) {
            return;
        }
        if let Some(entered) = lock(&self.entered).take() {
            let _ = entered.send(());
        }
        let _ = lock(&self.release).recv_timeout(Duration::from_secs(5));
    }
}

/// One owner lookup call: the location and its user and group ids.
type LookupCall = (Location, Vec<u32>, Vec<u32>);

/// One storage that blocks or overrides remote calls and delegates local
/// calls to `Local`.
struct FakeSsh {
    inner: Local,
    reads: Mutex<Vec<Location>>,
    read_listing: Mutex<Option<Listing>>,
    read_error: Mutex<Option<String>>,
    read_gate: Option<Arc<Gate>>,
    copy_gate: Option<Arc<Gate>>,
    copies: Mutex<usize>,
    reconnects: Mutex<Vec<SshSession>>,
    closed: Mutex<Vec<SshSession>>,
    lookup_names: Mutex<OwnerNames>,
    lookup_error: Mutex<Option<String>>,
    lookup_gate: Mutex<Option<Arc<Gate>>>,
    lookups: Mutex<Vec<LookupCall>>,
}

impl FakeSsh {
    fn new() -> Self {
        Self {
            inner: Local::new(),
            reads: Mutex::new(Vec::new()),
            read_listing: Mutex::new(None),
            read_error: Mutex::new(None),
            read_gate: None,
            copy_gate: None,
            copies: Mutex::new(0),
            reconnects: Mutex::new(Vec::new()),
            closed: Mutex::new(Vec::new()),
            lookup_names: Mutex::new(OwnerNames::default()),
            lookup_error: Mutex::new(None),
            lookup_gate: Mutex::new(None),
            lookups: Mutex::new(Vec::new()),
        }
    }

    fn read_gate(mut self, gate: Arc<Gate>) -> Self {
        self.read_gate = Some(gate);
        self
    }

    fn copy_gate(mut self, gate: Arc<Gate>) -> Self {
        self.copy_gate = Some(gate);
        self
    }

    fn with_listing(mut self, listing: Listing) -> Self {
        self.read_listing = Mutex::new(Some(listing));
        self
    }

    fn with_names(self, names: OwnerNames) -> Self {
        *lock(&self.lookup_names) = names;
        self
    }

    fn with_lookup_error(self, message: &str) -> Self {
        *lock(&self.lookup_error) = Some(message.to_string());
        self
    }

    fn set_lookup_gate(&self, gate: Arc<Gate>) {
        *lock(&self.lookup_gate) = Some(gate);
    }

    fn lookups(&self) -> Vec<LookupCall> {
        lock(&self.lookups).clone()
    }

    fn with_error(mut self, message: &str) -> Self {
        self.read_error = Mutex::new(Some(message.to_string()));
        self
    }

    fn reads(&self) -> Vec<Location> {
        lock(&self.reads).clone()
    }

    fn reconnects(&self) -> Vec<SshSession> {
        lock(&self.reconnects).clone()
    }
}

fn local_of(at: &Location) -> Location {
    Location::new_local(&at.path)
}

impl Storage for FakeSsh {
    fn read_dir(&self, at: &Location) -> bower_shared::Result<Listing> {
        if !matches!(at.scheme, Scheme::Ssh { .. }) {
            return self.inner.read_dir(at);
        }
        lock(&self.reads).push(at.clone());
        if let Some(gate) = &self.read_gate {
            gate.wait();
        }
        if let Some(message) = lock(&self.read_error).clone() {
            return Err(BowerError::new(ErrorKind::Denied, message));
        }
        if let Some(mut listing) = lock(&self.read_listing).clone() {
            listing.at = at.clone();
            return Ok(listing);
        }
        let mut listing = self.inner.read_dir(&local_of(at))?;
        listing.at = at.clone();
        Ok(listing)
    }

    fn stat(&self, at: &Location) -> bower_shared::Result<Entry> {
        self.inner.stat(&local_of(at))
    }

    fn read_prefix(&self, at: &Location, max: u64) -> bower_shared::Result<Vec<u8>> {
        self.inner.read_prefix(&local_of(at), max)
    }

    fn read(&self, at: &Location, range: Range<u64>) -> bower_shared::Result<BoxReader> {
        self.inner.read(&local_of(at), range)
    }

    fn write(&self, at: &Location, data: &[u8]) -> bower_shared::Result<()> {
        self.inner.write(&local_of(at), data)
    }

    fn create_dir(&self, at: &Location) -> bower_shared::Result<()> {
        self.inner.create_dir(&local_of(at))
    }

    fn create_file(&self, at: &Location) -> bower_shared::Result<()> {
        self.inner.create_file(&local_of(at))
    }

    fn remove(&self, at: &Location) -> bower_shared::Result<()> {
        if matches!(at.scheme, Scheme::Ssh { .. }) {
            return Ok(());
        }
        self.inner.remove(at)
    }

    fn trash(&self, at: &Location) -> bower_shared::Result<()> {
        self.inner.trash(&local_of(at))
    }

    fn rename(&self, from: &Location, to: &Location) -> bower_shared::Result<()> {
        self.inner.rename(&local_of(from), &local_of(to))
    }

    fn copy(
        &self,
        from: &Location,
        to: &Location,
        watch: Progress,
        cancel: &CancelToken,
    ) -> bower_shared::Result<()> {
        if !matches!(from.scheme, Scheme::Ssh { .. }) && !matches!(to.scheme, Scheme::Ssh { .. }) {
            return self.inner.copy(from, to, watch, cancel);
        }
        *lock(&self.copies) += 1;
        if let Some(gate) = &self.copy_gate {
            gate.wait();
        }
        if cancel.is_cancelled() {
            return Err(BowerError::cancelled());
        }
        Ok(())
    }

    fn symlink(&self, target: &Location, at: &Location) -> bower_shared::Result<()> {
        self.inner.symlink(&local_of(target), &local_of(at))
    }

    fn hard_link(&self, from: &Location, to: &Location) -> bower_shared::Result<()> {
        self.inner.hard_link(&local_of(from), &local_of(to))
    }

    fn free_space(&self, at: &Location) -> bower_shared::Result<Option<u64>> {
        self.inner.free_space(&local_of(at))
    }

    fn mounts(&self) -> bower_shared::Result<Vec<Mount>> {
        self.inner.mounts()
    }

    fn watch(&self, at: &Location, sink: WatchSink) -> bower_shared::Result<WatcherHandle> {
        self.inner.watch(&local_of(at), sink)
    }

    fn close_ssh(&self, session: SshSession) {
        lock(&self.closed).push(session);
    }

    fn reconnect_ssh(&self, session: SshSession) {
        lock(&self.reconnects).push(session);
    }

    fn lookup_ids(
        &self,
        at: &Location,
        uids: &[u32],
        gids: &[u32],
    ) -> bower_shared::Result<OwnerNames> {
        lock(&self.lookups).push((at.clone(), uids.to_vec(), gids.to_vec()));
        let gate = lock(&self.lookup_gate).clone();
        if let Some(gate) = gate {
            gate.wait();
        }
        if let Some(message) = lock(&self.lookup_error).clone() {
            return Err(BowerError::new(ErrorKind::Io, message));
        }
        Ok(lock(&self.lookup_names).clone())
    }
}

fn remote_at(destination: &str, session: SshSession, dir: &Path) -> Location {
    Location::from_parts(
        Scheme::Ssh {
            destination: destination.to_string(),
            session,
        },
        dir.to_path_buf(),
    )
}

fn dir_entry(name: &str) -> Entry {
    let mut entry = Entry::file(name);
    entry.kind = Kind::Dir;
    entry
}

fn listing_at(at: &Location, entries: Vec<Entry>, generation: u64) -> Listing {
    Listing {
        at: at.clone(),
        entries: Arc::from(entries),
        generation,
        readable: true,
        truncated: false,
    }
}

fn remote_state(
    at: &Location,
    entries: Vec<Entry>,
    ssh_state: SshState,
    generation: u64,
) -> AppState {
    let Scheme::Ssh {
        destination,
        session,
    } = &at.scheme
    else {
        panic!("expected a remote location");
    };
    let listing = listing_at(at, entries, generation);
    let mut state = AppState::new(Tab::new(TabId(1), Pane::new(PaneId(1), listing)));
    state.tabs[0].ssh_sessions.insert(
        *session,
        SshSessionEntry {
            destination: destination.clone(),
            state: ssh_state,
        },
    );
    state.focus = FocusId::Pane(PaneId(1));
    state
}

fn root_with_fake(state: AppState, fake: Arc<FakeSsh>) -> Root {
    let storage: Arc<dyn Storage> = fake;
    let mut handles = handles();
    handles.storage = Arc::clone(&storage);
    handles.tasks = TaskEngine::new(1, Arc::clone(&storage));
    Root::new(state, Theme::default(), handles)
}

fn session_state(root: &Root, session: SshSession) -> SshState {
    root.state.tabs[0]
        .ssh_sessions
        .get(&session)
        .expect("the session entry")
        .state
        .clone()
}

fn wait_for_reply(root: &mut Root) -> bool {
    wait_until(|| {
        root.poll_root_mode();
        !root.io_pending
    })
}

#[test]
fn ssh_connect_blocked_backend_leaves_the_window_responsive() {
    let dir = tempfile::tempdir().unwrap();
    let at = remote_at("box", SshSession(7), dir.path());
    let sub = dir.path().join("sub");
    let local = Local::new();
    local.create_dir(&Location::new_local(&sub)).unwrap();
    local
        .write(&Location::new_local(sub.join("inner.txt")), b"")
        .unwrap();
    let (gate, entered, release) = Gate::new();
    let fake = Arc::new(FakeSsh::new().read_gate(gate));
    let mut root = root_with_fake(
        remote_state(&at, vec![dir_entry("sub")], SshState::Connecting, 3),
        fake.clone(),
    );
    assert!(
        root.pane_header_line_for(PaneId(1))
            .is_some_and(|line| line.contains(CONNECTING_LABEL))
    );
    let start = Instant::now();
    assert!(root.run_command(CommandId("pane:enter"), None));
    assert!(
        start.elapsed() < Duration::from_millis(500),
        "the command returns before the remote read"
    );
    assert!(
        entered.recv_timeout(Duration::from_secs(2)).is_ok(),
        "the worker starts the read"
    );
    assert_eq!(
        focus_pane(&root.state).expect("the pane").at,
        at,
        "the old pane stays while the read blocks"
    );
    release.send(()).unwrap();
    assert!(wait_until(|| {
        root.poll_root_mode();
        focus_pane(&root.state).expect("the pane").at == remote_at("box", SshSession(7), &sub)
    }));
    assert_eq!(boot_rows(&root.state), ["inner.txt"]);
    assert_eq!(session_state(&root, SshSession(7)), SshState::Ready);
    assert_eq!(fake.reads().len(), 1);
    assert!(root.notifier.is_empty());
}

#[test]
fn ssh_connect_stale_reply_is_dropped_with_one_notice() {
    let dir = tempfile::tempdir().unwrap();
    let at = remote_at("box", SshSession(7), dir.path());
    let sub = dir.path().join("sub");
    Local::new().create_dir(&Location::new_local(&sub)).unwrap();
    let (gate, entered, release) = Gate::new();
    let fake = Arc::new(FakeSsh::new().read_gate(gate));
    let mut root = root_with_fake(
        remote_state(&at, vec![dir_entry("sub")], SshState::Ready, 3),
        fake,
    );
    assert!(root.run_command(CommandId("pane:enter"), None));
    assert!(entered.recv_timeout(Duration::from_secs(2)).is_ok());
    focus_pane_mut(&mut root.state)
        .expect("the pane")
        .listing
        .generation = 9;
    release.send(()).unwrap();
    assert!(wait_for_reply(&mut root));
    assert_eq!(
        focus_pane(&root.state).expect("the pane").at,
        at,
        "the stale reply moves no pane"
    );
    assert_eq!(boot_rows(&root.state), ["sub"]);
    let notices = root.notifier.snapshot();
    assert_eq!(notices.len(), 1);
    assert_eq!(notices[0].kind, NoticeKind::Error);
    assert!(notices[0].text.contains("stale"), "{}", notices[0].text);
}

#[test]
fn ssh_connect_failed_connect_keeps_the_old_pane_and_shows_one_notice() {
    let fake = Arc::new(FakeSsh::new().with_error("Host key verification failed"));
    let mut root = root_with_fake(state(), fake.clone());
    let old_at = focus_pane(&root.state).expect("the pane").at.clone();
    assert!(root.run_command(
        CommandId("ssh:add"),
        Some(&Answer::new("SSH destination", "box")),
    ));
    assert!(wait_for_reply(&mut root));
    let pane = focus_pane(&root.state).expect("the pane");
    assert_eq!(pane.at, old_at, "the old pane stays");
    assert_eq!(
        boot_rows(&root.state),
        ["alpha.txt", "beta.txt", "gamma.txt"]
    );
    let session = root.state.tabs[0]
        .ssh_sessions
        .keys()
        .next()
        .copied()
        .expect("the connect session");
    assert_eq!(
        session_state(&root, session),
        SshState::Failed("Host key verification failed".to_string())
    );
    let notices = root.notifier.snapshot();
    assert_eq!(notices.len(), 1);
    assert_eq!(notices[0].kind, NoticeKind::Error);
    assert!(notices[0].text.contains("Host key verification failed"));
    assert_eq!(root.palette_context, PaletteContext::local());
    assert_eq!(fake.reads().len(), 1);
}

#[test]
fn ssh_connect_duplicate_open_waits_for_the_pane_job() {
    let dir = tempfile::tempdir().unwrap();
    let at = remote_at("box", SshSession(7), dir.path());
    let sub = dir.path().join("sub");
    Local::new().create_dir(&Location::new_local(&sub)).unwrap();
    let (gate, entered, release) = Gate::new();
    let fake = Arc::new(FakeSsh::new().read_gate(gate));
    let mut root = root_with_fake(
        remote_state(&at, vec![dir_entry("sub")], SshState::Ready, 3),
        fake.clone(),
    );
    assert!(root.run_command(CommandId("pane:enter"), None));
    assert!(entered.recv_timeout(Duration::from_secs(2)).is_ok());
    let generation = root.io_generation;
    assert!(root.run_command(CommandId("pane:enter"), None));
    assert_eq!(root.io_generation, generation);
    assert_eq!(fake.reads().len(), 1, "one open per pane");
    release.send(()).unwrap();
    assert!(wait_for_reply(&mut root));
    assert_eq!(
        focus_pane(&root.state).expect("the pane").at,
        remote_at("box", SshSession(7), &sub)
    );
}

#[test]
fn ssh_connect_priority_read_runs_while_a_transfer_blocks() {
    let dir = tempfile::tempdir().unwrap();
    let at = remote_at("box", SshSession(7), dir.path());
    let sub = dir.path().join("sub");
    Local::new().create_dir(&Location::new_local(&sub)).unwrap();
    let (gate, entered, release) = Gate::new();
    let fake = Arc::new(FakeSsh::new().copy_gate(gate));
    let mut root = root_with_fake(
        remote_state(&at, vec![dir_entry("sub")], SshState::Ready, 3),
        fake.clone(),
    );
    let plan = Plan {
        kind: PlanKind::Copy,
        items: vec![PlanItem {
            from: at.join("source.bin"),
            to: at.join("target.bin"),
            policy: ConflictPolicy::Replace,
        }],
        total_bytes: None,
    };
    let id = root.tasks.submit(plan, Priority::User);
    assert!(
        entered.recv_timeout(Duration::from_secs(2)).is_ok(),
        "the transfer starts and blocks"
    );
    assert!(root.run_command(CommandId("pane:enter"), None));
    assert!(wait_until(|| {
        root.poll_root_mode();
        focus_pane(&root.state).expect("the pane").at == remote_at("box", SshSession(7), &sub)
    }));
    assert!(
        root.tasks
            .snapshot()
            .iter()
            .any(|view| view.id == id && view.state == TaskState::Running),
        "the transfer still blocks"
    );
    release.send(()).unwrap();
    assert!(wait_until(|| root
        .tasks
        .snapshot()
        .iter()
        .any(|view| view.id == id && view.state == TaskState::Done)));
}

#[test]
fn ssh_connect_retry_cancels_session_tasks_and_reconnects() {
    let dir = tempfile::tempdir().unwrap();
    let at = remote_at("box", SshSession(7), dir.path());
    let session = SshSession(7);
    let (gate, entered, release) = Gate::new();
    let fake = Arc::new(FakeSsh::new().copy_gate(gate));
    let mut root = root_with_fake(
        remote_state(
            &at,
            vec![Entry::file("keep.txt")],
            SshState::Disconnected,
            3,
        ),
        fake.clone(),
    );
    let mark = at.join("keep.txt");
    root.state.marks.insert(mark.clone());
    let plan = Plan {
        kind: PlanKind::Copy,
        items: vec![PlanItem {
            from: at.join("a.bin"),
            to: at.join("b.bin"),
            policy: ConflictPolicy::Replace,
        }],
        total_bytes: None,
    };
    let id = root.tasks.submit(plan, Priority::User);
    assert!(entered.recv_timeout(Duration::from_secs(2)).is_ok());
    assert!(root.click_pane_retry(PaneId(1)));
    assert_eq!(session_state(&root, session), SshState::Connecting);
    assert!(root.io_pending);
    assert_eq!(
        root.pane_header_line_for(PaneId(1)),
        Some(format!("{at}  {CONNECTING_LABEL}"))
    );
    release.send(()).unwrap();
    assert!(
        wait_until(|| root
            .tasks
            .snapshot()
            .iter()
            .any(|view| view.id == id && view.state == TaskState::Cancelled)),
        "Retry cancels the session task"
    );
    assert!(wait_for_reply(&mut root));
    assert_eq!(session_state(&root, session), SshState::Ready);
    assert_eq!(fake.reconnects(), vec![session]);
    assert!(root.state.marks.contains(&mark), "Retry keeps marks");
    assert_eq!(
        focus_pane(&root.state).expect("the pane").at,
        at,
        "Retry keeps pane paths"
    );
    assert!(root.notifier.is_empty());
}

#[test]
fn ssh_connect_refreshes_remote_panes_after_a_task_ends() {
    let dir = tempfile::tempdir().unwrap();
    let at = remote_at("box", SshSession(7), dir.path());
    Local::new()
        .write(&Location::new_local(dir.path().join("after.txt")), b"")
        .unwrap();
    let fake = Arc::new(FakeSsh::new());
    let mut root = root_with_fake(
        remote_state(&at, vec![Entry::file("before.txt")], SshState::Ready, 1),
        fake.clone(),
    );
    let plan = Plan {
        kind: PlanKind::Copy,
        items: vec![PlanItem {
            from: at.join("source.bin"),
            to: at.join("target.bin"),
            policy: ConflictPolicy::Replace,
        }],
        total_bytes: None,
    };
    let id = root.tasks.submit(plan, Priority::User);
    let view = root
        .tasks
        .wait(id, Duration::from_secs(5))
        .expect("the task ends");
    assert_eq!(view.state, TaskState::Done);
    assert_eq!(boot_rows(&root.state), ["before.txt"]);
    root.tick_tasks();
    assert!(root.io_pending, "the task tick submits the remote read");
    assert!(wait_until(|| {
        root.poll_root_mode();
        boot_rows(&root.state) == ["after.txt"]
    }));
    assert_eq!(fake.reads().len(), 1);
}

#[test]
fn ssh_connect_palette_context_follows_the_focused_scheme() {
    let dir = tempfile::tempdir().unwrap();
    let at = remote_at("box", SshSession(1), dir.path());
    let fake =
        Arc::new(FakeSsh::new().with_listing(listing_at(&at, vec![Entry::file("remote.txt")], 0)));
    let mut root = root_with_fake(state(), fake);
    assert_eq!(root.palette_context, PaletteContext::local());
    assert!(root.run_command(
        CommandId("ssh:add"),
        Some(&Answer::new("SSH destination", "box")),
    ));
    assert!(wait_for_reply(&mut root));
    assert_eq!(root.palette_context, PaletteContext::ssh());
    root.refresh_overlays();
    let ids: Vec<&str> = root.palette.rows.iter().map(|row| row.id).collect();
    assert!(ids.contains(&"ssh:add"));
    assert!(ids.contains(&"file:delete"));
    assert!(!ids.contains(&"file:trash"));
}

#[gpui_kit::test]
fn ssh_connect_idle_drop_shows_lost_state_and_retry_button(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let at = remote_at("box", SshSession(7), dir.path());
    let (gate, entered, release) = Gate::new();
    let fake = Arc::new(FakeSsh::new().read_gate(gate));
    let root = root_with_fake(
        remote_state(
            &at,
            vec![Entry::file("keep.txt")],
            SshState::Disconnected,
            3,
        ),
        fake,
    );
    assert_eq!(
        root.pane_header_line_for(PaneId(1)),
        Some(format!("{at}  {CONNECTION_LOST_LABEL}"))
    );
    assert!(root.pane_retry_visible(PaneId(1)));
    let (window, view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        assert!(window.try_find(("pane-retry", 1u64)).is_some());
        window.hover(("pane-retry", 1u64), cx);
        view.read_with(cx, |root, _| {
            assert_eq!(root.pane_retry_hover, Some(PaneId(1)));
        });
        window.click(("pane-retry", 1u64), cx);
        view.read_with(cx, |root, _| {
            assert_eq!(
                root.state.tabs[0]
                    .ssh_sessions
                    .get(&SshSession(7))
                    .expect("the session")
                    .state,
                SshState::Connecting
            );
            assert!(root.io_pending);
            assert_eq!(
                root.pane_header_line_for(PaneId(1)),
                Some(format!("{at}  {CONNECTING_LABEL}"))
            );
        });
        assert!(entered.recv_timeout(Duration::from_secs(2)).is_ok());
        release.send(()).unwrap();
    })
    .unwrap();
}

#[gpui_kit::test]
fn ssh_connect_delete_confirmation_has_ok_and_cancel_buttons(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let at = remote_at("box", SshSession(7), dir.path());
    let fake = Arc::new(FakeSsh::new());
    let mut root = root_with_fake(
        remote_state(&at, vec![Entry::file("drop.txt")], SshState::Ready, 3),
        fake,
    );
    assert!(root.run_command(CommandId("file:delete"), None));
    assert_eq!(
        root.input.as_ref().map(|spec| spec.prompt.as_str()),
        Some("Permanently delete 1 item on box? Undo is not available.")
    );
    let (window, view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        assert_eq!(window.find("confirm-yes").label(), Some("OK"));
        assert_eq!(window.find("confirm-no").label(), Some("Cancel"));
        window.hover("confirm-yes", cx);
        view.read_with(cx, |root, _| {
            assert_eq!(root.input_hover, Some("confirm-yes"));
        });
        window.click("confirm-no", cx);
        view.read_with(cx, |root, _| {
            assert!(root.input.is_none(), "Cancel closes the row");
            assert!(root.tasks.snapshot().is_empty());
        });
        view.update(cx, |root, _| {
            root.state.focus = FocusId::Pane(PaneId(1));
            assert!(root.run_command(CommandId("file:delete"), None));
        });
        window.render_frame(cx);
        window.render_frame(cx);
        window.click("confirm-yes", cx);
        view.read_with(cx, |root, _| {
            assert!(root.input.is_none(), "OK closes the row");
            let views = root.tasks.snapshot();
            assert_eq!(views.len(), 1);
            assert_eq!(views[0].kind, PlanKind::Delete);
        });
    })
    .unwrap();
}

#[gpui_kit::test]
fn ssh_connect_add_server_input_accepts_the_ok_button(cx: &mut TestAppContext) {
    let (gate, entered, release) = Gate::new();
    let fake = Arc::new(FakeSsh::new().read_gate(gate));
    let mut root = root_with_fake(state(), fake);
    assert!(root.run_command(CommandId("ssh:add"), None));
    assert_eq!(
        root.input.as_ref().map(|spec| spec.prompt.as_str()),
        Some("SSH destination")
    );
    root.input_text = "box".to_string();
    root.input_cursor = 3;
    let (window, view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        assert_eq!(window.find("input-ok").label(), Some("OK"));
        assert_eq!(window.find("input-cancel").label(), Some("Cancel"));
        window.click("input-ok", cx);
        view.read_with(cx, |root, _| {
            assert!(root.input.is_none());
            assert!(root.io_pending);
            assert!(
                root.state
                    .sidebar
                    .places
                    .iter()
                    .any(|place| { place.kind == PlaceKind::Server && place.name == "box" })
            );
            assert_eq!(root.state.tabs[0].ssh_sessions.len(), 1);
        });
        assert!(entered.recv_timeout(Duration::from_secs(2)).is_ok());
        release.send(()).unwrap();
    })
    .unwrap();
}

fn owner_entry(name: &str, uid: u32, gid: u32) -> Entry {
    let mut entry = Entry::file(name);
    entry.uid = uid;
    entry.gid = gid;
    entry
}

fn named_owners(uid: u32, gid: u32) -> OwnerNames {
    OwnerNames {
        users: HashMap::from([(uid, "alice".to_string())]),
        groups: HashMap::from([(gid, "staff".to_string())]),
    }
}

#[test]
fn remote_owner_properties_show_server_names_from_the_lookup_reply() {
    let dir = tempfile::tempdir().unwrap();
    let at = remote_at("box", SshSession(7), dir.path());
    let fake = Arc::new(FakeSsh::new().with_names(named_owners(1000, 1001)));
    let mut root = root_with_fake(
        remote_state(
            &at,
            vec![owner_entry("keep.txt", 1000, 1001)],
            SshState::Ready,
            3,
        ),
        fake.clone(),
    );
    assert!(root.run_command(CommandId("file:properties"), None));
    root.refresh_overlays();
    assert!(
        root.io_pending,
        "opening properties submits the owner lookup"
    );
    assert!(wait_for_reply(&mut root));
    root.refresh_overlays();
    assert_eq!(root.properties.rows.len(), 1);
    assert_eq!(root.properties.rows[0].owner, "alice");
    assert_eq!(root.properties.rows[0].group, "staff");
    let lookups = fake.lookups();
    assert_eq!(lookups.len(), 1);
    assert_eq!(lookups[0].0, at.join("keep.txt"));
    assert_eq!(lookups[0].1, vec![1000]);
    assert_eq!(lookups[0].2, vec![1001]);
}

#[test]
fn remote_owner_properties_show_numeric_ids_without_names() {
    let dir = tempfile::tempdir().unwrap();
    let at = remote_at("box", SshSession(7), dir.path());
    let fake = Arc::new(FakeSsh::new());
    let mut root = root_with_fake(
        remote_state(
            &at,
            vec![owner_entry("keep.txt", 1000, 1001)],
            SshState::Ready,
            3,
        ),
        fake.clone(),
    );
    assert!(root.run_command(CommandId("file:properties"), None));
    root.refresh_overlays();
    assert!(
        root.io_pending,
        "opening properties submits the owner lookup"
    );
    assert!(wait_for_reply(&mut root));
    root.refresh_overlays();
    assert_eq!(root.properties.rows[0].owner, "1000");
    assert_eq!(root.properties.rows[0].group, "1001");
    assert_eq!(fake.lookups().len(), 1);
    assert_eq!(session_state(&root, SshSession(7)), SshState::Ready);
}

#[test]
fn remote_owner_failed_lookup_keeps_numeric_ids_and_a_ready_session() {
    let dir = tempfile::tempdir().unwrap();
    let at = remote_at("box", SshSession(7), dir.path());
    let fake = Arc::new(FakeSsh::new().with_lookup_error("the server holds no name extension"));
    let mut root = root_with_fake(
        remote_state(
            &at,
            vec![owner_entry("keep.txt", 1000, 1001)],
            SshState::Ready,
            3,
        ),
        fake.clone(),
    );
    assert!(root.run_command(CommandId("file:properties"), None));
    root.refresh_overlays();
    assert!(
        root.io_pending,
        "opening properties submits the owner lookup"
    );
    assert!(wait_for_reply(&mut root));
    root.refresh_overlays();
    assert_eq!(root.properties.rows[0].owner, "1000");
    assert_eq!(root.properties.rows[0].group, "1001");
    assert_eq!(session_state(&root, SshSession(7)), SshState::Ready);
    assert!(root.notifier.is_empty());
    assert_eq!(fake.lookups().len(), 1);
}

#[test]
fn remote_owner_reconnect_clears_names_until_a_fresh_reply() {
    let dir = tempfile::tempdir().unwrap();
    let at = remote_at("box", SshSession(7), dir.path());
    let fake = Arc::new(
        FakeSsh::new()
            .with_names(named_owners(1000, 1001))
            .with_listing(listing_at(
                &at,
                vec![owner_entry("keep.txt", 1000, 1001)],
                3,
            )),
    );
    let mut root = root_with_fake(
        remote_state(
            &at,
            vec![owner_entry("keep.txt", 1000, 1001)],
            SshState::Ready,
            3,
        ),
        fake.clone(),
    );
    assert!(root.run_command(CommandId("file:properties"), None));
    root.refresh_overlays();
    assert!(wait_for_reply(&mut root));
    root.refresh_overlays();
    assert_eq!(root.properties.rows[0].owner, "alice");
    assert_eq!(root.properties.rows[0].group, "staff");
    let (gate, entered, release) = Gate::new();
    fake.set_lookup_gate(gate);
    root.state.tabs[0]
        .ssh_sessions
        .get_mut(&SshSession(7))
        .expect("the session entry")
        .state = SshState::Disconnected;
    assert!(root.run_command(CommandId("ssh:reconnect"), None));
    assert_eq!(root.properties.rows[0].owner, "1000");
    assert_eq!(root.properties.rows[0].group, "1001");
    assert!(wait_for_reply(&mut root));
    root.refresh_overlays();
    assert!(
        entered.recv_timeout(Duration::from_secs(2)).is_ok(),
        "the fresh lookup starts"
    );
    assert_eq!(root.properties.rows[0].owner, "1000");
    assert_eq!(root.properties.rows[0].group, "1001");
    assert_eq!(fake.lookups().len(), 2);
    release.send(()).unwrap();
    assert!(wait_for_reply(&mut root));
    root.refresh_overlays();
    assert_eq!(root.properties.rows[0].owner, "alice");
    assert_eq!(root.properties.rows[0].group, "staff");
    assert_eq!(fake.reconnects(), vec![SshSession(7)]);
}
