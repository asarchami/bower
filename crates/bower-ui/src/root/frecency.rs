//! Frecency index wiring, the recent-folder overlay state, the editable path
//! bar, and the small navigation context menu (R-1, R-2, N-2, A-2).
//!
//! The module makes no file system call. Completion reads through the storage
//! seam on a worker thread.

use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use bower_core::{AppState, CommandId, FocusId, FrecencyRow, FrecencyStore, Pane};
use bower_fs::Storage;
use bower_shared::{Listing, Location, PaneId, Scheme};

use crate::gpui_prelude::{App, Global, KeyBinding, ScrollDelta};
use crate::input::edit_text;
use crate::layout_metrics::LayoutMetrics;
use crate::surface::{SectionId, resolve_section};

use super::Root;
use super::model::{focus_pane, pane_mut_by_id};
use super::preview::lock_value;

crate::gpui_prelude::actions!(bower_root, [PathBarComplete]);

/// The key context of the active path bar (R-1).
pub(super) const PATH_BAR_KEY_CONTEXT: &str = "PathBar";

/// The visible row count of the recent-folder overlay (R-2).
pub(super) const FRECENCY_VISIBLE_ROWS: usize = 10;

/// The marker that the path bar Tab binding is installed.
struct PathBarKeysInstalled;

impl Global for PathBarKeysInstalled {}

/// Install the path bar Tab binding in its own context (R-1).
///
/// The base window root binds Tab to focus traversal. The active path bar
/// binds Tab to completion in its own context.
pub fn install_key_bindings(cx: &mut App) {
    if cx.has_global::<PathBarKeysInstalled>() {
        return;
    }
    cx.set_global(PathBarKeysInstalled);
    cx.bind_keys([KeyBinding::new(
        "tab",
        PathBarComplete,
        Some(PATH_BAR_KEY_CONTEXT),
    )]);
}

/// The current time in seconds from the Unix epoch (A-2).
pub(super) fn now_epoch() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs())
        .unwrap_or(0)
}

/// The frecency store and the open overlay state (R-2).
pub(super) struct FrecencyUi {
    pub(super) open: bool,
    pub(super) store: FrecencyStore,
    pub(super) query: String,
    pub(super) cursor: usize,
    pub(super) hover: Option<usize>,
    pub(super) rows: Vec<FrecencyRow>,
    pub(super) scroll: usize,
}

impl FrecencyUi {
    /// One overlay model from the rows that the boot loaded (R-2, A-2).
    pub(super) fn new(rows: Vec<FrecencyRow>) -> Self {
        let mut ui = Self {
            open: false,
            store: FrecencyStore::from_rows(rows),
            query: String::new(),
            cursor: 0,
            hover: None,
            rows: Vec::new(),
            scroll: 0,
        };
        ui.refresh(now_epoch());
        ui
    }

    /// Rank the rows for the current query and time (R-2).
    pub(super) fn refresh(&mut self, now: u64) {
        self.rows = self.store.ranked(now, &self.query);
        self.cursor = self.cursor.min(self.rows.len().saturating_sub(1));
        if self.rows.is_empty() || self.hover.is_some_and(|index| index >= self.rows.len()) {
            self.hover = None;
        }
        let max_scroll = self.rows.len().saturating_sub(FRECENCY_VISIBLE_ROWS);
        self.scroll = self.scroll.min(max_scroll);
    }
}

/// One finished path completion from the worker (R-1, N-2).
struct PathCompletion {
    generation: u64,
    base: String,
    prefix: String,
    names: Vec<String>,
}

/// The state of the editable path bar (R-1).
pub(super) struct PathBar {
    pub(super) active: bool,
    pub(super) pane: Option<PaneId>,
    pub(super) text: String,
    pub(super) cursor: usize,
    fresh: bool,
    completion_slot: Arc<Mutex<Option<PathCompletion>>>,
    completion_generation: u64,
    pub(super) completion_pending: bool,
}

impl PathBar {
    /// An inactive path bar.
    pub(super) fn new() -> Self {
        Self {
            active: false,
            pane: None,
            text: String::new(),
            cursor: 0,
            fresh: false,
            completion_slot: Arc::new(Mutex::new(None)),
            completion_generation: 0,
            completion_pending: false,
        }
    }

    /// Drop one waiting completion result and make older results stale.
    fn invalidate_completion(&mut self) {
        self.completion_generation += 1;
        self.completion_pending = false;
        *lock_value(&self.completion_slot) = None;
    }
}

/// One item of a small navigation context menu (R-1, R-2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum NavMenuAction {
    /// Open the target in the focused pane.
    Open,
    /// Open the target in a new tab.
    OpenInNewTab,
    /// Put the path text on the system clipboard.
    CopyPath,
}

impl NavMenuAction {
    /// The visible row label.
    pub(super) fn label(self) -> &'static str {
        match self {
            NavMenuAction::Open => "Open",
            NavMenuAction::OpenInNewTab => "Open in new tab",
            NavMenuAction::CopyPath => "Copy path",
        }
    }
}

/// One small context menu with its target and pointer anchor (R-1, R-2).
#[derive(Clone, Debug)]
pub(super) struct NavMenu {
    target: Location,
    actions: Vec<NavMenuAction>,
    pub(super) cursor: usize,
    pub(super) hover: Option<usize>,
    pub(super) anchor: (f32, f32),
}

impl NavMenu {
    /// The actions of one menu in row order.
    pub(super) fn actions(&self) -> &[NavMenuAction] {
        &self.actions
    }
}

/// One clickable ancestor segment of the breadcrumb bar (R-1).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BreadcrumbSegment {
    /// The text of the segment.
    pub label: String,
    /// The directory that the segment names.
    pub at: Location,
}

/// Expand a leading `~` with the home directory (R-1).
pub(super) fn expand_tilde(text: &str, home: &Path) -> PathBuf {
    let text = text.trim();
    if text == "~" {
        return home.to_path_buf();
    }
    match text.strip_prefix("~/") {
        Some(rest) => home.join(rest),
        None => PathBuf::from(text),
    }
}

/// Resolve the typed path against the current local pane (R-1).
pub(super) fn resolve_input_path(text: &str, pane_at: Option<&Location>, home: &Path) -> PathBuf {
    let text = text.trim();
    let expanded = expand_tilde(text, home);
    if expanded.is_absolute() || text.starts_with('~') {
        return expanded;
    }
    match pane_at {
        Some(at) if matches!(at.scheme, Scheme::Local) => at.path.join(expanded),
        _ => expanded,
    }
}

/// The absolute directory, display base, and typed prefix of one completion
/// request (R-1).
struct CompletionInput {
    dir: PathBuf,
    base: String,
    prefix: String,
}

/// Split one typed path into its directory and name prefix (R-1).
fn completion_input(
    text: &str,
    home: &Path,
    pane_at: Option<&Location>,
) -> Option<CompletionInput> {
    if text == "~" {
        return Some(CompletionInput {
            dir: home.to_path_buf(),
            base: "~/".to_string(),
            prefix: String::new(),
        });
    }
    if let Some(position) = text.rfind('/') {
        let (base, rest) = text.split_at(position + 1);
        let prefix = rest.to_string();
        let dir = expand_dir_part(base, home, pane_at)?;
        return Some(CompletionInput {
            dir,
            base: base.to_string(),
            prefix,
        });
    }
    if text.starts_with('~') {
        return None;
    }
    let dir = match pane_at {
        Some(at) if matches!(at.scheme, Scheme::Local) => at.path.clone(),
        _ => return None,
    };
    Some(CompletionInput {
        dir,
        base: String::new(),
        prefix: text.to_string(),
    })
}

/// Expand the directory part of a typed completion path (R-1).
fn expand_dir_part(base: &str, home: &Path, pane_at: Option<&Location>) -> Option<PathBuf> {
    if let Some(rest) = base.strip_prefix("~/") {
        return Some(home.join(rest));
    }
    if base == "/" {
        return Some(PathBuf::from("/"));
    }
    if base.starts_with('/') {
        return Some(PathBuf::from(base));
    }
    match pane_at {
        Some(at) if matches!(at.scheme, Scheme::Local) => Some(at.path.join(base)),
        _ => None,
    }
}

/// The longest common prefix of a sorted candidate list.
fn common_prefix(names: &[String]) -> String {
    let Some(first) = names.first() else {
        return String::new();
    };
    let mut chars: Vec<char> = first.chars().collect();
    for name in names.iter().skip(1) {
        let mut common = 0usize;
        for (left, right) in chars.iter().zip(name.chars()) {
            if *left != right {
                break;
            }
            common += 1;
        }
        chars.truncate(common);
        if chars.is_empty() {
            break;
        }
    }
    chars.into_iter().collect()
}

/// The breadcrumb segments of one location (R-1).
pub(super) fn breadcrumb_segments_of(at: &Location) -> Vec<BreadcrumbSegment> {
    let scheme = at.scheme.clone();
    let mut prefix = PathBuf::from("/");
    let mut out = vec![BreadcrumbSegment {
        label: "/".to_string(),
        at: Location::from_parts(scheme.clone(), prefix.clone()),
    }];
    for component in at.path.components() {
        if let Component::Normal(name) = component {
            prefix.push(name);
            out.push(BreadcrumbSegment {
                label: name.to_string_lossy().into_owned(),
                at: Location::from_parts(scheme.clone(), prefix.clone()),
            });
        }
    }
    out
}

/// The initial visited-directory map of one window (R-2).
pub(super) fn seed_seen(state: &AppState) -> HashMap<PaneId, Location> {
    let mut seen = HashMap::new();
    for tab in &state.tabs {
        for (id, pane) in &tab.panes {
            if matches!(pane.at.scheme, Scheme::Local) {
                seen.insert(*id, pane.at.clone());
            }
        }
    }
    seen
}

/// One pane across every tab.
fn pane_of(state: &AppState, id: PaneId) -> Option<&Pane> {
    state
        .tabs
        .iter()
        .flat_map(|tab| tab.panes.values())
        .find(|pane| pane.id == id)
}

impl Root {
    /// The breadcrumb segments of one pane (R-1).
    pub fn breadcrumb_segments(&self, pane_id: PaneId) -> Vec<BreadcrumbSegment> {
        let Some(pane) = pane_of(&self.state, pane_id) else {
            return Vec::new();
        };
        breadcrumb_segments_of(&pane.at)
    }

    /// Record each new local directory visit and save the rows (R-2, A-2).
    pub(super) fn record_frecency_visits(&mut self) -> bool {
        let mut current: HashMap<PaneId, Location> = HashMap::new();
        for tab in &self.state.tabs {
            for (id, pane) in &tab.panes {
                if matches!(pane.at.scheme, Scheme::Local) {
                    current.insert(*id, pane.at.clone());
                }
            }
        }
        let now = now_epoch();
        let mut changed = false;
        for (id, at) in &current {
            if self.frecency_seen.get(id) != Some(at) {
                self.frecency.store.record_visit(&at.path, now);
                changed = true;
            }
        }
        for (id, at) in current {
            self.frecency_seen.insert(id, at);
        }
        self.frecency_seen
            .retain(|id, _| self.state.tabs.iter().any(|tab| tab.panes.contains_key(id)));
        if !changed {
            return false;
        }
        let rows = self.frecency.store.rows().to_vec();
        (self.persist).frecency(&rows);
        if self.frecency.open {
            self.frecency.refresh(now);
        }
        true
    }

    /// Open the recent-folder overlay (R-2).
    pub fn open_frecency(&mut self) {
        self.clear_overlays();
        self.cancel_path_bar();
        self.frecency.open = true;
        self.frecency.query.clear();
        self.frecency.cursor = 0;
        self.frecency.hover = None;
        self.frecency.refresh(now_epoch());
        self.stale = true;
        self.overlay = self.derive_overlay();
    }

    /// Close the recent-folder overlay (R-2).
    pub fn close_frecency(&mut self) {
        self.frecency.open = false;
        self.frecency.query.clear();
        self.frecency.hover = None;
        self.frecency.cursor = 0;
        self.nav_menu = None;
        self.overlay = self.derive_overlay();
        self.stale = true;
    }

    /// Route one unmodified key to the open navigation menu (R-1, R-2).
    pub(super) fn nav_menu_key(&mut self, key: &str) -> Option<bool> {
        self.nav_menu.as_ref()?;
        match key {
            "Esc" => self.close_nav_menu(),
            "Down" => {
                let last = self
                    .nav_menu
                    .as_ref()
                    .map_or(0, |menu| menu.actions.len().saturating_sub(1));
                if let Some(menu) = self.nav_menu.as_mut() {
                    menu.cursor = (menu.cursor + 1).min(last);
                }
            }
            "Up" => {
                if let Some(menu) = self.nav_menu.as_mut() {
                    menu.cursor = menu.cursor.saturating_sub(1);
                }
            }
            "Enter" => {
                let index = self.nav_menu.as_ref().map_or(0, |menu| menu.cursor);
                self.click_nav_menu_row(index);
            }
            _ => self.close_nav_menu(),
        }
        Some(true)
    }

    /// Scroll the recent-folder rows by one wheel step (R-2).
    pub(super) fn scroll_frecency_wheel(&mut self, delta: ScrollDelta) -> bool {
        let pane_style = resolve_section(&self.theme, SectionId::MainPane);
        let steps = super::list::wheel_row_steps(delta, crate::pane::row_height(&pane_style));
        let max_scroll = self
            .frecency
            .rows
            .len()
            .saturating_sub(FRECENCY_VISIBLE_ROWS);
        let next = (self.frecency.scroll as i32 + steps).clamp(0, max_scroll as i32) as usize;
        if next == self.frecency.scroll {
            return false;
        }
        self.frecency.scroll = next;
        self.stale = true;
        true
    }

    /// Give one unmodified key to the recent-folder overlay (R-2).
    pub(super) fn frecency_key(&mut self, key: &str) -> Option<bool> {
        if let Some(taken) = self.nav_menu_key(key) {
            return Some(taken);
        }
        match key {
            "Esc" => {
                self.close_frecency();
                Some(true)
            }
            "Down" => {
                let last = self.frecency.rows.len().saturating_sub(1);
                self.frecency.cursor = (self.frecency.cursor + 1).min(last);
                Some(true)
            }
            "Up" => {
                self.frecency.cursor = self.frecency.cursor.saturating_sub(1);
                Some(true)
            }
            "Enter" => {
                let _ = self.jump_frecency_selected();
                Some(true)
            }
            "Backspace" => {
                self.frecency.query.pop();
                self.frecency.cursor = 0;
                self.frecency.hover = None;
                self.frecency.refresh(now_epoch());
                Some(true)
            }
            "Space" | " " => {
                self.frecency_push_query(" ");
                Some(true)
            }
            other if other.chars().count() == 1 => {
                self.frecency_push_query(other);
                Some(true)
            }
            _ => None,
        }
    }

    /// Add text to the frecency filter query (R-2).
    pub(super) fn frecency_push_query(&mut self, text: &str) {
        self.frecency.query.push_str(text);
        self.frecency.cursor = 0;
        self.frecency.hover = None;
        self.frecency.refresh(now_epoch());
        self.stale = true;
    }

    /// Select and open one recent-folder row from the keyboard (R-2).
    pub(super) fn jump_frecency_selected(&mut self) -> bool {
        let Some(row) = self.frecency.rows.get(self.frecency.cursor).cloned() else {
            self.notify_error("the recent list is empty");
            return false;
        };
        self.jump_frecency_path(&row.path)
    }

    /// Open one frecency path in the focused pane (R-2).
    pub(super) fn jump_frecency_path(&mut self, path: &Path) -> bool {
        let target = Location::new_local(path);
        self.close_frecency();
        let Some(pane_id) = focus_pane(&self.state).map(|pane| pane.id) else {
            self.notify_error("the window holds no pane");
            return false;
        };
        let ok = self.navigate_pane(pane_id, target);
        if ok {
            self.record_frecency_visits();
        }
        ok
    }

    /// Set one frecency row hover state (R-2).
    pub(super) fn hover_frecency_row(&mut self, index: usize, hovered: bool) {
        if hovered {
            self.frecency.hover = Some(index);
        } else if self.frecency.hover == Some(index) {
            self.frecency.hover = None;
        }
    }

    /// Select and jump to one frecency row from a pointer click (R-2).
    pub(super) fn click_frecency_row(&mut self, index: usize) {
        let last = self.frecency.rows.len().saturating_sub(1);
        self.frecency.cursor = index.min(last);
        let _ = self.jump_frecency_selected();
    }

    /// Open the row menu of one frecency row (R-2).
    pub(super) fn right_click_frecency_row(&mut self, index: usize, anchor: (f32, f32)) {
        let Some(row) = self.frecency.rows.get(index) else {
            return;
        };
        let target = Location::new_local(&row.path);
        self.open_nav_menu(
            target,
            &[
                NavMenuAction::Open,
                NavMenuAction::OpenInNewTab,
                NavMenuAction::CopyPath,
            ],
            anchor,
        );
    }

    /// Open the editable path bar for one pane (R-1).
    pub fn enter_path_bar(&mut self, pane_id: Option<PaneId>) {
        let pane_id = pane_id.or_else(|| focus_pane(&self.state).map(|pane| pane.id));
        let Some(pane_id) = pane_id else {
            self.notify_error("the window holds no pane");
            return;
        };
        let Some(pane) = pane_of(&self.state, pane_id) else {
            return;
        };
        if !matches!(pane.at.scheme, Scheme::Local) {
            self.notify_error("the path bar supports a local folder");
            return;
        }
        let text = pane.at.path.to_string_lossy().into_owned();
        self.clear_overlays();
        if let Some(tab) = self.state.active_tab_mut()
            && tab.panes.contains_key(&pane_id)
        {
            tab.focus = pane_id;
        }
        self.state.focus = FocusId::Pane(pane_id);
        self.sidebar.focused = false;
        self.path_bar.active = true;
        self.path_bar.pane = Some(pane_id);
        self.path_bar.text = text;
        self.path_bar.cursor = self.path_bar.text.chars().count();
        self.path_bar.fresh = true;
        self.path_bar.invalidate_completion();
        self.stale = true;
    }

    /// Close the path bar without a navigation (R-1).
    pub fn cancel_path_bar(&mut self) {
        let was_active = self.path_bar.active;
        self.path_bar.active = false;
        self.path_bar.pane = None;
        self.path_bar.text.clear();
        self.path_bar.cursor = 0;
        self.path_bar.fresh = false;
        self.path_bar.invalidate_completion();
        if was_active {
            self.stale = true;
        }
    }

    /// Give one unmodified key to the active path bar (R-1).
    pub(super) fn path_bar_key(&mut self, key: &str) -> bool {
        if !self.path_bar.active {
            return false;
        }
        match key {
            "Esc" => {
                self.cancel_path_bar();
                return true;
            }
            "Enter" => {
                let text = self.path_bar.text.clone();
                let pane = self.path_bar.pane;
                let _ = self.goto_path_in_pane(&text, pane);
                return true;
            }
            "Tab" => {
                return self.start_path_completion();
            }
            _ => {}
        }
        let printable = key.chars().count() == 1;
        if self.path_bar.fresh && printable {
            self.path_bar.text.clear();
            self.path_bar.cursor = 0;
        }
        self.path_bar.fresh = false;
        let Some((text, cursor)) = edit_text(&self.path_bar.text, self.path_bar.cursor, key) else {
            return false;
        };
        self.path_bar.text = text;
        self.path_bar.cursor = cursor;
        self.path_bar.invalidate_completion();
        self.stale = true;
        true
    }

    /// Start a background completion for the current path text (R-1, N-2).
    pub(super) fn start_path_completion(&mut self) -> bool {
        if !self.path_bar.active || self.path_bar.completion_pending {
            return true;
        }
        let Some(pane_id) = self.path_bar.pane else {
            return true;
        };
        let pane_at = pane_of(&self.state, pane_id).map(|pane| pane.at.clone());
        let Some(input) = completion_input(&self.path_bar.text, &self.home, pane_at.as_ref())
        else {
            return true;
        };
        let storage: Arc<dyn Storage> = Arc::clone(&self.storage);
        let slot = Arc::clone(&self.path_bar.completion_slot);
        let generation = self.path_bar.completion_generation;
        *lock_value(&slot) = None;
        self.path_bar.completion_pending = true;
        let dir = input.dir;
        let base = input.base;
        let prefix = input.prefix;
        let built = std::thread::Builder::new()
            .name("bower-path-complete".to_string())
            .spawn(move || {
                let names = match storage.read_dir(&Location::new_local(&dir)) {
                    Ok(listing) => {
                        let mut names: Vec<String> = listing
                            .entries
                            .iter()
                            .map(|entry| entry.name_lossy().into_owned())
                            .filter(|name| name.starts_with(&prefix))
                            .collect();
                        names.sort();
                        names
                    }
                    Err(_) => Vec::new(),
                };
                *lock_value(&slot) = Some(PathCompletion {
                    generation,
                    base,
                    prefix,
                    names,
                });
            });
        if let Err(error) = built {
            self.path_bar.completion_pending = false;
            self.notify_error(format!("the path completion starts no worker: {error}"));
        }
        true
    }

    /// Apply one finished path completion result (R-1, N-2).
    pub fn poll_path_completion(&mut self) -> bool {
        let Some(done) = lock_value(&self.path_bar.completion_slot).take() else {
            return false;
        };
        if !self.path_bar.active
            || !self.path_bar.completion_pending
            || done.generation != self.path_bar.completion_generation
        {
            return false;
        }
        self.path_bar.completion_pending = false;
        if done.names.is_empty() {
            self.notify_error("no path completion matches");
            self.stale = true;
            return true;
        }
        let completed = if done.names.len() == 1 {
            done.names[0].clone()
        } else {
            common_prefix(&done.names)
        };
        if done.names.len() > 1 && completed.len() <= done.prefix.len() {
            self.notify_info("the path holds several matches");
            self.stale = true;
            return true;
        }
        let text = format!("{}{}", done.base, completed);
        self.path_bar.text = text;
        self.path_bar.cursor = self.path_bar.text.chars().count();
        self.path_bar.fresh = false;
        self.path_bar.completion_generation += 1;
        self.stale = true;
        true
    }

    /// True while the path completion worker runs (R-1, N-2).
    pub(super) fn path_completion_pending(&self) -> bool {
        self.path_bar.completion_pending
    }

    /// Navigate the focused pane to the typed path text (R-1).
    pub fn goto_path(&mut self, text: &str) -> bool {
        let pane = focus_pane(&self.state).map(|pane| pane.id);
        self.goto_path_in_pane(text, pane)
    }

    /// Navigate one pane to the typed path text (R-1).
    fn goto_path_in_pane(&mut self, text: &str, pane_id: Option<PaneId>) -> bool {
        let pane_id = pane_id.or_else(|| focus_pane(&self.state).map(|pane| pane.id));
        let Some(pane_id) = pane_id else {
            self.notify_error("the window holds no pane");
            return false;
        };
        let Some(pane) = pane_of(&self.state, pane_id) else {
            self.notify_error("the pane is gone");
            return false;
        };
        if !matches!(pane.at.scheme, Scheme::Local) {
            self.notify_error("the path bar supports a local folder");
            return false;
        }
        if text.trim().is_empty() {
            self.notify_error("the path is empty");
            return false;
        }
        let pane_at = pane.at.clone();
        let path = resolve_input_path(text, Some(&pane_at), &self.home);
        let target = Location::new_local(path);
        let ok = self.navigate_pane(pane_id, target);
        if ok {
            self.cancel_path_bar();
        }
        ok
    }

    /// Move one pane to a local target through the storage seam (R-1).
    fn navigate_pane(&mut self, pane_id: PaneId, to: Location) -> bool {
        if pane_of(&self.state, pane_id).is_none() {
            self.notify_error("the pane is gone");
            return false;
        }
        self.focus_path_bar_pane(pane_id);
        if !matches!(to.scheme, Scheme::Local) {
            self.notify_error("the path bar supports a local folder");
            return false;
        }
        if self.start_pane_navigation(pane_id, to.clone(), None) {
            return true;
        }
        match self.storage.read_dir(&to) {
            Ok(listing) => {
                self.apply_path_bar_move(pane_id, to, listing);
                true
            }
            Err(error) => {
                self.notify_error(error.to_string());
                false
            }
        }
    }

    /// Focus one pane for a path bar move and keep the tab focus in sync
    /// (R-1).
    fn focus_path_bar_pane(&mut self, pane_id: PaneId) {
        if let Some(tab) = self.state.active_tab_mut()
            && tab.panes.contains_key(&pane_id)
        {
            tab.focus = pane_id;
        }
        self.state.focus = FocusId::Pane(pane_id);
        self.sidebar.focused = false;
    }

    /// Apply one direct listing read to one path bar pane (R-1, R-4).
    fn apply_path_bar_move(&mut self, pane_id: PaneId, to: Location, listing: Listing) {
        if let Some(pane) = pane_mut_by_id(&mut self.state, pane_id) {
            pane.move_to(to, listing);
        }
        self.stale = true;
        self.record_frecency_visits();
    }

    /// The breadcrumb item count: every segment plus four toolbar actions
    /// (R-1, R-12).
    pub fn breadcrumb_item_count(&self, pane_id: PaneId) -> usize {
        let segments = self.breadcrumb_segments(pane_id);
        if segments.is_empty() {
            return 0;
        }
        segments.len() + 4
    }

    /// Activate one breadcrumb segment or toolbar action (R-1, R-12).
    ///
    /// A parent segment navigates and returns the focus to the pane. The last
    /// segment opens the path bar. The four trailing indices run Split V,
    /// Split H, find here, and View settings.
    pub fn activate_breadcrumb_item(&mut self, pane_id: PaneId, index: usize) -> bool {
        let segments = self.breadcrumb_segments(pane_id);
        if segments.is_empty() {
            return false;
        }
        let segment_count = segments.len();
        if index < segment_count {
            if index == segment_count - 1 {
                let local = pane_of(&self.state, pane_id)
                    .is_some_and(|pane| matches!(pane.at.scheme, Scheme::Local));
                self.enter_path_bar(Some(pane_id));
                return local;
            }
            return self.click_breadcrumb_segment(pane_id, index);
        }
        self.sync_breadcrumb_tab_focus(pane_id);
        match index - segment_count {
            0 => self.run_command(CommandId("view:split-v"), None),
            1 => self.run_command(CommandId("view:split-h"), None),
            2 => self.run_command(CommandId("find:current"), None),
            3 => {
                let anchor = self.view_settings_anchor(pane_id);
                self.open_view_settings(pane_id, anchor)
            }
            _ => false,
        }
    }

    /// The popover anchor near the right-side View settings toolbar button
    /// (R-1).
    fn view_settings_anchor(&self, pane_id: PaneId) -> (f32, f32) {
        let Some((left, top, width, _)) = self.pane_content_bounds(pane_id) else {
            return (0.0, 0.0);
        };
        let header = resolve_section(&self.theme, SectionId::MainHeader);
        let role = LayoutMetrics::for_text_size(header.font.size).pane_header();
        let button = role.toolbar_button_size.as_f32();
        let padding = role.padding_x.as_f32();
        let x = (left + width - padding - button).max(left);
        (x, top.max(0.0))
    }

    /// Keep the tab focus on one breadcrumb pane before a toolbar command
    /// (R-12).
    fn sync_breadcrumb_tab_focus(&mut self, pane_id: PaneId) {
        if let Some(tab) = self.state.active_tab_mut()
            && tab.panes.contains_key(&pane_id)
        {
            tab.focus = pane_id;
        }
    }

    /// Navigate from one breadcrumb segment (R-1).
    pub(super) fn click_breadcrumb_segment(&mut self, pane_id: PaneId, index: usize) -> bool {
        let Some(segment) = self.breadcrumb_segments(pane_id).into_iter().nth(index) else {
            return false;
        };
        self.breadcrumb_hover = None;
        self.breadcrumb_bar_hover = None;
        let ok = self.navigate_pane(pane_id, segment.at);
        if ok {
            self.cancel_path_bar();
        }
        ok
    }

    /// Set one breadcrumb segment hover state (R-1).
    pub(super) fn hover_breadcrumb_segment(
        &mut self,
        pane_id: PaneId,
        index: usize,
        hovered: bool,
    ) {
        if hovered {
            self.breadcrumb_hover = Some((pane_id, index));
        } else if self.breadcrumb_hover == Some((pane_id, index)) {
            self.breadcrumb_hover = None;
        }
    }

    /// Set the breadcrumb empty-space hover state (R-1).
    pub(super) fn hover_breadcrumb_bar(&mut self, pane_id: PaneId, hovered: bool) {
        if hovered {
            self.breadcrumb_bar_hover = Some(pane_id);
        } else if self.breadcrumb_bar_hover == Some(pane_id) {
            self.breadcrumb_bar_hover = None;
        }
    }

    /// Open the context menu of one breadcrumb segment (R-1).
    pub(super) fn right_click_breadcrumb_segment(
        &mut self,
        pane_id: PaneId,
        index: usize,
        anchor: (f32, f32),
    ) {
        let Some(segment) = self.breadcrumb_segments(pane_id).into_iter().nth(index) else {
            return;
        };
        self.open_nav_menu(
            segment.at,
            &[NavMenuAction::CopyPath, NavMenuAction::OpenInNewTab],
            anchor,
        );
    }

    /// Open the context menu of the empty breadcrumb space (R-1).
    pub(super) fn right_click_breadcrumb_bar(&mut self, pane_id: PaneId, anchor: (f32, f32)) {
        let Some(pane) = pane_of(&self.state, pane_id) else {
            return;
        };
        self.open_nav_menu(pane.at.clone(), &[NavMenuAction::CopyPath], anchor);
    }

    /// Open one navigation context menu at a pointer anchor (R-1, R-2).
    pub(super) fn open_nav_menu(
        &mut self,
        target: Location,
        actions: &[NavMenuAction],
        anchor: (f32, f32),
    ) {
        self.nav_menu = Some(NavMenu {
            target,
            actions: actions.to_vec(),
            cursor: 0,
            hover: None,
            anchor,
        });
        self.stale = true;
    }

    /// Close the navigation context menu (R-1, R-2).
    pub(super) fn close_nav_menu(&mut self) {
        if self.nav_menu.take().is_some() {
            self.stale = true;
        }
    }

    /// Set one navigation menu row hover state (R-1, R-2).
    pub(super) fn hover_nav_menu_row(&mut self, index: usize, hovered: bool) {
        let Some(menu) = self.nav_menu.as_mut() else {
            return;
        };
        if hovered {
            menu.hover = Some(index);
        } else if menu.hover == Some(index) {
            menu.hover = None;
        }
    }

    /// Run one navigation menu row action (R-1, R-2).
    pub(super) fn click_nav_menu_row(&mut self, index: usize) {
        let Some(menu) = self.nav_menu.take() else {
            return;
        };
        let Some(action) = menu.actions.get(index).copied() else {
            self.stale = true;
            return;
        };
        let target = menu.target;
        self.stale = true;
        match action {
            NavMenuAction::Open => {
                if self.frecency.open {
                    self.close_frecency();
                }
                let _ = self.jump_location(target);
            }
            NavMenuAction::OpenInNewTab => {
                if self.frecency.open {
                    self.close_frecency();
                }
                if matches!(target.scheme, Scheme::Local) {
                    let cursor = target.file_name().map(|name| name.to_os_string());
                    let (dir, cursor) = match cursor {
                        Some(name)
                            if self
                                .storage
                                .stat(&target)
                                .is_ok_and(|entry| entry.kind == bower_shared::Kind::File) =>
                        {
                            (
                                target.parent().unwrap_or_else(|| target.clone()),
                                Some(name),
                            )
                        }
                        _ => (target, None),
                    };
                    self.open_path_tab(dir, cursor.as_deref());
                    self.record_frecency_visits();
                } else {
                    self.notify_error("the path bar supports a local folder");
                }
            }
            NavMenuAction::CopyPath => self.copy_path_text(&target.to_string()),
        }
    }

    /// Open one target in the focused pane (R-1, R-2).
    fn jump_location(&mut self, target: Location) -> bool {
        let Some(pane_id) = focus_pane(&self.state).map(|pane| pane.id) else {
            self.notify_error("the window holds no pane");
            return false;
        };
        let ok = self.navigate_pane(pane_id, target);
        if ok {
            self.record_frecency_visits();
        }
        ok
    }

    /// Put one path text on the system clipboard (R-1, R-2).
    fn copy_path_text(&mut self, text: &str) {
        match self.clipboard.copy(text) {
            Ok(Some(())) => {}
            Ok(None) => self.notify_error("the desktop holds no wl-copy program"),
            Err(error) => self.notify_error(error.to_string()),
        }
    }

    /// Run one navigation command that the root handles itself (R-1, R-2).
    pub(super) fn run_nav_ux_command(&mut self, id: CommandId, args: Option<&[String]>) -> bool {
        match id.as_str() {
            "nav:frecency" => {
                self.open_frecency();
                true
            }
            "pane:goto" => {
                if let Some(args) = args.filter(|args| !args.is_empty()) {
                    let text = args.join(" ");
                    let _ = self.goto_path(&text);
                } else {
                    self.enter_path_bar(None);
                }
                true
            }
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use bower_core::{Pane, Tab};
    use bower_fs::Storage;

    use crate::root::test_root_over;

    use super::*;

    fn focused_pane(root: &Root) -> &Pane {
        root.state
            .active_tab()
            .and_then(Tab::focused)
            .expect("the focused pane")
    }

    #[test]
    fn breadcrumb_activation_navigates_parents_and_opens_the_path_bar() {
        let dir = tempfile::tempdir().expect("the test directory");
        let storage = bower_fs::Local::new();
        let base = Location::new_local(dir.path());
        let alpha = base.join("alpha");
        let beta = alpha.join("beta");
        storage.create_dir(&alpha).unwrap();
        storage.create_dir(&beta).unwrap();
        let mut root = test_root_over(&storage, &beta);
        root.state.focus = FocusId::Breadcrumb(PaneId(1));
        let segments = root.breadcrumb_segments(PaneId(1));
        assert_eq!(root.breadcrumb_item_count(PaneId(1)), segments.len() + 4);
        let alpha_index = segments
            .iter()
            .position(|segment| segment.label == "alpha")
            .expect("the alpha segment");
        assert!(root.activate_breadcrumb_item(PaneId(1), alpha_index));
        assert_eq!(focused_pane(&root).at, alpha);
        assert_eq!(root.state.focus, FocusId::Pane(PaneId(1)));
        assert_eq!(
            root.state.active_tab().map(|tab| tab.focus),
            Some(PaneId(1))
        );
        let segments = root.breadcrumb_segments(PaneId(1));
        let last = segments.len() - 1;
        assert!(root.activate_breadcrumb_item(PaneId(1), last));
        assert!(root.path_bar.active);
        assert_eq!(root.path_bar.pane, Some(PaneId(1)));
        assert_eq!(root.path_bar.text, alpha.path.to_string_lossy());
    }

    #[test]
    fn breadcrumb_trailing_items_run_the_toolbar_actions() {
        let dir = tempfile::tempdir().expect("the test directory");
        let storage = bower_fs::Local::new();
        let base = Location::new_local(dir.path());
        let alpha = base.join("alpha");
        storage.create_dir(&alpha).unwrap();
        let mut view_root = test_root_over(&storage, &alpha);
        let segments = view_root.breadcrumb_segments(PaneId(1));
        assert!(view_root.activate_breadcrumb_item(PaneId(1), segments.len() + 3));
        let state = view_root.view_settings.as_ref().expect("the popover");
        assert!(state.open);
        assert_eq!(state.pane, PaneId(1));
        let mut find_root = test_root_over(&storage, &alpha);
        let segments = find_root.breadcrumb_segments(PaneId(1));
        assert!(find_root.activate_breadcrumb_item(PaneId(1), segments.len() + 2));
        assert!(find_root.search.is_some());
        for offset in [0, 1] {
            let mut split_root = test_root_over(&storage, &alpha);
            let segments = split_root.breadcrumb_segments(PaneId(1));
            assert!(split_root.activate_breadcrumb_item(PaneId(1), segments.len() + offset));
            assert_eq!(
                split_root.state.active_tab().map(|tab| tab.panes.len()),
                Some(2)
            );
        }
        let mut extra_root = test_root_over(&storage, &alpha);
        let segments = extra_root.breadcrumb_segments(PaneId(1));
        assert!(!extra_root.activate_breadcrumb_item(PaneId(1), segments.len() + 4));
    }
}
