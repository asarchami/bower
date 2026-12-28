//! bower: the binary.

// This crate tests a path with `std::fs::metadata`, so it opts out of the
// workspace lint that keeps `bower-core` and `bower-ui` free of file calls.
#![allow(clippy::disallowed_methods)]

use std::collections::{BTreeSet, HashSet};
use std::ffi::{OsStr, OsString};
use std::io::{Read, Write};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::mpsc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[cfg(feature = "portal")]
use bower::portal;
use bower::{
    cli, config_dir, favorites, file_manager, frecency, home_dir, instance, persist, servers,
    session, user_dirs,
};
use bower_config::{
    Config, Keymap, SearchEngine, ServerRow, SidebarPersist, Theme, ThemeMode, defaults,
};
use bower_core::{
    AppState, Bindings, FocusId, Notifier, Pane, PaneDefaults, Registry, RuntimeConfig, Tab,
    TaskEngine, build_keymap, full_registry,
};
use bower_fs::elevated::{ElevatedOp, ElevatedStorage, Reply, Request, WireEntry};
use bower_fs::trash::{empty_at, restore_at};
use bower_fs::{
    Engine, Local, Mount, Progress, ProgressMsg, Router, Storage, decode, encode, error_kind_to_u8,
    frame, read_frame, wire_to_time,
};
use bower_shared::{
    BowerError, CancelToken, ErrorKind, Listing, Location, PaneId, Result as FsResult, Scheme,
    TabId,
};
use bower_ui::ExternalEvent;
use bower_ui::dispatch::Dispatcher;
use bower_ui::gpui_prelude::{
    AppContext, Bounds, TitlebarOptions, WindowBounds, WindowOptions, application, init,
    open_window, point, px, size,
};
use bower_ui::root::{Persist, Root, WindowHandles};

/// The time that the app waits for the file manager service (R-55).
const SERVICE_START_TIMEOUT: Duration = Duration::from_secs(2);

/// The bindings of an empty keymap. No command row exists, so the build cannot
/// fail.
fn empty_bindings() -> Bindings {
    build_keymap(&Keymap::default(), &Registry::new(), "").expect("the empty keymap builds")
}

enum Entry {
    Window(cli::Args),
    Exit(ExitCode),
}

fn main() -> ExitCode {
    match entry() {
        Entry::Window(args) => run_desktop(args),
        Entry::Exit(code) => code,
    }
}

fn entry() -> Entry {
    let arguments: Vec<OsString> = std::env::args_os().skip(1).collect();
    if cli::elevated_mode(&arguments) {
        // The helper takes the hidden argument only and no other value (R-105,
        // N-17). This route runs before the parse, the socket, and the UI.
        return Entry::Exit(elevated_exit(&arguments));
    }
    if cli::portal_mode(&arguments) {
        // The portal backend runs before the parse, the socket, and the main
        // window (R-225, C-47, D-220).
        return Entry::Exit(portal_exit(&arguments));
    }
    if cli::portal_check_mode(&arguments) {
        // The diagnostic changes no state and runs before the parse, the
        // socket, and the main window (R-232, C-47, D-233).
        println!("{}", bower_portal::check::report());
        return Entry::Exit(ExitCode::SUCCESS);
    }
    let args = match cli::parse(arguments) {
        Ok(args) => args,
        Err(error) => {
            eprintln!("{error}\n\n{}", cli::USAGE);
            return Entry::Exit(ExitCode::from(2));
        }
    };
    if args.help {
        println!("{}", cli::USAGE);
        return Entry::Exit(ExitCode::SUCCESS);
    }
    if args.version {
        // Two lines let a reader check the linked binary against the commit
        // time (D-53).
        print_meta(true);
        return Entry::Exit(ExitCode::SUCCESS);
    }
    if let Err(code) = wayland_display_exit() {
        return Entry::Exit(code);
    }
    Entry::Window(args)
}

fn run_desktop(args: cli::Args) -> ExitCode {
    let Ok(cwd) = std::env::current_dir() else {
        eprintln!("cannot read the current directory");
        return ExitCode::from(1);
    };
    let (event_tx, event_rx) = mpsc::channel();
    if let Err(code) = start_event_sources(&args, &cwd, &event_tx) {
        return code;
    }
    run_desktop_window(args, cwd, event_rx, event_tx)
}

fn start_event_sources(
    args: &cli::Args,
    cwd: &Path,
    event_tx: &mpsc::Sender<ExternalEvent>,
) -> Result<(), ExitCode> {
    if !args.new_window {
        let bound = bind_or_forward(&args.paths, cwd)?;
        if let Some(bound) = bound {
            spawn_instance_acceptor(bound, event_tx.clone());
        }
    }
    // The desktop calls `ShowItems` and `ShowItemProperties` (R-55).
    start_event_service(
        file_manager::serve,
        "file manager",
        event_tx.clone(),
        file_manager_event,
    );
    // The desktop starts the app through `org.freedesktop.Application` (R-53).
    #[cfg(feature = "portal")]
    start_event_service(portal::serve, "desktop", event_tx.clone(), portal_event);
    Ok(())
}

fn run_desktop_window(
    args: cli::Args,
    cwd: PathBuf,
    event_rx: mpsc::Receiver<ExternalEvent>,
    event_tx: mpsc::Sender<ExternalEvent>,
) -> ExitCode {
    let paths = BootPaths::resolve();
    let is_dir = |path: &Path| std::fs::metadata(path).is_ok_and(|meta| meta.is_dir());
    let (at, cli_cursor) = cli::first_tab(args.path.as_deref(), &cwd, is_dir);
    let extra_tabs = args
        .paths
        .iter()
        .skip(1)
        .map(|path| cli::first_tab(Some(path), &cwd, is_dir))
        .collect();
    let dir = config_dir();
    if let Err(error) = bower_config::write_defaults(&dir) {
        eprintln!("the default config files do not write: {error}");
    }
    let config = load_boot_config(&dir);
    let (storage, listing) = boot_storage(&at, &config);
    print_meta(false);
    let settings = load_settings(&storage, &dir, config);
    let loaded = bower_config::Loaded {
        config: settings.config.clone(),
        keymap: settings.keymap.clone(),
        theme: settings.theme.clone(),
    };
    let reloader = Arc::new(bower_config::reload::Reloader::new(loaded));
    let _config_watch = start_config_watch(&dir, reloader, event_tx.clone());
    let _mount_watch = start_mount_watch(event_tx.clone());
    let theme = settings.theme.clone();
    let restore = settings.config.session.restore;
    let restored = load_session(restore, &paths.session_path);
    let favorite_rows =
        favorites::load_or_migrate(&paths.favorites_path, &settings.config.favorites.items);
    let server_rows = servers::load_servers(&paths.servers_path);
    let frecency_rows = frecency::load(&paths.frecency_path);
    let (sidebar_order, sidebar_warning) = persist::load_sidebar(&paths.sidebar_path);
    if let Some(reason) = sidebar_warning {
        let line = reason.replace(['\n', '\r'], " ");
        eprintln!("the sidebar file does not load: {line}");
    }
    let mounts = match storage.mounts() {
        Ok(mounts) => mounts,
        Err(error) => {
            eprintln!("cannot read the mount list: {error}");
            Vec::new()
        }
    };
    let boot = Boot {
        paths,
        restored,
        favorite_rows,
        server_rows,
        frecency_rows,
        sidebar_order,
        mounts,
        cli_path: args.path.is_some(),
        cli_cursor,
        extra_tabs,
    };
    let request = BuildRequest {
        listing,
        settings,
        boot,
        events: Some(event_rx),
    };
    let (state, handles) = build_state(&storage, request);
    // The window runs the event loop until the user closes it.
    run_window(state, theme, handles);
    ExitCode::SUCCESS
}

/// Read the boot config with the built-in fallback (R-5, AG-2).
fn load_boot_config(dir: &Path) -> Config {
    Config::from_path(&dir.join(defaults::CONFIG_FILE)).unwrap_or_else(|error| {
        eprintln!("the config does not load: {error}");
        Config::default()
    })
}

/// Start the config watch and forward each result to the window channel (R-5).
fn start_config_watch(
    dir: &Path,
    reloader: Arc<bower_config::reload::Reloader>,
    events: mpsc::Sender<ExternalEvent>,
) -> Option<bower_config::reload::ReloaderHandle> {
    let sink_reloader = Arc::clone(&reloader);
    let result = bower_config::reload::watch(dir, reloader, move |event| {
        let event = match event {
            bower_config::reload::ReloadEvent::Applied => {
                let loaded = sink_reloader.current();
                ExternalEvent::ConfigReloaded(Box::new((*loaded).clone()))
            }
            bower_config::reload::ReloadEvent::Failed(error) => {
                ExternalEvent::ConfigReloadFailed(error.to_string())
            }
        };
        let _ = events.send(event);
    });
    match result {
        Ok(handle) => Some(handle),
        Err(error) => {
            eprintln!("the config watch does not start: {error}");
            None
        }
    }
}

/// Start the UDisks2 mount watch and forward each signal to the window
/// channel (R-2).
fn start_mount_watch(events: mpsc::Sender<ExternalEvent>) -> Option<bower_fs::WatcherHandle> {
    let result = bower_fs::device::watch_mounts(move || {
        let _ = events.send(ExternalEvent::MountsChanged);
    });
    match result {
        Ok(handle) => Some(handle),
        Err(error) => {
            eprintln!("the mount watch does not start: {error}");
            None
        }
    }
}

/// Run the hidden helper mode from the elevated command line arguments.
fn elevated_exit(arguments: &[OsString]) -> ExitCode {
    if arguments.len() != 1 {
        return ExitCode::from(1);
    }
    let mut input = std::io::stdin().lock();
    let mut output = std::io::stdout().lock();
    let code = run_elevated(&mut input, &mut output);
    ExitCode::from(u8::try_from(code).unwrap_or(1))
}

/// Run the hidden portal backend mode (R-225, C-47, D-220).
fn portal_exit(arguments: &[OsString]) -> ExitCode {
    if arguments.len() != 1 {
        eprintln!("the portal mode takes no other argument");
        return ExitCode::from(1);
    }
    let config = bower::PortalAdapter::load().into_run_config();
    match bower_portal::boot::run(config) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("the portal service does not start: {error}");
            ExitCode::from(1)
        }
    }
}

/// Print the binary version and build stamp.
///
/// A true value gives the two version lines. A false value gives the one
/// startup line.
fn print_meta(version: bool) {
    if version {
        println!("bower {}", env!("CARGO_PKG_VERSION"));
        println!("build {}", build_stamp());
    } else {
        println!(
            "bower {} (build {})",
            env!("CARGO_PKG_VERSION"),
            build_stamp()
        );
    }
}

/// Build the storage router and read the first tab directory (R-77, D-24,
/// D-134).
///
/// A failed read keeps the window with an empty listing.
fn boot_storage(at: &Location, config: &Config) -> (Arc<dyn Storage>, Listing) {
    let elevated = if config.elevation.enabled {
        let timeout = (config.elevation.timeout_seconds > 0)
            .then(|| Duration::from_secs(config.elevation.timeout_seconds));
        Some(Box::new(ElevatedStorage::with_timeout(timeout)) as Box<dyn Storage>)
    } else {
        None
    };
    let storage: Arc<dyn Storage> = Arc::new(Router::with_elevated(elevated));
    let listing = match storage.read_dir(at) {
        Ok(listing) => listing,
        Err(error) => {
            eprintln!("cannot read {at}: {error}");
            Listing::unreadable(at.clone(), 0)
        }
    };
    (storage, listing)
}

/// True when one display variable value names a Wayland display (R-3).
fn wayland_display_ok(value: Option<&OsStr>) -> bool {
    value.is_some_and(|value| !value.is_empty())
}

/// Check that the window has a Wayland display (R-3, A-8, D-4).
fn require_wayland_display() -> Result<(), &'static str> {
    let value = std::env::var_os("WAYLAND_DISPLAY");
    if wayland_display_ok(value.as_deref()) {
        Ok(())
    } else {
        Err("WAYLAND_DISPLAY is not set; bower needs a Wayland display")
    }
}

/// Write the missing display error and give the failure code (R-3).
fn wayland_display_exit() -> Result<(), ExitCode> {
    require_wayland_display().map_err(|message| {
        eprintln!("{message}");
        ExitCode::FAILURE
    })
}

/// Bind the single instance socket or forward the paths to the running window.
///
/// The caller keeps the bound socket in scope until the exit. A forwarded path
/// gives the success exit code, so this process starts no window.
fn bind_or_forward(paths: &[PathBuf], cwd: &Path) -> Result<Option<instance::Instance>, ExitCode> {
    match instance::Instance::bind() {
        Ok(bound) => Ok(Some(bound)),
        Err(error) => {
            let targets = forward_targets(paths, cwd);
            let name = instance::socket_name();
            if instance::Instance::send_paths(&name, &targets).is_ok() {
                // A stale window keeps the socket, so the caller must know that
                // this process reached it and started no window (D-51).
                println!("the path went to the running window");
                return Err(ExitCode::SUCCESS);
            }
            println!("the socket {name} is not free ({error}), so a second window starts");
            Ok(None)
        }
    }
}

/// Resolve the command line paths for the running window.
///
/// No path sends the current directory, as the first tab rule does.
fn forward_targets(paths: &[PathBuf], cwd: &Path) -> Vec<PathBuf> {
    if paths.is_empty() {
        return vec![cwd.to_path_buf()];
    }
    paths.iter().map(|path| cwd.join(path)).collect()
}

/// Send every accepted socket path group to the event channel.
fn spawn_instance_acceptor(bound: instance::Instance, events: mpsc::Sender<ExternalEvent>) {
    let (paths_tx, paths_rx) = mpsc::channel();
    if let Err(error) = bound.spawn_acceptor(paths_tx) {
        eprintln!("the single instance acceptor does not start: {error}");
        return;
    }
    std::thread::spawn(move || forward_socket_paths(paths_rx, events));
}

/// Forward each accepted path group from the socket thread.
fn forward_socket_paths(
    paths_rx: mpsc::Receiver<Vec<PathBuf>>,
    events: mpsc::Sender<ExternalEvent>,
) {
    while let Ok(paths) = paths_rx.recv() {
        if events.send(ExternalEvent::OpenPaths(paths)).is_err() {
            break;
        }
    }
}

/// Map one file manager request to an external event (R-55).
fn file_manager_event(request: file_manager::FileManagerRequest) -> ExternalEvent {
    if request.properties {
        ExternalEvent::ShowProperties(request.paths)
    } else {
        ExternalEvent::OpenPaths(request.paths)
    }
}

/// Map one application request to an external event (R-53).
#[cfg(feature = "portal")]
fn portal_event(request: portal::PortalRequest) -> ExternalEvent {
    if request.paths.is_empty() {
        ExternalEvent::Activate
    } else {
        ExternalEvent::OpenPaths(request.paths)
    }
}

/// Start one desktop service with a forwarder thread into the event channel.
fn start_event_service<Request: Send + 'static>(
    serve: fn(mpsc::Sender<Request>) -> zbus::Result<zbus::blocking::Connection>,
    name: &str,
    events: mpsc::Sender<ExternalEvent>,
    map: fn(Request) -> ExternalEvent,
) {
    let received = start_service(serve, name);
    std::thread::spawn(move || {
        while let Ok(request) = received.recv() {
            if events.send(map(request)).is_err() {
                break;
            }
        }
    });
}

/// Start one desktop service and report its start result.
///
/// A failed bus prints one line, and the app keeps running. The returned
/// receiver stays in scope until the exit, because the drop closes the
/// channel.
fn start_service<Request: Send + 'static>(
    serve: fn(mpsc::Sender<Request>) -> zbus::Result<zbus::blocking::Connection>,
    name: &str,
) -> mpsc::Receiver<Request> {
    let (requests, received) = mpsc::channel();
    let (report, started) = mpsc::channel();
    std::thread::spawn(move || match serve(requests) {
        // The parked thread holds the connection open until the exit.
        Ok(_connection) => {
            let _ = report.send(Ok(()));
            loop {
                std::thread::park();
            }
        }
        Err(error) => {
            let _ = report.send(Err(error));
        }
    });
    match started.recv_timeout(SERVICE_START_TIMEOUT) {
        Ok(Err(error)) => eprintln!("the {name} service is off: {error}"),
        Ok(Ok(())) => {}
        Err(error) => eprintln!("the {name} service gives no answer: {error}"),
    }
    received
}

/// The paths and session facts of one boot (R-151, R-153).
struct Boot {
    paths: BootPaths,
    restored: Option<session::Session>,
    favorite_rows: favorites::FavoriteRows,
    server_rows: Vec<ServerRow>,
    frecency_rows: Vec<bower_core::FrecencyRow>,
    sidebar_order: SidebarPersist,
    mounts: Vec<Mount>,
    cli_path: bool,
    cli_cursor: Option<String>,
    extra_tabs: Vec<(Location, Option<String>)>,
}

/// The home and file paths that one boot resolves once.
struct BootPaths {
    home: Location,
    data_home: PathBuf,
    session_path: PathBuf,
    favorites_path: PathBuf,
    servers_path: PathBuf,
    frecency_path: PathBuf,
    sidebar_path: PathBuf,
    config_path: PathBuf,
}

impl BootPaths {
    /// Resolve the home, data, favorites, servers, frecency, session, and
    /// sidebar paths (R-151, R-153, R-4, A-5, R-7).
    fn resolve() -> Self {
        let home = Location::new_local(home_dir());
        let data_home = bower_shared::paths::data_home(None);
        let state_home = bower_shared::paths::state_home(None);
        let frecency_path = frecency::frecency_path(Some(&state_home), &home.path);
        Self {
            home,
            session_path: session::session_path(Some(state_home)),
            favorites_path: favorites::favorites_path(Some(data_home.clone())),
            servers_path: servers::servers_path(Some(data_home.clone())),
            frecency_path,
            sidebar_path: persist::sidebar_path(Some(data_home.clone())),
            config_path: config_dir().join(defaults::CONFIG_FILE),
            data_home,
        }
    }
}

/// Load the session file when restore is on (R-151, D-151).
///
/// A missing file gives `None`. A bad file prints one line and gives `None`.
fn load_session(restore: bool, path: &Path) -> Option<session::Session> {
    if !restore {
        return None;
    }
    let (session, reason) = session::load(path);
    if let Some(reason) = reason {
        let line = reason.replace(['\n', '\r'], " ");
        eprintln!("the session file does not load: {line}");
    }
    session
}

/// Append the saved server rows to a place list (R-4, A-5).
fn append_server_places(places: &mut Vec<bower_core::Place>, rows: &[ServerRow]) {
    let destinations: Vec<String> = rows.iter().map(|row| row.destination.clone()).collect();
    places.extend(bower_core::sidebar::server_places(&destinations));
}

/// Append the favorite places after the fixed and mount rows (R-154, R-157).
fn append_favorite_places(
    places: &mut Vec<bower_core::Place>,
    rows: &[(String, String)],
    home: &Path,
) {
    places.extend(bower_core::sidebar::favorite_places(rows, home));
}

/// Set the folder and file favorite rows on the booted sidebar (R-154, R-160,
/// R-162).
fn set_boot_favorites(
    sidebar: &mut bower_core::SidebarState,
    rows: &favorites::FavoriteRows,
    home: &Path,
) {
    append_favorite_places(&mut sidebar.places, &rows.folders, home);
    bower_core::sidebar::set_favorite_files(sidebar, &rows.files, home);
}

/// The index of the CLI file name in one listing, or zero (R-159).
fn cursor_of_name(listing: &Listing, name: Option<&str>) -> usize {
    name.and_then(|name| {
        listing
            .entries
            .iter()
            .position(|entry| entry.name_lossy().as_ref() == name)
    })
    .unwrap_or(0)
}

/// One fresh tab at the CLI path with its file cursor (R-159).
fn cli_tab(listing: Listing, cursor_name: Option<&str>, defaults: PaneDefaults) -> Tab {
    let mut pane = Pane::with_defaults(PaneId(1), listing, defaults);
    pane.cursor = cursor_of_name(&pane.listing, cursor_name);
    Tab::new(TabId(1), pane)
}

/// Append one tab for one more CLI path (A-6).
fn append_cli_tab(
    state: &mut AppState,
    listing: Listing,
    cursor_name: Option<&str>,
    defaults: PaneDefaults,
) {
    let tab_id = TabId(state.tabs.iter().map(|tab| tab.id.0).max().unwrap_or(0) + 1);
    let pane_id = PaneId(
        state
            .tabs
            .iter()
            .flat_map(|tab| tab.panes.keys())
            .map(|id| id.0)
            .max()
            .unwrap_or(0)
            + 1,
    );
    let mut pane = Pane::with_defaults(pane_id, listing, defaults);
    pane.cursor = cursor_of_name(&pane.listing, cursor_name);
    state.tabs.push(Tab::new(tab_id, pane));
}

/// Replace the first tab with one pane at the CLI path and keep the rest
/// (D-146, R-159).
#[cfg(test)]
fn replace_first_tab(state: &mut AppState, listing: Listing, cursor_name: Option<&str>) {
    replace_first_tab_with_defaults(state, listing, cursor_name, PaneDefaults::default());
}

/// Replace the first tab with one pane at the CLI path using the config
/// defaults (D-146, R-159, R-6).
fn replace_first_tab_with_defaults(
    state: &mut AppState,
    listing: Listing,
    cursor_name: Option<&str>,
    defaults: PaneDefaults,
) {
    let id = state.tabs.first().map_or(TabId(1), |tab| tab.id);
    let mut pane = Pane::with_defaults(PaneId(1), listing, defaults);
    pane.cursor = cursor_of_name(&pane.listing, cursor_name);
    let focus = pane.id;
    let tab = Tab::new(id, pane);
    match state.tabs.first_mut() {
        Some(first) => *first = tab,
        None => state.tabs.push(tab),
    }
    state.active = 0;
    state.focus = FocusId::Pane(focus);
}

/// Read each restored pane directory and clamp the stored cursor (R-151).
fn hydrate_restored(state: &mut AppState, storage: &Arc<dyn Storage>) {
    for tab in &mut state.tabs {
        for pane in tab.panes.values_mut() {
            match storage.read_dir(&pane.at) {
                Ok(listing) => {
                    pane.listing = listing;
                    pane.full = Arc::clone(&pane.listing.entries);
                    pane.resort();
                    pane.clamp_cursor();
                }
                Err(error) => {
                    eprintln!("cannot read {}: {error}", pane.at);
                    pane.listing = Listing::unreadable(pane.at.clone(), 0);
                    pane.full = Arc::clone(&pane.listing.entries);
                    pane.resort();
                    pane.clamp_cursor();
                }
            }
        }
    }
}

/// The settings that the boot loads before the window starts.
struct Settings {
    theme: Theme,
    config: Config,
    keymap: Keymap,
    registry: Registry,
    bindings: Bindings,
    tasks: TaskEngine,
}

/// Load the theme file over one loaded config (R-7, R-8).
///
/// The fallback theme also receives the config mode.
fn load_theme(dir: &Path, config: &Config) -> Theme {
    Theme::from_path(&dir.join(defaults::THEME_FILE))
        .unwrap_or_else(|error| {
            eprintln!("the theme file does not load: {error}");
            Theme::from_text(Path::new(defaults::THEME_FILE), defaults::THEME_TEXT)
                .unwrap_or_default()
        })
        .with_mode(config.general.theme)
}

/// Load the theme, keymap, and undo journal over one loaded config.
///
/// The theme falls back to the default values when the file is absent or bad.
/// A bad journal gives one line and no undo.
fn load_settings(storage: &Arc<dyn Storage>, dir: &Path, config: Config) -> Settings {
    let theme = load_theme(dir, &config);
    let keymap = Keymap::from_path(&dir.join(defaults::KEYMAP_FILE)).unwrap_or_else(|error| {
        eprintln!("the keymap file does not load: {error}");
        Keymap::default()
    });
    // The registry holds every command of design section 9.1. A keymap fault
    // prints one line, and the window opens with no binding.
    let registry = full_registry();
    let bindings = match build_keymap(&keymap, &registry, &config.general.leader) {
        Ok(bindings) => bindings,
        Err(error) => {
            eprintln!("the keymap does not load: {error}");
            empty_bindings()
        }
    };
    // The undo journal loads once at start with the configured limits
    // (R-128, R-6). A bad journal gives one line and no undo.
    let journal = bower_fs::undo::Journal::load_with_limits(
        None,
        config.operations.undo_limit,
        config.operations.undo_max_age_days,
    );
    if let Err(error) = &journal {
        eprintln!("the undo journal does not load: {error}");
    }
    let tasks = match journal {
        Ok(journal) => TaskEngine::new(2, Arc::clone(storage)).attach_journal(journal),
        Err(_) => TaskEngine::new(2, Arc::clone(storage)),
    };
    Settings {
        theme,
        config,
        keymap,
        registry,
        bindings,
        tasks,
    }
}

/// The `bower-ui` persistence hook over the disk adapter (N-31, D-150).
struct AppPersist(persist::DiskPersist);

impl Persist for AppPersist {
    fn session(&self, state: &AppState) {
        self.0.session(state);
    }

    fn favorites(&self, folders: &[(String, String)], files: &[(String, String)]) {
        self.0.favorites(folders, files);
    }

    fn servers(&self, rows: &[ServerRow]) {
        self.0.servers(rows);
    }

    fn frecency(&self, rows: &[bower_core::FrecencyRow]) {
        self.0.frecency(rows);
    }

    fn sidebar(&self, data: &SidebarPersist) {
        self.0.sidebar(data);
    }

    fn theme_mode(&self, mode: ThemeMode) -> Result<(), String> {
        self.0.theme_mode(mode)
    }
}

/// Map the config engine onto the file system runner engine (R-210).
fn search_engine(engine: SearchEngine) -> Engine {
    match engine {
        SearchEngine::Auto => Engine::Auto,
        SearchEngine::Fd => Engine::Fd,
        SearchEngine::Rg => Engine::Rg,
        SearchEngine::Walk => Engine::Walk,
    }
}

/// The input of one window state build.
struct BuildRequest {
    listing: Listing,
    settings: Settings,
    boot: Boot,
    events: Option<mpsc::Receiver<ExternalEvent>>,
}

/// Build the window handles and the initial app state.
fn build_state(storage: &Arc<dyn Storage>, request: BuildRequest) -> (AppState, WindowHandles) {
    let BuildRequest {
        listing,
        settings,
        boot,
        events,
    } = request;
    let Boot {
        paths,
        restored,
        favorite_rows,
        server_rows,
        frecency_rows,
        sidebar_order,
        mounts,
        cli_path,
        cli_cursor,
        extra_tabs,
    } = boot;
    let config = settings.config.clone();
    let runtime = RuntimeConfig::from_config(&config);
    let pane_defaults = runtime.pane_defaults.clone();
    let dirs = user_dirs();
    let folders = build_fixed_folders(&paths, &dirs);
    let handles = build_handles(
        storage,
        HandleParts {
            settings,
            paths: &paths,
            events,
            fixed_folders: folders.clone(),
            frecency_rows,
            sidebar_order: sidebar_order.clone(),
        },
    );
    let sidebar = build_sidebar(
        &paths,
        &folders,
        &mounts,
        &favorite_rows,
        &server_rows,
        &sidebar_order,
    );
    let mut state = match restored {
        Some(session) => {
            let exists_path = |path: &Path| path.is_dir();
            let mut state = session::to_state_with_defaults(
                &session,
                exists_path,
                &paths.home,
                pane_defaults.clone(),
            );
            hydrate_restored(&mut state, storage);
            if cli_path {
                replace_first_tab_with_defaults(
                    &mut state,
                    listing,
                    cli_cursor.as_deref(),
                    pane_defaults.clone(),
                );
            }
            state
        }
        None => AppState::new(cli_tab(
            listing,
            cli_cursor.as_deref(),
            pane_defaults.clone(),
        )),
    };
    append_extra_tabs(&mut state, extra_tabs, storage, pane_defaults);
    state.sidebar = sidebar;
    state.linemode = config.general.linemode;
    state.theme_mode = config.general.theme;
    state.auto_hide_single_tab = config.general.auto_hide_single_tab;
    state.config = runtime;
    if let Some(pane) = state.active_tab().and_then(Tab::focused)
        && let Some(space) = storage.disk_space(&pane.at).ok().flatten()
    {
        state.disk_space.insert(pane.id, space);
    }
    if let Err(error) = state.load_undo_with_limits(
        None,
        config.operations.undo_limit,
        config.operations.undo_max_age_days,
    ) {
        eprintln!("the undo journal does not load: {error}");
    }
    (state, handles)
}

/// The settings and paths of one handle build.
struct HandleParts<'a> {
    settings: Settings,
    paths: &'a BootPaths,
    events: Option<mpsc::Receiver<ExternalEvent>>,
    fixed_folders: bower_core::FixedFolders,
    frecency_rows: Vec<bower_core::FrecencyRow>,
    sidebar_order: SidebarPersist,
}

/// Build the window handles from one loaded settings tree.
fn build_handles(storage: &Arc<dyn Storage>, parts: HandleParts<'_>) -> WindowHandles {
    let HandleParts {
        settings,
        paths,
        events,
        fixed_folders,
        frecency_rows,
        sidebar_order,
    } = parts;
    let restore = settings.config.session.restore;
    let disk = persist::DiskPersist {
        session_path: paths.session_path.clone(),
        favorites_path: paths.favorites_path.clone(),
        servers_path: paths.servers_path.clone(),
        frecency_path: paths.frecency_path.clone(),
        sidebar_path: paths.sidebar_path.clone(),
        config_path: paths.config_path.clone(),
        home: paths.home.path.clone(),
    };
    WindowHandles {
        dispatcher: Dispatcher::new(settings.bindings, settings.registry),
        tasks: settings.tasks,
        notifier: Notifier::new(),
        storage: Arc::clone(storage),
        shell_template: settings.config.shell.command.clone(),
        terminal_template: settings.config.terminal.command.clone(),
        opener_rules: settings.config.opener.rules.clone(),
        preview: bower_core::PreviewRules::from(&settings.config.preview),
        favorite_prompt_dir: settings.config.favorites.prompt_add_dir,
        favorite_prompt_file: settings.config.favorites.prompt_add_file,
        hint_delay: settings.config.general.hint_delay,
        persist: Arc::new(AppPersist(disk)),
        session_restore: restore,
        search_engine: search_engine(settings.config.search.recursive_engine),
        search_max_depth: settings.config.search.max_depth,
        search_prewarm: settings.config.search.prewarm,
        search_prewarm_root: settings.config.search.prewarm_root,
        events,
        sidebar_share: settings
            .config
            .general
            .ratio
            .first()
            .copied()
            .unwrap_or(0.18),
        fixed_folders,
        async_local_reads: true,
        frecency_rows,
        home: paths.home.path.clone(),
        sidebar_order,
    }
}

/// Build the fixed folder paths for a boot and a mount refresh (R-6, R-2).
fn build_fixed_folders(paths: &BootPaths, dirs: &[(&str, PathBuf)]) -> bower_core::FixedFolders {
    let folder = |name: &str| {
        dirs.iter()
            .find(|(dir, _)| *dir == name)
            .map(|(_, path)| Location::new_local(path))
    };
    bower_core::FixedFolders {
        home: Some(paths.home.clone()),
        desktop: folder("Desktop"),
        downloads: folder("Downloads"),
        documents: folder("Documents"),
        pictures: folder("Pictures"),
        videos: folder("Videos"),
        music: folder("Music"),
        trash: Some(Location::new_local(
            paths.data_home.join("Trash").join("files"),
        )),
    }
}

/// True when one local location exists on disk (R-2, R-17).
fn local_exists(at: &Location) -> bool {
    std::fs::metadata(&at.path).is_ok()
}

/// True when the Trash folder holds at least one item (R-17).
fn trash_has_items(path: &Path) -> bool {
    std::fs::read_dir(path).is_ok_and(|mut entries| entries.next().is_some())
}

/// The local favorite rows whose target is absent on disk (R-17).
fn missing_local_favorites(
    sidebar: &bower_core::SidebarState,
    exists: impl Fn(&Location) -> bool,
) -> HashSet<Location> {
    sidebar
        .places
        .iter()
        .filter(|place| {
            matches!(
                place.kind,
                bower_core::PlaceKind::Favorite | bower_core::PlaceKind::FavoriteFile
            )
        })
        .filter(|place| matches!(place.at.scheme, Scheme::Local))
        .filter(|place| !exists(&place.at))
        .map(|place| place.at.clone())
        .collect()
}

/// Build the booted sidebar state from the folders, mounts, saved places, and
/// sidebar order (R-2, R-4, R-7, R-13, R-15, R-17, D-2).
fn build_sidebar(
    paths: &BootPaths,
    folders: &bower_core::FixedFolders,
    mounts: &[Mount],
    favorite_rows: &favorites::FavoriteRows,
    server_rows: &[ServerRow],
    order: &SidebarPersist,
) -> bower_core::SidebarState {
    let mut sidebar = bower_core::SidebarState::default();
    append_server_places(&mut sidebar.places, server_rows);
    set_boot_favorites(&mut sidebar, favorite_rows, &paths.home.path);
    bower_core::sidebar::load_into(&mut sidebar, folders, mounts, order, local_exists);
    sidebar.missing_places = missing_local_favorites(&sidebar, local_exists);
    sidebar.trash_has_items = trash_has_items(&paths.data_home.join("Trash").join("files"));
    sidebar
}

/// Append one tab for each extra command line path (A-6).
fn append_extra_tabs(
    state: &mut AppState,
    extra_tabs: Vec<(Location, Option<String>)>,
    storage: &Arc<dyn Storage>,
    defaults: PaneDefaults,
) {
    for (dir, cursor) in extra_tabs {
        let listing = match storage.read_dir(&dir) {
            Ok(listing) => listing,
            Err(error) => {
                eprintln!("cannot read {dir}: {error}");
                Listing::unreadable(dir.clone(), 0)
            }
        };
        append_cli_tab(state, listing, cursor.as_deref(), defaults.clone());
    }
}

/// Run the window event loop until the user closes it.
fn run_window(state: AppState, theme: Theme, handles: WindowHandles) {
    application()
        .with_assets(bower_ui::gpui_prelude::assets::AllAssets)
        .run(move |cx| {
            init(cx);
            bower_ui::root::install_key_bindings(cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds {
                    origin: point(px(200.0), px(200.0)),
                    size: size(px(1000.0), px(700.0)),
                })),
                titlebar: Some(TitlebarOptions {
                    title: Some("bower".into()),
                    ..Default::default()
                }),
                app_id: Some("org.bower.Bower".into()),
                ..Default::default()
            };
            if let Err(error) = open_window(options, cx, move |_window, cx| {
                // The root builds the pane list on the first render (R-4).
                let root = Root::new(state, theme, handles);
                cx.new(|_| root)
            }) {
                eprintln!("the window does not open: {error}");
            }
        });
}

/// Run the hidden helper mode over one input and one output stream (R-105,
/// R-106, N-17).
///
/// The call reads one framed `Request` and writes `Reply` frames. The answer
/// is 0 after `Done` and 1 after `Failed`. The helper opens no window, reads
/// no config file, and writes no journal record (D-101).
pub fn run_elevated(input: &mut impl Read, output: &mut impl Write) -> i32 {
    let body = match read_frame(input) {
        Ok(Some(body)) => body,
        Ok(None) => {
            let error = BowerError::parse("the request frame is absent");
            let _ = write_reply(output, &failed_reply(&error));
            return 1;
        }
        Err(error) => {
            let _ = write_reply(output, &failed_reply(&error));
            return 1;
        }
    };
    let request: Request = match decode(&body) {
        Ok(request) => request,
        Err(error) => {
            let _ = write_reply(output, &failed_reply(&error));
            return 1;
        }
    };
    match run_request(&request, output) {
        Ok(count) => match write_reply(output, &Reply::Done { count }) {
            Ok(()) => 0,
            Err(_) => 1,
        },
        Err(error) => {
            let _ = write_reply(output, &failed_reply(&error));
            1
        }
    }
}

/// Run one request through the local file calls (R-106, R-107).
///
/// The answer is the count of the `Done` reply. The match holds no execute
/// operation, because a root program is AG-11 (D-95).
fn run_request(request: &Request, output: &mut impl Write) -> FsResult<u64> {
    check_paths(request)?;
    let local = Local::new();
    if !request.items.is_empty() {
        return batch_request(&local, request, output);
    }
    dispatch_request(&local, request, output)
}

/// Dispatch one non-batch request to its operation group.
fn dispatch_request(local: &Local, request: &Request, output: &mut impl Write) -> FsResult<u64> {
    match request.op {
        ElevatedOp::Probe => Ok(0),
        ElevatedOp::ReadDir | ElevatedOp::Stat => read_operation(local, request, output),
        ElevatedOp::Copy | ElevatedOp::Move | ElevatedOp::Trash | ElevatedOp::Delete => {
            file_operation(local, request, output)
        }
        ElevatedOp::CreateDir
        | ElevatedOp::CreateFile
        | ElevatedOp::Symlink
        | ElevatedOp::HardLink => create_operation(local, request),
        ElevatedOp::SetPerms | ElevatedOp::SetOwner | ElevatedOp::SetTimes => {
            metadata_operation(local, request)
        }
        ElevatedOp::RestoreTrash | ElevatedOp::EmptyTrash => trash_operation(request),
        ElevatedOp::Extract | ElevatedOp::Compress => archive_operation(local, request),
        ElevatedOp::Write => write_request(local, request),
    }
}

/// Dispatch one read request.
fn read_operation(local: &Local, request: &Request, output: &mut impl Write) -> FsResult<u64> {
    match request.op {
        ElevatedOp::ReadDir => read_dir_request(local, request, output),
        ElevatedOp::Stat => stat_request(local, request, output),
        _ => unreachable!("the read operation is fixed"),
    }
}

/// Dispatch one file request that changes paths.
fn file_operation(local: &Local, request: &Request, output: &mut impl Write) -> FsResult<u64> {
    match request.op {
        ElevatedOp::Copy => copy_request(local, request, output),
        ElevatedOp::Move => move_request(local, request),
        ElevatedOp::Trash => trash_request(request),
        ElevatedOp::Delete => delete_request(local, request),
        _ => unreachable!("the file operation is fixed"),
    }
}

/// Dispatch one create request.
fn create_operation(local: &Local, request: &Request) -> FsResult<u64> {
    match request.op {
        ElevatedOp::CreateDir => create_dir_request(local, request),
        ElevatedOp::CreateFile => create_file_request(local, request),
        ElevatedOp::Symlink => symlink_request(local, request),
        ElevatedOp::HardLink => hard_link_request(local, request),
        _ => unreachable!("the create operation is fixed"),
    }
}

/// Dispatch one metadata request.
fn metadata_operation(local: &Local, request: &Request) -> FsResult<u64> {
    match request.op {
        ElevatedOp::SetPerms => set_perms_request(local, request),
        ElevatedOp::SetOwner => set_owner_request(local, request),
        ElevatedOp::SetTimes => set_times_request(local, request),
        _ => unreachable!("the metadata operation is fixed"),
    }
}

/// Dispatch one trash restore or empty request.
fn trash_operation(request: &Request) -> FsResult<u64> {
    match request.op {
        ElevatedOp::RestoreTrash => restore_trash_request(request),
        ElevatedOp::EmptyTrash => empty_trash_request(request),
        _ => unreachable!("the trash operation is fixed"),
    }
}

/// Dispatch one archive request.
fn archive_operation(local: &Local, request: &Request) -> FsResult<u64> {
    match request.op {
        ElevatedOp::Extract => extract_request(request),
        ElevatedOp::Compress => compress_request(local, request),
        _ => unreachable!("the archive operation is fixed"),
    }
}

/// Refuse every path that is not absolute (R-106, D-87).
fn check_paths(request: &Request) -> FsResult<()> {
    for bytes in &request.sources {
        absolute_path(bytes)?;
    }
    for (from, to) in &request.items {
        absolute_path(from)?;
        if let Some(bytes) = to {
            absolute_path(bytes)?;
        }
    }
    if let Some(bytes) = &request.target {
        absolute_path(bytes)?;
    }
    if let Some(bytes) = &request.backup {
        absolute_path(bytes)?;
    }
    if let Some(bytes) = &request.trash_dir {
        absolute_path(bytes)?;
    }
    Ok(())
}

/// Build one local location from path bytes (R-106).
///
/// A path that is not absolute gives `ErrorKind::Denied`.
fn absolute_path(bytes: &[u8]) -> FsResult<Location> {
    let path = PathBuf::from(OsString::from_vec(bytes.to_vec()));
    if !path.is_absolute() {
        return Err(BowerError::at(
            ErrorKind::Denied,
            "the helper accepts only absolute paths",
            Location::from_parts(Scheme::Local, path),
        ));
    }
    Ok(Location::from_parts(Scheme::Local, path))
}

/// The one source path of a request.
fn one_source(request: &Request) -> FsResult<Location> {
    match request.sources.as_slice() {
        [bytes] => absolute_path(bytes),
        _ => Err(BowerError::parse("the request needs one source path")),
    }
}

/// Every source path of a request.
fn sources(request: &Request) -> FsResult<Vec<Location>> {
    request
        .sources
        .iter()
        .map(|bytes| absolute_path(bytes))
        .collect()
}

/// The target path of a request.
fn target_path(request: &Request) -> FsResult<Location> {
    match &request.target {
        Some(bytes) => absolute_path(bytes),
        None => Err(BowerError::parse("the request needs a target path")),
    }
}

/// The trash root of a request (D-127).
fn trash_root(request: &Request) -> FsResult<PathBuf> {
    match &request.trash_dir {
        Some(bytes) => Ok(absolute_path(bytes)?.path),
        None => Err(BowerError::parse("the request needs a trash directory")),
    }
}

/// The path bytes of one path.
fn path_bytes(path: &Path) -> Vec<u8> {
    path.as_os_str().as_bytes().to_vec()
}

/// Build one `Failed` reply from an error.
fn failed_reply(error: &BowerError) -> Reply {
    Reply::Failed {
        kind: error_kind_to_u8(error.kind),
        message: error.message.clone(),
        item: error.at.as_ref().map(|at| path_bytes(&at.path)),
    }
}

/// Write one `Reply` frame and flush it.
fn write_reply(output: &mut impl Write, reply: &Reply) -> FsResult<()> {
    let bytes = encode(reply)?;
    output.write_all(&frame(&bytes))?;
    output.flush()?;
    Ok(())
}

/// Run one `ReadDir` request and write one `Listing` reply.
fn read_dir_request(local: &Local, request: &Request, output: &mut impl Write) -> FsResult<u64> {
    let at = one_source(request)?;
    let listing = local.read_dir(&at)?;
    let entries: Vec<WireEntry> = listing.entries.iter().map(WireEntry::from_entry).collect();
    let count = entries.len() as u64;
    let reply = Reply::Listing {
        at: path_bytes(&listing.at.path),
        entries,
    };
    write_reply(output, &reply)?;
    Ok(count)
}

/// Run one `Stat` request and write one `Entry` reply.
fn stat_request(local: &Local, request: &Request, output: &mut impl Write) -> FsResult<u64> {
    let at = one_source(request)?;
    let entry = local.stat(&at)?;
    write_reply(output, &Reply::Entry(WireEntry::from_entry(&entry)))?;
    Ok(1)
}

/// Run every item of one batch request in this process (N-15).
///
/// The call reuses the per-item operation for each pair. It writes one
/// `Progress` frame for each item and answers the item count.
fn batch_request(local: &Local, request: &Request, output: &mut impl Write) -> FsResult<u64> {
    if !matches!(
        request.op,
        ElevatedOp::Copy | ElevatedOp::Move | ElevatedOp::Trash
    ) {
        return Err(BowerError::parse(
            "the batch request holds an unsupported operation",
        ));
    }
    let total = request.items.len() as u64;
    let mut count = 0u64;
    for (from_bytes, to_bytes) in &request.items {
        let mut one = request.clone();
        one.items = Vec::new();
        one.sources = vec![from_bytes.clone()];
        one.target = to_bytes.clone();
        one.backup = None;
        match request.op {
            ElevatedOp::Copy => {
                copy_request(local, &one, output)?;
            }
            ElevatedOp::Move => {
                move_request(local, &one)?;
            }
            ElevatedOp::Trash => {
                trash_request(&one)?;
            }
            _ => unreachable!("the batch operation is fixed"),
        }
        count += 1;
        write_reply(
            output,
            &Reply::Progress {
                done: count,
                total: Some(total),
            },
        )?;
    }
    Ok(count)
}

/// Run one `Copy` request and stream `Progress` frames (R-106).
fn copy_request(local: &Local, request: &Request, output: &mut impl Write) -> FsResult<u64> {
    let from = one_source(request)?;
    let to = target_path(request)?;
    let created = prepare_target(request, &to)?;
    let count = copy_with_progress(output, local, &from, &to)?;
    chown_if_created(local, &to, request.owner, created)?;
    Ok(count)
}

/// Move an existing target to the backup path when the request names one
/// (D-125).
///
/// The answer is true when the target is absent, so the next call creates it.
fn prepare_target(request: &Request, target: &Location) -> FsResult<bool> {
    let present = std::fs::symlink_metadata(&target.path).is_ok();
    if let Some(bytes) = &request.backup
        && present
    {
        let backup = absolute_path(bytes)?;
        move_local_exdev(target, &backup)?;
        return Ok(true);
    }
    Ok(!present)
}

/// Move one local entry and copy it when the move crosses a file system (R-5).
fn move_local_exdev(from: &Location, to: &Location) -> FsResult<()> {
    let local = Local::new();
    move_local_with(from, to, |from, to| local.rename(from, to))
}

/// Run one local move and use the copy fallback on a cross-device error.
fn move_local_with(
    from: &Location,
    to: &Location,
    rename: impl FnOnce(&Location, &Location) -> FsResult<()>,
) -> FsResult<()> {
    let local = Local::new();
    match rename(from, to) {
        Ok(()) => Ok(()),
        Err(error) if error.kind == ErrorKind::CrossDevice => {
            local.copy(from, to, Progress::none(), &CancelToken::new())?;
            local.remove(from)
        }
        Err(error) => Err(error),
    }
}

/// Give one created entry the owner of the request (D-128).
fn chown_if_created(
    local: &Local,
    at: &Location,
    owner: Option<(u32, u32)>,
    created: bool,
) -> FsResult<()> {
    if !created {
        return Ok(());
    }
    let Some((uid, gid)) = owner else {
        return Ok(());
    };
    local.set_owner(at, uid, gid)
}

/// Copy one file and write each `Progress` frame before the copy ends.
///
/// The copy runs on a scoped thread, so the progress closure needs no borrow
/// of the output stream.
fn copy_with_progress(
    output: &mut impl Write,
    local: &Local,
    from: &Location,
    to: &Location,
) -> FsResult<u64> {
    let (sender, receiver) = mpsc::channel::<Reply>();
    std::thread::scope(|scope| {
        let copy = spawn_copy(scope, local, from, to, sender);
        let (write_error, copied) = drain_replies(receiver, output);
        join_copy(copy, write_error, copied)
    })
}

/// Start the copy worker on a scoped thread and send its progress frames.
fn spawn_copy<'scope, 'env>(
    scope: &'scope std::thread::Scope<'scope, 'env>,
    local: &Local,
    from: &Location,
    to: &Location,
    sender: mpsc::Sender<Reply>,
) -> std::thread::ScopedJoinHandle<'scope, FsResult<()>> {
    let local = local.clone();
    let from = from.clone();
    let to = to.clone();
    scope.spawn(move || {
        let progress = Progress::new(move |message| {
            if let ProgressMsg::Bytes(done) = message {
                let _ = sender.send(Reply::Progress { done, total: None });
            }
        });
        local.copy(&from, &to, progress, &CancelToken::new())
    })
}

/// Write every reply frame and keep the first write error and the last progress
/// count.
fn drain_replies(
    receiver: mpsc::Receiver<Reply>,
    output: &mut impl Write,
) -> (Option<BowerError>, u64) {
    let mut write_error = None;
    let mut copied = 0u64;
    for reply in receiver {
        if let Reply::Progress { done, .. } = &reply {
            copied = *done;
        }
        if let Err(error) = write_reply(&mut *output, &reply)
            && write_error.is_none()
        {
            write_error = Some(error);
        }
    }
    (write_error, copied)
}

/// Join the copy worker and keep the first write error.
fn join_copy(
    copy: std::thread::ScopedJoinHandle<'_, FsResult<()>>,
    write_error: Option<BowerError>,
    copied: u64,
) -> FsResult<u64> {
    let result = copy
        .join()
        .unwrap_or_else(|_| Err(BowerError::io("the copy worker stopped")));
    match write_error {
        Some(error) => Err(error),
        None => result.map(|()| copied),
    }
}

/// Run one `Move` request and send no progress frame.
fn move_request(local: &Local, request: &Request) -> FsResult<u64> {
    let from = one_source(request)?;
    let to = target_path(request)?;
    let _created = prepare_target(request, &to)?;
    local.rename(&from, &to)?;
    Ok(1)
}

/// Run one `Trash` request into the request trash folder (D-127).
fn trash_request(request: &Request) -> FsResult<u64> {
    let root = trash_root(request)?;
    let mut count = 0u64;
    for bytes in &request.sources {
        let at = absolute_path(bytes)?;
        trash_one(&root, &at, request.owner)?;
        count += 1;
    }
    Ok(count)
}

/// Move one entry into the user trash folder and write its record (D-127).
fn trash_one(root: &Path, at: &Location, owner: Option<(u32, u32)>) -> FsResult<()> {
    let files = root.join("files");
    let info = root.join("info");
    ensure_trash_dir(&files, owner)?;
    ensure_trash_dir(&info, owner)?;
    let name = at.file_name().map(OsStr::to_os_string).ok_or_else(|| {
        BowerError::at(
            ErrorKind::Denied,
            "the root path cannot enter the trash",
            at.clone(),
        )
    })?;
    let name = free_trash_name(&files, name);
    let dest = files.join(&name);
    let dest_at = Location::new_local(&dest);
    move_local_exdev(at, &dest_at)?;
    let record_path = info.join(record_name(&name));
    let record = format!(
        "[Trash Info]\nPath={}\nDeletionDate={}\n",
        percent_encode(at.path.as_os_str().as_bytes()),
        deletion_stamp()
    );
    if let Err(error) = std::fs::write(&record_path, record) {
        let _ = std::fs::remove_file(&record_path);
        let _ = move_local_exdev(&dest_at, at);
        return Err(io_error_at(&Location::new_local(&record_path), error));
    }
    chown_new_path(&dest, owner)?;
    chown_new_path(&record_path, owner)
}

/// Make one trash folder and give a new folder the owner of the request.
fn ensure_trash_dir(path: &Path, owner: Option<(u32, u32)>) -> FsResult<()> {
    let existed = std::fs::symlink_metadata(path).is_ok();
    std::fs::create_dir_all(path)
        .map_err(|error| io_error_at(&Location::new_local(path), error))?;
    if existed {
        return Ok(());
    }
    chown_new_path(path, owner)
}

/// Give one path the owner of the request when the request names one.
fn chown_new_path(path: &Path, owner: Option<(u32, u32)>) -> FsResult<()> {
    let Some((uid, gid)) = owner else {
        return Ok(());
    };
    Local::new().set_owner(&Location::new_local(path), uid, gid)
}

/// Choose one trash name that does not clash (D-127).
fn free_trash_name(files: &Path, name: OsString) -> OsString {
    if std::fs::symlink_metadata(files.join(&name)).is_err() {
        return name;
    }
    let mut number = 2u64;
    loop {
        let mut candidate = name.clone();
        candidate.push(format!(".{number}"));
        if std::fs::symlink_metadata(files.join(&candidate)).is_err() {
            return candidate;
        }
        number += 1;
    }
}

/// The record file name of one trash item name.
fn record_name(name: &OsStr) -> OsString {
    let mut file = OsString::from(name);
    file.push(".trashinfo");
    file
}

/// Percent-encode one path for a `.trashinfo` record (D-127).
fn percent_encode(bytes: &[u8]) -> String {
    let mut out = String::new();
    for &byte in bytes {
        let plain =
            byte.is_ascii_alphanumeric() || matches!(byte, b'/' | b'-' | b'.' | b'_' | b'~');
        if plain {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// The current UTC time as a trash record stamp (D-127).
fn deletion_stamp() -> String {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or(0);
    let days = seconds.div_euclid(86_400);
    let day_seconds = seconds.rem_euclid(86_400);
    let (year, month, day) = civil_date(days);
    let hour = day_seconds / 3_600;
    let minute = (day_seconds % 3_600) / 60;
    let second = day_seconds % 60;
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}")
}

/// Convert one count of days since 1970-01-01 into a civil date.
fn civil_date(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = (if mp < 10 { mp + 3 } else { mp - 9 }) as u32;
    let year = if month <= 2 { year + 1 } else { year };
    (year, month, day)
}

/// Run one `Delete` request.
fn delete_request(local: &Local, request: &Request) -> FsResult<u64> {
    let paths = sources(request)?;
    for at in &paths {
        local.remove(at)?;
    }
    Ok(paths.len() as u64)
}

/// Run one `CreateDir` request.
fn create_dir_request(local: &Local, request: &Request) -> FsResult<u64> {
    let paths = sources(request)?;
    for at in &paths {
        local.create_dir(at)?;
        chown_if_created(local, at, request.owner, true)?;
    }
    Ok(paths.len() as u64)
}

/// Run one `CreateFile` request.
fn create_file_request(local: &Local, request: &Request) -> FsResult<u64> {
    let paths = sources(request)?;
    for at in &paths {
        local.create_file(at)?;
        chown_if_created(local, at, request.owner, true)?;
    }
    Ok(paths.len() as u64)
}

/// Run one `Write` request.
fn write_request(local: &Local, request: &Request) -> FsResult<u64> {
    let at = one_source(request)?;
    let data = request
        .data
        .as_deref()
        .ok_or_else(|| BowerError::parse("the write request holds no data"))?;
    let created = prepare_target(request, &at)?;
    local.write(&at, data)?;
    chown_if_created(local, &at, request.owner, created)?;
    Ok(data.len() as u64)
}

/// Run one `Symlink` request.
fn symlink_request(local: &Local, request: &Request) -> FsResult<u64> {
    let target = one_source(request)?;
    let at = target_path(request)?;
    local.symlink(&target, &at)?;
    chown_if_created(local, &at, request.owner, true)?;
    Ok(1)
}

/// Run one `HardLink` request.
fn hard_link_request(local: &Local, request: &Request) -> FsResult<u64> {
    let from = one_source(request)?;
    let to = target_path(request)?;
    local.hard_link(&from, &to)?;
    chown_if_created(local, &to, request.owner, true)?;
    Ok(1)
}

/// Run one `SetPerms` request.
fn set_perms_request(local: &Local, request: &Request) -> FsResult<u64> {
    let mode = request
        .mode
        .ok_or_else(|| BowerError::parse("the mode request holds no mode"))?;
    let paths = sources(request)?;
    for at in &paths {
        local.set_perms(at, mode)?;
    }
    Ok(paths.len() as u64)
}

/// Run one `SetOwner` request.
fn set_owner_request(local: &Local, request: &Request) -> FsResult<u64> {
    let (uid, gid) = request
        .owner
        .ok_or_else(|| BowerError::parse("the owner request holds no owner"))?;
    let paths = sources(request)?;
    for at in &paths {
        local.set_owner(at, uid, gid)?;
    }
    Ok(paths.len() as u64)
}

/// Run one `SetTimes` request.
fn set_times_request(local: &Local, request: &Request) -> FsResult<u64> {
    let atime = match request.atime {
        Some((seconds, nanos)) => Some(wire_to_time((seconds, nanos))?),
        None => None,
    };
    let mtime = match request.mtime {
        Some((seconds, nanos)) => Some(wire_to_time((seconds, nanos))?),
        None => None,
    };
    let paths = sources(request)?;
    for at in &paths {
        local.set_times(at, atime, mtime)?;
    }
    Ok(paths.len() as u64)
}

/// Run one `RestoreTrash` request.
fn restore_trash_request(request: &Request) -> FsResult<u64> {
    let root = trash_root(request)?;
    let marks = sources(request)?;
    let count = restore_at(&root, &marks)?;
    Ok(count as u64)
}

/// Run one `EmptyTrash` request.
fn empty_trash_request(request: &Request) -> FsResult<u64> {
    let root = trash_root(request)?;
    let count = empty_at(&root)?;
    Ok(count as u64)
}

/// Run one `Extract` request.
fn extract_request(request: &Request) -> FsResult<u64> {
    let archive = one_source(request)?;
    let target = target_path(request)?;
    let before = if request.owner.is_some() {
        collect_tree(&target.path)
    } else {
        BTreeSet::new()
    };
    let count = bower_fs::extract(&archive, &target)?;
    if request.owner.is_some() {
        let after = collect_tree(&target.path);
        for path in after {
            if !before.contains(&path) {
                chown_new_path(&path, request.owner)?;
            }
        }
    }
    Ok(count as u64)
}

/// Collect one directory and every path below it.
fn collect_tree(root: &Path) -> BTreeSet<PathBuf> {
    let mut paths = BTreeSet::new();
    if std::fs::symlink_metadata(root).is_err() {
        return paths;
    }
    paths.insert(root.to_path_buf());
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(rows) = std::fs::read_dir(&dir) else {
            continue;
        };
        for row in rows.flatten() {
            let path = row.path();
            paths.insert(path.clone());
            if row.file_type().is_ok_and(|kind| kind.is_dir()) {
                stack.push(path);
            }
        }
    }
    paths
}

/// Run one `Compress` request.
fn compress_request(local: &Local, request: &Request) -> FsResult<u64> {
    let archive = target_path(request)?;
    let paths = sources(request)?;
    let created = std::fs::symlink_metadata(&archive.path).is_err();
    let count = bower_fs::compress(&archive, &paths)?;
    chown_if_created(local, &archive, request.owner, created)?;
    Ok(count as u64)
}

/// Map one file system failure to the helper error class.
fn io_error_at(at: &Location, error: std::io::Error) -> BowerError {
    let kind = match error.kind() {
        std::io::ErrorKind::NotFound => ErrorKind::NotFound,
        std::io::ErrorKind::PermissionDenied => ErrorKind::Denied,
        std::io::ErrorKind::CrossesDevices => ErrorKind::CrossDevice,
        _ if error.raw_os_error() == Some(18) => ErrorKind::CrossDevice,
        _ => ErrorKind::Io,
    };
    BowerError::at(kind, error.to_string(), at.clone())
}

/// The modification time of this binary as `YYYY-MM-DD HH:MM` in UTC.
fn build_stamp() -> String {
    let stamp = std::env::current_exe()
        .ok()
        .and_then(|path| std::fs::metadata(path).ok())
        .and_then(|meta| meta.modified().ok());
    bower_shared::format::stamp_label(stamp)
}

#[cfg(test)]
mod headless_display_tests {
    use super::*;

    #[test]
    fn wayland_display_accepts_a_nonempty_name() {
        assert!(wayland_display_ok(Some(OsStr::new("wayland-0"))));
    }

    #[test]
    fn wayland_display_rejects_missing_and_empty_values() {
        assert!(!wayland_display_ok(None));
        assert!(!wayland_display_ok(Some(OsStr::new(""))));
    }
}

#[cfg(test)]
mod elevated_tests {
    use std::io::Cursor;
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::MetadataExt;

    use super::*;

    /// Frame one request for the helper input.
    fn request_bytes(request: &Request) -> Vec<u8> {
        frame(&encode(request).expect("the request encodes"))
    }

    /// Decode every reply frame and prove that no byte stays outside a frame.
    fn replies_of(bytes: &[u8]) -> Vec<Reply> {
        let mut reader = Cursor::new(bytes);
        let mut replies = Vec::new();
        while let Some(body) = read_frame(&mut reader).expect("a well formed reply frame") {
            replies.push(decode(&body).expect("the reply decodes"));
        }
        assert_eq!(
            reader.position() as usize,
            bytes.len(),
            "no byte stays outside a frame"
        );
        replies
    }

    #[test]
    fn an_elevated_read_directory_request_gives_a_listing_and_zero_exit() {
        let dir = tempfile::tempdir().expect("the test directory");
        std::fs::write(dir.path().join("a.txt"), b"x").expect("the test file");
        let mut request = Request::new(ElevatedOp::ReadDir);
        request.sources = vec![dir.path().as_os_str().as_bytes().to_vec()];
        let mut input = Cursor::new(request_bytes(&request));
        let mut output = Vec::new();
        let code = run_elevated(&mut input, &mut output);
        assert_eq!(code, 0);
        let replies = replies_of(&output);
        let expected = dir.path().as_os_str().as_bytes().to_vec();
        match replies.first() {
            Some(Reply::Listing { at, entries }) => {
                assert_eq!(at, &expected);
                assert!(entries.iter().any(|entry| entry.name == b"a.txt"));
            }
            other => panic!("the first reply must be a listing: {other:?}"),
        }
        assert_eq!(replies.last(), Some(&Reply::Done { count: 1 }));
    }

    #[test]
    fn an_elevated_refused_operation_gives_a_failed_frame_and_one_exit() {
        let mut request = Request::new(ElevatedOp::ReadDir);
        request.sources = vec![b"relative/path".to_vec()];
        let mut input = Cursor::new(request_bytes(&request));
        let mut output = Vec::new();
        let code = run_elevated(&mut input, &mut output);
        assert_eq!(code, 1);
        let replies = replies_of(&output);
        match replies.first() {
            Some(Reply::Failed { kind, .. }) => {
                assert_eq!(*kind, error_kind_to_u8(ErrorKind::Denied));
            }
            other => panic!("the first reply must be a failure: {other:?}"),
        }
    }

    #[test]
    fn an_elevated_unknown_operation_gives_a_failed_frame_and_one_exit() {
        let mut input = Cursor::new(frame(&[19u8]));
        let mut output = Vec::new();
        let code = run_elevated(&mut input, &mut output);
        assert_eq!(code, 1);
        let replies = replies_of(&output);
        assert!(matches!(replies.as_slice(), [Reply::Failed { .. }]));
    }

    #[test]
    fn a_malformed_elevated_frame_gives_exit_one_and_no_panic() {
        let longer = frame(b"xy");
        let short = &longer[..longer.len() - 1];
        let mut input = Cursor::new(short.to_vec());
        let mut output = Vec::new();
        let code = run_elevated(&mut input, &mut output);
        assert_eq!(code, 1);
        let replies = replies_of(&output);
        assert!(matches!(replies.as_slice(), [Reply::Failed { .. }]));
        let mut empty = Cursor::new(Vec::new());
        let mut empty_output = Vec::new();
        assert_eq!(run_elevated(&mut empty, &mut empty_output), 1);
    }

    #[test]
    fn an_elevated_created_file_takes_the_request_owner() {
        let dir = tempfile::tempdir().expect("the test directory");
        let meta = std::fs::metadata(dir.path()).expect("the directory metadata");
        let target = dir.path().join("new.txt");
        let mut request = Request::new(ElevatedOp::Write);
        request.sources = vec![target.as_os_str().as_bytes().to_vec()];
        request.data = Some(b"hello".to_vec());
        request.owner = Some((meta.uid(), meta.gid()));
        let mut input = Cursor::new(request_bytes(&request));
        let mut output = Vec::new();
        let code = run_elevated(&mut input, &mut output);
        assert_eq!(code, 0);
        assert_eq!(std::fs::read(&target).expect("the new file"), b"hello");
        let created = std::fs::metadata(&target).expect("the new file metadata");
        assert_eq!((created.uid(), created.gid()), (meta.uid(), meta.gid()));
    }

    #[test]
    fn an_elevated_batch_handles_three_items_and_writes_one_done_frame() {
        let dir = tempfile::tempdir().expect("the test directory");
        let mut request = Request::new(ElevatedOp::Copy);
        for index in 0..3 {
            let from = dir.path().join(format!("from-{index}.txt"));
            let to = dir.path().join(format!("to-{index}.txt"));
            std::fs::write(&from, format!("data-{index}")).expect("the source file");
            request.items.push((
                from.as_os_str().as_bytes().to_vec(),
                Some(to.as_os_str().as_bytes().to_vec()),
            ));
        }
        let mut input = Cursor::new(request_bytes(&request));
        let mut output = Vec::new();
        let code = run_elevated(&mut input, &mut output);
        assert_eq!(code, 0);
        let replies = replies_of(&output);
        let done_frames = replies
            .iter()
            .filter(|reply| matches!(reply, Reply::Done { .. }))
            .count();
        assert_eq!(done_frames, 1, "the batch writes one done frame");
        assert_eq!(replies.last(), Some(&Reply::Done { count: 3 }));
        assert!(
            replies
                .iter()
                .any(|reply| matches!(reply, Reply::Progress { .. })),
            "the batch writes progress frames"
        );
        for index in 0..3 {
            let to = dir.path().join(format!("to-{index}.txt"));
            assert_eq!(
                std::fs::read(to).expect("the copied file"),
                format!("data-{index}").into_bytes()
            );
        }
    }

    #[test]
    fn an_elevated_trash_uses_the_request_trash_dir() {
        let dir = tempfile::tempdir().expect("the test directory");
        let root = dir.path().join("Trash");
        let item = dir.path().join("old file.txt");
        std::fs::write(&item, b"data").expect("the test file");
        let mut request = Request::new(ElevatedOp::Trash);
        request.sources = vec![item.as_os_str().as_bytes().to_vec()];
        request.trash_dir = Some(root.as_os_str().as_bytes().to_vec());
        let mut input = Cursor::new(request_bytes(&request));
        let mut output = Vec::new();
        let code = run_elevated(&mut input, &mut output);
        assert_eq!(code, 0);
        assert!(!item.exists(), "the item leaves its path");
        let trashed = root.join("files").join("old file.txt");
        assert_eq!(std::fs::read(trashed).expect("the trashed file"), b"data");
        let record = std::fs::read_to_string(root.join("info").join("old file.txt.trashinfo"))
            .expect("the trash record");
        assert!(record.contains("[Trash Info]"));
        assert!(record.contains("old%20file.txt"));
    }

    #[test]
    fn an_io_error_maps_a_cross_device_failure() {
        let at = Location::new_local("/tmp/item");
        let from_kind = std::io::Error::from(std::io::ErrorKind::CrossesDevices);
        assert_eq!(io_error_at(&at, from_kind).kind, ErrorKind::CrossDevice);
        let raw = std::io::Error::from_raw_os_error(18);
        assert_eq!(io_error_at(&at, raw).kind, ErrorKind::CrossDevice);
    }

    #[test]
    fn move_local_exdev_moves_an_entry_on_one_file_system() {
        let dir = tempfile::tempdir().expect("the test directory");
        let from = Location::new_local(dir.path().join("from.txt"));
        let to = Location::new_local(dir.path().join("to.txt"));
        std::fs::write(&from.path, b"data").expect("the test file");
        move_local_exdev(&from, &to).expect("the move");
        assert!(!from.path.exists(), "the source leaves its path");
        assert_eq!(std::fs::read(&to.path).expect("the moved file"), b"data");
    }

    #[test]
    fn move_local_exdev_copies_and_removes_after_a_cross_device_move() {
        let dir = tempfile::tempdir().expect("the test directory");
        let from = Location::new_local(dir.path().join("from.txt"));
        let to = Location::new_local(dir.path().join("to.txt"));
        std::fs::write(&from.path, b"data").expect("the test file");
        move_local_with(&from, &to, |from, _| {
            Err(BowerError::at(
                ErrorKind::CrossDevice,
                "the move crosses two file systems",
                from.clone(),
            ))
        })
        .expect("the copy fallback");
        assert!(!from.path.exists(), "the source leaves its path");
        assert_eq!(std::fs::read(&to.path).expect("the copy"), b"data");
    }

    #[test]
    fn an_elevated_trash_returns_the_entry_when_the_record_write_fails() {
        let dir = tempfile::tempdir().expect("the test directory");
        let root = dir.path().join("Trash");
        let item = dir.path().join("old.txt");
        std::fs::write(&item, b"data").expect("the test file");
        std::fs::create_dir_all(root.join("info").join("old.txt.trashinfo"))
            .expect("the blocking directory");
        let result = trash_one(&root, &Location::new_local(&item), None);
        assert!(result.is_err(), "the failed record write gives an error");
        assert_eq!(std::fs::read(&item).expect("the returned file"), b"data");
        assert!(!root.join("files").join("old.txt").exists());
    }
}

#[cfg(test)]
mod persistence_tests {
    use std::fs;

    use bower_core::{Place, PlaceKind};
    use bower_shared::{Entry, IconId};

    use super::*;

    /// One listing over `at` with the named file rows.
    fn listing_at(at: &str, names: &[&str]) -> Listing {
        Listing {
            at: Location::new_local(at),
            entries: Arc::from(
                names
                    .iter()
                    .map(|name| Entry::file(*name))
                    .collect::<Vec<Entry>>(),
            ),
            generation: 0,
            readable: true,
            truncated: false,
        }
    }

    /// The boot paths of one test over one root, home, and data home.
    fn boot_paths(root: &Path, home: &Path, data_home: &Path) -> BootPaths {
        BootPaths {
            home: Location::new_local(home),
            data_home: data_home.to_path_buf(),
            session_path: root.join("session.toml"),
            favorites_path: root.join("favorites.toml"),
            servers_path: root.join("servers.toml"),
            frecency_path: root.join("frecency.toml"),
            sidebar_path: root.join("sidebar.toml"),
            config_path: root.join("config.toml"),
        }
    }

    /// One state with two tabs. The first tab holds a split with the focus on
    /// the second pane.
    fn split_two_tab_state() -> AppState {
        let mut first = Tab::new(
            TabId(1),
            Pane::new(
                PaneId(1),
                Listing::empty(Location::new_local("/old/one"), 0),
            ),
        );
        let second = first
            .split(bower_core::Axis::Horizontal, 0.5)
            .expect("one split");
        first.focus = second;
        let mut state = AppState::new(first);
        let other = Tab::new(
            TabId(2),
            Pane::new(
                PaneId(3),
                Listing::empty(Location::new_local("/old/two"), 0),
            ),
        );
        state.tabs.push(other);
        state.focus = FocusId::Pane(second);
        state
    }

    #[test]
    fn a_cli_directory_replaces_the_first_tab_and_keeps_the_other_tabs() {
        let mut state = split_two_tab_state();
        let listing = listing_at("/new/dir", &["a.txt", "b.txt"]);
        replace_first_tab(&mut state, listing, None);
        assert_eq!(state.tabs.len(), 2);
        assert_eq!(state.tabs[0].id, TabId(1));
        assert_eq!(state.tabs[0].len(), 1);
        assert_eq!(state.tabs[0].root, bower_core::Node::Leaf(PaneId(1)));
        let first = state.tabs[0].focused().expect("the first pane");
        assert_eq!(first.at, Location::new_local("/new/dir"));
        assert_eq!(first.listing.len(), 2);
        assert_eq!(first.cursor, 0);
        assert_eq!(state.focus, FocusId::Pane(PaneId(1)));
        let second = state.tabs[1].focused().expect("the second pane");
        assert_eq!(second.at, Location::new_local("/old/two"));
    }

    #[test]
    fn a_cli_path_activates_the_first_tab() {
        let mut state = split_two_tab_state();
        state.active = 1;
        let listing = listing_at("/new/dir", &["a.txt"]);
        replace_first_tab(&mut state, listing, None);
        assert_eq!(state.active, 0);
        assert_eq!(state.focus, FocusId::Pane(PaneId(1)));
    }

    #[test]
    fn a_cli_file_puts_the_cursor_on_that_file() {
        let mut state = split_two_tab_state();
        let listing = listing_at("/new/dir", &["alpha.txt", "beta.txt", "gamma.txt"]);
        replace_first_tab(&mut state, listing, Some("beta.txt"));
        let first = state.tabs[0].focused().expect("the first pane");
        assert_eq!(first.cursor, 1);
        assert_eq!(
            first.current().map(|entry| entry.name_lossy().into_owned()),
            Some("beta.txt".to_string())
        );
        assert_eq!(first.at, Location::new_local("/new/dir"));
    }

    #[test]
    fn a_missing_cli_file_name_keeps_the_cursor_at_zero() {
        let mut state = split_two_tab_state();
        let listing = listing_at("/new/dir", &["alpha.txt", "beta.txt"]);
        replace_first_tab(&mut state, listing, Some("absent.txt"));
        let first = state.tabs[0].focused().expect("the first pane");
        assert_eq!(first.cursor, 0);
    }

    #[test]
    fn restore_off_skips_the_session_load() {
        let dir = tempfile::tempdir().expect("a temp directory");
        let path = dir.path().join("session.toml");
        let at = Location::new_local(dir.path());
        let state = AppState::new(Tab::new(
            TabId(1),
            Pane::new(PaneId(1), Listing::empty(at, 0)),
        ));
        session::save(&state, &path, &Location::new_local(dir.path())).expect("the session write");
        assert!(load_session(true, &path).is_some());
        assert!(load_session(false, &path).is_none());
    }

    #[test]
    fn a_missing_or_bad_session_gives_no_restore() {
        let dir = tempfile::tempdir().expect("a temp directory");
        assert!(load_session(true, &dir.path().join("absent.toml")).is_none());
        let bad = dir.path().join("session.toml");
        fs::write(&bad, "[[tabs]]\nactive = \"yes\"\n").expect("the bad session");
        assert!(load_session(true, &bad).is_none());
    }

    #[test]
    fn probe_bad_session_report() {
        let Ok(path) = std::env::var("BOWER_SESSION_PROBE") else {
            return;
        };
        let _ = load_session(true, Path::new(&path));
    }

    #[test]
    fn a_bad_session_reports_one_line() {
        let dir = tempfile::tempdir().expect("a temp directory");
        let path = dir.path().join("session.toml");
        fs::write(&path, "[[tabs]]\nactive = \"yes\"\n").expect("the bad session");
        let output = std::process::Command::new(current_exe())
            .args([
                "--exact",
                "persistence_tests::probe_bad_session_report",
                "--nocapture",
            ])
            .env("BOWER_SESSION_PROBE", &path)
            .output()
            .expect("the probe process");
        assert!(output.status.success(), "the probe test must pass");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(stderr.lines().count(), 1, "{stderr:?}");
        assert!(stderr.contains("session.toml"), "{stderr:?}");
    }

    #[test]
    fn favorite_places_are_appended_after_the_fixed_and_mount_rows() {
        let home = Path::new("/home/ada");
        let mut places = vec![
            Place {
                name: "Home".to_string(),
                icon: IconId::new("home"),
                at: Location::new_local(home),
                kind: PlaceKind::Fixed,
            },
            Place {
                name: "disk".to_string(),
                icon: IconId::new("mount"),
                at: Location::new_local("/mnt"),
                kind: PlaceKind::Fixed,
            },
        ];
        let rows = vec![
            ("Home".to_string(), "~".to_string()),
            ("Work".to_string(), "~/work".to_string()),
            ("Again".to_string(), "~".to_string()),
        ];
        append_favorite_places(&mut places, &rows, home);
        let names: Vec<&str> = places.iter().map(|place| place.name.as_str()).collect();
        assert_eq!(names, vec!["Home", "disk", "Home", "Work"]);
        assert_eq!(places[2].kind, PlaceKind::Favorite);
        assert_eq!(places[2].at, Location::new_local(home));
        assert_eq!(places[3].at, Location::new_local(home.join("work")));
    }

    #[test]
    fn boot_favorites_set_the_folder_and_file_rows_in_order() {
        let home = Path::new("/home/ada");
        let mut sidebar = bower_core::SidebarState {
            places: vec![Place {
                name: "Home".to_string(),
                icon: IconId::new("home"),
                at: Location::new_local(home),
                kind: PlaceKind::Fixed,
            }],
            ..bower_core::SidebarState::default()
        };
        let rows = favorites::FavoriteRows {
            folders: vec![("Work".to_string(), "~/work".to_string())],
            files: vec![
                ("notes.txt".to_string(), "~/notes.txt".to_string()),
                ("todo.md".to_string(), "~/todo.md".to_string()),
            ],
        };
        set_boot_favorites(&mut sidebar, &rows, home);
        let names: Vec<&str> = sidebar
            .places
            .iter()
            .map(|place| place.name.as_str())
            .collect();
        assert_eq!(names, vec!["Home", "Work", "notes.txt", "todo.md"]);
        assert_eq!(sidebar.places[1].kind, PlaceKind::Favorite);
        assert_eq!(sidebar.places[2].kind, PlaceKind::FavoriteFile);
        assert_eq!(sidebar.places[3].kind, PlaceKind::FavoriteFile);
        assert_eq!(
            sidebar.places[2].at,
            Location::new_local(home.join("notes.txt"))
        );
        assert_eq!(
            bower_core::sidebar::favorite_file_rows(&sidebar),
            vec![
                (
                    "notes.txt".to_string(),
                    home.join("notes.txt").to_string_lossy().into_owned(),
                ),
                (
                    "todo.md".to_string(),
                    home.join("todo.md").to_string_lossy().into_owned(),
                ),
            ]
        );
    }

    #[test]
    fn restored_panes_read_their_listings_and_clamp_the_cursor() {
        let dir = tempfile::tempdir().expect("a temp directory");
        let at = dir.path();
        fs::write(at.join("a.txt"), b"x").expect("the first file");
        fs::write(at.join("b.txt"), b"x").expect("the second file");
        let session = session::Session {
            tabs: vec![session::SessionTab {
                title: "work".to_string(),
                active: true,
                root: at.to_string_lossy().into_owned(),
                panes: vec![session::SessionPane {
                    path: at.to_string_lossy().into_owned(),
                    cursor: 99,
                }],
                ..session::SessionTab::default()
            }],
        };
        let home = Location::new_local(at);
        let mut state = session::to_state(&session, |path| path.is_dir(), &home);
        let storage: Arc<dyn Storage> = Arc::new(Local::new());
        hydrate_restored(&mut state, &storage);
        let pane = state.tabs[0].focused().expect("the pane");
        assert_eq!(pane.at, home);
        assert_eq!(pane.listing.len(), 2);
        assert_eq!(pane.full.len(), 2);
        assert_eq!(pane.cursor, 1);
    }

    /// The path of the current test binary.
    fn current_exe() -> PathBuf {
        std::env::current_exe().expect("the test binary")
    }

    #[test]
    fn boot_sidebar_loads_videos_music_mounts_order_and_metadata() {
        let dir = tempfile::tempdir().expect("a temp directory");
        let root = dir.path();
        let home = root.join("home");
        let data_home = root.join("data");
        for name in [
            "Desktop",
            "Downloads",
            "Documents",
            "Pictures",
            "Videos",
            "Music",
        ] {
            fs::create_dir_all(home.join(name)).expect("the user folder");
        }
        let work = root.join("work");
        fs::create_dir_all(&work).expect("the favorite folder");
        let trash_files = data_home.join("Trash").join("files");
        fs::create_dir_all(&trash_files).expect("the Trash folder");
        fs::write(trash_files.join("old.txt"), b"x").expect("the trash item");
        let notes = home.join("notes.txt");
        fs::write(&notes, b"x").expect("the favorite file");
        let shortcuts = vec![
            ("Desktop", home.join("Desktop")),
            ("Downloads", home.join("Downloads")),
            ("Documents", home.join("Documents")),
            ("Pictures", home.join("Pictures")),
            ("Videos", home.join("Videos")),
            ("Music", home.join("Music")),
        ];
        let paths = boot_paths(root, &home, &data_home);
        let folders = build_fixed_folders(&paths, &shortcuts);
        let mounts = vec![
            Mount {
                at: Location::new_local("/"),
                name: "root".to_string(),
                free: Some(1),
            },
            Mount {
                at: Location::new_local("/mnt/a"),
                name: "A".to_string(),
                free: Some(1024),
            },
            Mount {
                at: Location::new_local("/mnt/b"),
                name: "B".to_string(),
                free: Some(2048),
            },
        ];
        let order = SidebarPersist {
            places: vec!["downloads".to_string(), "home".to_string()],
            devices: vec!["disk:/mnt/b".to_string(), "disk:/mnt/a".to_string()],
            collapsed: vec!["remote".to_string()],
        };
        let gone = root.join("gone");
        let lost = home.join("lost.txt");
        let favorite_rows = favorites::FavoriteRows {
            folders: vec![
                ("Work".to_string(), work.to_string_lossy().into_owned()),
                ("Gone".to_string(), gone.to_string_lossy().into_owned()),
            ],
            files: vec![
                (
                    "notes.txt".to_string(),
                    notes.to_string_lossy().into_owned(),
                ),
                ("lost.txt".to_string(), lost.to_string_lossy().into_owned()),
            ],
        };
        let server_rows = vec![ServerRow {
            destination: "box".to_string(),
        }];
        let sidebar = build_sidebar(
            &paths,
            &folders,
            &mounts,
            &favorite_rows,
            &server_rows,
            &order,
        );
        let names: Vec<&str> = sidebar
            .places
            .iter()
            .map(|place| place.name.as_str())
            .collect();
        assert_eq!(
            names,
            vec![
                "Downloads",
                "Home",
                "Desktop",
                "Documents",
                "Pictures",
                "Videos",
                "Music",
                "Trash",
                "Work",
                "Gone",
                "B",
                "A",
                "root",
                "box",
                "notes.txt",
                "lost.txt"
            ]
        );
        assert_eq!(sidebar.places[5].icon, IconId::new("videos"));
        assert_eq!(sidebar.places[6].icon, IconId::new("music"));
        assert_eq!(sidebar.places[10].kind, PlaceKind::Device);
        assert_eq!(sidebar.places[11].kind, PlaceKind::Device);
        assert_eq!(sidebar.places[12].kind, PlaceKind::Device);
        assert_eq!(sidebar.places[13].kind, PlaceKind::Server);
        assert_eq!(sidebar.places[14].kind, PlaceKind::FavoriteFile);
        assert_eq!(
            sidebar.device_free.get(&Location::new_local("/mnt/a")),
            Some(&1024)
        );
        assert_eq!(
            sidebar.device_free.get(&Location::new_local("/mnt/b")),
            Some(&2048)
        );
        assert_eq!(sidebar.device_free.get(&Location::new_local("/")), Some(&1));
        assert!(sidebar.missing_places.contains(&Location::new_local(&gone)));
        assert!(sidebar.missing_places.contains(&Location::new_local(&lost)));
        assert!(!sidebar.missing_places.contains(&Location::new_local(&work)));
        assert!(
            !sidebar
                .missing_places
                .contains(&Location::new_local(&notes))
        );
        assert!(sidebar.trash_has_items);
        assert!(
            sidebar
                .collapsed_sections
                .contains(&bower_core::SidebarSection::Remote)
        );
        assert_eq!(sidebar.favorite_files.len(), 2);
    }

    #[test]
    fn boot_sidebar_keeps_the_trash_indicator_off_when_trash_is_empty() {
        let dir = tempfile::tempdir().expect("a temp directory");
        let root = dir.path();
        let home = root.join("home");
        let data_home = root.join("data");
        fs::create_dir_all(&home).expect("the home folder");
        fs::create_dir_all(data_home.join("Trash").join("files")).expect("the Trash folder");
        let paths = boot_paths(root, &home, &data_home);
        let folders = build_fixed_folders(&paths, &[]);
        let sidebar = build_sidebar(
            &paths,
            &folders,
            &[],
            &favorites::FavoriteRows::default(),
            &[],
            &SidebarPersist::default(),
        );
        let names: Vec<&str> = sidebar
            .places
            .iter()
            .map(|place| place.name.as_str())
            .collect();
        assert_eq!(names, vec!["Home", "Trash"]);
        assert!(!sidebar.trash_has_items);
        assert!(sidebar.device_free.is_empty());
        assert!(sidebar.missing_places.is_empty());
    }

    #[test]
    fn session_ssh_boot_places_hold_saved_servers_before_favorites() {
        let dir = tempfile::tempdir().expect("a temp directory");
        let path = dir.path().join("bower").join("servers.toml");
        let rows = vec![
            ServerRow {
                destination: "ada@box".to_string(),
            },
            ServerRow {
                destination: "alias".to_string(),
            },
        ];
        servers::save_servers(&path, &rows).expect("the servers write");
        let loaded = servers::load_servers(&path);
        assert_eq!(loaded, rows);
        let home = Path::new("/home/ada");
        let mut places = vec![Place {
            name: "Home".to_string(),
            icon: IconId::new("home"),
            at: Location::new_local(home),
            kind: PlaceKind::Fixed,
        }];
        append_server_places(&mut places, &loaded);
        let mut sidebar = bower_core::SidebarState {
            places,
            ..bower_core::SidebarState::default()
        };
        let favorite_rows = favorites::FavoriteRows {
            folders: vec![("Work".to_string(), "~/work".to_string())],
            files: vec![("notes.txt".to_string(), "~/notes.txt".to_string())],
        };
        set_boot_favorites(&mut sidebar, &favorite_rows, home);
        let names: Vec<&str> = sidebar
            .places
            .iter()
            .map(|place| place.name.as_str())
            .collect();
        assert_eq!(names, vec!["Home", "ada@box", "alias", "Work", "notes.txt"]);
        assert_eq!(sidebar.places[1].kind, PlaceKind::Server);
        assert_eq!(sidebar.places[2].kind, PlaceKind::Server);
        assert_eq!(
            sidebar.places[1].at.canonical(),
            Some("ssh://ada@box/".to_string())
        );
        assert!(matches!(
            sidebar.places[1].at.scheme,
            bower_shared::Scheme::Ssh { ref destination, session }
                if destination == "ada@box" && session == bower_shared::UNBOUND
        ));
        assert_eq!(sidebar.places[3].kind, PlaceKind::Favorite);
    }

    #[test]
    fn app_persist_theme_mode_writes_the_config_file() {
        let dir = tempfile::tempdir().expect("a temp directory");
        let config_path = dir.path().join("config.toml");
        let disk = persist::DiskPersist {
            session_path: dir.path().join("session.toml"),
            favorites_path: dir.path().join("favorites.toml"),
            servers_path: dir.path().join("servers.toml"),
            frecency_path: dir.path().join("frecency.toml"),
            sidebar_path: dir.path().join("sidebar.toml"),
            config_path: config_path.clone(),
            home: dir.path().to_path_buf(),
        };
        Persist::theme_mode(&AppPersist(disk), ThemeMode::Light).expect("the theme write");
        let config = Config::from_path(&config_path).expect("the config loads");
        assert_eq!(config.general.theme, ThemeMode::Light);
    }
}

#[cfg(test)]
mod boot_config_tests {
    use bower_config::DetailsColumn;

    use super::*;

    const LIGHT_CONFIG: &str = "[general]\ntheme = \"light\"\n";

    fn light_config() -> Config {
        Config::from_text(Path::new("/tmp/config.toml"), LIGHT_CONFIG)
            .expect("the test config parses")
    }

    fn test_settings(storage: &Arc<dyn Storage>, text: &str) -> Settings {
        let config =
            Config::from_text(Path::new("/tmp/config.toml"), text).expect("the test config parses");
        let keymap = Keymap::from_text(Path::new("/tmp/keymap.toml"), defaults::KEYMAP_TEXT)
            .expect("the test keymap parses");
        let registry = full_registry();
        let bindings = build_keymap(&keymap, &registry, &config.general.leader)
            .expect("the test keymap builds");
        Settings {
            theme: Theme::default().with_mode(config.general.theme),
            config,
            keymap,
            registry,
            bindings,
            tasks: TaskEngine::new(1, Arc::clone(storage)),
        }
    }

    fn test_paths(dir: &Path, home: Location) -> BootPaths {
        BootPaths {
            home,
            data_home: dir.join("data"),
            session_path: dir.join("session.toml"),
            favorites_path: dir.join("favorites.toml"),
            servers_path: dir.join("servers.toml"),
            frecency_path: dir.join("frecency.toml"),
            sidebar_path: dir.join("sidebar.toml"),
            config_path: dir.join("config.toml"),
        }
    }

    fn test_boot(paths: BootPaths) -> Boot {
        Boot {
            paths,
            restored: None,
            favorite_rows: favorites::FavoriteRows::default(),
            server_rows: Vec::new(),
            frecency_rows: Vec::new(),
            sidebar_order: SidebarPersist::default(),
            mounts: Vec::new(),
            cli_path: false,
            cli_cursor: None,
            extra_tabs: Vec::new(),
        }
    }

    fn boot_state_for_config(text: &str) -> AppState {
        let dir = tempfile::tempdir().expect("the test directory");
        let storage: Arc<dyn Storage> = Arc::new(Local::new());
        let home = Location::new_local(dir.path());
        let listing = storage.read_dir(&home).expect("the home listing");
        let settings = test_settings(&storage, text);
        let boot = test_boot(test_paths(dir.path(), home));
        let request = BuildRequest {
            listing,
            settings,
            boot,
            events: None,
        };
        let (state, _handles) = build_state(&storage, request);
        state
    }

    #[test]
    fn boot_wires_auto_hide_and_details_columns_defaults() {
        let text = "[general]\nauto_hide_single_tab = true\ndetails_columns = [\"permissions\"]\n";
        let state = boot_state_for_config(text);
        assert!(state.auto_hide_single_tab);
        assert!(state.config.auto_hide_single_tab);
        let pane = state
            .active_tab()
            .and_then(Tab::focused)
            .expect("the focused pane");
        assert_eq!(pane.details_columns, vec![DetailsColumn::Permissions]);
    }

    #[test]
    fn load_theme_sets_the_mode_from_the_config() {
        let dir = tempfile::tempdir().expect("the test directory");
        let theme = load_theme(dir.path(), &light_config());
        assert_eq!(theme.mode, ThemeMode::Light);
    }

    #[test]
    fn the_fallback_theme_keeps_the_config_mode() {
        let dir = tempfile::tempdir().expect("the test directory");
        std::fs::write(dir.path().join(defaults::THEME_FILE), "[surface.window]\n")
            .expect("the bad theme file");
        let theme = load_theme(dir.path(), &light_config());
        assert_eq!(theme.mode, ThemeMode::Light);
    }

    #[test]
    fn boot_sets_the_initial_theme_mode_from_the_config() {
        let state = boot_state_for_config(LIGHT_CONFIG);
        assert_eq!(state.theme_mode, ThemeMode::Light);
    }
}
