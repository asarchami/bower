//! Shared command test fixtures.

use std::ops::Range;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use bower_config::config::OpenerRule;
use bower_fs::undo::{Journal, JournalItem, JournalKind, NewRecord, SchemeTag, WireLocation};
use bower_fs::{BoxReader, Local, Mount, Progress, Storage, WatchSink, WatcherHandle};
use bower_shared::{
    BowerError, CancelToken, Entry, ErrorKind, IconId, Listing, Location, PaneId, Result, Scheme,
    TabId,
};

use crate::Answer;
use crate::FocusId;
use crate::commands::*;
use crate::layout::{Axis, Pane, Tab};
use crate::notifier::{Notice, Notifier};
use crate::plan::{ConflictPolicy, Plan, PlanItem, PlanKind};
use crate::preview::{self};
use crate::register::{Clipboard, ClipboardFiles, gnome_copied_files, parse_uri_list, uri_list};
use crate::state::{AppState, Place, PlaceKind};
use crate::task::{TaskEngine, TaskState, TaskView};
use crate::{CmdCtx, Command, Outcome};

/// The size of the test file.
pub(super) const MIB: u64 = 1024 * 1024;

/// The timeout of one test wait.
pub(super) const TIMEOUT: Duration = Duration::from_secs(30);

/// Forward the named `Storage` methods to `self.inner`.
macro_rules! forward_storage {
    ($($name:ident),* $(,)?) => {
        $(forward_storage_method!($name);)*
    };
}

/// Forward one `Storage` method to `self.inner`.
macro_rules! forward_storage_method {
    (read_dir) => {
        fn read_dir(&self, at: &Location) -> Result<Listing> {
            self.inner.read_dir(at)
        }
    };
    (stat) => {
        fn stat(&self, at: &Location) -> Result<Entry> {
            self.inner.stat(at)
        }
    };
    (read_prefix) => {
        fn read_prefix(&self, at: &Location, max: u64) -> Result<Vec<u8>> {
            self.inner.read_prefix(at, max)
        }
    };
    (read) => {
        fn read(&self, at: &Location, range: Range<u64>) -> Result<BoxReader> {
            self.inner.read(at, range)
        }
    };
    (write) => {
        fn write(&self, at: &Location, data: &[u8]) -> Result<()> {
            self.inner.write(at, data)
        }
    };
    (create_dir) => {
        fn create_dir(&self, at: &Location) -> Result<()> {
            self.inner.create_dir(at)
        }
    };
    (create_file) => {
        fn create_file(&self, at: &Location) -> Result<()> {
            self.inner.create_file(at)
        }
    };
    (remove) => {
        fn remove(&self, at: &Location) -> Result<()> {
            self.inner.remove(at)
        }
    };
    (trash) => {
        fn trash(&self, at: &Location) -> Result<()> {
            self.inner.trash(at)
        }
    };
    (rename) => {
        fn rename(&self, from: &Location, to: &Location) -> Result<()> {
            self.inner.rename(from, to)
        }
    };
    (copy) => {
        fn copy(
            &self,
            from: &Location,
            to: &Location,
            watch: Progress,
            cancel: &CancelToken,
        ) -> Result<()> {
            self.inner.copy(from, to, watch, cancel)
        }
    };
    (symlink) => {
        fn symlink(&self, target: &Location, at: &Location) -> Result<()> {
            self.inner.symlink(target, at)
        }
    };
    (hard_link) => {
        fn hard_link(&self, from: &Location, to: &Location) -> Result<()> {
            self.inner.hard_link(from, to)
        }
    };
    (free_space) => {
        fn free_space(&self, at: &Location) -> Result<Option<u64>> {
            self.inner.free_space(at)
        }
    };
    (mounts) => {
        fn mounts(&self) -> Result<Vec<Mount>> {
            self.inner.mounts()
        }
    };
    (watch) => {
        fn watch(&self, at: &Location, sink: WatchSink) -> Result<WatcherHandle> {
            self.inner.watch(at, sink)
        }
    };
}

/// One command test run with one state, storage, and task engine.
pub(super) struct TestRun {
    /// The app state of the run.
    pub(super) state: AppState,
    /// The storage of the run.
    pub(super) storage: Arc<dyn Storage>,
    /// The task engine of the run.
    pub(super) tasks: TaskEngine,
    /// The `[shell]` template of the run (R-37).
    shell_template: &'static str,
    /// The `[terminal]` template of the run (R-37, D-16).
    terminal_template: &'static str,
    /// True when `sidebar:favorite-add` asks for a name (R-169, D-165).
    favorite_prompt_dir: bool,
    /// True when `file:favorite-add` asks for a name (R-170, D-165).
    favorite_prompt_file: bool,
}

impl TestRun {
    /// One run over `state` with a local storage and a fresh task engine.
    pub(super) fn new(state: AppState) -> Self {
        let storage: Arc<dyn Storage> = Arc::new(Local::new());
        Self::with_storage(state, storage)
    }

    /// One run over `state` and `storage` with a fresh task engine.
    pub(super) fn with_storage(state: AppState, storage: Arc<dyn Storage>) -> Self {
        let tasks = TaskEngine::new(1, Arc::clone(&storage));
        Self::with_parts(state, storage, tasks)
    }

    /// One run over `state` and `storage` with the undo journal in `home` (R-128).
    pub(super) fn with_journal(state: AppState, storage: Arc<dyn Storage>, home: &Path) -> Self {
        let tasks = engine_with_journal(&storage, home);
        Self::with_parts(state, storage, tasks)
    }

    /// One run over `state`, `storage`, and `tasks`.
    pub(super) fn with_parts(
        state: AppState,
        storage: Arc<dyn Storage>,
        tasks: TaskEngine,
    ) -> Self {
        Self {
            state,
            storage,
            tasks,
            shell_template: "",
            terminal_template: "",
            favorite_prompt_dir: false,
            favorite_prompt_file: false,
        }
    }

    /// Set the `[shell]` and `[terminal]` templates of the run.
    pub(super) fn templates(mut self, shell: &'static str, terminal: &'static str) -> Self {
        self.shell_template = shell;
        self.terminal_template = terminal;
        self
    }

    /// Make the favorite add commands ask for a name (R-169, R-170).
    pub(super) fn favorite_prompts(mut self, prompt_dir: bool, prompt_file: bool) -> Self {
        self.favorite_prompt_dir = prompt_dir;
        self.favorite_prompt_file = prompt_file;
        self
    }

    /// Run `command` with the default test context.
    pub(super) fn run(&mut self, command: &dyn Command) -> Outcome {
        self.run_context(RunConfig::default(), |cx| command.run(cx))
            .0
    }

    /// Run `command` with `rules` as the opener rules (R-36).
    pub(super) fn with_rules(&mut self, command: &dyn Command, rules: &[OpenerRule]) -> Outcome {
        let config = RunConfig {
            rules,
            ..RunConfig::default()
        };
        self.run_context(config, |cx| command.run(cx)).0
    }

    /// Run `command` with the answer to its prompt (R-70).
    ///
    /// The focus moves to pane one as the view does (R-27).
    pub(super) fn with_answer(
        &mut self,
        command: &dyn Command,
        prompt: &str,
        text: &str,
    ) -> Outcome {
        self.state.focus = FocusId::Pane(PaneId(1));
        let answer = Answer::new(prompt, text);
        let config = RunConfig {
            answer: Some(&answer),
            ..RunConfig::default()
        };
        self.run_context(config, |cx| command.run(cx)).0
    }

    /// Run `step` over one command context with the given answer (R-70).
    pub(super) fn with_context<T>(
        &mut self,
        answer: Option<&Answer>,
        step: impl FnOnce(&mut CmdCtx) -> T,
    ) -> T {
        let config = RunConfig {
            answer,
            ..RunConfig::default()
        };
        self.run_context(config, step).0
    }

    /// Run one file step with a clipboard and give the outcome and notices (R-111).
    pub(super) fn with_clipboard(
        &mut self,
        clipboard: &dyn Clipboard,
        step: impl FnOnce(&mut CmdCtx, &dyn Clipboard) -> Outcome,
    ) -> (Outcome, Vec<Notice>) {
        self.run_context(RunConfig::default(), |cx| step(cx, clipboard))
    }

    fn run_context<T>(
        &mut self,
        config: RunConfig<'_>,
        step: impl FnOnce(&mut CmdCtx) -> T,
    ) -> (T, Vec<Notice>) {
        let target = self.state.focus;
        let notify = Notifier::new();
        let preview_rules = preview::PreviewRules::default();
        let io = crate::io::InlineSubmit::new();
        let mut cx = CmdCtx {
            state: &mut self.state,
            storage: &self.storage,
            tasks: &self.tasks,
            notify: &notify,
            target,
            shell_template: self.shell_template,
            terminal_template: self.terminal_template,
            opener_rules: config.rules,
            preview: &preview_rules,
            favorite_prompt_dir: self.favorite_prompt_dir,
            favorite_prompt_file: self.favorite_prompt_file,
            answer: config.answer,
            io: &io,
        };
        let value = step(&mut cx);
        (value, notify.snapshot())
    }
}

/// The opener rules and the answer of one run context.
#[derive(Default)]
struct RunConfig<'a> {
    rules: &'a [OpenerRule],
    answer: Option<&'a Answer>,
}

/// One state with one pane at `/tmp`.
pub(super) fn state() -> AppState {
    let at = Location::new_local("/tmp");
    let pane = Pane::new(PaneId(1), Listing::empty(at, 0));
    AppState::new(Tab::new(TabId(1), pane))
}

/// One archive location inside `container` at the archive root.
pub(super) fn archive_root(container: &str) -> Location {
    Location::from_parts(
        Scheme::Archive {
            container: PathBuf::from(container),
        },
        PathBuf::from("/"),
    )
}

/// One plan with one copy from `dir/from` to `dir/to`.
pub(super) fn one_copy(dir: &Path, from: &str, to: &str) -> Plan {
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
pub(super) struct GateStorage {
    inner: Local,
    entered: Mutex<bool>,
    entered_wake: Condvar,
    release: Mutex<bool>,
    release_wake: Condvar,
}

impl GateStorage {
    /// One gate over a local storage.
    pub(super) fn new() -> Self {
        Self {
            inner: Local::new(),
            entered: Mutex::new(false),
            entered_wake: Condvar::new(),
            release: Mutex::new(false),
            release_wake: Condvar::new(),
        }
    }

    /// Wait until a worker starts the first copy.
    pub(super) fn wait_entered(&self) {
        let mut entered = self.entered.lock().expect("the entered lock");
        while !*entered {
            entered = self.entered_wake.wait(entered).expect("the entered wait");
        }
    }

    /// Let the held copy continue.
    pub(super) fn release(&self) {
        let mut release = self.release.lock().expect("the release lock");
        *release = true;
        self.release_wake.notify_all();
    }
}

impl Storage for GateStorage {
    fn copy(
        &self,
        from: &Location,
        to: &Location,
        watch: Progress,
        cancel: &CancelToken,
    ) -> Result<()> {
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
        self.inner.copy(from, to, watch, cancel)
    }

    #[rustfmt::skip]
    forward_storage!(read_dir, stat, read_prefix, read, write, create_dir, create_file, remove, trash, rename, symlink, hard_link, free_space, mounts, watch);
}

/// One listing of `names` in the directory `at`.
pub(super) fn listing_of(at: &Path, names: &[&str]) -> Listing {
    Listing {
        at: Location::new_local(at),
        entries: Arc::from(
            names
                .iter()
                .map(|name| Entry::file(*name))
                .collect::<Vec<Entry>>(),
        ),
        generation: 1,
        readable: true,
        truncated: false,
    }
}

/// One state with one pane at `at` and one listing of `names`.
pub(super) fn pane_state(at: &Path, names: &[&str]) -> AppState {
    let pane = Pane::new(PaneId(1), listing_of(at, names));
    AppState::new(Tab::new(TabId(1), pane))
}

/// Move the focused pane of `state` to `at`.
pub(super) fn set_focused_at(state: &mut AppState, at: Location) {
    state
        .active_tab_mut()
        .expect("the active tab")
        .focused_mut()
        .expect("the focused pane")
        .at = at;
}

/// Move one pane to `at` and give it an empty listing there.
pub(super) fn place_pane(tab: &mut Tab, id: PaneId, at: &Path) {
    let pane = tab.panes.get_mut(&id).expect("the tab holds the pane");
    pane.at = Location::new_local(at);
    pane.listing = Listing::empty(pane.at.clone(), 1);
    pane.cursor = 0;
}

/// Write one file of `size` bytes and give its location.
pub(super) fn write_file(storage: &dyn Storage, dir: &Path, name: &str, size: usize) -> Location {
    let at = Location::new_local(dir.join(name));
    storage
        .write(&at, &vec![3u8; size])
        .expect("write the test file");
    at
}

/// Create one sub directory `name` in `dir` and give its path.
pub(super) fn sub_dir(storage: &dyn Storage, dir: &Path, name: &str) -> PathBuf {
    let sub = dir.join(name);
    storage
        .create_dir(&Location::new_local(&sub))
        .expect("make the test directory");
    sub
}

/// Write one empty test file at `at`.
pub(super) fn touch_row(storage: &dyn Storage, at: &Path) {
    storage
        .write(&Location::new_local(at), b"")
        .expect("write the test row");
}

/// One pane state at `target` with two marked source files.
pub(super) fn marked_state(
    sources: &Path,
    target: &Path,
    storage: &Arc<dyn Storage>,
) -> (AppState, Location, Location) {
    let mut state = pane_state(target, &["a.txt", "b.txt"]);
    let first = write_file(&**storage, sources, "a.txt", 3);
    let second = write_file(&**storage, sources, "b.txt", 5);
    state.marks.insert(first.clone());
    state.marks.insert(second.clone());
    (state, first, second)
}

/// One clipboard and the outcome of one yank over two marked files.
pub(super) fn yank_two(run: &mut TestRun, cut: bool) -> (StubClipboard, Outcome) {
    let clipboard = StubClipboard::default();
    let (outcome, _) = run.with_clipboard(&clipboard, |cx, clip| fill_register(cx, cut, clip));
    (clipboard, outcome)
}

/// The text of one open request, with the arguments joined by a space.
pub(super) fn open_text(state: &AppState) -> String {
    state
        .open_request
        .as_ref()
        .expect("the run asks for an open request")
        .args
        .join(" ")
}

/// Run one yank or cut step and one paste step over two marks, and give
/// the mark count after the paste.
pub(super) fn marks_after_one_run(cut: bool) -> usize {
    let sources = tempfile::tempdir().expect("the source directory");
    let target = tempfile::tempdir().expect("the target directory");
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    let (state, _, _) = marked_state(sources.path(), target.path(), &storage);
    let mut run = TestRun::with_storage(state, storage);
    let (clipboard, outcome) = yank_two(&mut run, cut);
    assert_eq!(outcome, Outcome::Handled);
    assert_eq!(
        run.with_clipboard(&clipboard, |cx, clip| paste(cx, clip)).0,
        Outcome::Handled
    );
    let id = run.tasks.snapshot()[0].id;
    run.tasks.wait(id, TIMEOUT).expect("the task ends");
    run.state.marks.len()
}

#[derive(Default)]
/// One clipboard stub with a fixed text or file paste and no child process
/// (R-111, D-2).
pub(super) struct StubClipboard {
    text: Option<String>,
    files: Option<ClipboardFiles>,
    written: Mutex<Vec<String>>,
}

impl StubClipboard {
    /// One clipboard that answers `text`.
    pub(super) fn with_text(text: &str) -> Self {
        Self {
            text: Some(text.to_string()),
            ..Self::default()
        }
    }

    /// One clipboard that answers one file paste with a cut flag (D-2).
    pub(super) fn with_files(items: Vec<Location>, cut: bool) -> Self {
        Self {
            files: Some(ClipboardFiles {
                items,
                skipped: Vec::new(),
                cut,
            }),
            ..Self::default()
        }
    }

    /// The texts that the test wrote, in call order.
    pub(super) fn written(&self) -> Vec<String> {
        self.written.lock().expect("the written lock").clone()
    }
}

impl Clipboard for StubClipboard {
    fn copy(&self, text: &str) -> Result<Option<()>> {
        self.written
            .lock()
            .expect("the written lock")
            .push(text.to_string());
        Ok(Some(()))
    }

    fn paste(&self) -> Result<Option<String>> {
        Ok(self.text.clone())
    }

    fn copy_files(&self, items: &[Location], cut: bool) -> Result<Option<()>> {
        let text = if cut {
            gnome_copied_files(items, true)
        } else {
            uri_list(items)
        };
        self.copy(&text)
    }

    fn paste_files(&self) -> Result<Option<ClipboardFiles>> {
        if let Some(files) = &self.files {
            return Ok(Some(files.clone()));
        }
        let Some(text) = self.paste()? else {
            return Ok(None);
        };
        let (items, skipped) = parse_uri_list(&text);
        Ok(Some(ClipboardFiles {
            items,
            skipped,
            cut: false,
        }))
    }
}

/// One engine with the undo journal of a temp state home (R-128).
pub(super) fn engine_with_journal(storage: &Arc<dyn Storage>, home: &Path) -> TaskEngine {
    let journal = Journal::load(Some(home.to_path_buf())).expect("the journal");
    TaskEngine::new(1, Arc::clone(storage)).attach_journal(journal)
}

/// Wait for the newest task and assert that it ends `Done` (N-16).
pub(super) fn wait_last_done(tasks: &TaskEngine) -> TaskView {
    let views = tasks.snapshot();
    let id = views.last().expect("one task").id;
    let view = tasks.wait(id, TIMEOUT).expect("the task ends");
    assert_eq!(view.state, TaskState::Done);
    view
}

/// The journal form of one local location (D-117).
pub(super) fn wire(at: &Location) -> WireLocation {
    WireLocation {
        scheme: SchemeTag::Local,
        container: None,
        path: at.path.as_os_str().as_bytes().to_vec(),
    }
}

/// One journal item with the given size and mtime.
pub(super) fn wire_item(
    from: &Location,
    to: Option<&Location>,
    size: u64,
    at: i128,
) -> JournalItem {
    JournalItem {
        from: wire(from),
        to: to.map(wire),
        backup: None,
        size,
        mtime_ns: at,
        inode: 0,
        old: None,
        new: None,
    }
}

/// The fingerprint of one location as the journal keeps it (D-99).
pub(super) fn fingerprint(storage: &dyn Storage, at: &Location) -> (u64, i128) {
    let entry = storage.stat(at).expect("the test stat");
    let mtime = entry
        .modified
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|since| since.as_nanos() as i128)
        .unwrap_or(0);
    (entry.size, mtime)
}

/// One state over an empty pane at `dir`.
pub(super) fn empty_state(dir: &Path) -> AppState {
    let at = Location::new_local(dir);
    AppState::new(Tab::new(
        TabId(1),
        Pane::new(PaneId(1), Listing::empty(at, 0)),
    ))
}

/// One storage that records each copy pair and each trash call, then
/// passes the call to `Local`.
pub(super) struct RecordStorage {
    inner: Local,
    copies: Mutex<Vec<(Location, Location)>>,
    removes: Mutex<Vec<Location>>,
    restores: Mutex<Vec<Vec<Location>>>,
    restore_error: Mutex<Option<String>>,
    empties: Mutex<usize>,
    read_dir_override: Mutex<Option<Result<Listing>>>,
}

impl RecordStorage {
    /// One record storage over a local storage.
    pub(super) fn new() -> Self {
        Self {
            inner: Local::new(),
            copies: Mutex::new(Vec::new()),
            removes: Mutex::new(Vec::new()),
            restores: Mutex::new(Vec::new()),
            restore_error: Mutex::new(None),
            empties: Mutex::new(0),
            read_dir_override: Mutex::new(None),
        }
    }

    /// The copy pairs that the storage holds, in call order.
    pub(super) fn copies(&self) -> Vec<(Location, Location)> {
        self.copies.lock().expect("the copies lock").clone()
    }

    /// The remove calls that the storage holds, in call order.
    pub(super) fn removes(&self) -> Vec<Location> {
        self.removes.lock().expect("the removes lock").clone()
    }

    /// The trash restore calls that the storage holds, in call order.
    pub(super) fn restores(&self) -> Vec<Vec<Location>> {
        self.restores.lock().expect("the restores lock").clone()
    }

    /// Make each later trash restore fail with `message`.
    pub(super) fn fail_restores(&self, message: &str) {
        *self.restore_error.lock().expect("the restore error lock") = Some(message.to_string());
    }

    /// The number of trash empty calls.
    pub(super) fn empties(&self) -> usize {
        *self.empties.lock().expect("the empties lock")
    }

    /// Make each later directory read fail with `NotFound`.
    pub(super) fn missing_read_dir(&self, at: &Location) {
        *self.read_dir_override.lock().expect("the read dir lock") = Some(Err(BowerError::at(
            ErrorKind::NotFound,
            "no folder",
            at.clone(),
        )));
    }

    /// Make each later directory read return an empty listing.
    pub(super) fn empty_read_dir(&self, at: &Location) {
        *self.read_dir_override.lock().expect("the read dir lock") =
            Some(Ok(Listing::empty(at.clone(), 0)));
    }
}

impl Storage for RecordStorage {
    fn read_dir(&self, at: &Location) -> Result<Listing> {
        if let Some(result) = self
            .read_dir_override
            .lock()
            .expect("the read dir lock")
            .clone()
        {
            return result;
        }
        self.inner.read_dir(at)
    }

    fn remove(&self, at: &Location) -> Result<()> {
        self.removes
            .lock()
            .expect("the removes lock")
            .push(at.clone());
        self.inner.remove(at)
    }

    fn copy(
        &self,
        from: &Location,
        to: &Location,
        watch: Progress,
        cancel: &CancelToken,
    ) -> Result<()> {
        self.copies
            .lock()
            .expect("the copies lock")
            .push((from.clone(), to.clone()));
        self.inner.copy(from, to, watch, cancel)
    }

    fn restore_trash(&self, items: &[Location]) -> Result<usize> {
        self.restores
            .lock()
            .expect("the restores lock")
            .push(items.to_vec());
        if let Some(message) = self
            .restore_error
            .lock()
            .expect("the restore error lock")
            .clone()
        {
            let at = items
                .first()
                .cloned()
                .unwrap_or_else(|| Location::new_local("/tmp"));
            return Err(BowerError::at(ErrorKind::NotFound, message, at));
        }
        Ok(items.len())
    }

    fn empty_trash(&self) -> Result<usize> {
        *self.empties.lock().expect("the empties lock") += 1;
        Ok(2)
    }

    #[rustfmt::skip]
    forward_storage!(stat, read_prefix, read, write, create_dir, create_file, trash, rename, symlink, hard_link, free_space, mounts, watch);
}

/// Run one Create-record undo with the given storage pair (R-128).
///
/// The result is the remove call list of the base storage and the elevated
/// storage.
pub(super) fn run_elevated_create_undo(elevated: bool) -> (Vec<Location>, Vec<Location>) {
    let dir = tempfile::tempdir().expect("the pane directory");
    let home = tempfile::tempdir().expect("the state home");
    let base = Arc::new(RecordStorage::new());
    let base_dyn: Arc<dyn Storage> = base.clone();
    let elevated_storage = Arc::new(RecordStorage::new());
    let elevated_dyn: Arc<dyn Storage> = elevated_storage.clone();
    let at = write_file(&*base, dir.path(), "made.txt", 3);
    let (size, time) = fingerprint(&*base, &at);
    let mut state = empty_state(dir.path());
    state.focus = FocusId::Pane(PaneId(1));
    let mut run = TestRun::with_journal(state, Arc::clone(&base_dyn), home.path());
    run.tasks
        .with_journal(|journal| {
            let mut new =
                NewRecord::done(JournalKind::Create, vec![wire_item(&at, None, size, time)]);
            new.elevated = elevated;
            journal.append(new)
        })
        .expect("the engine holds a journal")
        .expect("the record");
    assert_eq!(
        run.with_context(None, |cx| undo_step_with_elevated(
            cx,
            false,
            Some(elevated_dyn)
        )),
        Outcome::Handled
    );
    let id = run.tasks.snapshot()[0].id;
    let view = run.tasks.wait(id, TIMEOUT).expect("the undo task ends");
    assert_eq!(view.state, TaskState::Done);
    assert!(base_dyn.stat(&at).is_err(), "the undo removed the entry");
    (base.removes(), elevated_storage.removes())
}

/// One sidebar row with the given kind.
pub(super) fn sidebar_place(name: &str, path: &str, kind: PlaceKind) -> Place {
    Place {
        name: name.to_string(),
        icon: IconId::new("dir"),
        at: Location::new_local(path),
        kind,
    }
}

/// One state with a fixed Home row and the given favorite rows.
pub(super) fn sidebar_state(favorites: &[(&str, &str)]) -> AppState {
    let mut state = state();
    let mut places = vec![sidebar_place("Home", "/home/ada", PlaceKind::Fixed)];
    for (name, path) in favorites {
        places.push(sidebar_place(name, path, PlaceKind::Favorite));
    }
    state.sidebar.places = places;
    state
}

/// One state with one pane and three rows, one of them hidden.
pub(super) fn view_state() -> AppState {
    pane_state(Path::new("/tmp"), &[".hidden", "b.rs", "a.txt"])
}

/// The focused pane of the active tab.
pub(super) fn pane_of(state: &AppState) -> &Pane {
    state
        .active_tab()
        .expect("the active tab")
        .focused()
        .expect("the focused pane")
}

/// The focused pane of the active tab.
pub(super) fn active_pane(state: &AppState) -> &Pane {
    state
        .active_tab()
        .expect("the tab")
        .focused()
        .expect("the pane")
}

/// The drawn names of the focused pane.
pub(super) fn rows_of(state: &AppState) -> Vec<String> {
    pane_of(state)
        .listing
        .entries
        .iter()
        .map(|entry| entry.name_lossy().into_owned())
        .collect()
}

/// One local backend over a fresh test directory.
pub(super) fn local_tree() -> (tempfile::TempDir, Arc<dyn Storage>) {
    let dir = tempfile::tempdir().expect("the test directory");
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    (dir, storage)
}

/// One state with one pane at `dir` and the real rows of that directory.
pub(super) fn local_state(dir: &Path, storage: &Arc<dyn Storage>) -> AppState {
    let at = Location::new_local(dir);
    let listing = storage.read_dir(&at).expect("the test read");
    AppState::new(Tab::new(TabId(1), Pane::new(PaneId(1), listing)))
}

/// Put the cursor of the focused pane on the row of `name`.
pub(super) fn put_cursor_on(state: &mut AppState, name: &str) {
    let pane = state
        .active_tab_mut()
        .expect("the active tab")
        .focused_mut()
        .expect("the focused pane");
    pane.cursor = pane
        .listing
        .entries
        .iter()
        .position(|entry| entry.name_lossy() == name)
        .unwrap_or_else(|| panic!("the pane holds the row {name}"));
}

/// One run over one pane with the real rows of `dir`.
pub(super) fn local_run(dir: &Path, storage: Arc<dyn Storage>) -> TestRun {
    let state = local_state(dir, &storage);
    TestRun::with_storage(state, storage)
}

/// One run over one pane at `dir` with the cursor on `name`.
pub(super) fn cursor_run(dir: &Path, storage: Arc<dyn Storage>, name: &str) -> TestRun {
    let mut run = local_run(dir, storage);
    put_cursor_on(&mut run.state, name);
    run
}

/// One journal run over one pane at `dir` with the cursor on `name`.
pub(super) fn cursor_journal_run(
    dir: &Path,
    storage: Arc<dyn Storage>,
    name: &str,
    home: &Path,
) -> TestRun {
    let state = local_state(dir, &storage);
    let mut run = TestRun::with_journal(state, storage, home);
    put_cursor_on(&mut run.state, name);
    run
}

/// The cursor of the focused pane.
pub(super) fn cursor_of(state: &AppState) -> usize {
    pane_of(state).cursor
}

/// One state of two panes across one split on `axis`, and the focus on
/// pane one.
pub(super) fn split_state(dir: &Path, storage: &Arc<dyn Storage>, axis: Axis) -> AppState {
    let mut state = local_state(dir, storage);
    let tab = state.active_tab_mut().expect("the active tab");
    tab.split(axis, 0.5).expect("the first split");
    state
}

/// The SHA-256 digest of `abc`.
pub(super) const ABC_DIGEST: &str =
    "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

/// The SHA-256 digest of no bytes.
pub(super) const EMPTY_DIGEST: &str =
    "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";

/// One backend that denies every read to the user (R-139).
pub(super) struct DeniedStorage {
    inner: Local,
}

impl DeniedStorage {
    /// One storage that denies every user read.
    pub(super) fn new() -> Self {
        Self {
            inner: Local::new(),
        }
    }
}

impl Storage for DeniedStorage {
    fn stat(&self, at: &Location) -> Result<Entry> {
        Err(BowerError::at(ErrorKind::Denied, "denied", at.clone()))
    }

    fn read_prefix(&self, at: &Location, _max: u64) -> Result<Vec<u8>> {
        Err(BowerError::at(ErrorKind::Denied, "denied", at.clone()))
    }

    #[rustfmt::skip]
    forward_storage!(read_dir, read, write, create_dir, create_file, remove, trash, rename, copy, symlink, hard_link, free_space, mounts, watch);
}

/// One root-mode pane with the rows `names` at `/tmp`.
pub(super) fn root_mode_state(names: &[&str]) -> AppState {
    let mut state = pane_state(Path::new("/tmp"), names);
    state
        .active_tab_mut()
        .expect("the active tab")
        .focused_mut()
        .expect("the focused pane")
        .root = true;
    state
}
