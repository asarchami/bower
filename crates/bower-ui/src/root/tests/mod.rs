//! Shared test support for the root view submodules.

use std::collections::{HashMap, VecDeque};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use bower_config::{LineMode, Theme};
use bower_core::{
    AppState, Axis, NoticeKind, Notifier, Pane, ProcessSpec, SpawnMode, Tab, TaskEngine, TaskState,
};
use bower_fs::undo::{
    Journal, JournalItem, JournalKind, JournalState, NewRecord, OldMeta, SchemeTag, WireLocation,
};
use bower_fs::{BoxReader, DiskSpace, Local, Mount, Progress, Storage, WatchSink, WatcherHandle};
use bower_shared::{
    BowerError, CancelToken, Entry, ErrorKind, IconId, Listing, Location, PaneId, Scheme, TabId,
};

use crate::dispatch::Dispatcher;
use crate::pane::{ClipFlag, RowSource};
use crate::status::StatusView;

use super::model::{
    clip_rows, draw_order, focus_pane, focus_pane_mut, marked_rows, other_leaf, palette_context_of,
    split_plan,
};
use super::preview::lock_value;
use super::*;

mod drag;
mod events;
mod favorite_files;
mod history;
mod keys;
mod lists;
mod menu;
mod nav_ux;
mod overlays;
mod persistence;
mod preview;
mod root_mode;
mod search;
mod ssh_connect;
mod ssh_pointer;
mod tasks;

/// One persistence hook that writes nothing.
struct NoopPersist;

impl Persist for NoopPersist {
    fn session(&self, _state: &AppState) {}

    fn favorites(&self, _folders: &[(String, String)], _files: &[(String, String)]) {}

    fn servers(&self, _rows: &[bower_config::ServerRow]) {}

    fn frecency(&self, _rows: &[bower_core::frecency::FrecencyRow]) {}

    fn sidebar(&self, _data: &bower_config::SidebarPersist) {}
}

/// One clipboard stub with fixed paste text and no child process.
pub(super) struct StubClipboard {
    pub(super) text: Option<String>,
}

impl bower_core::Clipboard for StubClipboard {
    fn copy(&self, _text: &str) -> bower_shared::Result<Option<()>> {
        Ok(Some(()))
    }

    fn paste(&self) -> bower_shared::Result<Option<String>> {
        Ok(self.text.clone())
    }
}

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

/// The handles of one test window: the shipped keymap, one worker, and the
/// local storage.
fn handles() -> WindowHandles {
    let keymap = bower_config::Keymap::from_text(
        std::path::Path::new("keymap.toml"),
        bower_config::defaults::KEYMAP_TEXT,
    )
    .unwrap_or_default();
    let registry = bower_core::full_registry();
    let bindings = bower_core::build_keymap(&keymap, &registry, "\\").unwrap_or_default();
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
        favorite_prompt_dir: false,
        favorite_prompt_file: false,
        hint_delay: 300,
        persist: Arc::new(NoopPersist),
        session_restore: true,
        search_engine: bower_fs::Engine::Auto,
        search_max_depth: 8,
        search_prewarm: true,
        search_prewarm_root: false,
        events: None,
        sidebar_share: 0.18,
        fixed_folders: bower_core::FixedFolders::default(),
        async_local_reads: false,
        frecency_rows: Vec::new(),
        home: std::env::var_os("HOME")
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("/")),
        sidebar_order: bower_config::SidebarPersist::default(),
    }
}

fn root() -> Root {
    Root::new(state(), Theme::default(), handles())
}

#[test]
fn the_root_holds_the_search_config() {
    let mut window_handles = handles();
    window_handles.search_engine = bower_fs::Engine::Rg;
    window_handles.search_max_depth = 12;
    window_handles.search_prewarm = false;
    window_handles.search_prewarm_root = true;
    let root = Root::new(state(), Theme::default(), window_handles);
    assert_eq!(root.search_engine, bower_fs::Engine::Rg);
    assert_eq!(root.search_max_depth, 12);
    assert!(!root.search_prewarm);
    assert!(root.search_prewarm_root);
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

/// One root over `entered_state`, with the cursor on the `sub` directory.
fn entered_root(dir: &tempfile::TempDir) -> Root {
    let mut root = Root::new(entered_state(dir), Theme::default(), handles());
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
    root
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

/// One scripted `read_dir` result for the async read tests (R-8).
pub(super) struct ReadStep {
    pub(super) result: std::result::Result<Listing, BowerError>,
    pub(super) entered: Option<mpsc::Sender<()>>,
    pub(super) release: Option<mpsc::Receiver<()>>,
}

/// One backend for the root-mode tests.
///
/// The backend logs each copy, denies one copy name, or gates a read_dir
/// on a worker (R-102, R-104, D-121).
struct TestStorage {
    inner: Local,
    deny_copy: Option<&'static str>,
    mounts: Option<Vec<Mount>>,
    copies: Mutex<Vec<String>>,
    read_listing: Option<Listing>,
    read_entered: Option<Mutex<mpsc::Sender<()>>>,
    read_release: Option<Mutex<mpsc::Receiver<()>>>,
    read_steps: Mutex<VecDeque<ReadStep>>,
    disk_space: Option<DiskSpace>,
    trash_items: Option<Vec<bower_fs::storage::TrashItem>>,
}

impl TestStorage {
    fn new() -> Self {
        Self {
            inner: Local::new(),
            deny_copy: None,
            mounts: None,
            copies: Mutex::new(Vec::new()),
            read_listing: None,
            read_entered: None,
            read_release: None,
            read_steps: Mutex::new(VecDeque::new()),
            disk_space: None,
            trash_items: None,
        }
    }

    fn with_disk_space(mut self, space: DiskSpace) -> Self {
        self.disk_space = Some(space);
        self
    }

    fn push_read(&self, step: ReadStep) {
        lock_value(&self.read_steps).push_back(step);
    }

    fn with_read_listing(mut self, listing: Listing) -> Self {
        self.read_listing = Some(listing);
        self
    }

    fn with_trash_items(mut self, items: Vec<bower_fs::storage::TrashItem>) -> Self {
        self.trash_items = Some(items);
        self
    }

    fn with_mounts(mounts: Vec<Mount>) -> Self {
        let mut storage = Self::new();
        storage.mounts = Some(mounts);
        storage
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
        let step = lock_value(&self.read_steps).pop_front();
        if let Some(step) = step {
            if let Some(entered) = step.entered {
                let _ = entered.send(());
            }
            if let Some(release) = step.release {
                let _ = release.recv_timeout(Duration::from_secs(2));
            }
            return step.result;
        }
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
        cancel: &CancelToken,
    ) -> bower_shared::Result<()> {
        let name = from
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        if self.deny_copy == Some(name.as_str()) {
            return Err(BowerError::new(ErrorKind::Denied, "the item is denied"));
        }
        lock_value(&self.copies).push(name);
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

    fn disk_space(&self, _at: &Location) -> bower_shared::Result<Option<DiskSpace>> {
        Ok(self.disk_space)
    }

    fn mounts(&self) -> bower_shared::Result<Vec<Mount>> {
        match &self.mounts {
            Some(mounts) => Ok(mounts.clone()),
            None => self.inner.mounts(),
        }
    }

    fn watch(&self, at: &Location, sink: WatchSink) -> bower_shared::Result<WatcherHandle> {
        self.inner.watch(at, sink)
    }

    fn trash_items(&self) -> bower_shared::Result<Vec<bower_fs::storage::TrashItem>> {
        match &self.trash_items {
            Some(items) => Ok(items.clone()),
            None => self.inner.trash_items(),
        }
    }
}
