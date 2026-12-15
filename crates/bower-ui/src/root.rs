//! The window root: the sidebar, the tab bar, and the pane list in one view
//! tree (design sections 1, 6, and 7).
//!
//! The root holds one app state and one theme. The root builds the pane list
//! on the first render. It rebuilds the list after each command that changes
//! the state, so the middle region draws a real list. The root holds the key
//! dispatch, so one chord runs one command and the next frame shows the result
//! (design section 3.3, R-42).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use bower_config::{LineMode, Theme};
use bower_core::command::PaletteContext;
use bower_core::{
    Answer, AppState, Axis, Chord, CmdCtx, FocusId, Group, Mods, Node, Notice, NoticeKind,
    Notifier, Outcome, Pane, PlaceKind, PlanKind, ProcessSpec, SpawnMode, Tab, TaskEngine, TaskId,
    TaskState, TaskView,
};
use bower_fs::{ElevatedRouter, ElevatedStorage, Storage};
use bower_shared::{Kind, Listing, Location, PaneId, PlatformKey, Scheme};

use crate::colour::token;
use crate::dispatch::{self, Dispatcher, Step};
use crate::gpui_prelude::component::IndexPath;
use crate::gpui_prelude::component::list::ListState;
use crate::hints::HintPanel;
use crate::menu::{self, MenuContext, MenuRow};
use crate::notification::{self, NotificationArea};
use crate::palette::{self, Palette};
use crate::properties::{ChecksumPanel, PropertiesPanel};
use crate::tasks::TaskPanel;
// An explicit list, because the prelude glob also brings gpui's `test` name.
use crate::gpui_prelude::{
    App, ClickEvent, Context, Div, Entity, FocusHandle, InteractiveElement, IntoElement,
    KeyDownEvent, ParentElement, Render, Rgba, ScrollStrategy, StatefulInteractiveElement, Styled,
    Window, div, px, relative,
};
use crate::pane::{ClipFlag, PaneDelegate, PaneView, RowSource};
use crate::shell::STATUS_HEIGHT;
use crate::sidebar::SidebarView;
use crate::status::StatusView;
use crate::tabbar::{TabBar, chips};
use crate::undo::HistoryPanel;

/// The width share of the sidebar (R-1).
const SIDEBAR_SHARE: f32 = 0.18;

/// The marker text in the header of a root-mode pane (R-103).
pub const ROOT_MARKER: &str = "root";

/// The one confirm row of a denied task (R-102).
const RETRY_PROMPT: &str =
    "The task failed on a denied item. Retry the failed items with elevated rights?";

/// The label of the yes button of a confirm row (R-70).
const YES_LABEL: &str = "Yes";

/// The label of the cancel button of a confirm row (R-70).
const NO_LABEL: &str = "Cancel";

/// The label of the accept button of a text input row (R-70).
const OK_LABEL: &str = "OK";

/// The internal command id of the retry confirm row (R-102).
const RETRY_COMMAND: bower_core::CommandId = bower_core::CommandId("task:retry-failed");

/// The row text of the focused pane of the active tab (design section 5).
///
/// The helper reads the state only, so a test proves the row set with no
/// window.
pub fn boot_rows(state: &AppState) -> Vec<String> {
    let Some(pane) = focus_pane(state) else {
        return Vec::new();
    };
    let marked = marked_rows(state, pane);
    let rows = RowSource::new(
        pane,
        LineMode::Name,
        marked,
        state.dir_sizes.clone(),
        pane.at.clone(),
    )
    .with_clip(clip_rows(state, pane));
    (0..rows.count()).map(|index| rows.label(index)).collect()
}

/// The mark flag of each row of one pane (R-25).
fn marked_rows(state: &AppState, pane: &Pane) -> Vec<bool> {
    pane.listing
        .entries
        .iter()
        .map(|entry| state.marks.contains(&pane.at.join(&entry.name)))
        .collect()
}

/// The cut or copy flag of each row of one pane (R-109).
///
/// A row that the register holds shows its flag. Another row shows none.
fn clip_rows(state: &AppState, pane: &Pane) -> Vec<Option<ClipFlag>> {
    if state.register.is_empty() {
        return Vec::new();
    }
    let flag = if state.register.cut {
        ClipFlag::Cut
    } else {
        ClipFlag::Copy
    };
    pane.listing
        .entries
        .iter()
        .map(|entry| {
            let at = pane.at.join(&entry.name);
            state.register.items.contains(&at).then_some(flag)
        })
        .collect()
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
    /// The context menu (R-40, R-143).
    Menu,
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

/// The time between two task poll ticks (R-102, R-126).
const TASK_POLL: Duration = Duration::from_millis(100);

/// The time before an `Info` or `Task` notice leaves the list (R-41).
const NOTICE_TTL: Duration = Duration::from_secs(4);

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

    /// Kill the child and collect it (AG-13).
    fn close(&self) {
        kill_in(&self.slot);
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

/// Lock one shared value. A poisoned lock gives its inner value.
fn lock_value<T>(slot: &Mutex<T>) -> MutexGuard<'_, T> {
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

/// The header text of one pane, with the root-mode marker (R-103).
///
/// The marker joins the archive header when the pane holds both states.
pub fn pane_header_text(at: Option<&Location>, root: bool) -> Option<String> {
    let archive = at.and_then(pane_header);
    match (archive, root) {
        (Some(text), true) => Some(format!("{text}  {ROOT_MARKER}")),
        (Some(text), false) => Some(text),
        (None, true) => Some(ROOT_MARKER.to_string()),
        (None, false) => None,
    }
}

/// One probe result from the worker (R-103, R-104, N-16).
struct RootProbe {
    generation: u64,
    pane: PaneId,
    result: std::result::Result<(), String>,
}

/// The history step of one root-mode read (R-10).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RootHistory {
    Back,
    Forward,
}

/// One listing result from the root-mode worker (R-104, D-121).
struct RootRead {
    generation: u64,
    pane: PaneId,
    to: Location,
    listing: std::result::Result<Listing, String>,
    history: Option<RootHistory>,
}

/// The action of one root-mode navigation command (R-104).
enum RootNav {
    Read(Location, Option<RootHistory>),
    Reject(&'static str),
}

/// One pane by its id, across every tab.
fn pane_mut_by_id(state: &mut AppState, id: PaneId) -> Option<&mut Pane> {
    state
        .tabs
        .iter_mut()
        .flat_map(|tab| tab.panes.values_mut())
        .find(|pane| pane.id == id)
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
    /// The caret position of the input row, in characters (R-70).
    input_cursor: usize,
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
    /// The concrete elevated storage that `probe` runs on (R-103).
    probe_storage: Arc<ElevatedStorage>,
    /// The elevated backend for root-mode reads and retries (R-104, R-102).
    elevated: Arc<dyn Storage>,
    /// The result slot of the one running probe (N-16).
    probe_slot: Arc<Mutex<Option<RootProbe>>>,
    /// True while a probe runs on its worker.
    probe_pending: bool,
    /// The generation of the last probe, so a stale result drops.
    probe_generation: u64,
    /// The result slot of the one running root-mode read (D-121).
    read_slot: Arc<Mutex<Option<RootRead>>>,
    /// True while a root-mode read runs on its worker.
    read_pending: bool,
    /// The generation of the last root-mode read, so a stale result drops.
    read_generation: u64,
    /// The tasks that the retry confirm row asked about (R-102).
    retry_seen: HashSet<TaskId>,
    /// The tasks that a finished reload already read (R-27, R-110).
    reloaded_tasks: HashSet<TaskId>,
    /// The failed task of the open retry confirm row (R-102).
    retry_task: Option<TaskId>,
    /// True while the task poll loop runs (R-102).
    task_poll_active: bool,
    /// True after a task tick, so the next frame rebuilds the views.
    task_walk: bool,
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
        let probe_storage = Arc::new(ElevatedStorage::new());
        let elevated: Arc<dyn Storage> = probe_storage.clone();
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
            input_cursor: 0,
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
            probe_storage,
            elevated,
            probe_slot: Arc::new(Mutex::new(None)),
            probe_pending: false,
            probe_generation: 0,
            read_slot: Arc::new(Mutex::new(None)),
            read_pending: false,
            read_generation: 0,
            retry_seen: HashSet::new(),
            reloaded_tasks: HashSet::new(),
            retry_task: None,
            task_poll_active: false,
            task_walk: false,
        }
    }

    /// Walk one key through the keymap and run the command that the key names.
    ///
    /// The answer is true when the key reached a command or a waiting prefix.
    /// The caller redraws the frame either way (design section 9, R-42).
    pub fn on_key(&mut self, key: &str, ctrl: bool, shift: bool, alt: bool) -> bool {
        // A waiting preview closes on `Esc` or `q` while the bower window
        // holds the keyboard (R-99).
        if matches!(key, "Esc" | "q")
            && !ctrl
            && !alt
            && let Some(child) = self.preview_child.take()
        {
            child.close();
            return true;
        }
        // The open overlay takes the key first, and an unused key still reaches
        // the keymap (R-83, docs/overlays/design.md).
        if let Some(taken) = self.overlay_key(key, ctrl, alt) {
            return taken;
        }
        // `Esc` with no overlay drops the mark set and the register (R-25,
        // R-109).
        if key == "Esc"
            && !ctrl
            && !alt
            && (!self.state.marks.is_empty() || !self.state.register.is_empty())
        {
            self.state.marks.clear();
            self.state.register.clear();
            self.stale = true;
            return true;
        }
        let Ok(key) = PlatformKey::parse(key) else {
            return false;
        };
        let key_digit = key.as_str().chars().last().and_then(|c| c.to_digit(10));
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
                // A numbered tab chord sets the index first (R-43, R-56).
                if id.as_str() == "tab:select"
                    && let Some(digit) = key_digit
                {
                    self.state.tab_select = digit.saturating_sub(1) as usize;
                }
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
                if id.as_str() == "pane:elevate" {
                    self.start_elevation_probe();
                }
                if id.as_str() == "pane:drop-elevation" {
                    self.cancel_root_background();
                }
                // A create writes on the command thread, so the pane reads
                // its directory again here (R-29, N-16).
                if matches!(
                    id.as_str(),
                    "file:create-dir"
                        | "file:create-file"
                        | "file:create-symlink"
                        | "file:create-hardlink"
                ) {
                    self.reload_panes();
                }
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
                self.input_cursor = spec.initial.chars().count();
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

    /// True while a probe or a root-mode read waits on a worker (N-16).
    fn background_pending(&self) -> bool {
        self.probe_pending || self.read_pending
    }

    /// Send one `Probe` request on a worker (R-103, D-112, N-16).
    ///
    /// A zero exit sets the flag when the worker reports back. A failure
    /// leaves the flag false and shows one message (R-104).
    fn start_elevation_probe(&mut self) {
        if self.probe_pending {
            return;
        }
        let Some(pane) = focus_pane(&self.state) else {
            return;
        };
        if pane.root || !matches!(pane.at.scheme, Scheme::Local) {
            return;
        }
        let pane_id = pane.id;
        self.probe_generation += 1;
        let generation = self.probe_generation;
        let slot = Arc::clone(&self.probe_slot);
        let elevated = Arc::clone(&self.probe_storage);
        *lock_value(&self.probe_slot) = None;
        self.probe_pending = true;
        let built = std::thread::Builder::new()
            .name("bower-root-probe".to_string())
            .spawn(move || {
                let result = elevated.probe().map_err(|error| error.to_string());
                *lock_value(&slot) = Some(RootProbe {
                    generation,
                    pane: pane_id,
                    result,
                });
            });
        if let Err(error) = built {
            self.probe_pending = false;
            self.notifier.push(Notice {
                kind: NoticeKind::Error,
                text: format!("the root probe starts no worker: {error}"),
                action: None,
            });
        }
    }

    /// Read one root-mode directory through `ElevatedRouter` on a worker
    /// (R-104, D-121, N-16).
    fn start_root_read(&mut self, to: Location, history: Option<RootHistory>) {
        let Some(pane) = focus_pane(&self.state) else {
            return;
        };
        if !pane.root {
            return;
        }
        let pane_id = pane.id;
        self.read_generation += 1;
        let generation = self.read_generation;
        let slot = Arc::clone(&self.read_slot);
        let storage: Arc<dyn Storage> = Arc::new(ElevatedRouter::new(
            Arc::clone(&self.storage),
            Arc::clone(&self.elevated),
        ));
        *lock_value(&self.read_slot) = None;
        self.read_pending = true;
        let built = std::thread::Builder::new()
            .name("bower-root-read".to_string())
            .spawn(move || {
                let listing = storage.read_dir(&to).map_err(|error| error.to_string());
                let mut slot = lock_value(&slot);
                if slot
                    .as_ref()
                    .is_none_or(|current| current.generation <= generation)
                {
                    *slot = Some(RootRead {
                        generation,
                        pane: pane_id,
                        to,
                        listing,
                        history,
                    });
                }
            });
        if let Err(error) = built {
            self.read_pending = false;
            self.notifier.push(Notice {
                kind: NoticeKind::Error,
                text: format!("the root read starts no worker: {error}"),
                action: None,
            });
        }
    }

    /// Drop a pending probe or read after the root flag clears (R-103).
    fn cancel_root_background(&mut self) {
        self.probe_generation += 1;
        self.probe_pending = false;
        *lock_value(&self.probe_slot) = None;
        self.read_generation += 1;
        self.read_pending = false;
        *lock_value(&self.read_slot) = None;
    }

    /// Apply the results of the probe and root-mode read workers (R-103,
    /// R-104, D-121).
    ///
    /// The call runs from the frame loop and from tests, so a slow `pkexec`
    /// wait never blocks the UI (N-16).
    pub fn poll_root_mode(&mut self) {
        let probe = lock_value(&self.probe_slot).take();
        if let Some(done) = probe
            && done.generation == self.probe_generation
        {
            self.probe_pending = false;
            match done.result {
                Ok(()) => {
                    if let Some(pane) = pane_mut_by_id(&mut self.state, done.pane)
                        && matches!(pane.at.scheme, Scheme::Local)
                    {
                        pane.root = true;
                        self.stale = true;
                    }
                }
                Err(message) => {
                    if let Some(pane) = pane_mut_by_id(&mut self.state, done.pane) {
                        pane.root = false;
                    }
                    self.notifier.push(Notice {
                        kind: NoticeKind::Error,
                        text: format!("root mode stays off: {message}"),
                        action: None,
                    });
                }
            }
        }
        let read = lock_value(&self.read_slot).take();
        if let Some(done) = read
            && done.generation == self.read_generation
        {
            self.read_pending = false;
            self.apply_root_read(done);
        }
        self.prompt_retry_row();
        self.overlay = self.derive_overlay();
    }

    /// Move the pane of one finished root-mode read (R-104).
    fn apply_root_read(&mut self, done: RootRead) {
        match done.listing {
            Ok(listing) => {
                let Some(pane) = pane_mut_by_id(&mut self.state, done.pane) else {
                    return;
                };
                if let Some(step) = done.history {
                    let current = pane.at.clone();
                    match step {
                        RootHistory::Back => {
                            let _ = pane.history.back(current);
                        }
                        RootHistory::Forward => {
                            let _ = pane.history.forward(current);
                        }
                    }
                    let history = std::mem::take(&mut pane.history);
                    pane.move_to(done.to, listing);
                    pane.history = history;
                } else {
                    pane.move_to(done.to, listing);
                }
                self.state.focus = FocusId::Pane(done.pane);
                self.sidebar.focused = false;
                self.stale = true;
            }
            Err(message) => self.notifier.push(Notice {
                kind: NoticeKind::Error,
                text: format!("root mode read fails: {message}"),
                action: None,
            }),
        }
    }

    /// Show one retry confirm row for a denied task (R-102, D-111).
    fn prompt_retry_row(&mut self) {
        if self.input.is_some()
            || self.retry_task.is_some()
            || self.state.palette_open
            || self.state.menu_open
            || self.state.undo_history_open
            || self.state.properties_open
            || !self.state.checksums.is_empty()
        {
            return;
        }
        let views = self.tasks.snapshot();
        let mut candidate = None;
        for view in views {
            if matches!(view.state, TaskState::Failed(_))
                && !self.retry_seen.contains(&view.id)
                && self.tasks.failed_items(view.id).is_some()
            {
                candidate = Some(view.id);
                break;
            }
        }
        let Some(task_id) = candidate else {
            return;
        };
        self.retry_seen.insert(task_id);
        self.retry_task = Some(task_id);
        self.input = Some(bower_core::InputSpec::confirm(RETRY_PROMPT, false));
        self.input_text = "no".to_string();
        self.input_cursor = 0;
        self.input_origin = Some(RETRY_COMMAND);
        self.overlay = self.derive_overlay();
    }

    /// Answer the retry confirm row (R-102, D-111).
    ///
    /// A yes sends only the failed and unstarted items through the elevated
    /// storage. Any other text closes the row and asks no second time.
    fn retry_answer(&mut self, answer: Option<&Answer>) -> Outcome {
        let Some(task_id) = self.retry_task.take() else {
            return Outcome::rejected("the retry confirm row holds no task");
        };
        let yes = answer.is_some_and(|answer| answer.text.trim().eq_ignore_ascii_case("yes"));
        if !yes {
            return Outcome::Handled;
        }
        match self.tasks.retry_failed(task_id, &self.elevated) {
            Ok(_) => {
                self.notifier.push(Notice {
                    kind: NoticeKind::Info,
                    text: "the failed items run with elevated rights".to_string(),
                    action: None,
                });
                Outcome::Handled
            }
            Err(error) => Outcome::rejected(error.to_string()),
        }
    }

    /// Move one root-mode pane without a read on the UI thread (R-104,
    /// D-121).
    fn root_mode_navigation(&mut self, id: bower_core::CommandId) -> Option<Outcome> {
        let pane = focus_pane(&self.state)?;
        if !pane.root {
            return None;
        }
        let action = match id.as_str() {
            "pane:enter" | "preview:open" => match pane.current() {
                Some(entry) if matches!(entry.kind, Kind::Dir | Kind::Symlink) => {
                    Some(RootNav::Read(pane.at.join(&entry.name), None))
                }
                Some(_) => None,
                None => return None,
            },
            "pane:parent" => match pane.at.parent() {
                Some(parent) => Some(RootNav::Read(parent, None)),
                None => Some(RootNav::Reject("the pane is at the root")),
            },
            "pane:history-back" => match pane.history.back.last().cloned() {
                Some(to) => Some(RootNav::Read(to, Some(RootHistory::Back))),
                None => Some(RootNav::Reject("the history holds no earlier place")),
            },
            "pane:history-forward" => match pane.history.forward.last().cloned() {
                Some(to) => Some(RootNav::Read(to, Some(RootHistory::Forward))),
                None => Some(RootNav::Reject("the history holds no later place")),
            },
            "sidebar:goto" => match self.state.sidebar.current() {
                Some(place) => Some(RootNav::Read(place.at.clone(), None)),
                None => Some(RootNav::Reject("the sidebar holds no row")),
            },
            _ => None,
        }?;
        match action {
            RootNav::Read(to, history) => {
                self.start_root_read(to, history);
                Some(Outcome::Handled)
            }
            RootNav::Reject(reason) => Some(Outcome::rejected(reason)),
        }
    }

    /// Run one command and answer its outcome, with no view change (R-70).
    fn run_outcome(&mut self, id: bower_core::CommandId, answer: Option<&Answer>) -> Outcome {
        if id == RETRY_COMMAND {
            return self.retry_answer(answer);
        }
        if let Some(outcome) = self.root_mode_navigation(id) {
            return outcome;
        }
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
        if self.state.menu_open {
            return Overlay::Menu;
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
                text: "the paste task ends, so the register clears".to_string(),
                action: None,
            });
        }
        for notice in self.tasks.take_notices() {
            self.notifier.push(notice);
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
        self.prompt_retry_row();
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
            Overlay::Menu => self.menu_key(key),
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

    /// The context that the context menu filters on (R-40, R-143).
    fn menu_context(&self) -> MenuContext {
        let has_second_pane = self
            .state
            .active_tab()
            .is_some_and(|tab| tab.panes.len() >= 2);
        let is_favorite = self
            .state
            .sidebar
            .current()
            .is_some_and(|place| place.kind == PlaceKind::Favorite);
        MenuContext {
            group: Group::File,
            has_selection: !self.state.marks.is_empty(),
            has_second_pane,
            tabs: self.state.tabs.len(),
            is_favorite,
        }
    }

    /// The rows of the open context menu (R-40, R-143).
    pub fn menu_rows(&self) -> Vec<MenuRow> {
        menu::rows(
            &self.dispatcher.registry,
            &self.menu_context(),
            &self.palette_context,
        )
    }

    /// The key path of the open context menu (R-40, R-143).
    fn menu_key(&mut self, key: &str) -> Option<bool> {
        let last = self.menu_rows().len().saturating_sub(1);
        match key {
            "Esc" => {
                self.state.menu_open = false;
                self.state.menu_cursor = 0;
                self.overlay = self.derive_overlay();
                Some(true)
            }
            "j" | "Down" => {
                self.state.menu_cursor = (self.state.menu_cursor + 1).min(last);
                Some(true)
            }
            "k" | "Up" => {
                self.state.menu_cursor = self.state.menu_cursor.saturating_sub(1);
                Some(true)
            }
            "Enter" => {
                self.run_menu_row();
                Some(true)
            }
            _ => None,
        }
    }

    /// Run the command of the context menu cursor row (R-40, R-143).
    fn run_menu_row(&mut self) {
        let id = self
            .menu_rows()
            .get(self.state.menu_cursor)
            .map(|row| bower_core::CommandId(row.id));
        self.state.menu_open = false;
        self.state.menu_cursor = 0;
        self.overlay = self.derive_overlay();
        let Some(id) = id else {
            return;
        };
        self.stale = true;
        self.run_command(id, None);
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
    /// The walk waits on the task tick between two plan steps. A failed step
    /// clears the rest of the walk.
    fn run_history_row(&mut self) {
        let Some(action) = self.history.action() else {
            return;
        };
        let id = if action.redo {
            bower_core::CommandId("file:redo")
        } else {
            bower_core::CommandId("file:undo")
        };
        self.state.pending_undo_redo = action.redo;
        self.state.pending_undo_walk =
            bower_core::commands::history_walk_ids(&self.state.undo, action.redo, action.steps);
        self.state.pending_undo_task = None;
        if !self.run_step(id) {
            self.state.pending_undo_walk.clear();
            self.state.pending_undo_redo = false;
            self.state.pending_undo_task = None;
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
            Some((name, arguments)) => {
                if name == "tab:select"
                    && let Some(index) = arguments
                        .first()
                        .and_then(|text| text.parse::<usize>().ok())
                {
                    self.state.tab_select = index.saturating_sub(1);
                }
                self.command_id(name)
            }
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
        let confirm = self.input.as_ref().is_some_and(|spec| spec.confirm);
        match key {
            "Esc" => {
                self.input = None;
                self.input_origin = None;
                self.retry_task = None;
                self.input_text.clear();
                self.input_cursor = 0;
                self.overlay = self.derive_overlay();
                let id = bower_core::CommandId("input:cancel");
                self.run_command(id, None);
                Some(true)
            }
            "Enter" => {
                let text = std::mem::take(&mut self.input_text);
                let text = if confirm && text.is_empty() {
                    "no".to_string()
                } else {
                    text
                };
                self.submit_input(text);
                Some(true)
            }
            other if confirm && other.chars().count() == 1 => {
                // A confirm row takes the first key: y or Y gives yes, and any
                // other key cancels (R-70, R-115).
                let yes = other.eq_ignore_ascii_case("y");
                self.submit_input(if yes { "yes" } else { "no" }.to_string());
                Some(true)
            }
            "Left" if !confirm => {
                self.input_cursor = self.input_cursor.saturating_sub(1);
                Some(true)
            }
            "Right" if !confirm => {
                let len = self.input_text.chars().count();
                self.input_cursor = (self.input_cursor + 1).min(len);
                Some(true)
            }
            "Home" if !confirm => {
                self.input_cursor = 0;
                Some(true)
            }
            "End" if !confirm => {
                self.input_cursor = self.input_text.chars().count();
                Some(true)
            }
            "Backspace" if !confirm => {
                let mut chars: Vec<char> = self.input_text.chars().collect();
                let cursor = self.input_cursor.min(chars.len());
                if cursor > 0 {
                    chars.remove(cursor - 1);
                    self.input_text = chars.into_iter().collect();
                    self.input_cursor = cursor - 1;
                }
                Some(true)
            }
            "Delete" if !confirm => {
                let mut chars: Vec<char> = self.input_text.chars().collect();
                let cursor = self.input_cursor.min(chars.len());
                if cursor < chars.len() {
                    chars.remove(cursor);
                    self.input_text = chars.into_iter().collect();
                }
                Some(true)
            }
            other if !confirm && other.chars().count() == 1 => {
                let mut chars: Vec<char> = self.input_text.chars().collect();
                let cursor = self.input_cursor.min(chars.len());
                if let Some(ch) = other.chars().next() {
                    chars.insert(cursor, ch);
                    self.input_text = chars.into_iter().collect();
                    self.input_cursor = cursor + 1;
                }
                Some(true)
            }
            _ => None,
        }
    }

    /// Send one input answer to the command that asked (R-70).
    fn submit_input(&mut self, text: String) {
        let Some(spec) = self.input.take() else {
            return;
        };
        let Some(id) = self.input_origin.take() else {
            return;
        };
        self.input_text.clear();
        self.input_cursor = 0;
        self.overlay = self.derive_overlay();
        let answer = Answer::new(spec.prompt, text);
        self.run_command(id, Some(&answer));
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
        self.overlay_element_of(None)
    }

    /// The open overlay with the window context, so a confirm row holds
    /// clickable buttons (R-70).
    fn overlay_element_for(&self, cx: &mut Context<Self>) -> Option<Div> {
        self.overlay_element_of(Some(cx))
    }

    fn overlay_element_of(&self, cx: Option<&mut Context<Self>>) -> Option<Div> {
        match self.overlay {
            Overlay::None => None,
            Overlay::Hints => Some(self.hint_element()),
            Overlay::Palette => Some(self.palette_element()),
            Overlay::Tasks => Some(self.task_element()),
            Overlay::History => Some(self.history_element()),
            Overlay::Properties => Some(self.properties_element()),
            Overlay::Checksum => Some(self.checksum_element()),
            Overlay::Menu => Some(self.menu_element()),
            Overlay::Input => {
                let confirm = self.input.as_ref().is_some_and(|spec| spec.confirm);
                match (confirm, cx) {
                    (true, Some(cx)) => Some(self.confirm_element(cx)),
                    (false, Some(cx)) => Some(self.text_element(cx)),
                    _ => Some(self.input_element()),
                }
            }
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
        // The header states the row count and the keys (R-131).
        column = column.child(
            div()
                .flex()
                .flex_row()
                .gap(px(8.0))
                .text_color(self.colour("row", "meta"))
                .child(format!("{} commands", self.palette.rows.len()))
                .child(format!(
                    "rows {}-{} of {}",
                    self.palette.first + 1,
                    (self.palette.first + self.palette.window().len()).min(self.palette.rows.len()),
                    self.palette.rows.len()
                )),
        );
        for (index, row) in self.palette.window().iter().enumerate() {
            // The group name tells the reader what the app can do (R-131).
            let meta = self.colour("row", "meta");
            let mut line = div()
                .flex()
                .flex_row()
                .gap(px(8.0))
                .px(px(6.0))
                .child(div().child(row.title.clone()))
                .child(div().text_color(meta).child(row.group.label()));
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

    /// The context menu in the middle of the window (R-40, R-143).
    fn menu_element(&self) -> Div {
        let cursor = self.colour("row", "cursor_bg");
        let mut column = self.panel();
        for (index, row) in self.menu_rows().iter().enumerate() {
            let mut line = div().px(px(6.0)).child(row.title.clone());
            if index == self.state.menu_cursor {
                line = line.bg(cursor);
            }
            column = column.child(line);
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

    /// The input row at the bottom of the pane column (R-70).
    /// The centered yes/no confirm row with two buttons and the `y`/`n` keys
    /// (R-70, R-115).
    fn confirm_element(&self, cx: &mut Context<Self>) -> Div {
        let Some(spec) = &self.input else {
            return div();
        };
        let accent = self.colour("palette", "accent");
        let cursor = self.colour("row", "cursor_bg");
        let text = self.colour("row", "name");
        let yes = div()
            .px(px(12.0))
            .py(px(4.0))
            .bg(cursor)
            .text_color(accent)
            .child(YES_LABEL)
            .id("confirm-yes")
            .on_click(cx.listener(|root, _: &ClickEvent, window, cx| {
                root.input_key("y");
                if root.needs_rebuild() {
                    root.rebuild_views(window, cx);
                }
                cx.notify();
            }));
        let no = div()
            .px(px(12.0))
            .py(px(4.0))
            .bg(cursor)
            .text_color(text)
            .child(NO_LABEL)
            .id("confirm-no")
            .on_click(cx.listener(|root, _: &ClickEvent, window, cx| {
                root.input_key("n");
                if root.needs_rebuild() {
                    root.rebuild_views(window, cx);
                }
                cx.notify();
            }));
        let panel = self
            .panel()
            .child(div().text_color(text).child(spec.prompt.clone()))
            .child(div().flex().flex_row().gap(px(12.0)).child(yes).child(no));
        div()
            .absolute()
            .top(px(0.0))
            .left(px(0.0))
            .w_full()
            .h_full()
            .flex()
            .items_center()
            .justify_center()
            .child(panel.w(relative(0.45)))
    }

    /// The centered text input row with OK and Cancel buttons (R-70).
    fn text_element(&self, cx: &mut Context<Self>) -> Div {
        let Some(spec) = &self.input else {
            return div();
        };
        let accent = self.colour("palette", "accent");
        let cursor = self.colour("row", "cursor_bg");
        let text = self.colour("row", "name");
        let ok = div()
            .px(px(12.0))
            .py(px(4.0))
            .bg(cursor)
            .text_color(accent)
            .child(OK_LABEL)
            .id("input-ok")
            .on_click(cx.listener(|root, _: &ClickEvent, window, cx| {
                root.input_key("Enter");
                if root.needs_rebuild() {
                    root.rebuild_views(window, cx);
                }
                cx.notify();
            }));
        let cancel = div()
            .px(px(12.0))
            .py(px(4.0))
            .bg(cursor)
            .text_color(text)
            .child(NO_LABEL)
            .id("input-cancel")
            .on_click(cx.listener(|root, _: &ClickEvent, window, cx| {
                root.input_key("Esc");
                if root.needs_rebuild() {
                    root.rebuild_views(window, cx);
                }
                cx.notify();
            }));
        let panel = self
            .panel()
            .child(div().text_color(accent).child(spec.prompt.clone()))
            .child(self.input_field())
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap(px(12.0))
                    .child(ok)
                    .child(cancel),
            );
        div()
            .absolute()
            .top(px(0.0))
            .left(px(0.0))
            .w_full()
            .h_full()
            .flex()
            .items_center()
            .justify_center()
            .child(panel.w(relative(0.45)))
    }

    /// The bordered text field with a visible caret (R-70).
    ///
    /// The text splits at the caret, so the user sees where a key lands.
    fn input_field(&self) -> Div {
        let text = self.colour("row", "name");
        let accent = self.colour("palette", "accent");
        let background = self.colour("region", "sidebar_bg");
        let chars: Vec<char> = self.input_text.chars().collect();
        let cursor = self.input_cursor.min(chars.len());
        let before: String = chars[..cursor].iter().collect();
        let after: String = chars[cursor..].iter().collect();
        div()
            .flex()
            .flex_row()
            .items_center()
            .w_full()
            .min_h(px(22.0))
            .px(px(8.0))
            .py(px(4.0))
            .bg(background)
            .border_1()
            .border_color(accent)
            .text_color(text)
            .child(div().child(before))
            .child(div().w(px(2.0)).h(px(16.0)).bg(accent))
            .child(div().child(after))
    }

    fn input_element(&self) -> Div {
        let Some(spec) = &self.input else {
            return div();
        };
        let accent = self.colour("palette", "accent");
        let mut panel = self
            .panel()
            .child(div().text_color(accent).child(spec.prompt.clone()));
        if !spec.confirm {
            panel = panel.child(self.input_field());
        }
        // Every input row is centered in the window (R-70).
        div()
            .absolute()
            .top(px(0.0))
            .left(px(0.0))
            .w_full()
            .h_full()
            .flex()
            .items_center()
            .justify_center()
            .child(panel.w(relative(0.45)))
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
        if focus_pane(&self.state).is_some_and(|pane| pane.root) {
            self.start_root_read(to, None);
            return;
        }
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
            marked_rows(&self.state, &focus),
            clip_rows(&self.state, &focus),
            self.state.dir_sizes.clone(),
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
                let list = Self::pane_list(
                    existing,
                    &pane,
                    linemode,
                    marked_rows(&self.state, &pane),
                    clip_rows(&self.state, &pane),
                    self.state.dir_sizes.clone(),
                    false,
                    &theme,
                    window,
                    cx,
                );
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
        marked: Vec<bool>,
        clip: Vec<Option<ClipFlag>>,
        sizes: HashMap<Location, u64>,
        focused: bool,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<ListState<PaneDelegate>> {
        let cursor = pane.cursor;
        let source = RowSource::new(
            pane,
            linemode,
            marked.clone(),
            sizes.clone(),
            pane.at.clone(),
        )
        .with_clip(clip.clone());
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
        let list = PaneView::new(
            pane,
            linemode,
            marked,
            clip,
            sizes,
            pane.at.clone(),
            theme.clone(),
            focused,
        )
        .state(window, cx);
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
        // A page step moves half a viewport, as vim does (R-3).
        let height = window.viewport_size().height.as_f32();
        let half = (height / crate::pane::ROW_HEIGHT / 2.0) as usize;
        self.state.page_rows = half.max(1);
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

    /// Add the archive or root header row to one pane box (R-125, R-103).
    fn add_pane_header(&self, boxed: Div, pane: Option<&(Location, bool)>) -> Div {
        let (at, root) = match pane {
            Some((at, root)) => (Some(at), *root),
            None => (None, false),
        };
        match pane_header_text(at, root) {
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
                let near_pane = self.pane_state_of_leaf(0);
                let far_pane = self.pane_state_of_leaf(1);
                let mut split = div().flex().flex_1();
                let (first, other) = if axis == Axis::Horizontal {
                    split = split.flex_row();
                    (
                        self.add_pane_header(
                            div().flex().flex_col().w(near).h_full(),
                            near_pane.as_ref(),
                        )
                        .child(PaneView::element(near_list)),
                        self.add_pane_header(
                            div().flex().flex_col().w(far).h_full(),
                            far_pane.as_ref(),
                        )
                        .child(PaneView::element(far_list)),
                    )
                } else {
                    split = split.flex_col();
                    (
                        self.add_pane_header(
                            div().flex().flex_col().h(near).w_full(),
                            near_pane.as_ref(),
                        )
                        .child(PaneView::element(near_list)),
                        self.add_pane_header(
                            div().flex().flex_col().h(far).w_full(),
                            far_pane.as_ref(),
                        )
                        .child(PaneView::element(far_list)),
                    )
                };
                split.child(first).child(other)
            }
            (Some(list), None) => {
                let pane = focus_pane(&self.state).map(|pane| (pane.at.clone(), pane.root));
                self.add_pane_header(div().flex().flex_col().flex_1(), pane.as_ref())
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

    /// The location and root flag of the pane at one leaf of the active tab
    /// (R-125, R-103).
    fn pane_state_of_leaf(&self, index: usize) -> Option<(Location, bool)> {
        let tab = self.state.active_tab()?;
        let leaves = tab.root.leaves();
        let id = leaves.get(index)?;
        tab.panes.get(id).map(|pane| (pane.at.clone(), pane.root))
    }

    /// The status bar of the cursor entry (R-135, N-24).
    ///
    /// The bar reads `AppState::status` on each draw, so a cursor move and a
    /// mark change reach the same frame.
    fn status_bar(&self) -> Div {
        StatusView::new(self.state.status()).element(&self.theme, STATUS_HEIGHT)
    }

    /// The rows of the notification area (R-41).
    pub fn notification_rows(&self) -> Vec<String> {
        notification::rows(&self.notifier.snapshot())
    }

    /// The notification area above the status bar (R-41).
    ///
    /// The layer stays absolute, so it covers no row of the layout.
    fn notification_element(&self) -> Option<Div> {
        let notices = self.notifier.snapshot();
        if notices.is_empty() {
            return None;
        }
        let area = NotificationArea {
            notices,
            theme: self.theme.clone(),
        };
        Some(
            div()
                .absolute()
                .right(px(8.0))
                .bottom(px(STATUS_HEIGHT + 8.0))
                .child(self.panel().child(area.element())),
        )
    }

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
    fn task_tick_active(&self) -> bool {
        self.tasks_running()
            || !self.notifier.is_empty()
            || self.tasks.snapshot().iter().any(|view| {
                view.state == TaskState::Done && !self.reloaded_tasks.contains(&view.id)
            })
    }

    /// Run one task poll tick and refresh the overlays and status fields
    /// (R-102, R-126, R-129).
    pub fn tick_tasks(&mut self) {
        self.step_undo_walk();
        self.reload_done_panes();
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

    /// Read each pane of the active tab again (R-27, R-110).
    ///
    /// A task that writes can change the rows of a directory. The read
    /// replaces the listing and clamps the cursor to the new rows.
    fn reload_panes(&mut self) {
        let Some(tab) = self.state.active_tab_mut() else {
            return;
        };
        let mut changed = false;
        for pane in tab.panes.values_mut() {
            let Ok(listing) = self.storage.read_dir(&pane.at) else {
                continue;
            };
            pane.full = Arc::clone(&listing.entries);
            pane.listing = listing;
            pane.resort();
            pane.clamp_cursor();
            changed = true;
        }
        if changed {
            self.stale = true;
        }
    }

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

/// Poll the root-mode workers on each frame while one runs (R-103, R-104,
/// N-16).
fn walk_root_mode(entity: Entity<Root>, window: &mut Window, cx: &mut App) {
    entity.update(cx, |root, cx| {
        root.poll_root_mode();
        if root.needs_rebuild() {
            root.rebuild_views(window, cx);
        }
        cx.notify();
    });
    if entity.read(cx).background_pending() {
        window.on_next_frame(move |window, cx| walk_root_mode(entity, window, cx));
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
        // The quit command sets one flag, and the window closes (R-42).
        if self.state.quit_requested {
            cx.quit();
        }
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
                Some(text)
                    if text == " " && !keystroke.modifiers.control && !keystroke.modifiers.alt =>
                {
                    ("Space".to_string(), false)
                }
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
        let content = div()
            .flex()
            .flex_col()
            .size_full()
            .child(regions)
            .child(self.status_bar());
        let mut root = div().relative().size_full();
        if let Some(handle) = &self.root_focus {
            root = root.track_focus(handle);
        }
        root = root.child(content);
        // The notification area sits above the status bar and covers no row
        // (R-41).
        if let Some(notices) = self.notification_element() {
            root = root.child(notices);
        }
        // The overlay sits above the regions and holds no layout space (R-82).
        if let Some(overlay) = self.overlay_element_for(cx) {
            root = root.child(overlay);
        }
        // A task tick changes the rows and the notices, and a rebuild needs
        // the window, so the next frame applies it (R-27, R-110).
        if self.task_walk {
            self.task_walk = false;
            let entity = cx.entity();
            window.on_next_frame(move |window, cx| {
                entity.update(cx, |root, cx| {
                    if root.needs_rebuild() {
                        root.rebuild_views(window, cx);
                    }
                    cx.notify();
                });
            });
        }
        // A probe or a root-mode read waits on a worker, so the frame loop
        // polls its result without a block (N-16).
        if self.background_pending() {
            let entity = cx.entity();
            window.on_next_frame(move |window, cx| walk_root_mode(entity, window, cx));
        }
        // A running task polls its result every 100 ms, and a notice polls
        // until its time ends (R-102, R-126, R-41).
        if self.task_tick_active() && !self.task_poll_active {
            self.task_poll_active = true;
            cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(TASK_POLL).await;
                    let Ok(active) = this.update(cx, |root, cx| {
                        root.tick_tasks();
                        cx.notify();
                        root.task_tick_active()
                    }) else {
                        break;
                    };
                    if !active {
                        let _ = this.update(cx, |root, _| {
                            root.task_poll_active = false;
                        });
                        break;
                    }
                }
            })
            .detach();
        }
        root.on_key_down(keys)
    }
}

#[cfg(test)]
mod tests {
    use std::ops::Range;
    use std::sync::Arc;
    use std::sync::mpsc;

    use bower_fs::undo::{
        Journal, JournalItem, JournalKind, JournalState, NewRecord, OldMeta, SchemeTag,
        WireLocation,
    };
    use bower_fs::{BoxReader, Local, Mount, Progress, WatchSink, WatcherHandle};
    use bower_shared::{BowerError, Entry, ErrorKind, IconId, Listing, Location, PaneId, TabId};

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
    fn a_marked_entry_sets_its_row_mark_and_label() {
        let mut state = state();
        let at = focus_pane(&state)
            .expect("the tab holds a pane")
            .at
            .join("beta.txt");
        state.marks.insert(at);
        let pane = focus_pane(&state).expect("the tab holds a pane");
        let marked = marked_rows(&state, pane);
        assert!(!marked[0]);
        assert!(marked[1]);
        let rows = RowSource::new(
            pane,
            LineMode::Name,
            marked,
            HashMap::new(),
            pane.at.clone(),
        );
        assert!(rows.is_marked(1));
        let label = crate::accessibility::row_label(&rows.label(1), rows.is_marked(1), false);
        assert!(label.contains(crate::accessibility::ROW_MARKED));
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
    fn a_pushed_notice_gives_one_drawn_row() {
        let mut root = root();
        assert!(root.on_key("b", true, false, false));
        let rows = root.notification_rows();
        assert_eq!(rows.len(), 1);
        assert!(rows[0].starts_with("error: "));
        assert!(rows[0].contains("sidebar:toggle"));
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

    /// Open the context menu at its first row (R-40).
    fn open_menu(root: &mut Root) {
        root.state.menu_open = true;
        root.state.menu_cursor = 0;
        root.refresh_overlays();
    }

    #[test]
    fn the_context_menu_opens_from_the_command() {
        let mut root = root();
        let id = bower_core::CommandId("input:context-menu");
        assert!(root.run_command(id, None));
        assert!(root.state.menu_open);
        assert_eq!(root.state.menu_cursor, 0);
        root.refresh_overlays();
        assert_eq!(root.overlay, Overlay::Menu);
        assert!(root.overlay_element().is_some());
    }

    #[test]
    fn the_context_menu_cursor_moves_with_j_and_k() {
        let mut root = root();
        open_menu(&mut root);
        assert!(root.menu_rows().len() > 1);
        assert!(root.on_key("j", false, false, false));
        assert_eq!(root.state.menu_cursor, 1);
        assert!(root.on_key("k", false, false, false));
        assert_eq!(root.state.menu_cursor, 0);
    }

    #[test]
    fn enter_runs_the_context_menu_row_command() {
        let mut root = root();
        open_menu(&mut root);
        let index = root
            .menu_rows()
            .iter()
            .position(|row| row.id == "file:properties")
            .expect("the menu holds the properties row");
        root.state.menu_cursor = index;
        assert!(root.on_key("Enter", false, false, false));
        assert!(root.state.properties_open);
        assert!(!root.state.menu_open);
    }

    #[test]
    fn esc_closes_the_context_menu() {
        let mut root = root();
        open_menu(&mut root);
        assert!(root.on_key("Esc", false, false, false));
        assert!(!root.state.menu_open);
        assert_eq!(root.overlay, Overlay::None);
    }

    #[test]
    fn an_archive_context_hides_a_rejected_menu_row_and_keeps_an_allowed_row() {
        let mut root = root();
        root.palette_context = PaletteContext { in_archive: true };
        open_menu(&mut root);
        let ids: Vec<&str> = root.menu_rows().iter().map(|row| row.id).collect();
        assert!(!ids.contains(&"file:trash"));
        assert!(ids.contains(&"file:yank"));
        root.palette_context = PaletteContext::local();
        let local: Vec<&str> = root.menu_rows().iter().map(|row| row.id).collect();
        assert!(local.contains(&"file:trash"));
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
            new: None,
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

    /// The journal item of one done Copy record for the file `at` (R-128).
    ///
    /// The `to` path keeps the fingerprint of the file at `at`.
    fn copy_item(storage: &bower_fs::Local, at: &std::path::Path) -> JournalItem {
        use std::os::unix::ffi::OsStrExt;
        let entry = storage
            .stat(&Location::new_local(at))
            .expect("the stat of the entry");
        let wire = |path: &std::path::Path| WireLocation {
            scheme: SchemeTag::Local,
            container: None,
            path: path.as_os_str().as_bytes().to_vec(),
        };
        JournalItem {
            from: wire(&at.with_file_name("source.txt")),
            to: Some(wire(at)),
            backup: None,
            size: entry.size,
            mtime_ns: entry
                .modified
                .and_then(|at| at.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|since| since.as_nanos() as i128)
                .unwrap_or(0),
            inode: 0,
            old: None,
            new: None,
        }
    }

    /// One root with a journal of two done Copy records and the history
    /// overlay open (R-129).
    fn copy_history_root(dir: &tempfile::TempDir) -> Root {
        let storage = bower_fs::Local::new();
        let paths = [dir.path().join("one.txt"), dir.path().join("two.txt")];
        for at in &paths {
            storage
                .write(&Location::new_local(at), b"one")
                .expect("one file");
        }
        let mut journal = Journal::load(Some(dir.path().join("state"))).expect("one journal");
        for at in &paths {
            let item = copy_item(&storage, at);
            journal
                .append(NewRecord::done(JournalKind::Copy, vec![item]))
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
    fn a_history_walk_runs_two_plan_steps_in_order() {
        let dir = tempfile::tempdir().expect("the test directory");
        let mut root = copy_history_root(&dir);
        assert_eq!(root.history.rows.len(), 2);
        assert!(root.on_key("j", false, false, false));
        assert_eq!(root.history.cursor, 1);
        assert!(root.on_key("Enter", false, false, false));
        assert_eq!(root.tasks.snapshot().len(), 1);
        let first = root.tasks.snapshot()[0].id;
        let view = root
            .tasks
            .wait(first, std::time::Duration::from_secs(5))
            .expect("the first task ends");
        assert_eq!(view.state, TaskState::Done);
        assert!(
            !dir.path().join("two.txt").exists(),
            "the newer record undoes first"
        );
        assert!(
            dir.path().join("one.txt").exists(),
            "the older record waits"
        );
        assert_eq!(root.state.undo.records[1].state, JournalState::Undone);
        assert_eq!(root.state.undo.records[0].state, JournalState::Done);
        assert_eq!(
            root.state.pending_undo_walk,
            vec![root.state.undo.records[0].id]
        );

        root.tick_tasks();
        assert_eq!(root.tasks.snapshot().len(), 2);
        let second = root.tasks.snapshot()[1].id;
        let view = root
            .tasks
            .wait(second, std::time::Duration::from_secs(5))
            .expect("the second task ends");
        assert_eq!(view.state, TaskState::Done);
        assert!(
            !dir.path().join("one.txt").exists(),
            "the older record undoes next"
        );
        assert_eq!(root.state.undo.records[0].state, JournalState::Undone);
        assert!(root.state.pending_undo_walk.is_empty());
        assert!(!root.state.pending_undo_redo);
        assert!(root.state.pending_undo_task.is_none());
        assert!(root.notifier.is_empty());
    }

    #[test]
    fn a_history_walk_stops_and_clears_on_the_first_failure() {
        let dir = tempfile::tempdir().expect("the test directory");
        let mut root = copy_history_root(&dir);
        bower_fs::Local::new()
            .write(&Location::new_local(dir.path().join("one.txt")), b"changed")
            .expect("change the older target");
        assert!(root.on_key("j", false, false, false));
        assert!(root.on_key("Enter", false, false, false));
        let first = root.tasks.snapshot()[0].id;
        let view = root
            .tasks
            .wait(first, std::time::Duration::from_secs(5))
            .expect("the first task ends");
        assert_eq!(view.state, TaskState::Done);
        assert!(!dir.path().join("two.txt").exists());

        root.tick_tasks();
        let notices = root.notifier.snapshot();
        assert_eq!(notices.len(), 1);
        assert_eq!(notices[0].kind, NoticeKind::Error);
        assert!(notices[0].text.contains("changed after the operation"));
        assert_eq!(root.state.undo.records[0].state, JournalState::Done);
        assert!(root.state.pending_undo_walk.is_empty());
        assert!(!root.state.pending_undo_redo);
        assert!(root.state.pending_undo_task.is_none());
        assert_eq!(root.tasks.snapshot().len(), 1, "no second task starts");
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
    fn the_y_key_fills_the_register_and_sets_the_flag() {
        let dir = tempfile::tempdir().unwrap();
        let mut root = preview_root(&dir, bower_core::PreviewRules::default());
        assert!(root.on_key("y", false, false, false), "y is handled");
        assert_eq!(root.state.register.items.len(), 1);
        assert!(!root.state.register.cut);
        let pane = focus_pane(&root.state).unwrap();
        assert_eq!(clip_rows(&root.state, pane)[0], Some(ClipFlag::Copy));
    }

    #[test]
    fn the_input_caret_moves_and_edits_in_the_middle() {
        let mut root = root();
        root.input = Some(bower_core::InputSpec::with_initial("Rename", "abc"));
        root.input_origin = Some(bower_core::CommandId("file:rename"));
        root.input_text = "abc".to_string();
        root.input_cursor = 3;
        root.overlay = Overlay::Input;
        assert!(root.on_key("Left", false, false, false));
        assert_eq!(root.input_cursor, 2);
        assert!(root.on_key("X", false, false, false));
        assert_eq!(root.input_text, "abXc");
        assert_eq!(root.input_cursor, 3);
        assert!(root.on_key("Home", false, false, false));
        assert!(root.on_key("Delete", false, false, false));
        assert_eq!(root.input_text, "bXc");
        assert!(root.on_key("Backspace", false, false, false));
        assert_eq!(root.input_text, "bXc");
    }

    #[test]
    fn tab_chords_switch_tabs() {
        let mut root = root();
        let tab = root.state.tabs[0].clone();
        root.state.tabs.push(tab.clone());
        root.state.tabs.push(tab);
        assert_eq!(root.state.tabs.len(), 3);
        assert!(root.on_key("2", true, false, false), "Ctrl+2 picks tab 2");
        assert_eq!(root.state.active, 1);
        assert!(root.on_key("L", true, false, false), "Ctrl+Shift+L goes next");
        assert_eq!(root.state.active, 2);
        assert!(root.on_key("H", true, false, false), "Ctrl+Shift+H goes back");
        assert_eq!(root.state.active, 1);
        assert!(root.on_key("1", false, false, false), "1 picks tab 1");
        assert_eq!(root.state.active, 0);
    }

    #[test]
    fn split_then_ctrl_h_moves_the_focus() {
        let mut root = root();
        assert!(root.on_key("w", true, false, false));
        assert!(root.on_key("p", false, false, false));
        assert!(root.on_key("v", false, false, false));
        assert_eq!(root.state.tabs[0].panes.len(), 2, "the split adds a pane");
        root.state.focus = FocusId::Pane(PaneId(1));
        assert!(root.on_key("l", true, false, false), "Ctrl+l reaches focus:right");
        assert_eq!(root.state.focus, FocusId::Pane(PaneId(2)), "the focus moves right");
        assert!(root.on_key("h", true, false, false), "Ctrl+h reaches focus:left");
        assert_eq!(root.state.focus, FocusId::Pane(PaneId(1)), "the focus moves back");
        assert!(root.on_key("w", true, false, false));
        assert!(root.on_key("p", false, false, false));
        assert!(root.on_key("q", false, false, false));
        assert_eq!(root.state.tabs[0].panes.len(), 1, "the close drops a pane");
    }

    #[test]
    fn the_q_key_asks_the_app_to_quit() {
        let mut root = root();
        assert!(root.on_key("q", false, false, false));
        assert!(root.state.quit_requested, "q sets the quit flag");
    }

    #[test]
    fn a_confirm_row_takes_y_and_any_other_key_cancels() {
        let id = bower_core::CommandId("trash:empty");
        let mut root = root();
        root.input = Some(bower_core::InputSpec::confirm(
            "Empty the trash? [y/N]",
            false,
        ));
        root.input_origin = Some(id.clone());
        root.overlay = Overlay::Input;
        assert!(root.on_key("n", false, false, false));
        assert!(root.input.is_none());
        assert!(root.tasks.snapshot().is_empty(), "n cancels");

        root.input = Some(bower_core::InputSpec::confirm(
            "Empty the trash? [y/N]",
            false,
        ));
        root.input_origin = Some(id.clone());
        root.overlay = Overlay::Input;
        assert!(root.on_key("x", false, false, false));
        assert!(root.tasks.snapshot().is_empty(), "any other key cancels");

        root.input = Some(bower_core::InputSpec::confirm(
            "Empty the trash? [y/N]",
            false,
        ));
        root.input_origin = Some(id);
        root.overlay = Overlay::Input;
        assert!(root.on_key("Y", false, false, false));
        assert_eq!(root.tasks.snapshot().len(), 1, "Y runs the confirm");
    }

    #[test]
    fn the_colon_opens_the_palette() {
        let mut root = root();
        assert!(!root.on_key("p", true, false, false), "Ctrl+p is not bound");
        assert!(!root.state.palette_open);
        assert!(root.on_key(":", false, false, false));
        assert!(root.state.palette_open, "the colon opens the palette");
    }

    #[test]
    fn esc_clears_the_register_and_its_clip_tag() {
        let dir = tempfile::tempdir().unwrap();
        let mut root = preview_root(&dir, bower_core::PreviewRules::default());
        assert!(root.run_command(bower_core::CommandId("file:yank"), None));
        assert!(!root.state.register.is_empty());
        assert!(root.on_key("Esc", false, false, false));
        assert!(root.state.register.is_empty(), "Esc clears the register");
        let pane = focus_pane(&root.state).unwrap();
        assert!(
            clip_rows(&root.state, pane)
                .iter()
                .all(|flag| flag.is_none())
        );
    }

    #[test]
    fn the_clip_flag_survives_a_directory_change() {
        let dir = tempfile::tempdir().unwrap();
        let mut root = preview_root(&dir, bower_core::PreviewRules::default());
        root.storage
            .create_dir(&Location::new_local(dir.path().join("inner")))
            .unwrap();
        root.state = bower_core::AppState::new(bower_core::Tab::new(
            bower_shared::TabId(1),
            bower_core::Pane::new(
                bower_shared::PaneId(1),
                root.storage
                    .read_dir(&Location::new_local(dir.path()))
                    .unwrap(),
            ),
        ));
        assert!(root.run_command(bower_core::CommandId("file:yank"), None));
        let saved = root.state.register.items.clone();
        let other = Location::new_local(dir.path().join("inner"));
        let listing = root.storage.read_dir(&other).unwrap();
        if let Some(pane) = root
            .state
            .active_tab_mut()
            .and_then(|tab| tab.panes.get_mut(&bower_shared::PaneId(1)))
        {
            pane.move_to(other.clone(), listing);
        }
        assert_eq!(
            root.state.register.items, saved,
            "a directory change keeps the register"
        );
        let listing = root
            .storage
            .read_dir(&Location::new_local(dir.path()))
            .unwrap();
        if let Some(pane) = root
            .state
            .active_tab_mut()
            .and_then(|tab| tab.panes.get_mut(&bower_shared::PaneId(1)))
        {
            pane.move_to(Location::new_local(dir.path()), listing);
        }
        let pane = focus_pane(&root.state).unwrap();
        assert!(
            clip_rows(&root.state, pane)
                .iter()
                .any(|flag| *flag == Some(ClipFlag::Copy))
        );
    }

    #[test]
    fn a_yank_sets_the_clip_flag_on_the_cursor_row() {
        let dir = tempfile::tempdir().unwrap();
        let mut root = preview_root(&dir, bower_core::PreviewRules::default());
        assert!(root.run_command(bower_core::CommandId("file:yank"), None));
        let pane = focus_pane(&root.state).unwrap();
        let flags = clip_rows(&root.state, pane);
        assert_eq!(flags[0], Some(ClipFlag::Copy), "the cursor row is flagged");
    }

    #[test]
    fn q_kills_the_preview_child_and_clears_the_handle() {
        let dir = tempfile::tempdir().unwrap();
        let marker = dir.path().join("runs");
        let script = format!("printf 'start\\n' >> \"{}\"\nsleep 5", marker.display());
        let mut root = preview_root(&dir, shell_preview(&script));
        assert!(root.run_command(bower_core::CommandId("preview:open"), None));
        assert!(root.preview_child.is_some());
        assert!(
            wait_until(|| read_text(&marker) == "start\n"),
            "the child starts"
        );
        assert!(root.on_key("q", false, false, false));
        assert!(root.preview_child.is_none(), "q clears the preview handle");
    }

    #[test]
    fn esc_with_no_overlay_clears_the_mark_set() {
        let dir = tempfile::tempdir().unwrap();
        let mut root = preview_root(&dir, bower_core::PreviewRules::default());
        let at = focus_pane(&root.state).unwrap().at.join("alpha.txt");
        root.state.marks.insert(at);
        assert!(root.on_key("Esc", false, false, false));
        assert!(root.state.marks.is_empty(), "Esc clears the marks");
    }

    #[test]
    fn a_register_item_sets_its_row_clip_flag() {
        let mut state = state();
        let at = focus_pane(&state).unwrap().at.join("alpha.txt");
        state.register.set_yank(vec![at]);
        let pane = focus_pane(&state).unwrap();
        let flags = clip_rows(&state, pane);
        assert_eq!(flags[0], Some(ClipFlag::Copy));
        assert_eq!(flags[1], None);
        state
            .register
            .set_cut(vec![focus_pane(&state).unwrap().at.join("beta.txt")]);
        let pane = focus_pane(&state).unwrap();
        let flags = clip_rows(&state, pane);
        assert_eq!(flags[1], Some(ClipFlag::Cut));
    }

    #[test]
    fn esc_kills_the_preview_child_and_clears_the_handle() {
        let dir = tempfile::tempdir().unwrap();
        let marker = dir.path().join("runs");
        let script = format!("printf 'start\\n' >> \"{}\"\nsleep 5", marker.display());
        let mut root = preview_root(&dir, shell_preview(&script));
        assert!(root.run_command(bower_core::CommandId("preview:open"), None));
        assert!(root.preview_child.is_some());
        assert!(
            wait_until(|| read_text(&marker) == "start\n"),
            "the child starts"
        );
        assert!(root.on_key("Esc", false, false, false));
        assert!(
            root.preview_child.is_none(),
            "Esc clears the preview handle"
        );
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

    /// One backend for the root-mode tests.
    ///
    /// The backend logs each copy, denies one copy name, or gates a read_dir
    /// on a worker (R-102, R-104, D-121).
    struct TestStorage {
        inner: Local,
        deny_copy: Option<&'static str>,
        copies: Mutex<Vec<String>>,
        read_listing: Option<Listing>,
        read_entered: Option<Mutex<mpsc::Sender<()>>>,
        read_release: Option<Mutex<mpsc::Receiver<()>>>,
    }

    impl TestStorage {
        fn new() -> Self {
            Self {
                inner: Local::new(),
                deny_copy: None,
                copies: Mutex::new(Vec::new()),
                read_listing: None,
                read_entered: None,
                read_release: None,
            }
        }

        fn denying(name: &'static str) -> Self {
            let mut storage = Self::new();
            storage.deny_copy = Some(name);
            storage
        }

        fn gated(listing: Listing) -> (Self, mpsc::Receiver<()>, mpsc::Sender<()>) {
            let (entered_tx, entered_rx) = mpsc::channel();
            let (release_tx, release_rx) = mpsc::channel();
            let mut storage = Self::new();
            storage.read_listing = Some(listing);
            storage.read_entered = Some(Mutex::new(entered_tx));
            storage.read_release = Some(Mutex::new(release_rx));
            (storage, entered_rx, release_tx)
        }

        fn copied(&self) -> Vec<String> {
            lock_value(&self.copies).clone()
        }
    }

    impl Storage for TestStorage {
        fn read_dir(&self, at: &Location) -> bower_shared::Result<Listing> {
            if let Some(listing) = &self.read_listing {
                if let Some(entered) = &self.read_entered {
                    let _ = lock_value(entered).send(());
                }
                if let Some(release) = &self.read_release {
                    let _ = lock_value(release).recv_timeout(Duration::from_secs(2));
                }
                return Ok(listing.clone());
            }
            self.inner.read_dir(at)
        }

        fn stat(&self, at: &Location) -> bower_shared::Result<Entry> {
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
        ) -> bower_shared::Result<()> {
            let name = from
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            if self.deny_copy == Some(name.as_str()) {
                return Err(BowerError::new(ErrorKind::Denied, "the item is denied"));
            }
            lock_value(&self.copies).push(name);
            self.inner.copy(from, to, watch)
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

    /// Write one executable fake `pkexec` script in `dir`.
    fn fake_pkexec(dir: &Path, body: &str) -> PathBuf {
        let path = dir.join("pkexec-fake");
        let storage = Local::new();
        let location = Location::new_local(&path);
        storage
            .write(&location, format!("#!/bin/sh\n{body}\n").as_bytes())
            .expect("the script writes");
        storage
            .set_perms(&location, 0o755)
            .expect("the script is executable");
        path
    }

    #[test]
    fn root_mode_flag_sets_on_a_successful_probe() {
        let dir = tempfile::tempdir().unwrap();
        let script = fake_pkexec(dir.path(), "exit 0");
        let storage: Arc<dyn Storage> = Arc::new(Local::new());
        let at = Location::new_local(dir.path());
        let listing = storage.read_dir(&at).unwrap();
        let state = AppState::new(Tab::new(TabId(1), Pane::new(PaneId(1), listing)));
        let mut root = Root::new(state, Theme::default(), handles());
        let elevated = Arc::new(ElevatedStorage::with_pkexec(
            script,
            PathBuf::from("/bin/bower"),
            Some(Duration::from_secs(5)),
        ));
        root.probe_storage = Arc::clone(&elevated);
        root.elevated = elevated;
        assert!(root.run_command(bower_core::CommandId("pane:elevate"), None));
        assert!(
            wait_until(|| {
                root.poll_root_mode();
                focus_pane(&root.state).is_some_and(|pane| pane.root)
            }),
            "the zero exit sets the flag"
        );
        assert!(root.notifier.is_empty());
    }

    #[test]
    fn root_mode_flag_stays_false_on_a_failed_probe() {
        let dir = tempfile::tempdir().unwrap();
        let script = fake_pkexec(dir.path(), "exit 1");
        let storage: Arc<dyn Storage> = Arc::new(Local::new());
        let at = Location::new_local(dir.path());
        let listing = storage.read_dir(&at).unwrap();
        let state = AppState::new(Tab::new(TabId(1), Pane::new(PaneId(1), listing)));
        let mut root = Root::new(state, Theme::default(), handles());
        let elevated = Arc::new(ElevatedStorage::with_pkexec(
            script,
            PathBuf::from("/bin/bower"),
            Some(Duration::from_secs(5)),
        ));
        root.probe_storage = Arc::clone(&elevated);
        root.elevated = elevated;
        assert!(root.run_command(bower_core::CommandId("pane:elevate"), None));
        assert!(wait_until(|| {
            root.poll_root_mode();
            !root.probe_pending
        }));
        assert!(!focus_pane(&root.state).expect("the pane").root);
        let notices = root.notifier.snapshot();
        assert_eq!(notices.len(), 1);
        assert_eq!(notices[0].kind, NoticeKind::Error);
        assert!(notices[0].text.contains("root mode"));
    }

    #[test]
    fn root_mode_drop_elevation_clears_the_flag() {
        let mut root = root();
        focus_pane_mut(&mut root.state).expect("the pane").root = true;
        assert!(root.run_command(bower_core::CommandId("pane:drop-elevation"), None));
        assert!(!focus_pane(&root.state).expect("the pane").root);
    }

    #[test]
    fn root_mode_marker_draws_in_the_pane_header() {
        let at = Location::new_local("/tmp/one");
        assert_eq!(pane_header_text(Some(&at), false), None);
        let header = pane_header_text(Some(&at), true).expect("the root marker");
        assert!(header.contains(ROOT_MARKER));
        assert_eq!(pane_header_text(None, true).as_deref(), Some(ROOT_MARKER));
        let archive = Location::from_parts(
            Scheme::Archive {
                container: PathBuf::from("/tmp/a.zip"),
            },
            PathBuf::from("/inner"),
        );
        let both = pane_header_text(Some(&archive), true).expect("the archive and root header");
        assert!(both.contains(ROOT_MARKER));
        assert!(both.contains("a.zip"));
    }

    #[test]
    fn root_mode_archive_pane_rejects_pane_elevate() {
        let mut state = state();
        focus_pane_mut(&mut state).expect("the pane").at = Location::from_parts(
            Scheme::Archive {
                container: PathBuf::from("/tmp/a.zip"),
            },
            PathBuf::from("/"),
        );
        let mut root = Root::new(state, Theme::default(), handles());
        assert!(root.run_command(bower_core::CommandId("pane:elevate"), None));
        assert!(!focus_pane(&root.state).expect("the pane").root);
        let notices = root.notifier.snapshot();
        assert_eq!(notices.len(), 1);
        assert_eq!(notices[0].kind, NoticeKind::Error);
        assert!(notices[0].text.contains("root mode"));
        assert!(!root.probe_pending);
    }

    #[test]
    fn root_mode_navigation_reads_through_elevated_on_a_worker() {
        let dir = tempfile::tempdir().unwrap();
        let base: Arc<dyn Storage> = Arc::new(Local::new());
        let root_at = Location::new_local(dir.path());
        let sub = root_at.join("sub");
        base.create_dir(&sub).unwrap();
        let listing = base.read_dir(&root_at).unwrap();
        let mut state = AppState::new(Tab::new(TabId(1), Pane::new(PaneId(1), listing)));
        focus_pane_mut(&mut state).expect("the pane").root = true;
        let mut root = Root::new(state, Theme::default(), handles());
        let root_only = Listing {
            at: sub.clone(),
            entries: Arc::from(vec![Entry::file("root-only.txt")]),
            generation: 1,
            readable: true,
            truncated: false,
        };
        let (gated, entered, release) = TestStorage::gated(root_only);
        let gated = Arc::new(gated);
        root.elevated = gated;
        let start = Instant::now();
        assert!(root.run_command(bower_core::CommandId("pane:enter"), None));
        assert!(
            start.elapsed() < Duration::from_millis(500),
            "the key does not wait for the helper"
        );
        assert!(
            entered.recv_timeout(Duration::from_secs(2)).is_ok(),
            "the worker read starts"
        );
        assert_eq!(
            focus_pane(&root.state).expect("the pane").at,
            root_at,
            "the pane waits for the read"
        );
        release.send(()).unwrap();
        assert!(wait_until(|| {
            root.poll_root_mode();
            focus_pane(&root.state).expect("the pane").at == sub
        }));
        assert_eq!(boot_rows(&root.state), ["root-only.txt"]);
    }

    #[test]
    fn root_mode_retry_row_appears_and_retry_runs() {
        let dir = tempfile::tempdir().unwrap();
        let local = Local::new();
        for index in 0..2 {
            local
                .write(
                    &Location::new_local(dir.path().join(format!("source-{index}.bin"))),
                    b"source",
                )
                .unwrap();
        }
        let base = Arc::new(TestStorage::denying("source-1.bin"));
        let elevated = Arc::new(TestStorage::new());
        let base_dyn: Arc<dyn Storage> = base.clone();
        let elevated_dyn: Arc<dyn Storage> = elevated.clone();
        let at = Location::new_local(dir.path());
        let listing = base_dyn.read_dir(&at).unwrap();
        let state = AppState::new(Tab::new(TabId(1), Pane::new(PaneId(1), listing)));
        let mut handles = handles();
        handles.storage = base_dyn;
        handles.tasks = TaskEngine::new(1, Arc::clone(&handles.storage));
        let mut root = Root::new(state, Theme::default(), handles);
        root.elevated = elevated_dyn;
        let items: Vec<bower_core::PlanItem> = (0..2)
            .map(|index| bower_core::PlanItem {
                from: Location::new_local(dir.path().join(format!("source-{index}.bin"))),
                to: Location::new_local(dir.path().join(format!("target-{index}.bin"))),
                policy: bower_core::ConflictPolicy::Replace,
            })
            .collect();
        let plan = bower_core::Plan {
            kind: bower_core::PlanKind::Copy,
            items,
            total_bytes: None,
        };
        let id = root.tasks.submit(plan, bower_core::Priority::User);
        let view = root
            .tasks
            .wait(id, Duration::from_secs(5))
            .expect("the denied task ends");
        assert!(matches!(view.state, TaskState::Failed(_)));
        assert_eq!(base.copied(), vec!["source-0.bin"]);
        root.poll_root_mode();
        let row = root.input.as_ref().expect("the retry confirm row");
        assert!(row.prompt.contains("Retry"));
        assert_eq!(root.overlay, Overlay::Input);
        root.input_text = "yes".to_string();
        assert_eq!(root.input_key("Enter"), Some(true));
        assert!(
            wait_until(|| elevated.copied().contains(&"source-1.bin".to_string())),
            "the retry copies the failed and unstarted items"
        );
        assert_eq!(base.copied(), vec!["source-0.bin"]);
        assert_eq!(elevated.copied(), vec!["source-1.bin"]);
        assert!(root.input.is_none());
        root.refresh_overlays();
        assert!(root.input.is_none(), "the app asks one time");
    }

    #[test]
    fn the_task_tick_opens_the_retry_row_and_keeps_an_open_palette() {
        let dir = tempfile::tempdir().unwrap();
        let local = Local::new();
        local
            .write(
                &Location::new_local(dir.path().join("source.bin")),
                b"source",
            )
            .unwrap();
        let base = Arc::new(TestStorage::denying("source.bin"));
        let base_dyn: Arc<dyn Storage> = base.clone();
        let at = Location::new_local(dir.path());
        let listing = base_dyn.read_dir(&at).unwrap();
        let state = AppState::new(Tab::new(TabId(1), Pane::new(PaneId(1), listing)));
        let mut handles = handles();
        handles.storage = base_dyn;
        handles.tasks = TaskEngine::new(1, Arc::clone(&handles.storage));
        let mut root = Root::new(state, Theme::default(), handles);
        let plan = bower_core::Plan {
            kind: bower_core::PlanKind::Copy,
            items: vec![bower_core::PlanItem {
                from: Location::new_local(dir.path().join("source.bin")),
                to: Location::new_local(dir.path().join("target.bin")),
                policy: bower_core::ConflictPolicy::Replace,
            }],
            total_bytes: None,
        };
        let id = root.tasks.submit(plan, bower_core::Priority::User);
        let view = root
            .tasks
            .wait(id, Duration::from_secs(5))
            .expect("the denied task ends");
        assert!(matches!(view.state, TaskState::Failed(_)));
        root.state.palette_open = true;
        root.tick_tasks();
        assert!(root.input.is_none(), "the palette keeps the retry row");
        root.state.palette_open = false;
        root.tick_tasks();
        assert!(root.input.is_some());
        assert_eq!(root.overlay, Overlay::Input);
    }

    #[test]
    fn the_task_tick_refreshes_the_folder_size_status_field() {
        let dir = tempfile::tempdir().unwrap();
        let storage = bower_fs::Local::new();
        let at = Location::new_local(dir.path());
        let sub = at.join("sub");
        storage.create_dir(&sub).unwrap();
        storage.write(&sub.join("a.bin"), &[1u8; 10]).unwrap();
        let listing = storage.read_dir(&at).unwrap();
        let state = AppState::new(Tab::new(TabId(1), Pane::new(PaneId(1), listing)));
        let mut root = Root::new(state, Theme::default(), handles());
        assert_eq!(StatusView::new(root.state.status()).fields.folder_size, "-");
        let plan = bower_core::Plan {
            kind: bower_core::PlanKind::FolderSize,
            items: vec![bower_core::PlanItem {
                from: sub.clone(),
                to: sub,
                policy: bower_core::ConflictPolicy::Replace,
            }],
            total_bytes: None,
        };
        let id = root.tasks.submit(plan, bower_core::Priority::User);
        let view = root
            .tasks
            .wait(id, Duration::from_secs(5))
            .expect("the folder size task ends");
        assert_eq!(view.state, TaskState::Done);
        root.tick_tasks();
        let status = StatusView::new(root.state.status());
        assert_eq!(status.fields.folder_size, "10 B");
    }

    #[test]
    fn a_done_task_reloads_the_pane_listing() {
        let dir = tempfile::tempdir().unwrap();
        let local = Local::new();
        let at = Location::new_local(dir.path());
        let source = at.join("source.bin");
        local.write(&source, b"data").unwrap();
        let next = Listing {
            at: at.clone(),
            entries: Arc::from(vec![Entry::file("after.txt")]),
            generation: 2,
            readable: true,
            truncated: false,
        };
        let mut fake = TestStorage::new();
        fake.read_listing = Some(next);
        let storage: Arc<dyn Storage> = Arc::new(fake);
        let before = Listing {
            at: at.clone(),
            entries: Arc::from(vec![Entry::file("before.txt")]),
            generation: 1,
            readable: true,
            truncated: false,
        };
        let state = AppState::new(Tab::new(TabId(1), Pane::new(PaneId(1), before)));
        let mut handles = handles();
        handles.storage = storage;
        handles.tasks = TaskEngine::new(1, Arc::clone(&handles.storage));
        let mut root = Root::new(state, Theme::default(), handles);
        let plan = bower_core::Plan {
            kind: bower_core::PlanKind::Copy,
            items: vec![bower_core::PlanItem {
                from: source,
                to: at.join("target.bin"),
                policy: bower_core::ConflictPolicy::Replace,
            }],
            total_bytes: None,
        };
        let id = root.tasks.submit(plan, bower_core::Priority::User);
        let view = root
            .tasks
            .wait(id, Duration::from_secs(5))
            .expect("the task ends");
        assert_eq!(view.state, TaskState::Done);
        assert_eq!(boot_rows(&root.state), ["before.txt"]);
        root.tick_tasks();
        assert_eq!(boot_rows(&root.state), ["after.txt"]);
    }
}
