//! SSH route command tests.

use std::ops::Range;
use std::path::Path;
use std::sync::{Arc, Mutex};

use bower_fs::{BoxReader, Local, Mount, Progress, Storage, WatchSink, WatcherHandle};
use bower_shared::{
    CancelToken, Entry, Kind, Listing, Location, PaneId, Scheme, SshSession, TabId,
};

use super::*;
use crate::CmdCtx;
use crate::commands::common::conflict_label;
use crate::io::{IoJob, IoReply, IoSubmit};
use crate::layout::{Axis, Pane, Tab};
use crate::notifier::Notifier;
use crate::plan::ConflictPrompt;
use crate::preview::PreviewRules;
use crate::ssh::{SshSessionEntry, SshState};
use crate::state::AppState;
use crate::task::TaskEngine;

/// One storage that records each read and stat location, then calls `Local`.
struct TestStorage {
    inner: Local,
    reads: Mutex<Vec<Location>>,
    stats: Mutex<Vec<Location>>,
}

impl TestStorage {
    fn new() -> Self {
        Self {
            inner: Local::new(),
            reads: Mutex::new(Vec::new()),
            stats: Mutex::new(Vec::new()),
        }
    }

    fn reads(&self) -> Vec<Location> {
        self.reads.lock().expect("the reads lock").clone()
    }

    fn stats(&self) -> Vec<Location> {
        self.stats.lock().expect("the stats lock").clone()
    }

    fn calls(&self) -> usize {
        self.reads().len() + self.stats().len()
    }
}

impl Storage for TestStorage {
    fn read_dir(&self, at: &Location) -> bower_shared::Result<Listing> {
        self.reads.lock().expect("the reads lock").push(at.clone());
        self.inner.read_dir(at)
    }

    fn stat(&self, at: &Location) -> bower_shared::Result<Entry> {
        self.stats.lock().expect("the stats lock").push(at.clone());
        self.inner.stat(at)
    }

    fn read_prefix(&self, at: &Location, max: u64) -> bower_shared::Result<Vec<u8>> {
        self.inner.read_prefix(at, max)
    }

    fn read(&self, at: &Location, range: Range<u64>) -> bower_shared::Result<BoxReader> {
        self.inner.read(at, range)
    }

    fn write(&self, at: &Location, data: &[u8]) -> bower_shared::Result<()> {
        self.inner.write(at, data)
    }

    fn create_dir(&self, at: &Location) -> bower_shared::Result<()> {
        self.inner.create_dir(at)
    }

    fn create_file(&self, at: &Location) -> bower_shared::Result<()> {
        self.inner.create_file(at)
    }

    fn remove(&self, at: &Location) -> bower_shared::Result<()> {
        self.inner.remove(at)
    }

    fn trash(&self, at: &Location) -> bower_shared::Result<()> {
        self.inner.trash(at)
    }

    fn rename(&self, from: &Location, to: &Location) -> bower_shared::Result<()> {
        self.inner.rename(from, to)
    }

    fn copy(
        &self,
        from: &Location,
        to: &Location,
        watch: Progress,
        cancel: &CancelToken,
    ) -> bower_shared::Result<()> {
        self.inner.copy(from, to, watch, cancel)
    }

    fn symlink(&self, target: &Location, at: &Location) -> bower_shared::Result<()> {
        self.inner.symlink(target, at)
    }

    fn hard_link(&self, from: &Location, to: &Location) -> bower_shared::Result<()> {
        self.inner.hard_link(from, to)
    }

    fn free_space(&self, at: &Location) -> bower_shared::Result<Option<u64>> {
        self.inner.free_space(at)
    }

    fn mounts(&self) -> bower_shared::Result<Vec<Mount>> {
        self.inner.mounts()
    }

    fn watch(&self, at: &Location, sink: WatchSink) -> bower_shared::Result<WatcherHandle> {
        self.inner.watch(at, sink)
    }
}

/// One submit that keeps each job until the test runs it.
#[derive(Default)]
struct CaptureSubmit {
    jobs: Mutex<Vec<IoJob>>,
}

impl CaptureSubmit {
    fn new() -> Self {
        Self::default()
    }

    fn take(&self) -> Vec<IoJob> {
        std::mem::take(&mut *self.jobs.lock().expect("the jobs lock"))
    }
}

impl IoSubmit for CaptureSubmit {
    fn submit(&self, job: IoJob) {
        self.jobs.lock().expect("the jobs lock").push(job);
    }
}

struct Fixture {
    state: AppState,
    storage: Arc<TestStorage>,
    storage_dyn: Arc<dyn Storage>,
    tasks: TaskEngine,
    notify: Notifier,
    preview: PreviewRules,
    io: CaptureSubmit,
}

impl Fixture {
    fn new(state: AppState) -> Self {
        let storage = Arc::new(TestStorage::new());
        let storage_dyn: Arc<dyn Storage> = storage.clone();
        let tasks = TaskEngine::new(1, Arc::clone(&storage_dyn));
        Self {
            state,
            storage,
            storage_dyn,
            tasks,
            notify: Notifier::new(),
            preview: PreviewRules::default(),
            io: CaptureSubmit::new(),
        }
    }

    fn with_context<T>(
        &mut self,
        answer: Option<&Answer>,
        step: impl FnOnce(&mut CmdCtx) -> T,
    ) -> T {
        let target = self.state.focus;
        let mut cx = CmdCtx {
            state: &mut self.state,
            storage: &self.storage_dyn,
            tasks: &self.tasks,
            notify: &self.notify,
            target,
            shell_template: "",
            terminal_template: "",
            opener_rules: &[],
            preview: &self.preview,
            favorite_prompt_dir: false,
            favorite_prompt_file: false,
            answer,
            io: &self.io,
        };
        step(&mut cx)
    }

    fn run(&mut self, command: &dyn Command, answer: Option<&Answer>) -> Outcome {
        self.with_context(answer, |cx| command.run(cx))
    }

    fn take_job(&mut self) -> (IoJob, (TabId, PaneId, SshSession, u64)) {
        let mut jobs = self.io.take();
        assert_eq!(jobs.len(), 1, "one IO job");
        let job = jobs.remove(0);
        let tag = (job.tab, job.pane, job.session, job.generation);
        (job, tag)
    }
}

fn remote_at(destination: &str, session: SshSession, path: impl AsRef<Path>) -> Location {
    Location::from_parts(
        Scheme::Ssh {
            destination: destination.to_string(),
            session,
        },
        path.as_ref().to_path_buf(),
    )
}

fn session_of(at: &Location) -> SshSession {
    match &at.scheme {
        Scheme::Ssh { session, .. } => *session,
        other => panic!("expected an SSH location, got {other:?}"),
    }
}

fn dir_entry(name: &str) -> Entry {
    let mut entry = Entry::file(name);
    entry.kind = Kind::Dir;
    entry
}

fn remote_tab(
    tab_id: u64,
    pane_id: u64,
    destination: &str,
    session: SshSession,
    path: &Path,
    entries: Vec<Entry>,
) -> Tab {
    let at = remote_at(destination, session, path);
    let mut listing = Listing::empty(at, 7);
    listing.entries = Arc::from(entries);
    let mut tab = Tab::new(TabId(tab_id), Pane::new(PaneId(pane_id), listing));
    tab.ssh_sessions.insert(
        session,
        SshSessionEntry {
            destination: destination.to_string(),
            state: SshState::Ready,
        },
    );
    tab
}

/// A two-tab remote fixture on the target tab with one register item.
fn two_tab_fixture(
    source: &tempfile::TempDir,
    target: &tempfile::TempDir,
    register: (Location, bool),
) -> Fixture {
    let (item, cut) = register;
    let tab1 = remote_tab(1, 1, "box", SshSession(10), source.path(), Vec::new());
    let tab2 = remote_tab(2, 2, "box", SshSession(20), target.path(), Vec::new());
    let mut state = AppState::new(tab1);
    state.tabs.push(tab2);
    state.active = 1;
    state.focus = FocusId::Pane(PaneId(2));
    if cut {
        state.register.set_cut(vec![item]);
    } else {
        state.register.set_yank(vec![item]);
    }
    Fixture::new(state)
}

#[test]
fn ssh_route_paste_rebinds_two_tabs_to_active() {
    let source = tempfile::tempdir().expect("the source folder");
    let target = tempfile::tempdir().expect("the target folder");
    let first = remote_at("box", SshSession(10), source.path());
    let mut fixture = two_tab_fixture(&source, &target, (first.join("a.txt"), false));
    fixture
        .storage
        .write(&Location::new_local(source.path().join("a.txt")), b"a")
        .expect("write the source");

    assert_eq!(fixture.run(&FilePaste, None), Outcome::Handled);
    assert_eq!(
        fixture.storage.calls(),
        0,
        "the window thread reads no remote path"
    );
    let (job, tag) = fixture.take_job();
    assert_eq!(tag, (TabId(2), PaneId(2), SshSession(20), 7));
    let reply = (job.work)();
    let IoReply::Plan {
        tab,
        pane,
        session,
        plan,
        generation,
    } = reply
    else {
        panic!("expected a plan reply, got {reply:?}");
    };
    assert_eq!((tab, pane, session, generation), tag);
    assert_eq!(plan.kind, PlanKind::Copy);
    assert_eq!(plan.items.len(), 1);
    let item = &plan.items[0];
    assert_eq!(session_of(&item.from), SshSession(20));
    assert_eq!(session_of(&item.to), SshSession(20));
    assert_eq!(item.from.path, source.path().join("a.txt"));
    assert_eq!(item.to.path, target.path().join("a.txt"));
    assert_eq!(fixture.state.register.items, vec![item.from.clone()]);
    assert_eq!(fixture.state.tabs[0].ssh_sessions.len(), 1);
    assert_eq!(fixture.state.tabs[1].ssh_sessions.len(), 1);
}

#[test]
fn ssh_route_paste_uses_no_other_tab_session() {
    let source = tempfile::tempdir().expect("the source folder");
    let target = tempfile::tempdir().expect("the target folder");
    let tab1 = remote_tab(1, 1, "box", SshSession(10), source.path(), Vec::new());
    let tab2 = Tab::new(
        TabId(2),
        Pane::new(
            PaneId(2),
            Listing::empty(Location::new_local(target.path()), 1),
        ),
    );
    let mut state = AppState::new(tab1);
    state.tabs.push(tab2);
    state.active = 1;
    state.focus = FocusId::Pane(PaneId(2));
    state.register.set_yank(vec![remote_at(
        "box",
        SshSession(10),
        source.path().join("a.txt"),
    )]);
    let mut fixture = Fixture::new(state);
    fixture
        .storage
        .write(&Location::new_local(source.path().join("a.txt")), b"a")
        .expect("write the source");

    assert_eq!(fixture.run(&FilePaste, None), Outcome::Handled);
    assert_eq!(fixture.storage.calls(), 0);
    let (job, tag) = fixture.take_job();
    assert_eq!(tag.0, TabId(2));
    assert_eq!(tag.1, PaneId(2));
    assert_ne!(tag.2, SshSession(10));
    assert_ne!(tag.2, bower_shared::UNBOUND);
    assert!(
        fixture.state.tabs[1].ssh_sessions.contains_key(&tag.2),
        "the active tab owns the paste session"
    );
    assert_eq!(fixture.state.tabs[0].ssh_sessions.len(), 1);
    assert_eq!(
        fixture.state.tabs[0]
            .ssh_sessions
            .get(&SshSession(10))
            .expect("the first tab session")
            .state,
        SshState::Ready
    );
    let reply = (job.work)();
    let IoReply::Plan { session, plan, .. } = reply else {
        panic!("expected a plan reply, got {reply:?}");
    };
    assert_eq!(session, tag.2);
    let item = &plan.items[0];
    assert_eq!(session_of(&item.from), tag.2);
    assert!(!matches!(item.to.scheme, Scheme::Ssh { .. }));
    for stat in fixture.storage.stats() {
        assert_ne!(session_of_maybe(&stat), Some(SshSession(10)));
    }
}

fn session_of_maybe(at: &Location) -> Option<SshSession> {
    match &at.scheme {
        Scheme::Ssh { session, .. } => Some(*session),
        Scheme::Local | Scheme::Archive { .. } => None,
    }
}

#[test]
fn ssh_route_cut_and_other_pane_rebind_active_tab() {
    let source = tempfile::tempdir().expect("the source folder");
    let target = tempfile::tempdir().expect("the target folder");
    let tab1 = remote_tab(1, 1, "box", SshSession(10), source.path(), Vec::new());
    let mut tab2 = remote_tab(2, 2, "box", SshSession(20), target.path(), Vec::new());
    let other = tab2.split(Axis::Horizontal, 0.5).expect("the tab splits");
    let other_at = remote_at("box", SshSession(20), target.path());
    let pane = tab2.panes.get_mut(&other).expect("the other pane");
    pane.at = other_at.clone();
    pane.listing = Listing::empty(other_at, 1);
    let mut state = AppState::new(tab1);
    state.tabs.push(tab2);
    state.active = 1;
    state.focus = FocusId::Pane(PaneId(2));
    let source_file = remote_at("box", SshSession(10), source.path().join("a.txt"));
    state.marks.insert(source_file);
    let mut fixture = Fixture::new(state);
    fixture
        .storage
        .write(&Location::new_local(source.path().join("a.txt")), b"a")
        .expect("write the source");
    let clipboard = StubClipboard::default();

    let outcome = fixture.with_context(None, |cx| fill_register(cx, true, &clipboard));
    assert_eq!(outcome, Outcome::Handled);
    assert!(
        clipboard.written().is_empty(),
        "the clipboard stays local only"
    );
    assert!(fixture.state.register.cut);
    assert_eq!(session_of(&fixture.state.register.items[0]), SshSession(20));

    fixture.state.marks.clear();
    fixture.state.marks.insert(remote_at(
        "box",
        SshSession(10),
        source.path().join("a.txt"),
    ));
    assert_eq!(fixture.run(&PasteCopy, None), Outcome::Handled);
    assert_eq!(fixture.storage.calls(), 0);
    let (job, tag) = fixture.take_job();
    assert_eq!(tag.0, TabId(2));
    assert_eq!(tag.1, PaneId(2));
    assert_eq!(tag.2, SshSession(20));
    let reply = (job.work)();
    let IoReply::Plan { plan, .. } = reply else {
        panic!("expected a plan reply, got {reply:?}");
    };
    assert_eq!(plan.kind, PlanKind::Copy);
    let item = &plan.items[0];
    assert_eq!(session_of(&item.from), SshSession(20));
    assert_eq!(session_of(&item.to), SshSession(20));
    assert_eq!(item.to.path, target.path().join("a.txt"));
    assert_eq!(fixture.state.tabs[0].ssh_sessions.len(), 1);
    assert_eq!(fixture.state.tabs[1].ssh_sessions.len(), 1);
}

#[test]
fn ssh_route_remote_move_submits_read_job() {
    let root = tempfile::tempdir().expect("the remote folder");
    let child = root.path().join("child");
    let mut fixture = Fixture::new(AppState::new(remote_tab(
        1,
        1,
        "box",
        SshSession(5),
        root.path(),
        vec![dir_entry("child")],
    )));
    fixture
        .storage
        .create_dir(&Location::new_local(&child))
        .expect("make the child folder");
    fixture
        .storage
        .write(&Location::new_local(child.join("inside.txt")), b"x")
        .expect("write the inner file");
    fixture.state.focus = FocusId::Pane(PaneId(1));

    assert_eq!(fixture.run(&PaneEnter, None), Outcome::Handled);
    assert_eq!(
        fixture.storage.calls(),
        0,
        "the window thread reads no remote path"
    );
    let (job, tag) = fixture.take_job();
    assert_eq!(tag, (TabId(1), PaneId(1), SshSession(5), 7));
    let reply = (job.work)();
    let IoReply::Listing {
        tab,
        pane,
        session,
        at,
        listing,
        generation,
    } = reply
    else {
        panic!("expected a listing reply, got {reply:?}");
    };
    assert_eq!((tab, pane, session, generation), tag);
    assert_eq!(session_of(&at), SshSession(5));
    assert_eq!(at.path, child);
    assert_eq!(
        listing
            .entries
            .iter()
            .map(|entry| entry.name_lossy().into_owned())
            .collect::<Vec<_>>(),
        vec!["inside.txt".to_string()]
    );
    assert_eq!(fixture.storage.reads().len(), 1);
}

#[test]
fn ssh_route_remote_rename_builds_plan_in_worker() {
    let root = tempfile::tempdir().expect("the remote folder");
    let mut fixture = Fixture::new(AppState::new(remote_tab(
        1,
        1,
        "box",
        SshSession(7),
        root.path(),
        vec![Entry::file("old.txt")],
    )));
    fixture
        .storage
        .write(&Location::new_local(root.path().join("old.txt")), b"old")
        .expect("write the source");
    fixture.state.focus = FocusId::Pane(PaneId(1));
    let answer = Answer::new("Rename old.txt to:", "new.txt");

    assert_eq!(fixture.run(&FileRename, Some(&answer)), Outcome::Handled);
    assert_eq!(
        fixture.storage.calls(),
        0,
        "the window thread reads no remote path"
    );
    assert!(fixture.tasks.snapshot().is_empty());
    let (job, tag) = fixture.take_job();
    assert_eq!(tag, (TabId(1), PaneId(1), SshSession(7), 7));
    let reply = (job.work)();
    let IoReply::Plan { session, plan, .. } = reply else {
        panic!("expected a plan reply, got {reply:?}");
    };
    assert_eq!(session, SshSession(7));
    assert_eq!(plan.kind, PlanKind::Move);
    assert_eq!(plan.items.len(), 1);
    let item = &plan.items[0];
    assert_eq!(session_of(&item.from), SshSession(7));
    assert_eq!(session_of(&item.to), SshSession(7));
    assert_eq!(item.from.path, root.path().join("old.txt"));
    assert_eq!(item.to.path, root.path().join("new.txt"));
    assert_eq!(fixture.storage.stats()[0], item.to);
}

#[test]
fn ssh_route_tab_new_submits_remote_read_pane() {
    let root = tempfile::tempdir().expect("the remote folder");
    let mut fixture = Fixture::new(AppState::new(remote_tab(
        1,
        1,
        "box",
        SshSession(5),
        root.path(),
        vec![Entry::file("a.txt")],
    )));
    fixture
        .storage
        .write(&Location::new_local(root.path().join("a.txt")), b"a")
        .expect("write the source");
    fixture.state.focus = FocusId::Pane(PaneId(1));

    assert_eq!(fixture.run(&TabNew, None), Outcome::Handled);
    assert_eq!(fixture.storage.calls(), 0);
    let (job, tag) = fixture.take_job();
    assert_eq!(tag.0, TabId(2));
    assert_eq!(tag.1, PaneId(2));
    assert_eq!(tag.2, SshSession(1));
    assert_ne!(tag.2, SshSession(5));
    assert_eq!(fixture.state.tabs[0].ssh_sessions.len(), 1);
    assert_eq!(fixture.state.tabs[1].ssh_sessions.len(), 1);
    let reply = (job.work)();
    let IoReply::Listing {
        session,
        at,
        listing,
        ..
    } = reply
    else {
        panic!("expected a listing reply, got {reply:?}");
    };
    assert_eq!(session, SshSession(1));
    assert_eq!(at.path, root.path());
    assert_eq!(listing.entries.len(), 1);
}

#[test]
fn ssh_route_rejects_unsupported_remote_scheme() {
    let root = tempfile::tempdir().expect("the remote folder");
    let mut fixture = Fixture::new(AppState::new(remote_tab(
        1,
        1,
        "box",
        SshSession(4),
        root.path(),
        vec![Entry::file("a.txt")],
    )));
    fixture.state.focus = FocusId::Pane(PaneId(1));

    let outcome = fixture.run(&FileCompress, None);
    assert!(
        matches!(outcome, Outcome::Rejected(ref reason) if reason.contains("remote scheme")),
        "{outcome:?}"
    );
    assert!(fixture.tasks.snapshot().is_empty());
    assert!(fixture.io.take().is_empty());
    assert_eq!(fixture.storage.calls(), 0);
}

#[test]
fn ssh_route_system_clipboard_rejects_a_remote_scheme() {
    let root = tempfile::tempdir().expect("the local folder");
    let mut fixture = Fixture::new(AppState::new(Tab::new(
        TabId(1),
        Pane::new(
            PaneId(1),
            Listing::empty(Location::new_local(root.path()), 1),
        ),
    )));
    fixture.state.focus = FocusId::Pane(PaneId(1));
    let clipboard = StubClipboard::with_text("ssh://box/home/a.txt\n");

    let outcome = fixture.with_context(None, |cx| paste(cx, &clipboard));
    assert!(
        matches!(outcome, Outcome::Rejected(ref reason) if reason.contains("no local file")),
        "{outcome:?}"
    );
    let notices = fixture.notify.snapshot();
    assert_eq!(notices.len(), 1);
    assert!(notices[0].text.contains("not local"));
    assert!(fixture.tasks.snapshot().is_empty());
    assert!(fixture.io.take().is_empty());
    assert_eq!(fixture.storage.calls(), 0);
}

#[test]
fn ssh_route_stale_reply_is_dropped() {
    let root = tempfile::tempdir().expect("the remote folder");
    let child = root.path().join("child");
    let mut fixture = Fixture::new(AppState::new(remote_tab(
        1,
        1,
        "box",
        SshSession(9),
        root.path(),
        vec![dir_entry("child")],
    )));
    fixture
        .storage
        .create_dir(&Location::new_local(&child))
        .expect("make the child folder");
    fixture.state.focus = FocusId::Pane(PaneId(1));

    assert_eq!(fixture.run(&PaneEnter, None), Outcome::Handled);
    let (job, tag) = fixture.take_job();
    let reply = (job.work)();
    assert!(reply.clone().accept(tag.0, tag.1, tag.2, tag.3).is_some());
    assert!(
        reply
            .clone()
            .accept(tag.0, tag.1, tag.2, tag.3 + 1)
            .is_none(),
        "a newer generation drops the reply"
    );
    assert!(
        reply
            .clone()
            .accept(TabId(2), tag.1, tag.2, tag.3)
            .is_none(),
        "another tab drops the reply"
    );
    assert!(
        reply.accept(tag.0, tag.1, SshSession(10), tag.3).is_none(),
        "another session drops the reply"
    );
}

#[test]
fn ask_each_is_not_a_conflict_policy() {
    use crate::commands::common::{conflict_choice_of, conflict_policy_of};
    use crate::plan::ConflictChoice;

    assert_eq!(conflict_policy_of("replace"), Some(ConflictPolicy::Replace));
    assert_eq!(
        conflict_policy_of("keep both"),
        Some(ConflictPolicy::KeepBoth)
    );
    assert_eq!(
        conflict_policy_of("keep-both"),
        Some(ConflictPolicy::KeepBoth)
    );
    assert_eq!(conflict_policy_of("skip"), Some(ConflictPolicy::Skip));
    assert_eq!(conflict_policy_of("ask each"), None);
    assert_eq!(conflict_policy_of("ask-each"), None);
    assert_eq!(
        conflict_choice_of("replace"),
        Some(ConflictChoice {
            policy: ConflictPolicy::Replace,
            apply_all: false,
        })
    );
    assert_eq!(
        conflict_choice_of("keep-both:all"),
        Some(ConflictChoice {
            policy: ConflictPolicy::KeepBoth,
            apply_all: true,
        })
    );
    assert_eq!(
        conflict_choice_of("skip:all"),
        Some(ConflictChoice {
            policy: ConflictPolicy::Skip,
            apply_all: true,
        })
    );
    assert_eq!(
        conflict_choice_of("replace:all"),
        Some(ConflictChoice {
            policy: ConflictPolicy::Replace,
            apply_all: true,
        })
    );
    assert_eq!(conflict_choice_of("ask each"), None);
}

#[test]
fn ssh_route_remote_move_paste_prompts_before_submitting() {
    let source = tempfile::tempdir().expect("the source folder");
    let target = tempfile::tempdir().expect("the target folder");
    let source_at = remote_at("box", SshSession(10), source.path().join("a.txt"));
    let mut fixture = two_tab_fixture(&source, &target, (source_at.clone(), true));
    fixture
        .storage
        .write(&Location::new_local(source.path().join("a.txt")), b"a")
        .expect("write the source");
    fixture
        .storage
        .write(&Location::new_local(target.path().join("a.txt")), b"b")
        .expect("write the target conflict");
    let expected = ConflictPrompt {
        source: remote_at("box", SshSession(20), source.path().join("a.txt")),
        target: remote_at("box", SshSession(20), target.path().join("a.txt")),
        source_size: None,
        source_mtime: None,
        target_size: None,
        target_mtime: None,
        remaining: 1,
    };
    let prompt = conflict_label(&expected);

    assert_eq!(fixture.run(&FilePaste, None), Outcome::Conflict(expected));
    assert_eq!(fixture.storage.calls(), 0);
    assert!(fixture.io.take().is_empty());

    let invalid = Answer::new(&prompt, "ask each");
    assert_eq!(
        fixture.run(&FilePaste, Some(&invalid)),
        Outcome::rejected("the answer names no conflict policy")
    );
    assert_eq!(fixture.storage.calls(), 0);
    assert!(fixture.io.take().is_empty());

    let resolved = Answer::new(&prompt, "keep-both:all");
    assert_eq!(fixture.run(&FilePaste, Some(&resolved)), Outcome::Handled);
    assert_eq!(fixture.storage.calls(), 0);
    let (job, tag) = fixture.take_job();
    assert_eq!(tag, (TabId(2), PaneId(2), SshSession(20), 7));
    let reply = (job.work)();
    let IoReply::Plan { plan, .. } = reply else {
        panic!("expected a plan reply, got {reply:?}");
    };
    assert_eq!(plan.kind, PlanKind::Move);
    assert_eq!(plan.items.len(), 1);
    assert_eq!(plan.items[0].policy, ConflictPolicy::Replace);
    assert_eq!(plan.items[0].to.path, target.path().join("a (1).txt"));
}
