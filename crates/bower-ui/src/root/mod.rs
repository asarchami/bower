//! The window root: the sidebar, the tab bar, and the pane list in one view
//! tree (design sections 1, 6, and 7).
//!
//! The root holds one app state and one theme. The root builds the pane list
//! on the first render. It rebuilds the list after each command that changes
//! the state, so the middle region draws a real list. The root holds the key
//! dispatch, so one chord runs one command and the next frame shows the result
//! (design section 3.3, R-42).

mod bulk_rename;
mod commands;
mod drag;
mod events;
mod frecency;
mod keys;
mod list;
#[cfg(test)]
#[path = "tests/modals.rs"]
mod modals;
mod model;
mod overlay;
mod preview;
mod render;
mod root_mode;
mod search;
mod search_worker;
mod ssh;
#[cfg(test)]
mod tests;
mod tick;

use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use bower_config::{ServerRow, Theme};
use bower_core::command::PaletteContext;
use bower_core::frecency::FrecencyRow;
use bower_core::{AppState, FixedFolders, FocusId, Notifier, TaskEngine, TaskId};
use bower_fs::desktop_apps::DesktopApp;
use bower_fs::{ElevatedStorage, Storage, WatcherHandle};
use bower_shared::{Location, PaneId, SshSession, TabId};

use crate::colour::token;
use crate::dispatch::Dispatcher;
use crate::drag_ui::DragUi;
use crate::favorite_files::FavoriteFilesPanel;
use crate::gpui_prelude::component::list::ListState;
use crate::gpui_prelude::{Entity, FocusHandle, Rgba};
use crate::hints::HintPanel;
use crate::menu::MenuTarget;
use crate::palette::Palette;
use crate::pane::PaneDelegate;
use crate::properties::{ChecksumPanel, PropertiesPanel, PropertyNames};
use crate::sidebar::SidebarView;
use crate::tabbar::{TabBar, chips};
use crate::tasks::TaskPanel;
use crate::undo::HistoryPanel;

use model::{palette_context_of, row_count};
use preview::{PreviewChild, remove_current_preview_runtime};
use root_mode::{LocalReadRequest, RootProbe, RootRead};
use search::PrewarmWatch;
use search_worker::OpenReply;

pub use events::ExternalEvent;
pub use frecency::install_key_bindings;
pub use keys::key_name;
pub use model::{
    CONNECTING_LABEL, CONNECTION_LOST_LABEL, RETRY_LABEL, ROOT_MARKER, boot_rows, pane_header,
    pane_header_line, pane_header_text, revision_of, ssh_retry_state, ssh_state_label,
};
pub use overlay::Overlay;
pub use preview::clear_preview_runtime;
pub use search::{
    CurrentSearch, RecursiveSearch, SearchHover, SearchMode, SearchSession, SearchUi, WarmScan,
};
pub use search_worker::SearchWorkers;

/// The persistence hook of the root (R-152, R-155, N-31, D-150).
///
/// The binary crate supplies the file adapter. The root calls this trait, so
/// the UI makes no file system call (N-31).
pub trait Persist: Send + Sync {
    /// Save the current app state as the session (R-152).
    fn session(&self, state: &AppState);
    /// Save the folder and file favorite rows (R-155, R-167, D-162).
    fn favorites(&self, folders: &[(String, String)], files: &[(String, String)]);
    /// Save the saved server rows (R-4, A-5).
    fn servers(&self, rows: &[ServerRow]);
    /// Save the visited local directory rows (R-2, A-2).
    fn frecency(&self, rows: &[FrecencyRow]);
    /// Save the sidebar order and collapse state (R-7, R-15, D-2).
    fn sidebar(&self, data: &bower_config::SidebarPersist);
    /// Save the selected theme mode to `config.toml` (R-8, A-6, D-7).
    fn theme_mode(&self, _mode: bower_config::ThemeMode) -> Result<(), String> {
        Ok(())
    }
}

/// The handles that one window gives to the root (design section 3.3).
///
/// The dispatcher holds the keymap and the registry. The task engine and the
/// notifier serve the `CmdCtx` of each command run.
pub struct WindowHandles {
    /// The key dispatcher of the window.
    pub dispatcher: Dispatcher,
    /// The task engine of the window.
    pub tasks: TaskEngine,
    /// The notifier of the window.
    pub notifier: Notifier,
    /// The storage backend of the window.
    pub storage: Arc<dyn Storage>,
    /// The shell command template of the config.
    pub shell_template: String,
    /// The terminal command template of the config.
    pub terminal_template: String,
    /// The `[opener]` rules of `config.toml` (R-36).
    pub opener_rules: Vec<bower_config::config::OpenerRule>,
    /// The `[preview]` values of `config.toml` (R-100, R-124).
    pub preview: bower_core::PreviewRules,
    /// True when `sidebar:favorite-add` asks for a name (R-169, D-165).
    pub favorite_prompt_dir: bool,
    /// True when `file:favorite-add` asks for a name (R-170, D-165).
    pub favorite_prompt_file: bool,
    /// The delay before the hint panel opens, in ms (R-67, docs/overlays/design.md).
    pub hint_delay: u64,
    /// The persistence hook of the window (R-152, R-155, N-31, D-150).
    pub persist: Arc<dyn Persist>,
    /// True when the session loads and saves (D-151).
    pub session_restore: bool,
    /// The engine of `find:recursive` (R-210).
    pub search_engine: bower_fs::Engine,
    /// The largest depth of `find:recursive` (R-210).
    pub search_max_depth: u32,
    /// True when the idle timer starts one warm scan (R-217).
    pub search_prewarm: bool,
    /// True when the idle timer starts a warm scan at `/` (R-217).
    pub search_prewarm_root: bool,
    /// The external event receiver of the window (R-2).
    pub events: Option<mpsc::Receiver<ExternalEvent>>,
    /// The sidebar width share from `general.ratio[0]` (R-6).
    pub sidebar_share: f32,
    /// The fixed folder paths for a mount refresh (R-2, AG-1).
    pub fixed_folders: FixedFolders,
    /// True when local and archive reads run on a worker (R-8, A-9).
    pub async_local_reads: bool,
    /// The frecency rows that the boot loaded (R-2, A-2).
    pub frecency_rows: Vec<FrecencyRow>,
    /// The home directory for `~` expansion in the path bar (R-1).
    pub home: PathBuf,
    /// The sidebar order and collapse state across mount refreshes (R-7,
    /// R-15, D-2).
    pub sidebar_order: bower_config::SidebarPersist,
}

/// The open view-settings popover of one pane (R-2, R-3, R-13).
#[derive(Clone, Debug, PartialEq)]
pub struct ViewSettingsState {
    /// True while the popover draws.
    pub open: bool,
    /// The pane that the popover changes.
    pub pane: PaneId,
    /// The row under the popover cursor.
    pub cursor: usize,
    /// The window pointer anchor of the popover.
    pub anchor: (f32, f32),
    /// The row under the pointer, for the hover tint (R-13, C-2).
    pub hover: Option<usize>,
}

/// The label of the fallback row of the `Open with` chooser (R-6).
pub const CUSTOM_COMMAND_LABEL: &str = "Custom command…";

/// The prompt of the custom command input row (R-6).
pub const CUSTOM_COMMAND_PROMPT: &str = "Custom command";

/// The open `Open with` chooser of one entry (R-6).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenWithState {
    /// True while the chooser draws.
    pub open: bool,
    /// The file location that the chooser opens.
    pub target: Location,
    /// The MIME type of the target, or an empty text while it loads.
    pub mime: String,
    /// The desktop applications that match the MIME type.
    pub apps: Vec<DesktopApp>,
    /// The row under the chooser cursor.
    pub cursor: usize,
    /// True while the desktop-app lookup runs on a worker (R-6, N-1).
    pub loading: bool,
    /// The row under the pointer, for the hover tint (R-6, C-2).
    pub hover: Option<usize>,
}

impl OpenWithState {
    /// The row index of the `Custom command…` fallback (R-6).
    pub fn custom_row(&self) -> usize {
        self.apps.len()
    }

    /// The number of chooser rows, including the fallback row (R-6).
    pub fn item_count(&self) -> usize {
        self.apps.len() + 1
    }
}

/// The desktop-app lookup that runs off the UI thread (R-6, N-1).
type AppLookup = dyn Fn(&str) -> Vec<DesktopApp> + Send + Sync;

/// The finished desktop-app lookup reply (R-6, N-1).
pub(super) struct OpenWithReply {
    generation: u64,
    mime: String,
    apps: Vec<DesktopApp>,
}

/// The finished properties metadata reply (R-7, N-1).
pub(super) struct PropertyMetadata {
    generation: u64,
    mimes: Vec<(Location, String)>,
    sizes: Vec<(Location, u64)>,
}

/// The view tree of one window (design section 1).
pub struct Root {
    /// The app state of the window.
    pub state: AppState,
    /// The theme of the window.
    pub theme: Theme,
    /// The pane list of the active tab. `None` before the first render builds
    /// it.
    pub list: Option<Entity<ListState<PaneDelegate>>>,
    /// The second pane of a split tab, and its id (R-11).
    ///
    /// The focused pane keeps `list`, so a tab with one pane draws the same
    /// element as before.
    pub second: Option<(PaneId, Entity<ListState<PaneDelegate>>)>,
    /// The sidebar view of the window.
    pub sidebar: SidebarView,
    /// The tab bar view of the window.
    pub tabbar: TabBar,
    /// The palette context of the focused pane (R-132).
    ///
    /// A local pane answers false for `in_archive` today.
    pub palette_context: PaletteContext,
    /// The key dispatcher of the window.
    pub dispatcher: Dispatcher,
    /// The task engine of the window.
    pub tasks: TaskEngine,
    /// The notifier of the window.
    pub notifier: Notifier,
    /// The prompt of the bottom bar. A waiting prefix and a command that needs
    /// input set it (design section 18, R-70).
    pub prompt: Option<String>,
    /// The open overlay and its four models (docs/overlays/design.md, R-129).
    pub overlay: Overlay,
    /// The command palette of the overlay.
    pub palette: Palette,
    /// The task list panel of the overlay.
    pub task_panel: TaskPanel,
    /// The hint panel of the overlay.
    pub hint: HintPanel,
    /// The undo history rows and the row under its cursor (R-129).
    pub history: HistoryPanel,
    /// The properties rows of the item list (R-114).
    pub properties: PropertiesPanel,
    /// The checksum rows of the last checksum task (R-117).
    pub checksum: ChecksumPanel,
    /// The full favorite-file list panel (R-164, R-165).
    pub favorite_files: FavoriteFilesPanel,
    /// The open input row, its command, and the typed text (R-70).
    input: Option<bower_core::InputSpec>,
    /// The open conflict modal (R-6).
    conflict: Option<overlay::ConflictModalState>,
    /// The open bulk rename modal (R-7).
    bulk_rename: Option<bulk_rename::BulkRenameState>,
    input_origin: Option<bower_core::CommandId>,
    input_text: String,
    /// The caret position of the input row, in characters (R-70).
    input_cursor: usize,
    /// The system clipboard seam for paste in the input row.
    clipboard: Arc<dyn bower_core::Clipboard>,
    /// The time of the prefix press, while the hint timer runs (D-60).
    hint_start: Option<Instant>,
    hint_delay: u64,
    storage: Arc<dyn Storage>,
    /// True when local and archive reads run on a worker (R-8, A-9).
    async_local_reads: bool,
    shell_template: String,
    terminal_template: String,
    /// The `[opener]` rules of `config.toml` (R-36).
    opener_rules: Vec<bower_config::config::OpenerRule>,
    /// The `[preview]` values of `config.toml` (R-100, R-124).
    preview: bower_core::PreviewRules,
    /// True when `sidebar:favorite-add` asks for a name (R-169, D-165).
    favorite_prompt_dir: bool,
    /// True when `file:favorite-add` asks for a name (R-170, D-165).
    favorite_prompt_file: bool,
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
    /// The result slot of the one running local read (D-121, D-4).
    read_slot: Arc<Mutex<Option<RootRead>>>,
    /// True while a local read runs on its worker.
    read_pending: bool,
    /// The generation of the last local read, so a stale result drops.
    read_generation: u64,
    /// Refreshes that wait for the one running local read (R-8).
    pending_reads: Vec<LocalReadRequest>,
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
    /// The external event receiver of the window (R-2).
    events: Option<mpsc::Receiver<ExternalEvent>>,
    /// True while the external event poll loop runs (A-10).
    events_poll_active: bool,
    /// The sidebar width share from `general.ratio[0]` (R-6).
    pub sidebar_share: f32,
    /// The fixed folder paths for a mount refresh (R-2, AG-1).
    fixed_folders: FixedFolders,
    /// One live directory watch for each visible local pane (R-1).
    pane_watchers: HashMap<Location, WatcherHandle>,
    /// The sender of the internal watch events (R-1).
    watch_events: Option<mpsc::Sender<ExternalEvent>>,
    /// The receiver of the internal watch events (R-1).
    watch_receiver: Option<mpsc::Receiver<ExternalEvent>>,
    /// The sender into the debounce thread of the directory watches (R-1).
    fs_signal_tx: Option<mpsc::Sender<Location>>,
    /// The result slot of the one running mount read (R-2).
    mount_slot: Arc<Mutex<Option<events::MountRead>>>,
    /// True while a mount read runs on its worker (R-2).
    mount_pending: bool,
    /// The generation of the last mount read, so a stale result drops.
    mount_generation: u64,
    /// The persistence hook of the window (R-152, R-155, D-150).
    persist: Arc<dyn Persist>,
    /// True after one session save, so a quit and a drop write one time
    /// (D-149).
    session_saved: bool,
    /// True when the session loads and saves (D-151).
    session_restore: bool,
    /// The engine of `find:recursive` (R-210).
    pub search_engine: bower_fs::Engine,
    /// The largest depth of `find:recursive` (R-210).
    pub search_max_depth: u32,
    /// True when the idle timer starts one warm scan (R-217).
    pub search_prewarm: bool,
    /// True when the idle timer starts a warm scan at `/` (R-217).
    pub search_prewarm_root: bool,
    /// The open search surface and its session (R-201, R-206).
    pub search: Option<SearchUi>,
    /// The one warm scan slot of the focused pane (R-217).
    pub prewarm: Option<WarmScan>,
    /// The time of the next idle warm scan (R-217).
    pub prewarm_due: Option<Instant>,
    /// The pane state that the timer and the warm slot belong to (R-217).
    prewarm_watch: Option<PrewarmWatch>,
    /// The result slot of the one running parent listing read (D-212).
    open_slot: Arc<Mutex<Option<OpenReply>>>,
    /// The generation of the last open request, so a stale reply drops.
    open_generation: u64,
    /// The generation of the open read that still writes its reply.
    open_pending: Option<u64>,
    /// The result slot of the one running SSH IO job (D-14).
    io_slot: Arc<Mutex<Option<ssh::IoSlotEntry>>>,
    /// True while the last SSH IO job waits for its worker (D-14).
    io_pending: bool,
    /// The generation of the last SSH IO job, so a stale result drops.
    io_generation: u64,
    /// The identity of the last SSH IO job: tab, pane, session, and listing
    /// generation (R-15, N-1).
    io_tag: Option<(TabId, PaneId, SshSession, u64)>,
    /// The panes with an SSH read on a worker, so a second open waits.
    io_in_flight: Arc<Mutex<HashSet<(TabId, PaneId)>>>,
    /// True when a worker dropped a stale SSH reply (R-15, N-1).
    io_stale: Arc<AtomicBool>,
    /// The file that goes under the cursor after a remote favorite opens.
    io_select: Option<(PaneId, OsString)>,
    /// The cached owner names of each SSH session for the properties view
    /// (R-12, D-9).
    property_names: HashMap<SshSession, PropertyNames>,
    /// The owner and group ids that a session lookup already requested for
    /// the properties view (R-12, D-9).
    property_requested: HashMap<SshSession, (HashSet<u32>, HashSet<u32>)>,
    /// The open view-settings popover of one pane (R-2, R-3, R-13).
    pub view_settings: Option<ViewSettingsState>,
    /// The open `Open with` chooser of one entry (R-6).
    pub open_with: Option<OpenWithState>,
    /// The result slot of the one running desktop-app lookup (R-6, N-1).
    open_with_slot: Arc<Mutex<Option<OpenWithReply>>>,
    /// The generation of the last desktop-app lookup, so a stale reply drops.
    open_with_generation: u64,
    /// True while the desktop-app lookup runs on its worker (R-6, N-1).
    open_with_pending: bool,
    /// The desktop-app lookup that `open_open_with` runs on its worker (R-6).
    open_with_lookup: Arc<AppLookup>,
    /// The cached MIME type of each properties item (R-7).
    property_mime: HashMap<Location, String>,
    /// The result slot of the one running properties metadata worker (R-7, N-1).
    property_meta_slot: Arc<Mutex<Option<PropertyMetadata>>>,
    /// The generation of the last properties metadata request.
    property_meta_generation: u64,
    /// True while the properties metadata worker runs (R-7, N-1).
    property_meta_pending: bool,
    /// The input button under the pointer (R-70).
    input_hover: Option<&'static str>,
    /// The Retry button under the pointer (R-15).
    pane_retry_hover: Option<PaneId>,
    /// The range anchor of the pane row marks (R-198, D-193).
    pub mark_anchor: Option<Location>,
    /// The surface that owns the open context menu (R-181, R-182).
    pub menu_target: MenuTarget,
    /// The window pointer position of the open context menu (R-181, D-174).
    pub menu_anchor: Option<(f32, f32)>,
    /// True when the open context menu came from the keyboard (R-181).
    pub menu_keyboard: bool,
    /// The card width of a keyboard context menu (R-181).
    pub menu_width: Option<f32>,
    /// The menu row under the pointer (R-183, D-175).
    pub menu_hover: Option<usize>,
    /// The first drawn entry of the ten-row menu window (R-192, D-182).
    pub menu_first: usize,
    /// The active pointer drag (R-186 to R-191).
    pub drag: Option<DragUi>,
    /// The drop target under the pointer during a drag.
    drag_target: Option<drag::DragTarget>,
    /// The answer of the drop zone under the pointer.
    drag_answer: Option<crate::dropzone::ZoneAnswer>,
    /// The pointer position that a target handler saw.
    drag_target_at: Option<(f32, f32)>,
    /// The original pane directories to restore on `Esc` (D-181).
    drag_restore: Vec<(PaneId, Location)>,
    /// True after a drag started, so the release click is suppressed (R-186).
    drag_suppress_click: bool,
    /// The armed or active sidebar row reorder drag (R-7, C-2).
    sidebar_reorder: Option<drag::SidebarReorderDrag>,
    /// The pending full-path tooltip of one hovered favorite row (R-9).
    sidebar_tooltip_timer: Option<drag::SidebarTooltipTimer>,
    /// The full name and pointer anchor of one truncated pane row (R-2).
    pub(super) pane_hover_tooltip: Option<(PaneId, usize, String, (f32, f32))>,
    /// True while the spring-load frame walk is scheduled (D-178).
    drag_frame_scheduled: bool,
    /// The drop that waits for a conflict answer (R-27).
    pending_drop: Option<drag::PendingDrop>,
    /// The frecency index and the open overlay state (R-2).
    frecency: frecency::FrecencyUi,
    /// The last visited local directory of each pane (R-2).
    frecency_seen: HashMap<PaneId, Location>,
    /// The active editable path bar state (R-1).
    path_bar: frecency::PathBar,
    /// The open navigation context menu (R-1, R-2).
    nav_menu: Option<frecency::NavMenu>,
    /// The breadcrumb segment under the pointer (R-1).
    breadcrumb_hover: Option<(PaneId, usize)>,
    /// The breadcrumb empty space under the pointer (R-1).
    breadcrumb_bar_hover: Option<PaneId>,
    /// The active resize gutter drag (R-5).
    resize: Option<drag::ResizeDrag>,
    /// True while the sidebar gutter is under the pointer (R-5).
    sidebar_gutter_hover: bool,
    /// True while the split gutter is under the pointer (R-5).
    split_gutter_hover: bool,
    /// The configured sidebar share for a double-click reset (R-5).
    sidebar_default_share: f32,
    /// The home directory for `~` expansion (R-1).
    home: PathBuf,
    /// The live scroll offsets of each drawn pane list (R-5).
    pane_scroll: HashMap<PaneId, (f32, f32)>,
    /// The sidebar order and collapse state across mount refreshes (R-7,
    /// R-15, D-2).
    pub sidebar_order: bower_config::SidebarPersist,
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
        let favorite_files = FavoriteFilesPanel::new(&state.sidebar, state.favorite_files_cursor);
        let focused = state.focus == FocusId::Sidebar;
        let sidebar = SidebarView::new(state.sidebar.clone(), focused, theme.clone());
        let tabbar = TabBar::new(chips(&state.tabs, state.active, &[]), theme.clone());
        let palette_context = palette_context_of(&state);
        let revision = revision_of(&state);
        let rows = row_count(&state);
        let timeout = (state.config.elevation_timeout_seconds > 0)
            .then(|| Duration::from_secs(state.config.elevation_timeout_seconds));
        let probe_storage = Arc::new(ElevatedStorage::with_timeout(timeout));
        let elevated: Arc<dyn Storage> = probe_storage.clone();
        let (watch_tx, watch_rx) = mpsc::channel();
        let sidebar_default_share = handles.sidebar_share;
        let home = handles.home.clone();
        let sidebar_order = handles.sidebar_order;
        let frecency = frecency::FrecencyUi::new(handles.frecency_rows);
        let frecency_seen = frecency::seed_seen(&state);
        let mut root = Self {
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
            favorite_files,
            input: None,
            conflict: None,
            bulk_rename: None,
            input_origin: None,
            input_text: String::new(),
            input_cursor: 0,
            clipboard: Arc::new(bower_core::WaylandClipboard),
            hint_start: None,
            hint_delay,
            storage: handles.storage,
            async_local_reads: handles.async_local_reads,
            shell_template: handles.shell_template,
            terminal_template: handles.terminal_template,
            opener_rules: handles.opener_rules,
            preview: handles.preview,
            favorite_prompt_dir: handles.favorite_prompt_dir,
            favorite_prompt_file: handles.favorite_prompt_file,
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
            pending_reads: Vec::new(),
            retry_seen: HashSet::new(),
            reloaded_tasks: HashSet::new(),
            retry_task: None,
            task_poll_active: false,
            task_walk: false,
            events: handles.events,
            events_poll_active: false,
            sidebar_share: handles.sidebar_share,
            fixed_folders: handles.fixed_folders,
            pane_watchers: HashMap::new(),
            watch_events: Some(watch_tx),
            watch_receiver: Some(watch_rx),
            fs_signal_tx: None,
            mount_slot: Arc::new(Mutex::new(None)),
            mount_pending: false,
            mount_generation: 0,
            persist: handles.persist,
            session_saved: false,
            session_restore: handles.session_restore,
            search_engine: handles.search_engine,
            search_max_depth: handles.search_max_depth,
            search_prewarm: handles.search_prewarm,
            search_prewarm_root: handles.search_prewarm_root,
            search: None,
            prewarm: None,
            prewarm_due: None,
            prewarm_watch: None,
            open_slot: Arc::new(Mutex::new(None)),
            open_generation: 0,
            open_pending: None,
            io_slot: Arc::new(Mutex::new(None)),
            io_pending: false,
            io_generation: 0,
            io_tag: None,
            io_in_flight: Arc::new(Mutex::new(HashSet::new())),
            io_stale: Arc::new(AtomicBool::new(false)),
            io_select: None,
            property_names: HashMap::new(),
            property_requested: HashMap::new(),
            view_settings: None,
            open_with: None,
            open_with_slot: Arc::new(Mutex::new(None)),
            open_with_generation: 0,
            open_with_pending: false,
            open_with_lookup: Arc::new(bower_fs::desktop_apps::apps_for_mime),
            property_mime: HashMap::new(),
            property_meta_slot: Arc::new(Mutex::new(None)),
            property_meta_generation: 0,
            property_meta_pending: false,
            input_hover: None,
            pane_retry_hover: None,
            mark_anchor: None,
            menu_target: MenuTarget::PaneEmpty,
            menu_anchor: None,
            menu_keyboard: false,
            menu_width: None,
            menu_hover: None,
            menu_first: 0,
            drag: None,
            drag_target: None,
            drag_answer: None,
            drag_target_at: None,
            drag_restore: Vec::new(),
            drag_suppress_click: false,
            sidebar_reorder: None,
            sidebar_tooltip_timer: None,
            pane_hover_tooltip: None,
            drag_frame_scheduled: false,
            pending_drop: None,
            frecency,
            frecency_seen,
            path_bar: frecency::PathBar::new(),
            nav_menu: None,
            breadcrumb_hover: None,
            breadcrumb_bar_hover: None,
            resize: None,
            sidebar_gutter_hover: false,
            split_gutter_hover: false,
            sidebar_default_share,
            home,
            pane_scroll: HashMap::new(),
            sidebar_order,
        };
        root.arm_prewarm(Instant::now());
        root.sync_pane_watchers();
        root
    }

    /// True when a drag is active or waits for the start threshold (R-186).
    pub fn drag_active(&self) -> bool {
        self.drag.is_some()
    }

    /// Take the row-click suppression flag of a finished drag (R-186).
    pub fn take_drag_suppress_click(&mut self) -> bool {
        std::mem::take(&mut self.drag_suppress_click)
    }

    /// Save the session one time when session restore is on (R-152, D-149,
    /// D-151).
    fn save_session(&mut self) {
        if self.session_restore && !self.session_saved {
            (self.persist).session(&self.state);
            self.session_saved = true;
        }
    }

    /// The prompt of the bottom bar. A command that needs input sets it.
    ///
    /// A waiting prefix writes no text here. The hint panel lists its chords
    /// (design section 18, R-67).
    pub fn prompt_text(&self) -> Option<String> {
        self.prompt.clone()
    }

    /// Read one token as a colour, with the palette behind a missing token.
    fn colour(&self, group: &str, name: &str) -> Rgba {
        token(&self.theme, group, name)
    }
}

impl Drop for Root {
    /// Save the session on drop when no earlier save ran (R-152, D-149).
    ///
    /// The preview child exits before this process removes its runtime
    /// folder (R-12, AG-3, D-5).
    fn drop(&mut self) {
        self.preview_child = None;
        self.save_session();
        remove_current_preview_runtime(self.storage.as_ref());
    }
}

#[cfg(test)]
/// The handles of one test window over the local storage.
pub(super) fn test_handles() -> WindowHandles {
    let storage: Arc<dyn Storage> = Arc::new(bower_fs::Local::new());
    let task_storage = Arc::clone(&storage);
    let registry = bower_core::full_registry();
    let bindings = bower_core::build_keymap(&bower_config::Keymap::default(), &registry, "\\")
        .expect("the empty keymap builds");
    let preview = bower_core::PreviewRules::default();
    let fixed_folders = bower_core::FixedFolders::default();
    let home = std::env::var_os("HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/"));
    WindowHandles {
        storage,
        tasks: TaskEngine::new(1, task_storage),
        dispatcher: Dispatcher::new(bindings, registry),
        notifier: Notifier::new(),
        persist: Arc::new(NoopTestPersist),
        session_restore: true,
        shell_template: String::new(),
        terminal_template: String::new(),
        opener_rules: Vec::new(),
        preview,
        favorite_prompt_dir: false,
        favorite_prompt_file: false,
        hint_delay: 300,
        search_max_depth: 8,
        search_engine: bower_fs::Engine::Auto,
        search_prewarm: true,
        search_prewarm_root: false,
        events: None,
        sidebar_share: 0.18,
        fixed_folders,
        async_local_reads: false,
        frecency_rows: Vec::new(),
        home,
        sidebar_order: bower_config::SidebarPersist::default(),
    }
}

#[cfg(test)]
/// Poll one condition for up to two seconds.
pub(super) fn wait_until(mut done: impl FnMut() -> bool) -> bool {
    for _ in 0..200 {
        if done() {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    done()
}

#[cfg(test)]
/// One persistence hook that writes nothing.
struct NoopTestPersist;

#[cfg(test)]
impl Persist for NoopTestPersist {
    fn session(&self, _state: &AppState) {}

    fn favorites(&self, _folders: &[(String, String)], _files: &[(String, String)]) {}

    fn servers(&self, _rows: &[ServerRow]) {}

    fn frecency(&self, _rows: &[FrecencyRow]) {}

    fn sidebar(&self, _data: &bower_config::SidebarPersist) {}
}

#[cfg(test)]
/// Build one root over the given app state.
pub(super) fn test_root(state: AppState) -> Root {
    Root::new(state, Theme::default(), test_handles())
}

#[cfg(test)]
/// Build one root over the local listing of `at`.
pub(super) fn test_root_over(storage: &bower_fs::Local, at: &Location) -> Root {
    let listing = storage.read_dir(at).expect("the directory reads");
    test_root(AppState::new(bower_core::Tab::new(
        bower_shared::TabId(1),
        bower_core::Pane::new(PaneId(1), listing),
    )))
}
