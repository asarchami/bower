//! The window root: the sidebar, the tab bar, and the pane list in one view
//! tree (design sections 1, 6, and 7).
//!
//! The root holds one app state and one theme. The root builds the pane list
//! on the first render. It rebuilds the list after each command that changes
//! the state, so the middle region draws a real list. The root holds the key
//! dispatch, so one chord runs one command and the next frame shows the result
//! (design section 3.3, R-42).

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use bower_config::{LineMode, Theme};
use bower_core::command::PaletteContext;
use bower_core::{
    Answer, AppState, Axis, Chord, CmdCtx, FocusId, Mods, Node, Notice, NoticeKind, Notifier,
    Outcome, Pane, PlanKind, ProcessSpec, SpawnMode, Tab, TaskEngine, TaskState, TaskView,
};
use bower_fs::Storage;
use bower_shared::{Location, PaneId, PlatformKey, Scheme};

use crate::colour::token;
use crate::dispatch::{self, Dispatcher, Step};
use crate::gpui_prelude::component::IndexPath;
use crate::gpui_prelude::component::list::ListState;
use crate::hints::HintPanel;
use crate::palette::{self, Palette};
use crate::properties::{ChecksumPanel, PropertiesPanel};
use crate::tasks::TaskPanel;
// An explicit list, because the prelude glob also brings gpui's `test` name.
use crate::gpui_prelude::{
    App, ClickEvent, Context, Div, Entity, FocusHandle, InteractiveElement, IntoElement,
    KeyDownEvent, ParentElement, Render, Rgba, ScrollStrategy, StatefulInteractiveElement, Styled,
    Window, div, px, relative,
};
use crate::pane::{PaneDelegate, PaneView, RowSource};
use crate::shell::STATUS_HEIGHT;
use crate::sidebar::SidebarView;
use crate::status::StatusView;
use crate::tabbar::{TabBar, chips};
use crate::undo::HistoryPanel;

/// The width share of the sidebar (R-1).
const SIDEBAR_SHARE: f32 = 0.18;

/// The row text of the focused pane of the active tab (design section 5).
///
/// The helper reads the state only, so a test proves the row set with no
/// window.
pub fn boot_rows(state: &AppState) -> Vec<String> {
    let Some(pane) = focus_pane(state) else {
        return Vec::new();
    };
    let marked = vec![false; pane.listing.entries.len()];
    let rows = RowSource::new(pane, LineMode::Name, marked);
    (0..rows.count()).map(|index| rows.label(index)).collect()
}

/// The focused pane of the active tab.
fn focus_pane(state: &AppState) -> Option<&Pane> {
    state.active_tab().and_then(Tab::focused)
}

/// The focused pane of the active tab, for a write.
fn focus_pane_mut(state: &mut AppState) -> Option<&mut Pane> {
    state.active_tab_mut().and_then(Tab::focused_mut)
}

/// The palette context of the focused pane (R-132).
///
/// The archive scheme is the one condition. A local pane answers false.
fn palette_context_of(state: &AppState) -> PaletteContext {
    let in_archive =
        focus_pane(state).is_some_and(|pane| matches!(pane.at.scheme, Scheme::Archive { .. }));
    PaletteContext { in_archive }
}

/// The leaf of the active tab that the focus does not hold (R-11).
///
/// A tab with one pane answers `None`.
fn other_leaf(tab: &Tab, focus: PaneId) -> Option<PaneId> {
    tab.root.leaves().into_iter().find(|id| *id != focus)
}

/// The draw order of the two panes, from the tab tree (R-93).
///
/// The test of a swap reads it. The view reads the tree directly.
#[cfg(test)]
fn draw_order(state: &AppState) -> Option<(PaneId, PaneId)> {
    match state.active_tab()?.root.leaves().as_slice() {
        [first, second] => Some((*first, *second)),
        _ => None,
    }
}

/// The axis and the ratio of the open split (R-11).
///
/// A tab with one pane answers `None`, and the main column draws one list.
fn split_plan(state: &AppState) -> Option<(Axis, f32)> {
    match &state.active_tab()?.root {
        Node::Split { axis, ratio, .. } => Some((*axis, *ratio)),
        Node::Leaf(_) => None,
    }
}

/// The facts that the drawn list depends on: the active tab index, the
/// focused pane id, and the cursor (design section 5, R-4).
///
/// A change of this triple, or of the row count, marks the list stale.
pub fn revision_of(state: &AppState) -> (usize, usize, usize) {
    match focus_pane(state) {
        Some(pane) => (state.active, pane.id.0 as usize, pane.cursor),
        None => (state.active, usize::MAX, 0),
    }
}

/// The row count of the focused pane of the active tab.
fn row_count(state: &AppState) -> usize {
    focus_pane(state).map_or(0, |pane| pane.listing.entries.len())
}

/// The handles that one window gives to the root (design section 3.3).
///
/// The dispatcher holds the keymap and the registry. The task engine and the
/// notifier serve the `CmdCtx` of each command run.
pub struct WindowHandles {
    pub dispatcher: Dispatcher,
    pub tasks: TaskEngine,
    pub notifier: Notifier,
    pub storage: Arc<dyn Storage>,
    pub shell_template: String,
    pub terminal_template: String,
    /// The `[opener]` rules of `config.toml` (R-36).
    pub opener_rules: Vec<bower_config::config::OpenerRule>,
    /// The `[preview]` values of `config.toml` (R-100, R-124).
    pub preview: bower_core::PreviewRules,
    /// The delay before the hint panel opens, in ms (R-67, docs/overlays/design.md).
    pub hint_delay: u64,
}

/// The one overlay above the two regions and the status row (docs/overlays/design.md, D-59).
///
/// `Root` derives the value from the state flags on each rebuild, so a command
/// writes a flag and no view field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Overlay {
    None,
    Palette,
    Tasks,
    /// The undo history (R-129).
    History,
    /// The properties of the item list (R-114).
    Properties,
    /// The checksum rows of the last checksum task (R-117).
    Checksum,
    Hints,
    Input,
}

impl Overlay {
    /// True for a drawn panel.
    pub fn is_open(self) -> bool {
        self != Overlay::None
    }
}

/// The time between two exit checks of the preview worker (R-99).
const PREVIEW_POLL: Duration = Duration::from_millis(10);

/// The one waiting preview child (R-99, D-81, AG-13).
///
/// The slot holds the child, so the window can kill it at exit. One worker
/// thread waits for the exit and clears the slot (N-16).
pub struct PreviewChild {
    /// The running child. The worker clears the slot after the exit.
    slot: Arc<Mutex<Option<Child>>>,
    storage: Arc<dyn Storage>,
    temp_path: Option<PathBuf>,
}

impl PreviewChild {
    /// Start one waiting child and one worker thread (R-99, R-101, N-16).
    ///
    /// A missing program gives the error of the start, and the caller shows
    /// one notice (R-101). The worker removes `temp_path` after the exit
    /// (R-124, D-118).
    fn start(spec: &ProcessSpec, storage: Arc<dyn Storage>) -> std::io::Result<Self> {
        // The child keeps no pipe to the app, so the window never waits on a
        // pipe (R-37).
        let child = match Command::new(&spec.program)
            .args(&spec.args)
            .current_dir(&spec.cwd)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            Ok(child) => child,
            Err(error) => {
                remove_temp(storage.as_ref(), spec.temp_path.as_deref());
                return Err(error);
            }
        };
        let slot = Arc::new(Mutex::new(Some(child)));
        let worker_slot = Arc::clone(&slot);
        let worker_storage = Arc::clone(&storage);
        let worker_temp = spec.temp_path.clone();
        let built = std::thread::Builder::new()
            .name("bower-preview".to_string())
            .spawn(move || wait_for_exit(worker_slot, worker_storage, worker_temp));
        if let Err(error) = built {
            // A child with no worker would fill the slot for ever, so the
            // error path kills it (R-99, AG-13).
            kill_in(&slot);
            remove_temp(storage.as_ref(), spec.temp_path.as_deref());
            return Err(error);
        }
        Ok(Self {
            slot,
            storage,
            temp_path: spec.temp_path.clone(),
        })
    }

    /// True while the child runs (R-99).
    fn is_open(&self) -> bool {
        lock_slot(&self.slot).is_some()
    }
}

impl Drop for PreviewChild {
    /// Kill a child that still runs, then collect it (AG-13).
    fn drop(&mut self) {
        kill_in(&self.slot);
        remove_temp(self.storage.as_ref(), self.temp_path.as_deref());
    }
}

/// Take the child of the slot, kill it, and collect it (AG-13).
fn kill_in(slot: &Mutex<Option<Child>>) {
    let child = lock_slot(slot).take();
    if let Some(mut child) = child {
        let _ = child.kill();
        let _ = child.wait();
    }
}

/// Wait for the child and clear the slot after the exit (R-99, N-16).
///
/// The worker holds the lock for one short call, so the window can take the
/// child and kill it (AG-13). A blocking `wait` holds the lock and stops the
/// kill, so the worker uses `try_wait` with a short sleep. The worker removes
/// `temp_path` after the exit (R-124, D-118).
fn wait_for_exit(
    slot: Arc<Mutex<Option<Child>>>,
    storage: Arc<dyn Storage>,
    temp_path: Option<PathBuf>,
) {
    loop {
        let exited = {
            let mut guard = lock_slot(&slot);
            match guard.as_mut() {
                Some(child) => matches!(child.try_wait(), Ok(Some(_)) | Err(_)),
                None => true,
            }
        };
        if exited {
            lock_slot(&slot).take();
            remove_temp(storage.as_ref(), temp_path.as_deref());
            return;
        }
        std::thread::sleep(PREVIEW_POLL);
    }
}

/// Remove the runtime temp file of one preview request (R-124, D-118).
fn remove_temp(storage: &dyn Storage, path: Option<&Path>) {
    if let Some(path) = path {
        let _ = storage.remove(&Location::new_local(path));
    }
}

/// Clear the preview runtime folder at app start (R-124, D-118).
///
/// The call removes each entry of `preview::runtime_dir()`. A missing folder
/// changes nothing. An open temp stays until the next start (D-118).
pub fn clear_preview_runtime(storage: &dyn Storage) {
    let folder = Location::new_local(bower_core::preview::runtime_dir());
    let Ok(listing) = storage.read_dir(&folder) else {
        return;
    };
    for entry in listing.entries.iter() {
        let at = folder.join(&entry.name);
        let _ = storage.remove(&at);
    }
}

/// Lock the preview slot. A poisoned lock gives its inner value.
fn lock_slot(slot: &Mutex<Option<Child>>) -> MutexGuard<'_, Option<Child>> {
    slot.lock().unwrap_or_else(|error| error.into_inner())
}

/// The header text of one pane (R-125).
///
/// An archive pane shows the display form of the pane location, so the header
/// holds the archive name and the path inside the archive. A local pane has no
/// archive header.
pub fn pane_header(at: &Location) -> Option<String> {
    match at.scheme {
        Scheme::Archive { .. } => Some(at.to_string()),
        _ => None,
    }
}

/// The name of the entry of one request: the last argument, or the folder.
fn request_name(spec: &ProcessSpec) -> String {
    spec.args
        .last()
        .cloned()
        .unwrap_or_else(|| spec.cwd.display().to_string())
}

/// The view tree of one window (design section 1).
pub struct Root {
    pub state: AppState,
    pub theme: Theme,
    /// The pane list of the active tab. `None` before the first render builds
    /// it.
    pub list: Option<Entity<ListState<PaneDelegate>>>,
    /// The second pane of a split tab, and its id (R-11).
    ///
    /// The focused pane keeps `list`, so a tab with one pane draws the same
    /// element as before.
    pub second: Option<(PaneId, Entity<ListState<PaneDelegate>>)>,
    pub sidebar: SidebarView,
    pub tabbar: TabBar,
    /// The palette context of the focused pane (R-132).
    ///
    /// A local pane answers false for `in_archive` today.
    pub palette_context: PaletteContext,
    pub dispatcher: Dispatcher,
    pub tasks: TaskEngine,
    pub notifier: Notifier,
    /// The prompt of the bottom bar. A waiting prefix and a command that needs
    /// input set it (design section 18, R-70).
    pub prompt: Option<String>,
    /// The open overlay and its four models (docs/overlays/design.md, R-129).
    pub overlay: Overlay,
    pub palette: Palette,
    pub task_panel: TaskPanel,
    pub hint: HintPanel,
    /// The undo history rows and the row under its cursor (R-129).
    pub history: HistoryPanel,
    /// The properties rows of the item list (R-114).
    pub properties: PropertiesPanel,
    /// The checksum rows of the last checksum task (R-117).
    pub checksum: ChecksumPanel,
    /// The open input row, its command, and the typed text (R-70).
    input: Option<bower_core::InputSpec>,
    input_origin: Option<bower_core::CommandId>,
    input_text: String,
    /// The time of the prefix press, while the hint timer runs (D-60).
    hint_start: Option<Instant>,
    hint_delay: u64,
    storage: Arc<dyn Storage>,
    shell_template: String,
    terminal_template: String,
    /// The `[opener]` rules of `config.toml` (R-36).
    opener_rules: Vec<bower_config::config::OpenerRule>,
    /// The `[preview]` values of `config.toml` (R-100, R-124).
    preview: bower_core::PreviewRules,
    /// The one waiting preview child (R-99, D-81).
    ///
    /// The worker of the child clears the inner slot after the exit, and
    /// `sync_preview_child` drops the field (R-99).
    preview_child: Option<PreviewChild>,
    /// The list facts that the drawn list shows (R-4).
    revision: (usize, usize, usize),
    /// The row count of the drawn list.
    rows: usize,
    /// True after a command run that may change the drawn views.
    stale: bool,
    /// The handle of the root element, so every key reaches the listener.
    root_focus: Option<FocusHandle>,
    /// True while the window holds the compositor focus (D-56).
    window_active: bool,
    /// True once the kit hover token takes the app colour (D-57).
    hover_token_set: bool,
    /// True after the first render builds the drawn views.
    built: bool,
}

impl Root {
    /// Build the regions of one app state.
    pub fn new(state: AppState, theme: Theme, handles: WindowHandles) -> Self {
        // An open temp from the last run lives until this start (R-124,
        // D-118).
        clear_preview_runtime(handles.storage.as_ref());
        let hint_delay = handles.hint_delay;
        let palette_context = palette_context_of(&state);
        let palette = Palette::new(&handles.dispatcher.registry, &palette_context);
        let task_panel = TaskPanel::new(handles.tasks.snapshot(), state.task_cursor, theme.clone());
        let hint = HintPanel::new(bower_core::Section::Mgr, Vec::new(), hint_delay);
        let history = HistoryPanel::new(&state.undo, 0);
        let properties = PropertiesPanel::new(&state);
        let checksum = ChecksumPanel::new(&state, None);
        let focused = state.focus == FocusId::Sidebar;
        let sidebar = SidebarView::new(state.sidebar.clone(), focused, theme.clone());
        let tabbar = TabBar::new(chips(&state.tabs, state.active, &[]), theme.clone());
        let palette_context = palette_context_of(&state);
        let revision = revision_of(&state);
        let rows = row_count(&state);
        Self {
            state,
            theme,
            list: None,
            second: None,
            sidebar,
            tabbar,
            palette_context,
            dispatcher: handles.dispatcher,
            tasks: handles.tasks,
            notifier: handles.notifier,
            prompt: None,
            overlay: Overlay::None,
            palette,
            task_panel,
            hint,
            history,
            properties,
            checksum,
            input: None,
            input_origin: None,
            input_text: String::new(),
            hint_start: None,
            hint_delay,
            storage: handles.storage,
            shell_template: handles.shell_template,
            terminal_template: handles.terminal_template,
            opener_rules: handles.opener_rules,
            preview: handles.preview,
            preview_child: None,
            revision,
            rows,
            stale: false,
            root_focus: None,
            window_active: true,
            hover_token_set: false,
            built: false,
        }
    }

    /// Walk one key through the keymap and run the command that the key names.
    ///
    /// The answer is true when the key reached a command or a waiting prefix.
    /// The caller redraws the frame either way (design section 9, R-42).
    pub fn on_key(&mut self, key: &str, ctrl: bool, shift: bool, alt: bool) -> bool {
        // The open overlay takes the key first, and an unused key still reaches
        // the keymap (R-83, docs/overlays/design.md).
        if let Some(taken) = self.overlay_key(key, ctrl, alt) {
            return taken;
        }
        let Ok(key) = PlatformKey::parse(key) else {
            return false;
        };
        let chord = Chord {
            mods: Mods {
                ctrl,
                alt,
                shift,
                sup: false,
            },
            key,
        };
        // The focus region picks the keymap section, so `j` on the sidebar
        // moves the sidebar rows (design section 9, D-32).
        self.dispatcher.section = if self.state.focus == FocusId::Sidebar {
            bower_core::Section::Sidebar
        } else {
            bower_core::Section::Mgr
        };
        let step = self.dispatcher.press(chord);
        if std::env::var_os("BOWER_KEY_LOG").is_some() {
            eprintln!("bower step: {step:?}");
        }
        match step {
            Step::Prefix => {
                self.start_hint(Instant::now());
                true
            }
            Step::Run(id) => {
                self.prompt = None;
                self.clear_hint();
                self.run_command(id, None)
            }
            Step::Miss => {
                self.clear_hint();
                self.prompt = None;
                false
            }
        }
    }

    /// Run one command and answer true when it took the key (design section 9).
    pub fn run_command(&mut self, id: bower_core::CommandId, answer: Option<&Answer>) -> bool {
        let outcome = self.run_outcome(id, answer);
        if std::env::var_os("BOWER_KEY_LOG").is_some() {
            eprintln!("bower outcome: {outcome:?}");
        }
        self.apply_outcome(id, outcome)
    }

    /// Draw the result of one command run and answer true when it took the key
    /// (design section 9).
    fn apply_outcome(&mut self, id: bower_core::CommandId, outcome: Outcome) -> bool {
        match outcome {
            Outcome::Handled => {
                // The key handler holds no window, so the next render rebuilds
                // the list and the other views from the state (R-4).
                self.stale = true;
                // A child that exited frees the slot, so the next request
                // works (R-99).
                self.sync_preview_child();
                // D-43: a command never starts a child. The frame starts the
                // request and clears the field.
                if let Some(spec) = self.state.open_request.take() {
                    self.start_request(spec);
                }
                true
            }
            Outcome::Rejected(reason) => {
                self.notifier.push(Notice {
                    kind: NoticeKind::Error,
                    text: reason,
                    action: None,
                });
                // The command took the key, and the notice holds the reason.
                true
            }
            Outcome::NeedsInput(spec) => {
                // The rows wait for the answer, and the view draws the row
                // (R-70, docs/overlays/design.md).
                self.input_text = spec.initial.clone();
                self.input = Some(spec);
                self.input_origin = Some(id);
                self.overlay = self.derive_overlay();
                true
            }
        }
    }

    /// Start the child of one request, in its spawn mode (R-37, R-99, D-81).
    fn start_request(&mut self, spec: ProcessSpec) {
        match spec.mode {
            SpawnMode::Detached => self.start_detached(&spec),
            SpawnMode::Wait => self.start_preview(&spec),
        }
    }

    /// Start one detached child and report it (R-36, R-37, D-44).
    ///
    /// A started child reports one line, so the user sees that the opener took
    /// the entry. A terminal handler shows no window of its own.
    fn start_detached(&mut self, spec: &ProcessSpec) {
        match bower_core::process::spawn(spec) {
            Ok(()) => self.notifier.push(Notice {
                kind: NoticeKind::Info,
                text: format!("the opener starts: {}", request_name(spec)),
                action: None,
            }),
            Err(error) => self.notifier.push(Notice {
                kind: NoticeKind::Error,
                text: error.to_string(),
                action: None,
            }),
        }
    }

    /// Start the one preview child, or reject the request (R-99, R-101, D-81).
    ///
    /// A running child rejects the request with one notice, and a missing
    /// program gives one error notice with no handle (R-99, R-101).
    fn start_preview(&mut self, spec: &ProcessSpec) {
        if self.preview_child.is_some() {
            self.notifier.push(Notice {
                kind: NoticeKind::Error,
                text: "a preview is open".to_string(),
                action: None,
            });
            return;
        }
        let storage = Arc::clone(&self.storage);
        match PreviewChild::start(spec, storage) {
            Ok(child) => {
                self.preview_child = Some(child);
                self.notifier.push(Notice {
                    kind: NoticeKind::Info,
                    text: format!("the preview opens: {}", request_name(spec)),
                    action: None,
                });
            }
            Err(error) => self.notifier.push(Notice {
                kind: NoticeKind::Error,
                text: format!(
                    "the preview program starts no child: {}: {error}",
                    spec.program
                ),
                action: None,
            }),
        }
    }

    /// Drop the handle of a preview child that exited (R-99).
    fn sync_preview_child(&mut self) {
        if self
            .preview_child
            .as_ref()
            .is_some_and(|child| !child.is_open())
        {
            self.preview_child = None;
        }
    }

    /// Run one command and answer its outcome, with no view change (R-70).
    fn run_outcome(&mut self, id: bower_core::CommandId, answer: Option<&Answer>) -> Outcome {
        let target = self.state.focus;
        let mut cx = CmdCtx {
            state: &mut self.state,
            storage: &self.storage,
            tasks: &self.tasks,
            notify: &self.notifier,
            target,
            shell_template: &self.shell_template,
            terminal_template: &self.terminal_template,
            opener_rules: &self.opener_rules,
            preview: &self.preview,
            answer,
        };
        dispatch::run(&self.dispatcher.registry, id, &mut cx)
    }

    /// Run one command with the text of a `:` line (R-70, R-84).
    fn run_with_text(&mut self, id: bower_core::CommandId, text: &str) -> bool {
        let first = self.run_outcome(id, None);
        match first {
            Outcome::NeedsInput(spec) => {
                let answer = Answer::new(spec.prompt, text);
                self.run_command(id, Some(&answer))
            }
            _ => {
                self.stale = true;
                true
            }
        }
    }

    /// Start the hint timer for the pending prefix (R-67, D-60).
    fn start_hint(&mut self, now: Instant) {
        if self.dispatcher.pending.is_empty() {
            return;
        }
        self.hint = HintPanel::new(
            self.dispatcher.section,
            self.dispatcher.pending.clone(),
            self.hint_delay,
        );
        self.hint.refresh(
            &self.dispatcher.bindings,
            &self.dispatcher.registry,
            self.state.tabs.len(),
        );
        self.hint_start = Some(now);
        self.overlay = self.derive_overlay();
    }

    /// Drop the hint timer and the panel (R-69).
    fn clear_hint(&mut self) {
        self.hint_start = None;
        self.hint = HintPanel::new(self.dispatcher.section, Vec::new(), self.hint_delay);
        self.overlay = self.derive_overlay();
    }

    /// Add the time since the prefix press to the hint panel (N-11).
    pub fn tick_hint(&mut self, now: Instant) {
        let Some(start) = self.hint_start else {
            return;
        };
        self.hint.elapsed_ms = now.saturating_duration_since(start).as_millis() as u64;
        self.overlay = self.derive_overlay();
    }

    /// True while the frame walk must run again (D-60).
    pub fn hint_walking(&self) -> bool {
        self.hint_start.is_some()
            && !self.hint.is_open()
            && self.hint.elapsed_ms < self.hint_delay.saturating_add(250)
    }

    /// The open overlay, read from the state flags (D-59).
    fn derive_overlay(&self) -> Overlay {
        if self.input.is_some() {
            return Overlay::Input;
        }
        if self.state.palette_open {
            return Overlay::Palette;
        }
        if self.state.tasks_open {
            return Overlay::Tasks;
        }
        if self.state.undo_history_open {
            return Overlay::History;
        }
        if self.state.properties_open {
            return Overlay::Properties;
        }
        if !self.state.checksums.is_empty() {
            return Overlay::Checksum;
        }
        if !self.dispatcher.pending.is_empty() && self.hint.is_open() {
            return Overlay::Hints;
        }
        Overlay::None
    }

    /// Rebuild the four overlay models from the state (docs/overlays/design.md,
    /// R-129).
    ///
    /// The call also reports a finished paste task, so a cut register clears
    /// and one notice tells the user (R-110, R-136).
    pub fn refresh_overlays(&mut self) {
        self.palette.set_query(
            &self.state.palette_query,
            &self.dispatcher.registry,
            &self.palette_context,
        );
        self.palette.cursor = self
            .state
            .palette_cursor
            .min(self.palette.rows.len().saturating_sub(1));
        self.palette.follow();
        self.state.palette_cursor = self.palette.cursor;
        let views = self.tasks.snapshot();
        self.state.sync_task_results(&self.tasks);
        if self.state.finish_paste(&views) {
            self.notifier.push(Notice {
                kind: NoticeKind::Info,
                text: "the paste task ends, so the cut register clears".to_string(),
                action: None,
            });
        }
        self.task_panel = TaskPanel::new(views.clone(), self.state.task_cursor, self.theme.clone());
        self.history = HistoryPanel::new(&self.state.undo, self.history.cursor);
        self.properties = PropertiesPanel::new(&self.state);
        let failure = checksum_failure(&views);
        self.checksum = ChecksumPanel::new(&self.state, failure.as_deref());
        if !self.dispatcher.pending.is_empty() {
            self.hint.refresh(
                &self.dispatcher.bindings,
                &self.dispatcher.registry,
                self.state.tabs.len(),
            );
        }
        self.overlay = self.derive_overlay();
    }

    /// Give one key to the open overlay. `None` means the keymap takes it.
    fn overlay_key(&mut self, key: &str, ctrl: bool, alt: bool) -> Option<bool> {
        if ctrl || alt {
            // A chord with a modifier stays with the keymap, so the chord that
            // opened an overlay closes it again (R-83).
            return None;
        }
        match self.overlay {
            Overlay::None => None,
            Overlay::Palette => self.palette_key(key),
            Overlay::Tasks => self.task_key(key),
            Overlay::History => self.history_key(key),
            Overlay::Properties => self.properties_key(key),
            Overlay::Checksum => self.checksum_key(key),
            Overlay::Hints => self.hint_key(key),
            Overlay::Input => self.input_key(key),
        }
    }

    /// The key path of the open palette (R-42, R-83, R-84).
    fn palette_key(&mut self, key: &str) -> Option<bool> {
        match key {
            "Esc" => {
                self.state.palette_open = false;
                self.overlay = self.derive_overlay();
                Some(true)
            }
            "Down" => {
                self.palette.down();
                self.state.palette_cursor = self.palette.cursor;
                Some(true)
            }
            "Up" => {
                self.palette.up();
                self.state.palette_cursor = self.palette.cursor;
                Some(true)
            }
            "Backspace" => {
                self.state.palette_query.pop();
                self.refresh_overlays();
                Some(true)
            }
            "Enter" => {
                self.run_palette_row();
                Some(true)
            }
            other if other.chars().count() == 1 => {
                self.state.palette_query.push_str(other);
                self.refresh_overlays();
                Some(true)
            }
            _ => None,
        }
    }

    /// The key path of the open task list (R-30, R-83).
    fn task_key(&mut self, key: &str) -> Option<bool> {
        let last = self.task_panel.rows().len().saturating_sub(1);
        match key {
            "Esc" => {
                self.state.tasks_open = false;
                self.overlay = self.derive_overlay();
                Some(true)
            }
            "j" | "Down" => {
                self.state.task_cursor = (self.state.task_cursor + 1).min(last);
                self.refresh_overlays();
                Some(true)
            }
            "k" | "Up" => {
                self.state.task_cursor = self.state.task_cursor.saturating_sub(1);
                self.refresh_overlays();
                Some(true)
            }
            "x" => {
                let id = bower_core::CommandId("task:cancel");
                self.run_command(id, None);
                self.refresh_overlays();
                Some(true)
            }
            _ => None,
        }
    }

    /// The key path of the open hint panel (R-69, R-83).
    fn hint_key(&mut self, key: &str) -> Option<bool> {
        if key != "Esc" {
            return None;
        }
        self.clear_hint();
        self.dispatcher.reset();
        self.prompt = None;
        Some(true)
    }

    /// The key path of the open undo history (R-129, A-24).
    ///
    /// `Enter` sends the action of the cursor row. `Esc` closes the panel.
    fn history_key(&mut self, key: &str) -> Option<bool> {
        match key {
            "Esc" => {
                self.state.undo_history_open = false;
                self.overlay = self.derive_overlay();
                Some(true)
            }
            "j" | "Down" => {
                self.history.down();
                Some(true)
            }
            "k" | "Up" => {
                self.history.up();
                Some(true)
            }
            "Enter" => {
                self.run_history_row();
                Some(true)
            }
            _ => None,
        }
    }

    /// The key path of the open properties panel (R-114).
    ///
    /// `Esc` closes the panel and clears the core flag.
    fn properties_key(&mut self, key: &str) -> Option<bool> {
        if key != "Esc" {
            return None;
        }
        self.state.properties_open = false;
        self.properties = PropertiesPanel::new(&self.state);
        self.overlay = self.derive_overlay();
        Some(true)
    }

    /// The key path of the open checksum panel (R-117).
    ///
    /// `Esc` closes the panel and clears the checksum rows. `y` sends the
    /// whole list to the system clipboard.
    fn checksum_key(&mut self, key: &str) -> Option<bool> {
        match key {
            "Esc" => {
                self.state.checksums.clear();
                self.checksum = ChecksumPanel::default();
                self.overlay = self.derive_overlay();
                Some(true)
            }
            "y" => {
                self.copy_checksums();
                Some(true)
            }
            _ => None,
        }
    }

    /// Send the checksum list through the clipboard seam (R-117).
    ///
    /// A missing `wl-copy` program shows one error notice.
    fn copy_checksums(&mut self) {
        let clipboard = bower_core::register::WaylandClipboard;
        match self.checksum.copy(&clipboard) {
            Ok(Some(())) => {}
            Ok(None) => self.notifier.push(Notice {
                kind: NoticeKind::Error,
                text: "the desktop holds no wl-copy program".to_string(),
                action: None,
            }),
            Err(error) => self.notifier.push(Notice {
                kind: NoticeKind::Error,
                text: error.to_string(),
                action: None,
            }),
        }
    }

    /// Send the action of the cursor row and stop at the first failed step
    /// (R-129, A-24).
    ///
    /// One step moves one record, so the step of a failure changes nothing.
    /// The error notice of the engine names the reason.
    fn run_history_row(&mut self) {
        let Some(action) = self.history.action() else {
            return;
        };
        let id = if action.redo {
            bower_core::CommandId("file:redo")
        } else {
            bower_core::CommandId("file:undo")
        };
        for _ in 0..action.steps {
            if !self.run_step(id) {
                break;
            }
        }
        self.refresh_overlays();
    }

    /// Run one undo or redo step and answer true when the step took effect
    /// (R-129).
    fn run_step(&mut self, id: bower_core::CommandId) -> bool {
        let outcome = self.run_outcome(id, None);
        let took_effect = matches!(outcome, Outcome::Handled);
        self.apply_outcome(id, outcome);
        took_effect
    }

    /// Run the palette row or the `:` line (R-84).
    fn run_palette_row(&mut self) {
        let query = self.state.palette_query.clone();
        let line = if query.trim_start().starts_with(':') {
            palette::parse_line(&query)
        } else {
            None
        };
        let run = match &line {
            Some((name, _)) => self.command_id(name),
            None => self
                .palette
                .selected()
                .map(|row| bower_core::CommandId(row.id)),
        };
        // The palette closes before the command draws its own view (R-83).
        self.state.palette_open = false;
        self.overlay = self.derive_overlay();
        let Some(id) = run else {
            self.notifier.push(Notice {
                kind: NoticeKind::Error,
                text: "the command line names no command".to_string(),
                action: None,
            });
            return;
        };
        self.stale = true;
        match line {
            Some((_, arguments)) if !arguments.is_empty() => {
                let text = arguments.join(" ");
                self.run_with_text(id, &text);
            }
            _ => {
                self.run_command(id, None);
            }
        }
    }

    /// The key path of the open input row (R-70, R-83).
    fn input_key(&mut self, key: &str) -> Option<bool> {
        match key {
            "Esc" => {
                self.input = None;
                self.input_origin = None;
                self.input_text.clear();
                self.overlay = self.derive_overlay();
                let id = bower_core::CommandId("input:cancel");
                self.run_command(id, None);
                Some(true)
            }
            "Enter" => {
                let Some(spec) = self.input.take() else {
                    return Some(true);
                };
                let Some(id) = self.input_origin.take() else {
                    return Some(true);
                };
                let text = std::mem::take(&mut self.input_text);
                self.overlay = self.derive_overlay();
                let answer = Answer::new(spec.prompt, text);
                self.run_command(id, Some(&answer));
                Some(true)
            }
            "Backspace" => {
                self.input_text.pop();
                Some(true)
            }
            other if other.chars().count() == 1 => {
                self.input_text.push_str(other);
                Some(true)
            }
            _ => None,
        }
    }

    /// The registry id of one command name (R-84).
    fn command_id(&self, name: &str) -> Option<bower_core::CommandId> {
        self.dispatcher
            .registry
            .iter()
            .map(|command| command.id())
            .find(|id| id.as_str() == name)
    }

    /// The open overlay as one absolute element (R-82, D-62).
    pub fn overlay_element(&self) -> Option<Div> {
        match self.overlay {
            Overlay::None => None,
            Overlay::Hints => Some(self.hint_element()),
            Overlay::Palette => Some(self.palette_element()),
            Overlay::Tasks => Some(self.task_element()),
            Overlay::History => Some(self.history_element()),
            Overlay::Properties => Some(self.properties_element()),
            Overlay::Checksum => Some(self.checksum_element()),
            Overlay::Input => Some(self.input_element()),
        }
    }

    /// The panel surface: the pane colour and the border (D-62).
    fn panel(&self) -> Div {
        div()
            .flex()
            .flex_col()
            .gap(px(2.0))
            .px(px(8.0))
            .py(px(6.0))
            .bg(self.colour("region", "pane_bg"))
            .border_1()
            .border_color(self.colour("region", "border"))
            .text_size(px(12.0))
            .text_color(self.colour("row", "name"))
    }

    /// The hint panel near the bottom of the pane column (R-67).
    fn hint_element(&self) -> Div {
        let accent = self.colour("palette", "accent");
        let text = self.colour("row", "name");
        let mut column = self.panel();
        let quiet = self.colour("row", "meta");
        for row in &self.hint.rows {
            // A command that cannot run now draws dim (R-95).
            let key_colour = if row.disabled { quiet } else { accent };
            let title_colour = if row.disabled { quiet } else { text };
            column = column.child(
                div()
                    .flex()
                    .flex_row()
                    .gap(px(10.0))
                    .child(
                        div()
                            .w(px(60.0))
                            .text_color(key_colour)
                            .child(row.key.clone()),
                    )
                    .text_color(title_colour)
                    .child(row.title.clone()),
            );
        }
        // The layer draws in the middle of the window, over the two regions
        // and the status row. Design section 18 records the middle position
        // that the user asked for.
        div()
            .absolute()
            .top(px(0.0))
            .left(px(0.0))
            .w_full()
            .h_full()
            .flex()
            .items_center()
            .justify_center()
            .child(column.w(relative(0.5)))
    }

    /// The palette at the top of the pane column (R-42).
    fn palette_element(&self) -> Div {
        let accent = self.colour("palette", "accent");
        let cursor = self.colour("row", "cursor_bg");
        let mut column = self.panel();
        column = column.child(
            div()
                .text_color(accent)
                .child(self.state.palette_query.clone()),
        );
        for (index, row) in self.palette.window().iter().enumerate() {
            let mut line = div().px(px(6.0)).child(row.title.clone());
            if self.palette.first + index == self.palette.cursor {
                line = line.bg(cursor);
            }
            column = column.child(line);
        }
        // A full-window container centers the panel, and the panel keeps the
        // 55% width (R-89, D-70). The container stays absolute, so the overlay
        // holds no layout space (R-82).
        div()
            .absolute()
            .top(px(0.0))
            .left(px(0.0))
            .w_full()
            .h_full()
            .flex()
            .items_center()
            .justify_center()
            .child(column.w(relative(0.55)))
    }

    /// The input row at the bottom of the pane column (R-70).
    fn input_element(&self) -> Div {
        let Some(spec) = &self.input else {
            return div();
        };
        let accent = self.colour("palette", "accent");
        let text = self.colour("row", "name");
        div()
            .absolute()
            .left(px(24.0))
            .bottom(px(24.0))
            .w(relative(0.55))
            .child(
                self.panel()
                    .child(div().text_color(accent).child(spec.prompt.clone()))
                    .child(div().text_color(text).child(self.input_text.clone())),
            )
    }

    /// The task list on the right (R-30).
    fn task_element(&self) -> Div {
        div()
            .absolute()
            .right(px(8.0))
            .top(px(24.0))
            .w(relative(0.30))
            .child(self.panel().child(self.task_panel.element()))
    }

    /// The undo history in the middle of the window (R-129, A-24).
    ///
    /// The container stays absolute, so the panel holds no layout space
    /// (R-82). An empty journal draws its one empty row. The row text comes
    /// from the journal, so the view holds no drawn literal (N-8, D-28).
    fn history_element(&self) -> Div {
        let cursor = self.colour("row", "cursor_bg");
        let mut column = self.panel();
        for (index, line) in self.history.lines().iter().enumerate() {
            let mut row = div().px(px(6.0)).child(line.text.clone());
            if index == self.history.cursor {
                row = row.bg(cursor);
            }
            column = column.child(row);
        }
        div()
            .absolute()
            .top(px(0.0))
            .left(px(0.0))
            .w_full()
            .h_full()
            .flex()
            .items_center()
            .justify_center()
            .child(column.w(relative(0.55)))
    }

    /// The properties panel in the middle of the window (R-114).
    ///
    /// The container stays absolute, so the panel holds no layout space
    /// (R-82). The row text comes from the model.
    fn properties_element(&self) -> Div {
        let mut column = self.panel();
        for row in &self.properties.rows {
            column = column.child(div().px(px(6.0)).child(row.line()));
        }
        if let Some(rest) = self.properties.rest_line() {
            column = column.child(div().px(px(6.0)).child(rest));
        }
        div()
            .absolute()
            .top(px(0.0))
            .left(px(0.0))
            .w_full()
            .h_full()
            .flex()
            .items_center()
            .justify_center()
            .child(column.w(relative(0.55)))
    }

    /// The checksum panel in the middle of the window (R-117).
    ///
    /// The container stays absolute, so the panel holds no layout space
    /// (R-82). The row text comes from the model.
    fn checksum_element(&self) -> Div {
        let mut column = self.panel();
        for line in self.checksum.lines() {
            column = column.child(div().px(px(6.0)).child(line));
        }
        div()
            .absolute()
            .top(px(0.0))
            .left(px(0.0))
            .w_full()
            .h_full()
            .flex()
            .items_center()
            .justify_center()
            .child(column.w(relative(0.55)))
    }

    /// The press on one sidebar row (R-8, R-72, D-47).
    ///
    /// The press names the sidebar as the region and the row as the cursor. A
    /// press on the row that already holds the cursor opens the place in the
    /// focused pane (R-8).
    pub fn click_sidebar(&mut self, index: usize) {
        if index >= self.state.sidebar.places.len() {
            return;
        }
        let opens = self.state.focus == FocusId::Sidebar && self.state.sidebar.cursor == index;
        self.state.focus = FocusId::Sidebar;
        self.state.sidebar.cursor = index;
        self.sidebar.focused = true;
        self.stale = true;
        if opens {
            self.open_place(index);
        }
    }

    /// The press on one row of the pane list (R-72, D-47).
    ///
    /// The press names the pane as the region and the row as the app cursor.
    /// True means the state changed.
    pub fn click_row(&mut self, index: usize) -> bool {
        let Some(id) = focus_pane(&self.state).map(|pane| pane.id) else {
            return false;
        };
        let focus_moved = self.state.focus != FocusId::Pane(id);
        let Some(pane) = focus_pane_mut(&mut self.state) else {
            return false;
        };
        if pane.listing.entries.is_empty() {
            return false;
        }
        let cursor = index.min(pane.listing.entries.len() - 1);
        let row_moved = pane.cursor != cursor;
        pane.cursor = cursor;
        self.state.focus = FocusId::Pane(id);
        self.sidebar.focused = false;
        self.stale = true;
        row_moved || focus_moved
    }

    /// Open the place of one sidebar row in the focused pane (R-8).
    ///
    /// The call reads the place through the storage seam, so a missing
    /// directory gives one notice and no move.
    fn open_place(&mut self, index: usize) {
        let Some(place) = self.state.sidebar.places.get(index) else {
            return;
        };
        let to = place.at.clone();
        let listing = match self.storage.read_dir(&to) {
            Ok(listing) => listing,
            Err(error) => {
                self.notifier.push(Notice {
                    kind: NoticeKind::Error,
                    text: error.to_string(),
                    action: None,
                });
                return;
            }
        };
        let Some(pane) = focus_pane_mut(&mut self.state) else {
            return;
        };
        let id = pane.id;
        pane.move_to(to, listing);
        self.state.focus = FocusId::Pane(id);
        self.sidebar.focused = false;
    }

    /// Read the row selection of the kit and apply it to the state (R-72,
    /// D-47).
    ///
    /// The kit sets its own selection on a press and on an arrow key. The
    /// root moves the app cursor and the focus when that selection differs
    /// from the app cursor. True means the state changed.
    fn sync_list_selection(&mut self, cx: &App) -> bool {
        let Some(list) = &self.list else {
            return false;
        };
        let Some(index) = list.read(cx).selected_index().map(|path| path.row) else {
            return false;
        };
        let unread = match focus_pane(&self.state) {
            Some(pane) => pane.cursor != index,
            None => return false,
        };
        if !unread {
            return false;
        }
        self.click_row(index)
    }

    /// Give the keyboard focus to the region under the app focus.
    ///
    /// The pane list holds the gpui focus. A sidebar region blurs it, so
    /// `Enter` reaches the root listener. A pane region gives the focus back.
    fn sync_keyboard_focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        // The list keeps no gpui focus. It consumes `Enter` and a typed
        // character, and the root listener then never sees the key. The root
        // element holds the focus, so every chord reaches one place (D-50).
        if let Some(handle) = &self.root_focus {
            window.focus(handle, cx);
        }
    }

    /// The prompt of the bottom bar. A command that needs input sets it.
    ///
    /// A waiting prefix writes no text here. The hint panel lists its chords
    /// (design section 18, R-67).
    pub fn prompt_text(&self) -> Option<String> {
        self.prompt.clone()
    }

    /// True when the drawn views no longer match the state (R-4).
    ///
    /// A command run marks the views stale. A state change from another seam
    /// moves the revision or the row count. Both cases rebuild the views.
    fn needs_rebuild(&self) -> bool {
        if self.stale
            || self.revision != revision_of(&self.state)
            || self.rows != row_count(&self.state)
        {
            return true;
        }
        let panes = self
            .state
            .active_tab()
            .map(|tab| tab.root.leaves().len())
            .unwrap_or(0);
        let built = (panes > 1) == self.second.is_some();
        !built || (self.list.is_none() && focus_pane(&self.state).is_some())
    }

    /// Build the pane list of the focused pane of the active tab (R-4).
    ///
    /// The method clamps the cursor first, so a shorter listing keeps the
    /// cursor inside the rows. The kit then scrolls the list to the cursor
    /// row, so a directory enter shows the new rows.
    pub fn rebuild_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(pane) = focus_pane_mut(&mut self.state) {
            pane.clamp_cursor();
        }
        self.revision = revision_of(&self.state);
        self.rows = row_count(&self.state);
        self.stale = false;
        let linemode = self.state.linemode;
        let theme = self.theme.clone();
        let Some(focus) = focus_pane(&self.state).cloned() else {
            self.list = None;
            self.second = None;
            return;
        };
        let focused = matches!(self.state.focus, FocusId::Pane(_)) && self.window_active;
        let list = Self::pane_list(
            self.list.clone(),
            &focus,
            linemode,
            focused,
            &theme,
            window,
            cx,
        );
        self.list = Some(list);
        // The second pane of a split draws beside the focused pane (R-11).
        let other = self.state.active_tab().and_then(|tab| {
            let id = other_leaf(tab, focus.id)?;
            tab.panes.get(&id).cloned()
        });
        match other {
            Some(pane) => {
                let existing = self
                    .second
                    .as_ref()
                    .filter(|(id, _)| *id == pane.id)
                    .map(|(_, list)| list.clone());
                let list = Self::pane_list(existing, &pane, linemode, false, &theme, window, cx);
                self.second = Some((pane.id, list));
            }
            None => self.second = None,
        }
    }

    /// Build or update the list of one pane (design section 5).
    ///
    /// The entity lives for the window lifetime. A key press swaps the row
    /// source in place. A new entity on each press costs a layout pass, and the
    /// window stops answering.
    fn pane_list(
        existing: Option<Entity<ListState<PaneDelegate>>>,
        pane: &Pane,
        linemode: LineMode,
        focused: bool,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<ListState<PaneDelegate>> {
        let marked = vec![false; pane.listing.entries.len()];
        let cursor = pane.cursor;
        let source = RowSource::new(pane, linemode, marked.clone());
        if let Some(list) = existing {
            list.update(cx, |state, cx| {
                state.delegate_mut().source = source;
                // The focus tint belongs to the delegate, so a region move
                // must swap it too (D-55).
                state.delegate_mut().focused = focused;
                // The kit paints `list_active` through its selected index, so an
                // unfocused pane holds no selection and shows the quiet tint (D-57).
                let selection = focused.then(|| IndexPath::new(cursor));
                state.set_selected_index(selection, window, cx);
                state.scroll_to_item(IndexPath::new(cursor), ScrollStrategy::Nearest, window, cx);
                // A delegate swap changes the row count, so the list itself
                // must repaint. Without this call the old rows stay (D-54).
                cx.notify();
            });
            return list;
        }
        let list = PaneView::new(pane, linemode, marked, theme.clone(), focused).state(window, cx);
        list.update(cx, |state, cx| {
            // The kit paints `list_active` through its selected index, so an
            // unfocused pane holds no selection and shows the quiet tint (D-57).
            let selection = focused.then(|| IndexPath::new(cursor));
            state.set_selected_index(selection, window, cx);
            state.scroll_to_item(IndexPath::new(cursor), ScrollStrategy::Nearest, window, cx);
        });
        list
    }

    /// Rebuild the sidebar, the tab bar, and the pane list from the state
    /// (design sections 5, 6, and 7).
    pub fn rebuild_views(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // The palette reads the place of the focused pane on this frame (N-23).
        self.palette_context = palette_context_of(&self.state);
        self.refresh_overlays();
        let focused = self.state.focus == FocusId::Sidebar && self.window_active;
        self.sidebar = SidebarView::new(self.state.sidebar.clone(), focused, self.theme.clone());
        self.tabbar = TabBar::new(
            chips(&self.state.tabs, self.state.active, &[]),
            self.theme.clone(),
        );
        self.rebuild_list(window, cx);
        self.built = true;
    }

    /// Read one token as a colour, with the palette behind a missing token.
    fn colour(&self, group: &str, name: &str) -> Rgba {
        token(&self.theme, group, name)
    }

    /// Add the archive header row to one pane box (R-125).
    fn add_pane_header(&self, boxed: Div, at: Option<&Location>) -> Div {
        match at.and_then(pane_header) {
            Some(text) => boxed.child(
                div()
                    .flex()
                    .flex_row()
                    .px(px(8.0))
                    .py(px(2.0))
                    .text_size(px(12.0))
                    .text_color(token(&self.theme, "row", "meta"))
                    .child(text),
            ),
            None => boxed,
        }
    }

    /// The middle column: the tab bar over the pane list.
    fn main_column(&self, text_colour: Rgba) -> Div {
        let body = match (&self.list, &self.second) {
            // Two panes draw side by side or stacked, at the split ratio (R-11).
            (Some(list), Some((id, second))) => {
                let (axis, ratio) = split_plan(&self.state).unwrap_or((Axis::Horizontal, 0.5));
                // The tree names the order, so a swap moves the panes (R-93).
                let first = self
                    .state
                    .active_tab()
                    .and_then(|tab| tab.root.leaves().first().copied());
                let (near_list, far_list) = if first == Some(*id) {
                    (second, list)
                } else {
                    (list, second)
                };
                let near = relative(ratio);
                let far = relative(1.0 - ratio);
                let near_at = self.pane_at_of_leaf(0);
                let far_at = self.pane_at_of_leaf(1);
                let mut split = div().flex().flex_1();
                let (first, other) = if axis == Axis::Horizontal {
                    split = split.flex_row();
                    (
                        self.add_pane_header(
                            div().flex().flex_col().w(near).h_full(),
                            near_at.as_ref(),
                        )
                        .child(PaneView::element(near_list)),
                        self.add_pane_header(
                            div().flex().flex_col().w(far).h_full(),
                            far_at.as_ref(),
                        )
                        .child(PaneView::element(far_list)),
                    )
                } else {
                    split = split.flex_col();
                    (
                        self.add_pane_header(
                            div().flex().flex_col().h(near).w_full(),
                            near_at.as_ref(),
                        )
                        .child(PaneView::element(near_list)),
                        self.add_pane_header(
                            div().flex().flex_col().h(far).w_full(),
                            far_at.as_ref(),
                        )
                        .child(PaneView::element(far_list)),
                    )
                };
                split.child(first).child(other)
            }
            (Some(list), None) => {
                let at = focus_pane(&self.state).map(|pane| pane.at.clone());
                self.add_pane_header(div().flex().flex_col().flex_1(), at.as_ref())
                    .child(PaneView::element(list))
            }
            (None, _) => {
                let at = focus_pane(&self.state)
                    .map(|pane| pane.at.to_string())
                    .unwrap_or_default();
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .px(px(8.0))
                    .py(px(4.0))
                    .text_size(px(12.0))
                    .text_color(text_colour)
                    .child(at)
            }
        };
        let mut column = div()
            .flex()
            .flex_col()
            .flex_1()
            .child(self.tabbar.element())
            .child(body);
        if let Some(prompt) = self.prompt_text() {
            let accent = self.colour("palette", "accent");
            column = column.child(
                div()
                    .h(px(20.0))
                    .px(px(8.0))
                    .text_size(px(12.0))
                    .text_color(accent)
                    .child(prompt),
            );
        }
        column
    }

    /// The location of the pane at one leaf of the active tab (R-125).
    fn pane_at_of_leaf(&self, index: usize) -> Option<Location> {
        let tab = self.state.active_tab()?;
        let leaves = tab.root.leaves();
        let id = leaves.get(index)?;
        tab.panes.get(id).map(|pane| pane.at.clone())
    }

    /// The status bar of the cursor entry (R-135, N-24).
    ///
    /// The bar reads `AppState::status` on each draw, so a cursor move and a
    /// mark change reach the same frame.
    fn status_bar(&self) -> Div {
        StatusView::new(self.state.status()).element(&self.theme, STATUS_HEIGHT)
    }
}

/// The failure message of the last checksum task (R-117).
///
/// A checksum task that fails keeps its message. A row with no digest shows
/// this message.
fn checksum_failure(views: &[TaskView]) -> Option<String> {
    views
        .iter()
        .rev()
        .find(|view| view.kind == PlanKind::Checksum)
        .and_then(|view| match &view.state {
            TaskState::Failed(message) => Some(message.clone()),
            _ => None,
        })
}

/// Add one frame step to the hint timer, and ask for the next frame while the
/// panel stays closed (D-60, N-11).
fn walk_hint(entity: Entity<Root>, window: &mut Window, cx: &mut App) {
    entity.update(cx, |root, cx| {
        root.tick_hint(Instant::now());
        cx.notify();
    });
    if entity.read(cx).hint_walking() {
        window.on_next_frame(move |window, cx| walk_hint(entity, window, cx));
    }
}

/// Read one gpui key name as a `PlatformKey` name and a shift flag.
///
/// gpui names the named keys in lower case. It reports a shifted letter as a
/// lower-case letter with the shift flag. `PlatformKey` holds `Esc`, `PageUp`,
/// and an upper-case letter (design section 3.7).
pub fn key_name(key: &str, shift: bool) -> (String, bool) {
    let named = match key {
        // A Linux keysym name arrives for punctuation, and the app keymap
        // holds the character (design section 3.7, D-51).
        "period" => ".",
        "comma" => ",",
        "slash" => "/",
        "minus" => "-",
        "equal" => "=",
        "bracketleft" => "[",
        "bracketright" => "]",
        "backslash" => "\\",
        "semicolon" => ";",
        "apostrophe" => "'",
        "grave" => "`",
        "escape" => "Esc",
        "space" => "Space",
        "enter" => "Enter",
        "tab" => "Tab",
        "backspace" => "Backspace",
        "delete" => "Delete",
        "insert" => "Insert",
        "home" => "Home",
        "end" => "End",
        "pageup" | "page_up" => "PageUp",
        "pagedown" | "page_down" => "PageDown",
        "up" => "Up",
        "down" => "Down",
        "left" => "Left",
        "right" => "Right",
        other => other,
    };
    let letter = named.chars().count() == 1
        && named
            .chars()
            .next()
            .is_some_and(|first| first.is_ascii_alphabetic());
    if shift && letter {
        (named.to_ascii_uppercase(), false)
    } else {
        (named.to_string(), shift)
    }
}

/// One region of the window (R-1).
///
/// `left_edge` marks the region with a left border. The sidebar draws none, so
/// the window edge stays clean.
fn region(share: f32, background: Rgba, border: Rgba, left_edge: bool, body: Div) -> Div {
    let mut region = div()
        .flex()
        .flex_col()
        .h_full()
        .w(relative(share))
        .bg(background);
    if left_edge {
        region = region.border_l_1().border_color(border);
    }
    region.child(body)
}

impl Render for Root {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The first frame builds the list one time. A later rebuild runs in
        // the key listener, because an entity build inside `render` starts a
        // second render and the loop never ends (design section 5).
        if self.root_focus.is_none() {
            let handle = cx.focus_handle();
            handle.focus(window, cx);
            self.root_focus = Some(handle);
        }
        if !self.built {
            self.built = true;
            self.rebuild_views(window, cx);
        }
        // The kit paints its own row hover from a near-white accent. One write
        // sets both copies of the token to the soft tint (D-57).
        if !self.hover_token_set {
            let colour = self
                .theme
                .color("row", "hover_bg")
                .map_or_else(|| crate::colour::hex("#1b1e24"), crate::colour::hex);
            let hsla: crate::gpui_prelude::Hsla = colour.into();
            let cursor = self
                .theme
                .color("row", "cursor_bg")
                .map_or_else(|| crate::colour::hex("#382f24"), crate::colour::hex);
            let cursor: crate::gpui_prelude::Hsla = cursor.into();
            let theme = crate::gpui_prelude::component::Theme::global_mut(cx);
            theme.colors.list_hover = hsla;
            theme.tokens.list_hover = hsla.into();
            theme.colors.list_active = cursor;
            theme.tokens.list_active = cursor.into();
            theme.colors.list_active_border = cursor;
            theme.tokens.list_active_border = cursor.into();
            self.hover_token_set = true;
        }
        // A window without the compositor focus keeps the quiet cursor, so the
        // app says which window answers (D-56).
        let active = window.is_window_active();
        if active != self.window_active {
            self.window_active = active;
            self.rebuild_views(window, cx);
        }
        // The kit owns the row selection of the list. The root reads it, so a
        // press on a row moves the app cursor and the focus (R-72, D-47).
        self.sync_list_selection(cx);
        let surface = self.colour("region", "pane_bg");
        let sidebar_bg = self.colour("region", "sidebar_bg");
        let border = self.colour("region", "border");
        let text_colour = self.colour("row", "name");
        // One press on a row names the sidebar and the row cursor (R-8, D-47).
        let sidebar = self.sidebar.element_with(|index, row| {
            row.id(("sidebar-row", index))
                .on_click(cx.listener(move |root, _: &ClickEvent, window, cx| {
                    root.click_sidebar(index);
                    if root.needs_rebuild() {
                        root.rebuild_views(window, cx);
                    }
                    cx.notify();
                }))
                // A row under the pointer takes the light hover tint (D-57).
                .on_hover(cx.listener(move |root, hovered: &bool, _window, cx| {
                    if std::env::var_os("BOWER_KEY_LOG").is_some() {
                        eprintln!("bower hover: row {index} hovered={hovered}");
                    }
                    let next = hovered.then_some(index);
                    if root.sidebar.hover != next {
                        root.sidebar.hover = next;
                        cx.notify();
                    }
                }))
                .into_any_element()
        });
        let main = self.main_column(text_colour);
        // gpui binds a key listener to an element, so the root element holds
        // the handler. A prefix waits and a command run redraws the frame.
        let keys = cx.listener(|root, event: &KeyDownEvent, window, cx| {
            let keystroke = &event.keystroke;
            // A printable key names itself through `key_char`, so `.` and `,`
            // reach the keymap whatever name the platform reports (D-51).
            let typed = keystroke
                .key_char
                .clone()
                .filter(|text| text.chars().count() == 1);
            let (key, shift) = match typed {
                Some(text) if text == " " => ("Space".to_string(), false),
                Some(text) if !keystroke.modifiers.control && !keystroke.modifiers.alt => {
                    (text, false)
                }
                _ => key_name(&keystroke.key, keystroke.modifiers.shift),
            };
            if std::env::var_os("BOWER_KEY_LOG").is_some() {
                eprintln!(
                    "bower key: report={} char={:?} key={} shift={} ctrl={} alt={}",
                    keystroke.key,
                    keystroke.key_char,
                    key,
                    shift,
                    keystroke.modifiers.control,
                    keystroke.modifiers.alt
                );
            }
            // A press on a row comes before the key, so the key moves from the
            // row that the user pressed (R-72, D-47).
            root.sync_list_selection(cx);
            let handled = root.on_key(
                &key,
                keystroke.modifiers.control,
                shift,
                keystroke.modifiers.alt,
            );
            // The list holds a copy of the rows, so a command that changed the
            // pane rebuilds it here, where the window handle lives.
            if handled && root.needs_rebuild() {
                root.rebuild_views(window, cx);
            }
            // The gpui focus follows the region. A focused list eats `Enter`
            // before the root listener sees it, so the sidebar blurs it and a
            // pane gives it back (R-8, R-72).
            root.sync_keyboard_focus(window, cx);
            // The hint timer adds one step per frame until the delay passes
            // (R-67, D-60, N-11).
            if root.hint_walking() {
                let entity = cx.entity();
                window.on_next_frame(move |window, cx| walk_hint(entity, window, cx));
            }
            cx.notify();
            if handled {
                cx.stop_propagation();
            }
        });
        let regions = div()
            .flex()
            .flex_row()
            .flex_1()
            .w_full()
            .bg(surface)
            .child(region(SIDEBAR_SHARE, sidebar_bg, border, false, sidebar))
            .child(main);
        // The status bar is the bottom row of the window (R-135, D-110).
        let window = div()
            .flex()
            .flex_col()
            .size_full()
            .child(regions)
            .child(self.status_bar());
        let mut root = div().relative().size_full();
        if let Some(handle) = &self.root_focus {
            root = root.track_focus(handle);
        }
        root = root.child(window);
        // The overlay sits above the regions and holds no layout space (R-82).
        if let Some(overlay) = self.overlay_element() {
            root = root.child(overlay);
        }
        root.on_key_down(keys)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use bower_fs::undo::{
        Journal, JournalItem, JournalKind, JournalState, NewRecord, OldMeta, SchemeTag,
        WireLocation,
    };
    use bower_shared::{Entry, IconId, Listing, Location, PaneId, TabId};

    use super::*;

    /// One tab with three entries.
    fn state() -> AppState {
        let at = Location::new_local("/tmp/one");
        let listing = Listing {
            at,
            entries: Arc::from(vec![
                Entry::file("alpha.txt"),
                Entry::file("beta.txt"),
                Entry::file("gamma.txt"),
            ]),
            generation: 0,
            readable: true,
            truncated: false,
        };
        AppState::new(Tab::new(TabId(1), Pane::new(PaneId(1), listing)))
    }

    #[test]
    fn the_boot_rows_hold_the_three_names_of_the_focused_pane() {
        let state = state();
        assert_eq!(boot_rows(&state), ["alpha.txt", "beta.txt", "gamma.txt"]);
    }

    #[test]
    fn archive_pane_header_names_the_archive_and_the_inner_path() {
        let at = Location::from_parts(
            Scheme::Archive {
                container: PathBuf::from("/tmp/a.zip"),
            },
            PathBuf::from("/inner/sub"),
        );
        let header = pane_header(&at).expect("the archive header");
        assert_eq!(header, "archive:/tmp/a.zip:/inner/sub");
        assert!(header.contains("a.zip"));
        assert!(header.contains("/inner/sub"));
        assert_eq!(pane_header(&Location::new_local("/tmp/one")), None);
    }

    #[test]
    fn the_palette_context_reads_the_scheme_of_the_focused_pane() {
        let mut state = state();
        assert_eq!(palette_context_of(&state), PaletteContext::local());
        let pane = state
            .active_tab_mut()
            .and_then(Tab::focused_mut)
            .expect("the tab holds a pane");
        pane.at = Location {
            scheme: Scheme::Archive {
                container: "/tmp/one.zip".into(),
            },
            path: "/tmp/one.zip/alpha.txt".into(),
        };
        assert_eq!(
            palette_context_of(&state),
            PaletteContext { in_archive: true }
        );
    }

    /// The handles of one test window: the shipped keymap, one worker, and the
    /// local storage.
    fn handles() -> WindowHandles {
        let keymap = bower_config::Keymap::from_text(
            std::path::Path::new("keymap.toml"),
            bower_config::defaults::KEYMAP_TEXT,
        )
        .unwrap();
        let registry = bower_core::full_registry();
        let bindings = bower_core::build_keymap(&keymap, &registry, "\\").unwrap();
        let storage: Arc<dyn Storage> = Arc::new(bower_fs::Local::new());
        WindowHandles {
            dispatcher: Dispatcher::new(bindings, registry),
            tasks: TaskEngine::new(1, Arc::clone(&storage)),
            notifier: Notifier::new(),
            storage,
            shell_template: String::new(),
            terminal_template: String::new(),
            opener_rules: Vec::new(),
            preview: bower_core::PreviewRules::default(),
            hint_delay: 300,
        }
    }

    fn root() -> Root {
        Root::new(state(), Theme::default(), handles())
    }

    #[test]
    fn the_split_chord_gives_a_second_pane() {
        let mut root = root();
        assert!(root.on_key("w", true, false, false));
        assert!(root.on_key("p", false, false, false));
        assert!(root.on_key("v", false, false, false));
        assert_eq!(root.state.active_tab().map(|tab| tab.panes.len()), Some(2));
        assert_eq!(
            split_plan(&root.state).map(|(axis, _)| axis),
            Some(Axis::Horizontal)
        );
    }

    #[test]
    fn a_swap_reverses_the_draw_order() {
        let mut state = state();
        let focus = state.active_tab().expect("the tab").focus;
        let new = state
            .active_tab_mut()
            .expect("the tab")
            .split(Axis::Horizontal, 0.5)
            .expect("the first split");
        assert_eq!(draw_order(&state), Some((focus, new)));
        state.active_tab_mut().expect("the tab").swap_panes();
        assert_eq!(draw_order(&state), Some((new, focus)));
    }

    #[test]
    fn a_split_plan_reads_the_axis_and_the_ratio() {
        let mut state = state();
        assert_eq!(split_plan(&state), None);
        let focus = state.active_tab().expect("the tab is there").focus;
        let new = state
            .active_tab_mut()
            .expect("the tab is there")
            .split(Axis::Horizontal, 0.5)
            .expect("the first split");
        assert_eq!(split_plan(&state), Some((Axis::Horizontal, 0.5)));
        let tab = state.active_tab().expect("the tab is there");
        assert_eq!(other_leaf(tab, focus), Some(new));
        assert_eq!(other_leaf(tab, new), Some(focus));
    }

    #[test]
    fn one_tab_gives_one_chip_one_pane_and_the_same_rows() {
        let root = root();
        assert_eq!(root.state.tabs.len(), 1);
        assert_eq!(root.state.active_tab().map(|tab| tab.panes.len()), Some(1));
        assert_eq!(root.tabbar.chips.len(), 1);
        assert_eq!(root.tabbar.chips[0].title, "one");
        assert!(root.sidebar.rows().is_empty());
        assert!(root.list.is_none());
        assert_eq!(
            boot_rows(&root.state),
            ["alpha.txt", "beta.txt", "gamma.txt"]
        );
    }

    #[test]
    fn a_state_without_a_tab_gives_no_rows() {
        let empty = AppState::default();
        assert!(boot_rows(&empty).is_empty());
    }

    /// One tab over `dir` with one subdirectory, and a sidebar of two places.
    fn two_places_state(dir: &tempfile::TempDir) -> AppState {
        let storage = bower_fs::Local::new();
        let at = Location::new_local(dir.path());
        let sub = at.join("sub");
        storage.create_dir(&sub).unwrap();
        storage.write(&sub.join("inner.txt"), b"").unwrap();
        let listing = storage.read_dir(&at).unwrap();
        let mut state = AppState::new(Tab::new(TabId(1), Pane::new(PaneId(1), listing)));
        state.sidebar.places = vec![
            bower_core::Place {
                name: "Home".to_string(),
                icon: IconId::new("home"),
                at,
                kind: bower_core::PlaceKind::Fixed,
            },
            bower_core::Place {
                name: "Work".to_string(),
                icon: IconId::new("dir"),
                at: sub,
                kind: bower_core::PlaceKind::Favorite,
            },
        ];
        state
    }

    #[test]
    fn a_sidebar_click_sets_the_focus_and_the_cursor_and_a_second_click_opens_the_place() {
        let dir = tempfile::tempdir().unwrap();
        let mut root = Root::new(two_places_state(&dir), Theme::default(), handles());
        root.click_sidebar(1);
        assert_eq!(root.state.focus, FocusId::Sidebar);
        assert_eq!(root.state.sidebar.cursor, 1);
        assert!(root.sidebar.focused);
        // The second press on the same row opens the place (R-8).
        root.click_sidebar(1);
        let pane = focus_pane(&root.state).expect("the tab holds a pane");
        assert_eq!(pane.at, Location::new_local(dir.path().join("sub")));
        assert_eq!(root.state.focus, FocusId::Pane(PaneId(1)));
        assert!(!root.sidebar.focused);
        assert_eq!(boot_rows(&root.state), ["inner.txt"]);
    }

    #[test]
    fn a_pane_click_sets_the_app_cursor_and_the_focus() {
        let mut root = root();
        root.state.focus = FocusId::Sidebar;
        assert!(root.click_row(2));
        assert_eq!(root.state.focus, FocusId::Pane(PaneId(1)));
        assert_eq!(
            focus_pane(&root.state)
                .expect("the tab holds a pane")
                .cursor,
            2
        );
        assert!(!root.sidebar.focused);
    }

    /// One directory with one file and one subdirectory that holds one file.
    fn entered_state(dir: &tempfile::TempDir) -> AppState {
        let storage = bower_fs::Local::new();
        let root = Location::new_local(dir.path());
        let sub = root.join("sub");
        storage.create_dir(&sub).unwrap();
        storage.write(&root.join("top.txt"), b"").unwrap();
        storage.write(&sub.join("inner.txt"), b"").unwrap();
        let listing = storage.read_dir(&root).unwrap();
        AppState::new(Tab::new(TabId(1), Pane::new(PaneId(1), listing)))
    }

    #[test]
    fn one_enter_run_changes_the_rows_of_the_list() {
        let dir = tempfile::tempdir().unwrap();
        let mut root = Root::new(entered_state(&dir), Theme::default(), handles());
        let index = root
            .state
            .active_tab()
            .and_then(Tab::focused)
            .and_then(|pane| {
                pane.listing
                    .entries
                    .iter()
                    .position(|entry| entry.name_lossy() == "sub")
            })
            .expect("the listing holds the subdirectory");
        root.state
            .active_tab_mut()
            .and_then(Tab::focused_mut)
            .expect("the tab holds a pane")
            .cursor = index;
        assert!(root.on_key("l", false, false, false));
        assert_eq!(boot_rows(&root.state), ["inner.txt"]);
        // A handled command marks the views stale, so the next frame draws
        // the new rows (D-45).
        assert!(root.needs_rebuild());
    }

    #[test]
    fn a_thousand_cursor_keys_stay_under_a_tenth_of_a_millisecond_each() {
        let dir = tempfile::tempdir().unwrap();
        let entries: Vec<Entry> = (0..100_000)
            .map(|index| Entry::file(format!("file{index:06}.txt")))
            .collect();
        let at = Location::new_local(dir.path());
        let listing = Listing {
            at: at.clone(),
            entries: std::sync::Arc::from(entries),
            generation: 1,
            readable: true,
            truncated: false,
        };
        let pane = Pane::new(PaneId(1), listing);
        let state = AppState::new(Tab::new(TabId(1), pane));
        let mut root = Root::new(state, Theme::default(), handles());
        let start = std::time::Instant::now();
        for _ in 0..1000 {
            assert!(root.on_key("j", false, false, false));
        }
        let each = start.elapsed() / 1000;
        assert!(
            each < std::time::Duration::from_micros(100),
            "one key took {each:?}, and the list holds 100000 rows"
        );
    }

    #[test]
    fn a_parent_run_after_an_enter_returns_to_the_outer_rows() {
        let dir = tempfile::tempdir().unwrap();
        let mut root = Root::new(entered_state(&dir), Theme::default(), handles());
        let index = root
            .state
            .active_tab()
            .and_then(Tab::focused)
            .and_then(|pane| {
                pane.listing
                    .entries
                    .iter()
                    .position(|entry| entry.name_lossy() == "sub")
            })
            .expect("the listing holds the subdirectory");
        root.state
            .active_tab_mut()
            .and_then(Tab::focused_mut)
            .expect("the tab holds a pane")
            .cursor = index;
        assert!(root.on_key("l", false, false, false));
        assert_eq!(boot_rows(&root.state), ["inner.txt"]);
        assert!(root.on_key("h", false, false, false));
        assert!(
            boot_rows(&root.state).iter().any(|row| row == "sub"),
            "the parent rows come back"
        );
    }

    #[test]
    fn one_chord_runs_one_command() {
        let mut root = root();
        assert_eq!(root.state.tabs.len(), 1);
        assert!(root.on_key("t", false, false, false));
        assert_eq!(root.state.tabs.len(), 2);
        assert!(root.notifier.is_empty());
    }

    #[test]
    fn an_unbound_key_gives_no_command_and_no_notice() {
        let mut root = root();
        assert!(!root.on_key("z", false, false, false));
        assert!(root.notifier.is_empty());
        assert_eq!(root.prompt_text(), None);
    }

    #[test]
    fn a_waiting_prefix_writes_no_bottom_text() {
        let mut root = root();
        assert!(root.on_key("w", true, false, false));
        assert!(!root.dispatcher.pending.is_empty());
        assert_eq!(root.prompt_text(), None);
    }

    #[test]
    fn a_stub_command_pushes_one_error_notice() {
        let mut root = root();
        assert!(root.on_key("b", true, false, false));
        let notices = root.notifier.snapshot();
        assert_eq!(notices.len(), 1);
        assert_eq!(notices[0].kind, NoticeKind::Error);
        assert!(notices[0].text.contains("sidebar:toggle"));
    }

    #[test]
    fn a_shifted_letter_gives_the_upper_case_key() {
        assert_eq!(key_name("g", true), ("G".to_string(), false));
        assert_eq!(key_name("j", false), ("j".to_string(), false));
        assert_eq!(key_name("escape", false), ("Esc".to_string(), false));
        assert_eq!(key_name("space", true), ("Space".to_string(), true));
    }

    #[test]
    fn a_keysym_name_gives_the_character_of_the_key() {
        assert_eq!(key_name("period", false), (".".to_string(), false));
        assert_eq!(key_name("comma", false), (",".to_string(), false));
        assert_eq!(key_name("bracketleft", false), ("[".to_string(), false));
        assert_eq!(key_name(".", false), (".".to_string(), false));
        assert_eq!(key_name(",", false), (",".to_string(), false));
        assert_eq!(key_name("slash", true), ("/".to_string(), true));
    }

    /// Open the palette through the state, so a test holds no window.
    fn open_palette(root: &mut Root) {
        root.state.palette_open = true;
        root.refresh_overlays();
    }

    #[test]
    fn each_state_flag_derives_its_overlay() {
        let mut root = root();
        assert_eq!(root.overlay, Overlay::None);
        open_palette(&mut root);
        assert_eq!(root.overlay, Overlay::Palette);
        root.state.palette_open = false;
        root.state.tasks_open = true;
        root.refresh_overlays();
        assert_eq!(root.overlay, Overlay::Tasks);
        root.state.tasks_open = false;
        root.refresh_overlays();
        assert_eq!(root.overlay, Overlay::None);
    }

    #[test]
    fn the_overlay_element_exists_only_while_a_panel_is_open() {
        let mut root = root();
        assert!(root.overlay_element().is_none());
        open_palette(&mut root);
        assert!(root.overlay_element().is_some());
    }

    #[test]
    fn each_open_panel_gives_one_element() {
        let mut root = root();
        root.state.tasks_open = true;
        root.refresh_overlays();
        assert_eq!(root.overlay, Overlay::Tasks);
        assert!(root.overlay_element().is_some());
        let id = bower_core::CommandId("file:create-dir");
        assert!(root.run_command(id, None));
        assert_eq!(root.overlay, Overlay::Input);
        assert!(root.overlay_element().is_some());
    }

    #[test]
    fn a_prefix_with_two_children_opens_the_hint_panel_after_the_delay() {
        let mut root = root();
        assert!(root.on_key("w", true, false, false));
        assert_eq!(root.overlay, Overlay::None);
        let start = root.hint_start.expect("the timer starts");
        root.tick_hint(start + std::time::Duration::from_millis(400));
        assert_eq!(root.overlay, Overlay::Hints);
        assert!(root.hint.rows.len() >= 2);
    }

    #[test]
    fn esc_closes_the_hint_panel_and_the_pending_chord() {
        let mut root = root();
        assert!(root.on_key("w", true, false, false));
        let start = root.hint_start.expect("the timer starts");
        root.tick_hint(start + std::time::Duration::from_millis(400));
        assert_eq!(root.overlay, Overlay::Hints);
        assert!(root.on_key("Esc", false, false, false));
        assert_eq!(root.overlay, Overlay::None);
        assert!(root.dispatcher.pending.is_empty());
    }

    #[test]
    fn esc_closes_the_open_palette() {
        let mut root = root();
        open_palette(&mut root);
        assert!(root.on_key("Esc", false, false, false));
        assert!(!root.state.palette_open);
        assert_eq!(root.overlay, Overlay::None);
    }

    #[test]
    fn a_letter_in_the_palette_goes_to_the_query_and_not_to_the_pane() {
        let mut root = root();
        let before = focus_pane(&root.state).map(|pane| pane.cursor);
        open_palette(&mut root);
        assert!(root.on_key("j", false, false, false));
        assert_eq!(root.state.palette_query, "j");
        assert_eq!(focus_pane(&root.state).map(|pane| pane.cursor), before);
    }

    #[test]
    fn enter_runs_the_palette_row_under_the_cursor() {
        let mut root = root();
        open_palette(&mut root);
        root.state.palette_query = "Task list".to_string();
        root.refresh_overlays();
        assert_eq!(root.palette.selected().map(|row| row.id), Some("task:list"));
        assert!(root.on_key("Enter", false, false, false));
        assert!(root.state.tasks_open);
        assert!(!root.state.palette_open);
    }

    #[test]
    fn the_colon_line_runs_a_named_command() {
        let mut root = root();
        open_palette(&mut root);
        for character in ":tab:new".chars() {
            assert!(root.on_key(&character.to_string(), false, false, false));
        }
        assert!(root.on_key("Enter", false, false, false));
        assert_eq!(root.state.tabs.len(), 2);
    }

    #[test]
    fn a_command_that_asks_opens_the_input_row() {
        let mut root = root();
        let id = bower_core::CommandId("file:create-dir");
        assert!(root.run_command(id, None));
        assert!(root.input.is_some());
        assert_eq!(root.overlay, Overlay::Input);
        assert_eq!(
            root.input_origin.map(|id| id.as_str()),
            Some("file:create-dir")
        );
    }

    #[test]
    fn esc_closes_the_input_row() {
        let mut root = root();
        let id = bower_core::CommandId("file:create-dir");
        assert!(root.run_command(id, None));
        assert!(root.on_key("Esc", false, false, false));
        assert!(root.input.is_none());
        assert_eq!(root.overlay, Overlay::None);
    }

    #[test]
    fn the_answered_input_row_creates_the_directory() {
        let dir = tempfile::tempdir().unwrap();
        let mut root = Root::new(entered_state(&dir), Theme::default(), handles());
        root.state.focus = FocusId::Pane(PaneId(1));
        let id = bower_core::CommandId("file:create-dir");
        assert!(root.run_command(id, None));
        for character in "alpha".chars() {
            assert!(root.on_key(&character.to_string(), false, false, false));
        }
        assert!(root.on_key("Enter", false, false, false));
        assert!(root.input.is_none());
        assert!(
            dir.path().join("alpha").is_dir(),
            "the answered row builds the directory"
        );
    }

    #[test]
    fn the_colon_line_passes_its_argument() {
        let dir = tempfile::tempdir().unwrap();
        let mut root = Root::new(entered_state(&dir), Theme::default(), handles());
        root.state.focus = FocusId::Pane(PaneId(1));
        open_palette(&mut root);
        for character in ":file:create-dir beta".chars() {
            assert!(root.on_key(&character.to_string(), false, false, false));
        }
        assert!(root.on_key("Enter", false, false, false));
        assert!(
            dir.path().join("beta").is_dir(),
            "the argument reaches the command"
        );
    }

    #[test]
    fn the_task_panel_takes_esc() {
        let mut root = root();
        root.state.tasks_open = true;
        root.refresh_overlays();
        assert!(root.on_key("Esc", false, false, false));
        assert!(!root.state.tasks_open);
        assert_eq!(root.overlay, Overlay::None);
    }

    /// Open the undo history through the state, so a test holds no window
    /// (R-129).
    fn open_history(root: &mut Root) {
        root.state.undo_history_open = true;
        root.refresh_overlays();
    }

    #[test]
    fn the_history_overlay_opens_from_the_flag_and_draws_one_empty_row() {
        let mut root = root();
        assert_eq!(root.overlay, Overlay::None);
        open_history(&mut root);
        assert_eq!(root.overlay, Overlay::History);
        assert!(root.overlay_element().is_some());
        assert!(root.history.rows.is_empty());
        let lines = root.history.lines();
        assert_eq!(lines.len(), 1, "an empty journal draws one row");
        assert_eq!(lines[0].text, crate::undo::EMPTY_ROW);
        assert_eq!(root.history.action(), None);
    }

    #[test]
    fn esc_closes_the_history_overlay() {
        let mut root = root();
        open_history(&mut root);
        assert!(root.on_key("Esc", false, false, false));
        assert!(!root.state.undo_history_open);
        assert_eq!(root.overlay, Overlay::None);
        assert!(root.overlay_element().is_none());
    }

    #[test]
    fn properties_and_checksum_overlays_draw_and_close_on_esc() {
        let mut root = root();
        root.state.properties = vec![Location::new_local("/tmp/one/alpha.txt")];
        root.state.properties_open = true;
        root.refresh_overlays();
        assert_eq!(root.overlay, Overlay::Properties);
        assert!(root.overlay_element().is_some());
        assert_eq!(root.properties.rows.len(), 1);
        assert!(root.on_key("Esc", false, false, false));
        assert!(!root.state.properties_open);
        assert_eq!(root.overlay, Overlay::None);
        assert!(root.overlay_element().is_none());

        root.state.checksums = vec![bower_core::state::ChecksumRow {
            at: Location::new_local("/tmp/one/alpha.txt"),
            digest: "abcd".to_string(),
        }];
        root.refresh_overlays();
        assert_eq!(root.overlay, Overlay::Checksum);
        assert!(root.overlay_element().is_some());
        assert_eq!(
            root.checksum.lines(),
            vec!["/tmp/one/alpha.txt  abcd".to_string()]
        );
        assert!(root.on_key("Esc", false, false, false));
        assert!(root.state.checksums.is_empty());
        assert_eq!(root.overlay, Overlay::None);
        assert!(root.overlay_element().is_none());
    }

    #[test]
    fn a_finished_paste_task_clears_the_cut_register_with_one_notice() {
        let dir = tempfile::tempdir().unwrap();
        let mut root = Root::new(entered_state(&dir), Theme::default(), handles());
        let from = Location::new_local(dir.path().join("top.txt"));
        let to = Location::new_local(dir.path().join("copy.txt"));
        let plan = bower_core::Plan {
            kind: bower_core::PlanKind::Copy,
            items: vec![bower_core::PlanItem {
                from: from.clone(),
                to,
                policy: bower_core::ConflictPolicy::Replace,
            }],
            total_bytes: None,
        };
        let id = root.tasks.submit(plan, bower_core::Priority::User);
        let view = root
            .tasks
            .wait(id, std::time::Duration::from_secs(2))
            .expect("the copy task ends");
        assert_eq!(view.state, bower_core::TaskState::Done);
        root.state.register = bower_core::Register {
            items: vec![from],
            cut: true,
        };
        root.state.paste_task = Some(id);
        root.refresh_overlays();
        assert!(root.state.register.is_empty(), "the cut register clears");
        assert!(!root.state.register.cut);
        assert_eq!(root.state.paste_task, None);
        let notices = root.notifier.snapshot();
        assert_eq!(notices.len(), 1, "the paste shows one notice");
        assert_eq!(notices[0].kind, NoticeKind::Info);
        // A later draw reports nothing, so the notice stays one line.
        root.refresh_overlays();
        assert_eq!(root.notifier.snapshot().len(), 1);
    }

    /// The journal item of one local path, with its size and its time (D-99).
    fn journal_item(storage: &bower_fs::Local, at: &std::path::Path) -> JournalItem {
        use std::os::unix::ffi::OsStrExt;
        let entry = storage
            .stat(&Location::new_local(at))
            .expect("the stat of the entry");
        JournalItem {
            from: WireLocation {
                scheme: SchemeTag::Local,
                container: None,
                path: at.as_os_str().as_bytes().to_vec(),
            },
            to: None,
            backup: None,
            size: entry.size,
            mtime_ns: entry
                .modified
                .and_then(|at| at.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|since| since.as_nanos() as i128)
                .unwrap_or(0),
            inode: 0,
            old: Some(OldMeta {
                mode: 0o644,
                uid: 0,
                gid: 0,
                atime_ns: 0,
                mtime_ns: 0,
            }),
        }
    }

    /// One root over `state()`, with a journal of two mode records for two
    /// new files, and the history overlay open (R-129).
    fn history_root(dir: &tempfile::TempDir) -> Root {
        let storage = bower_fs::Local::new();
        let paths = [dir.path().join("one.txt"), dir.path().join("two.txt")];
        for at in &paths {
            storage
                .write(&Location::new_local(at), b"one")
                .expect("one file");
        }
        let mut journal = Journal::load(Some(dir.path().join("state"))).expect("one journal");
        for at in &paths {
            let item = journal_item(&storage, at);
            journal
                .append(NewRecord::done(JournalKind::SetMode, vec![item]))
                .expect("one record");
        }
        let mut handles = handles();
        let tasks = handles.tasks.attach_journal(journal);
        handles.tasks = tasks;
        let mut root = Root::new(state(), Theme::default(), handles);
        assert!(root.run_command(bower_core::CommandId("undo:history"), None));
        root.refresh_overlays();
        root
    }

    #[test]
    fn the_history_cursor_moves_and_enter_undoes_the_done_rows_above_it() {
        let dir = tempfile::tempdir().unwrap();
        let mut root = history_root(&dir);
        assert_eq!(root.overlay, Overlay::History);
        assert_eq!(root.history.rows.len(), 2);
        assert_eq!(root.state.undo.records.len(), 2);
        // The newer record sits first, so `j` moves toward the older one.
        assert_eq!(root.history.cursor, 0);
        assert!(root.on_key("j", false, false, false));
        assert_eq!(root.history.cursor, 1);
        assert!(root.on_key("j", false, false, false));
        assert_eq!(root.history.cursor, 1, "the cursor stops at the last row");
        assert!(root.on_key("k", false, false, false));
        assert_eq!(root.history.cursor, 0);
        assert!(root.on_key("j", false, false, false));
        // Enter sends one step for each done row above the target (R-129).
        assert!(root.on_key("Enter", false, false, false));
        let states: Vec<JournalState> = root
            .state
            .undo
            .records
            .iter()
            .map(|record| record.state)
            .collect();
        assert_eq!(states, [JournalState::Undone, JournalState::Undone]);
        assert!(root.notifier.is_empty(), "each step took effect");
        assert_eq!(root.overlay, Overlay::History, "the panel stays open");
    }

    #[test]
    fn enter_on_an_undone_row_stops_at_the_first_failed_step() {
        let dir = tempfile::tempdir().unwrap();
        let mut root = history_root(&dir);
        // The first undo leaves the newer record undone.
        assert!(root.on_key("Enter", false, false, false));
        assert_eq!(root.state.undo.records[1].state, JournalState::Undone);
        assert!(root.notifier.is_empty());
        assert_eq!(root.history.cursor, 0);
        // A mode record holds no redo value, so the redo refuses (R-129).
        assert!(root.on_key("Enter", false, false, false));
        assert_eq!(
            root.state.undo.records[1].state,
            JournalState::Undone,
            "a refused step changes no record"
        );
        let notices = root.notifier.snapshot();
        assert_eq!(notices.len(), 1);
        assert_eq!(notices[0].kind, NoticeKind::Error);
    }

    /// The preview rules of one shell script, which runs through `sh`
    /// (R-100, R-101).
    fn shell_preview(script: &str) -> bower_core::PreviewRules {
        bower_core::PreviewRules {
            program: "/bin/sh".to_string(),
            overlay_args: vec![
                "-c".to_string(),
                script.to_string(),
                "bower-preview-stub".to_string(),
            ],
            ..bower_core::PreviewRules::default()
        }
    }

    /// One root over a folder with one file, and `rules` as the preview rules
    /// (R-100).
    fn preview_root(dir: &tempfile::TempDir, rules: bower_core::PreviewRules) -> Root {
        let storage = bower_fs::Local::new();
        let at = Location::new_local(dir.path());
        storage.write(&at.join("alpha.txt"), b"one").unwrap();
        let listing = storage.read_dir(&at).unwrap();
        let state = AppState::new(Tab::new(TabId(1), Pane::new(PaneId(1), listing)));
        let mut handles = handles();
        handles.preview = rules;
        Root::new(state, Theme::default(), handles)
    }

    /// The text of one small file, through the local storage (R-101).
    fn read_text(path: &std::path::Path) -> String {
        let storage = bower_fs::Local::new();
        let at = Location::new_local(path);
        let bytes = storage.read_prefix(&at, 4096).unwrap_or_default();
        String::from_utf8_lossy(&bytes).into_owned()
    }

    /// Wait until `done` answers true, for up to two seconds (R-99).
    fn wait_until(mut done: impl FnMut() -> bool) -> bool {
        let start = Instant::now();
        while start.elapsed() < std::time::Duration::from_secs(2) {
            if done() {
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        done()
    }

    #[test]
    fn one_preview_child_starts_and_clears_the_handle_after_the_exit() {
        let dir = tempfile::tempdir().unwrap();
        let marker = dir.path().join("runs");
        let script = format!("printf '%s\\n' \"$1\" >> \"{}\"", marker.display());
        let mut root = preview_root(&dir, shell_preview(&script));
        let id = bower_core::CommandId("preview:open");
        assert!(root.run_command(id, None));
        assert!(
            root.preview_child.is_some(),
            "the first request keeps one child"
        );
        let notices = root.notifier.snapshot();
        assert_eq!(notices.len(), 1);
        assert_eq!(notices[0].kind, NoticeKind::Info);
        assert!(notices[0].text.contains("alpha.txt"));
        // The stub writes its one argument, then exits (R-100, R-101).
        let shown = Location::new_local(dir.path().join("alpha.txt")).to_string();
        assert!(
            wait_until(|| read_text(&marker) == format!("{shown}\n")),
            "the stub writes the one argument"
        );
        assert!(
            wait_until(|| {
                root.sync_preview_child();
                root.preview_child.is_none()
            }),
            "the handle clears after the exit"
        );
        // The next request works after the exit (R-99).
        assert!(root.run_command(id, None));
        assert!(root.preview_child.is_some());
    }

    #[test]
    fn a_second_preview_child_while_one_runs_is_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let marker = dir.path().join("runs");
        let script = format!("printf '%s\\n' \"$1\" >> \"{}\"\nsleep 5", marker.display());
        let mut root = preview_root(&dir, shell_preview(&script));
        let id = bower_core::CommandId("preview:open");
        assert!(root.run_command(id, None));
        assert!(root.preview_child.is_some());
        assert!(
            wait_until(|| read_text(&marker).lines().count() == 1),
            "the first child starts"
        );
        assert!(root.run_command(id, None));
        assert!(
            root.preview_child.is_some(),
            "the first child keeps the slot"
        );
        let notices = root.notifier.snapshot();
        assert_eq!(notices.len(), 2);
        assert_eq!(notices[1].kind, NoticeKind::Error);
        assert_eq!(notices[1].text, "a preview is open");
        // The rejected request starts no process (R-99).
        std::thread::sleep(std::time::Duration::from_millis(100));
        assert_eq!(read_text(&marker).lines().count(), 1);
    }

    #[test]
    fn a_missing_preview_child_program_gives_one_error_notice() {
        let dir = tempfile::tempdir().unwrap();
        let rules = bower_core::PreviewRules {
            program: "bower-no-such-preview-program".to_string(),
            ..bower_core::PreviewRules::default()
        };
        let mut root = preview_root(&dir, rules);
        assert!(root.run_command(bower_core::CommandId("preview:open"), None));
        assert!(
            root.preview_child.is_none(),
            "a missing program starts no child"
        );
        let notices = root.notifier.snapshot();
        assert_eq!(notices.len(), 1);
        assert_eq!(notices[0].kind, NoticeKind::Error);
        assert!(notices[0].text.contains("bower-no-such-preview-program"));
    }

    #[test]
    fn archive_preview_temp_is_removed_after_the_child_exits() {
        let dir = tempfile::tempdir().unwrap();
        let storage = bower_fs::Local::new();
        let temp_path = dir.path().join("preview-temp.txt");
        storage
            .write(&Location::new_local(&temp_path), b"the inner file")
            .unwrap();
        let mut root = preview_root(&dir, shell_preview("true"));
        let spec = ProcessSpec {
            program: "/bin/sh".to_string(),
            args: vec!["-c".to_string(), "true".to_string()],
            cwd: dir.path().to_path_buf(),
            mode: SpawnMode::Wait,
            temp_path: Some(temp_path.clone()),
        };
        root.start_request(spec);
        assert!(root.preview_child.is_some(), "the preview child starts");
        assert!(
            wait_until(|| storage.stat(&Location::new_local(&temp_path)).is_err()),
            "the preview exit removes the temp path"
        );
    }

    #[test]
    fn archive_open_temp_stays_until_the_next_start() {
        let dir = tempfile::tempdir().unwrap();
        let storage = bower_fs::Local::new();
        let temp_path = dir.path().join("open-temp.txt");
        storage
            .write(&Location::new_local(&temp_path), b"the inner file")
            .unwrap();
        let mut root = Root::new(state(), Theme::default(), handles());
        let spec = ProcessSpec {
            program: "/bin/sh".to_string(),
            args: vec!["-c".to_string(), "true".to_string()],
            cwd: dir.path().to_path_buf(),
            mode: SpawnMode::Detached,
            temp_path: Some(temp_path.clone()),
        };
        root.start_request(spec);
        assert!(
            storage.stat(&Location::new_local(&temp_path)).is_ok(),
            "a detached open keeps its temp"
        );
    }

    #[test]
    fn archive_start_clears_the_runtime_temp_folder() {
        let storage = bower_fs::Local::new();
        let folder = Location::new_local(bower_core::preview::runtime_dir());
        if storage.stat(&folder).is_err() {
            storage.create_dir(&folder).unwrap();
        }
        let marker = folder.join("archive-start-marker.txt");
        storage.write(&marker, b"open temp").unwrap();
        let _root = Root::new(state(), Theme::default(), handles());
        assert!(
            storage.stat(&marker).is_err(),
            "the start clears the runtime temp folder"
        );
    }

    #[test]
    fn a_preview_child_dies_with_the_root() {
        let dir = tempfile::tempdir().unwrap();
        let marker = dir.path().join("runs");
        let release = dir.path().join("release");
        let script = format!(
            "printf 'start\\n' >> \"{marker}\"\nwhile [ ! -e \"{release}\" ]; do sleep 0.02; done\nprintf 'end\\n' >> \"{marker}\"",
            marker = marker.display(),
            release = release.display(),
        );
        let mut root = preview_root(&dir, shell_preview(&script));
        assert!(root.run_command(bower_core::CommandId("preview:open"), None));
        assert!(
            wait_until(|| read_text(&marker) == "start\n"),
            "the child starts"
        );
        drop(root);
        let storage = bower_fs::Local::new();
        storage.create_file(&Location::new_local(&release)).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(200));
        assert_eq!(
            read_text(&marker),
            "start\n",
            "the drop kills the child (AG-13)"
        );
    }
}
