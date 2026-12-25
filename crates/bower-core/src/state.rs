//! The app state: tabs, marks, the focus ring, and the region flags
//! (design section 3.4, D-32).

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::SystemTime;

use bower_shared::{Kind, Location, PaneId, Result};

use crate::focus::FocusId;
use crate::layout::Tab;
use crate::process::ProcessSpec;
use crate::register::Register;
use crate::task::{TaskEngine, TaskId, TaskState, TaskView};
use crate::undo::UndoState;

/// One icon of the theme set (design section 3.8).
///
/// The type lives in `bower-shared` (D-36). This re-export keeps the wave 1
/// path.
pub use bower_shared::IconId;

/// The cancel flag of one task (design section 3.5).
///
/// The type lives in `bower-shared`, because `bower-fs` reads it too (D-37).
pub use bower_shared::CancelToken;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// The kind of one sidebar row.
pub enum PlaceKind {
    Fixed,
    Server,
    Favorite,
    FavoriteFile,
    FavoriteFilesMore,
}

/// The number of file favorite rows that the sidebar shows (R-162, D-159).
pub const SIDEBAR_FILE_ROWS: usize = 5;

#[derive(Clone, Debug, PartialEq)]
/// One sidebar row (design section 7).
pub struct Place {
    pub name: String,
    pub icon: IconId,
    pub at: Location,
    pub kind: PlaceKind,
}

#[derive(Clone, Debug, Default, PartialEq)]
/// The sidebar state.
pub struct SidebarState {
    pub places: Vec<Place>,
    pub cursor: usize,
    pub collapsed: bool,
    /// The full list of file favorites (R-162, D-163).
    pub favorite_files: Vec<Place>,
}

impl SidebarState {
    /// The place under the sidebar cursor.
    pub fn current(&self) -> Option<&Place> {
        self.places.get(self.cursor)
    }

    /// Keep the sidebar cursor inside the place count.
    pub fn clamp_cursor(&mut self) {
        self.cursor = self.cursor.min(self.places.len().saturating_sub(1));
    }
}

#[derive(Clone, Debug, PartialEq)]
/// The fields of the status bar (R-135).
///
/// The struct reads memory only, so a draw calls no file system.
/// A field that the entry lacks stays `None`.
pub struct StatusInfo {
    pub name: String,
    pub kind: String,
    pub size: Option<u64>,
    /// The computed size of the cursor directory (R-126).
    pub folder_size: Option<u64>,
    pub mode: Option<String>,
    pub changed: Option<SystemTime>,
    pub marks: usize,
    pub items: usize,
    pub path: Location,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
/// The marked entries. A mark belongs to the app, so it survives a tab change
/// (R-25).
pub struct MarkSet {
    rows: HashMap<Location, ()>,
}

impl MarkSet {
    /// Add one mark at `at`.
    pub fn insert(&mut self, at: Location) {
        self.rows.insert(at, ());
    }

    /// Remove the mark at `at`.
    pub fn remove(&mut self, at: &Location) {
        self.rows.remove(at);
    }

    /// Flip one mark and report the new state.
    pub fn toggle(&mut self, at: Location) -> bool {
        if self.rows.remove(&at).is_some() {
            false
        } else {
            self.rows.insert(at, ());
            true
        }
    }

    /// True when `at` holds a mark.
    pub fn contains(&self, at: &Location) -> bool {
        self.rows.contains_key(at)
    }

    /// Remove every mark.
    pub fn clear(&mut self) {
        self.rows.clear();
    }

    /// The number of marks.
    pub fn len(&self) -> usize {
        self.rows.len()
    }

    /// True when the set holds no mark.
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    /// The marks in a stable order, for a plan or a test.
    pub fn sorted(&self) -> Vec<Location> {
        let mut rows: Vec<Location> = self.rows.keys().cloned().collect();
        rows.sort_by(|left, right| left.path.cmp(&right.path));
        rows
    }
}

/// The item cap of the properties overlay (R-114).
pub const PROPERTIES_CAP: usize = 20;

#[derive(Clone, Debug, PartialEq, Eq)]
/// One checksum row of the checksum overlay (R-117).
pub struct ChecksumRow {
    pub at: Location,
    pub digest: String,
}

/// The visible row count of one page step before the view measures a page.
const PAGE_ROWS: usize = 40;

#[derive(Clone, Debug)]
/// The whole app state.
pub struct AppState {
    pub tabs: Vec<Tab>,
    pub active: usize,
    /// The index that `tab:select` activates (R-43, R-56).
    pub tab_select: usize,
    pub marks: MarkSet,
    pub focus: FocusId,
    pub sidebar: SidebarState,
    pub tasks_open: bool,
    pub task_cursor: usize,
    /// True while the command palette draws (R-42).
    pub palette_open: bool,
    /// True when the user asked the app to quit (R-42).
    pub quit_requested: bool,
    /// The typed query of the palette, and the `:` line (R-70).
    pub palette_query: String,
    /// The row under the palette cursor.
    pub palette_cursor: usize,
    /// True while the context menu draws (R-40, R-143).
    pub menu_open: bool,
    /// The row under the context menu cursor.
    pub menu_cursor: usize,
    /// True while the full favorite-file list overlay draws (R-164).
    pub favorite_files_open: bool,
    /// The row under the favorite-file list cursor (R-164).
    pub favorite_files_cursor: usize,
    /// The columns of every pane row (R-35).
    pub linemode: bower_config::LineMode,
    /// The visible row count of one page step (R-3).
    pub page_rows: usize,
    /// The first row of the range that `select:visual` opens (R-26).
    pub visual_start: Option<usize>,
    /// The child process that the view starts after a command run (D-43).
    ///
    /// A command never starts a child. It stores the description here, and
    /// the view reads the field after the run and clears it.
    pub open_request: Option<ProcessSpec>,
    /// The paste register (R-109, D-83).
    pub register: Register,
    /// The paste task that clears a cut register when it reports done
    /// (R-110).
    pub paste_task: Option<TaskId>,
    /// The journal view of the undo history (R-128, R-129).
    pub undo: UndoState,
    /// True while the undo history overlay draws (R-129).
    pub undo_history_open: bool,
    /// The ordered record ids of the open history walk (R-129).
    ///
    /// An empty list means that no history walk runs.
    pub pending_undo_walk: Vec<u64>,
    /// True when the open history walk redoes (R-129).
    pub pending_undo_redo: bool,
    /// The task of the walk step that runs now (R-129).
    pub pending_undo_task: Option<TaskId>,
    /// True while the properties overlay draws (R-114).
    pub properties_open: bool,
    /// The entries that the properties overlay shows, at most 20 (R-114).
    pub properties: Vec<Location>,
    /// The count of the item list past the properties cap (R-114).
    pub properties_rest: usize,
    /// The checksum rows of the last checksum task (R-117).
    pub checksums: Vec<ChecksumRow>,
    /// The folder sizes that folder-size tasks computed (R-126).
    pub dir_sizes: HashMap<Location, u64>,
    /// The next SSH session id that [`crate::ssh::allocate_session`] hands out
    /// (D-13).
    ///
    /// Zero stays reserved for `UNBOUND`.
    pub next_ssh_session: u64,
}

impl Default for AppState {
    fn default() -> Self {
        Self {
            tabs: Vec::new(),
            active: 0,
            tab_select: 0,
            marks: MarkSet::default(),
            focus: FocusId::Sidebar,
            sidebar: SidebarState::default(),
            tasks_open: false,
            task_cursor: 0,
            palette_open: false,
            quit_requested: false,
            palette_query: String::new(),
            palette_cursor: 0,
            menu_open: false,
            menu_cursor: 0,
            favorite_files_open: false,
            favorite_files_cursor: 0,
            linemode: bower_config::LineMode::default(),
            page_rows: PAGE_ROWS,
            visual_start: None,
            open_request: None,
            register: Register::default(),
            paste_task: None,
            undo: UndoState::default(),
            undo_history_open: false,
            pending_undo_walk: Vec::new(),
            pending_undo_redo: false,
            pending_undo_task: None,
            properties_open: false,
            properties: Vec::new(),
            properties_rest: 0,
            checksums: Vec::new(),
            dir_sizes: HashMap::new(),
            next_ssh_session: 1,
        }
    }
}

impl AppState {
    /// A state with one tab.
    pub fn new(tab: Tab) -> Self {
        let focus = FocusId::Pane(tab.focus);
        Self {
            tabs: vec![tab],
            active: 0,
            marks: MarkSet::default(),
            focus,
            ..Self::default()
        }
    }

    /// The active tab, if the state holds one.
    pub fn active_tab(&self) -> Option<&Tab> {
        self.tabs.get(self.active)
    }

    /// Keep the task cursor inside a list of `len` tasks.
    pub fn clamp_task_cursor(&mut self, len: usize) {
        self.task_cursor = self.task_cursor.min(len.saturating_sub(1));
    }

    /// The active tab, for a change.
    pub fn active_tab_mut(&mut self) -> Option<&mut Tab> {
        self.tabs.get_mut(self.active)
    }

    /// The regions in walk order: the sidebar and each pane (D-32).
    pub fn focus_order(&self) -> Vec<FocusId> {
        let mut order = vec![FocusId::Sidebar];
        if let Some(tab) = self.active_tab() {
            for pane in tab.root.leaves() {
                order.push(FocusId::Pane(pane));
            }
        }
        order
    }

    /// The position of the focus in the walk order.
    pub fn focus_index(&self) -> Option<usize> {
        self.focus_order().iter().position(|id| *id == self.focus)
    }

    /// Move the focus one region forward and wrap at the end.
    pub fn focus_next(&mut self) -> bool {
        let order = self.focus_order();
        if order.is_empty() {
            return false;
        }
        let at = self.focus_index().map(|index| index + 1).unwrap_or(0);
        self.focus = order[at % order.len()];
        true
    }

    /// Move the focus one region backward and wrap at the start.
    pub fn focus_prev(&mut self) -> bool {
        let order = self.focus_order();
        if order.is_empty() {
            return false;
        }
        let at = self.focus_index().unwrap_or(0);
        let back = (at + order.len() - 1) % order.len();
        self.focus = order[back];
        true
    }

    /// The pane under the focus, when the focus sits on a pane.
    pub fn focused_pane(&self) -> Option<PaneId> {
        match self.focus {
            FocusId::Pane(id) => Some(id),
            _ => None,
        }
    }

    /// Load the undo journal once at app start (R-128).
    ///
    /// `state_home` of `None` uses the default XDG path. The call keeps the
    /// records and the redo stack of the journal.
    pub fn load_undo(&mut self, state_home: Option<PathBuf>) -> Result<()> {
        self.undo = UndoState::load(state_home)?;
        Ok(())
    }

    /// Clear a cut register after the paste task reports done (R-110).
    ///
    /// The view calls this on each draw with the current task views. A task
    /// that runs keeps the register, and a task that fails keeps it too. The
    /// result is true when the call cleared the register.
    pub fn finish_paste(&mut self, views: &[TaskView]) -> bool {
        let Some(id) = self.paste_task else {
            return false;
        };
        let Some(view) = views.iter().find(|view| view.id == id) else {
            self.paste_task = None;
            return false;
        };
        match view.state {
            TaskState::Running => false,
            TaskState::Done => {
                self.paste_task = None;
                let had = !self.register.is_empty();
                self.register.clear();
                had
            }
            TaskState::Cancelled | TaskState::Failed(_) => {
                self.paste_task = None;
                false
            }
        }
    }

    /// Read the completed task results into the state (R-117, R-126).
    ///
    /// A checksum row takes the digest of its location. The call adds each
    /// completed folder size to `dir_sizes`. The task engine holds the
    /// results, because a worker cannot write the app state.
    pub fn sync_task_results(&mut self, tasks: &TaskEngine) {
        let checksums = tasks.checksum_results();
        for row in &mut self.checksums {
            if let Some(digest) = checksums.get(&row.at) {
                row.digest = digest.clone();
            }
        }
        self.dir_sizes.extend(tasks.folder_sizes());
    }

    /// The status fields of the drawn pane (R-135).
    ///
    /// The function reads the cursor entry, the mark set, the listing, and
    /// the pane path. It calls no file system. A pane without a cursor entry
    /// keeps its path and its counts, with `-` in the entry fields.
    pub fn status(&self) -> Option<StatusInfo> {
        let pane = self.active_tab().and_then(Tab::focused)?;
        let Some(entry) = pane.listing.get(pane.cursor) else {
            return Some(StatusInfo {
                name: "-".to_string(),
                kind: "-".to_string(),
                size: None,
                folder_size: None,
                mode: None,
                changed: None,
                marks: self.marks.len(),
                items: 0,
                path: pane.at.clone(),
            });
        };
        // The folder size belongs to the cursor directory, and the map holds
        // only a completed folder-size result (R-126).
        let folder_size = if entry.kind == Kind::Dir {
            self.dir_sizes.get(&pane.at.join(&entry.name)).copied()
        } else {
            None
        };
        Some(StatusInfo {
            name: entry.name_lossy().to_string(),
            kind: entry.kind.label().to_string(),
            size: Some(entry.size),
            folder_size,
            mode: entry.perms.map(|perms| perms.symbols()),
            changed: entry.modified,
            marks: self.marks.len(),
            items: pane.listing.entries.len(),
            path: pane.at.clone(),
        })
    }

    /// Route a press from one pane row (R-72).
    ///
    /// A press takes the focus and moves the cursor of that pane. True means
    /// the state changed. A press on a pane that the tab lacks, or past the
    /// last row, changes nothing and answers false.
    pub fn press(&mut self, pane: PaneId, index: usize) -> bool {
        let Some(tab) = self.active_tab_mut() else {
            return false;
        };
        let Some(target) = tab.panes.get(&pane) else {
            return false;
        };
        if index >= target.listing.entries.len() {
            return false;
        }
        let Some(target) = tab.panes.get_mut(&pane) else {
            return false;
        };
        target.cursor = index;
        self.focus = FocusId::Pane(pane);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::time::Duration;

    use bower_shared::{Entry, Listing, Perms, TabId};

    use bower_config::LineMode;

    use crate::layout::{Axis, Pane};

    fn tab() -> Tab {
        let at = Location::new_local("/tmp");
        Tab::new(TabId(1), Pane::new(PaneId(1), Listing::empty(at, 0)))
    }

    /// A listing of two files with generation 7.
    fn two_file_listing() -> Listing {
        Listing {
            at: Location::new_local("/tmp"),
            entries: Arc::from(vec![Entry::file("a"), Entry::file("b")]),
            generation: 7,
            readable: true,
            truncated: false,
        }
    }

    /// A tab of two panes, each with two rows, and the focus on pane one.
    fn two_pane_state() -> AppState {
        let mut tab = tab();
        tab.split(Axis::Horizontal, 0.5).unwrap();
        for pane in tab.panes.values_mut() {
            pane.listing = two_file_listing();
        }
        AppState::new(tab)
    }

    fn cursor_of(state: &AppState, pane: PaneId) -> usize {
        state.active_tab().unwrap().panes.get(&pane).unwrap().cursor
    }

    #[test]
    fn a_new_state_starts_in_name_mode() {
        assert_eq!(AppState::default().linemode, LineMode::Name);
    }

    #[test]
    fn a_mark_flips_and_survives_a_tab_change() {
        let mut marks = MarkSet::default();
        let at = Location::new_local("/tmp/a");
        assert!(marks.toggle(at.clone()));
        assert!(marks.contains(&at));
        assert!(!marks.toggle(at.clone()));
        assert!(marks.is_empty());
        marks.insert(at.clone());
        assert_eq!(marks.sorted(), vec![at]);
    }

    #[test]
    fn the_walk_visits_three_regions_and_wraps() {
        let mut tab = tab();
        tab.split(Axis::Horizontal, 0.5).unwrap();
        let mut state = AppState::new(tab);
        state.focus = FocusId::Sidebar;
        assert_eq!(state.focus_order().len(), 3);
        assert!(state.focus_next());
        assert_eq!(state.focus, FocusId::Pane(PaneId(1)));
        assert!(state.focus_next());
        assert_eq!(state.focus, FocusId::Pane(PaneId(2)));
        assert!(state.focus_next());
        assert_eq!(state.focus, FocusId::Sidebar);
        assert!(state.focus_prev());
        assert_eq!(state.focus, FocusId::Pane(PaneId(2)));
    }

    #[test]
    fn the_sidebar_cursor_stays_inside() {
        let mut sidebar = SidebarState::default();
        sidebar.clamp_cursor();
        assert_eq!(sidebar.cursor, 0);
        assert!(sidebar.current().is_none());
    }

    #[test]
    fn the_status_reads_the_cursor_entry() {
        let at = Location::new_local("/tmp");
        let mut file = Entry::file("notes.txt");
        file.size = 2048;
        file.perms = Some(Perms::new(0o644));
        file.modified = Some(SystemTime::UNIX_EPOCH + Duration::from_secs(90));
        let listing = Listing {
            at: at.clone(),
            entries: Arc::from(vec![Entry::file("alpha"), file]),
            generation: 3,
            readable: true,
            truncated: false,
        };
        let mut state = AppState::new(Tab::new(TabId(1), Pane::new(PaneId(1), listing)));
        state.marks.insert(at.join("alpha"));
        assert!(state.press(PaneId(1), 1));

        let info = state.status().expect("the pane holds two rows");
        assert_eq!(info.name, "notes.txt");
        assert_eq!(info.kind, "file");
        assert_eq!(info.size, Some(2048));
        assert_eq!(info.mode, Some("rw-r--r--".to_string()));
        assert_eq!(
            info.changed,
            Some(SystemTime::UNIX_EPOCH + Duration::from_secs(90))
        );
        assert_eq!(info.marks, 1);
        assert_eq!(info.items, 2);
        assert_eq!(info.path, at);

        assert!(state.press(PaneId(1), 0));
        let moved = state.status().expect("the pane holds two rows");
        assert_eq!(moved.name, "alpha");
        assert_eq!(moved.size, Some(0));
        assert_eq!(moved.mode, None);
    }

    #[test]
    fn an_empty_pane_shows_the_pane_path_and_the_counts() {
        let empty = tab();
        let at = empty.focused().expect("the tab holds a pane").at.clone();
        let mut state = AppState::new(empty);
        state.marks.insert(at.join("ghost"));
        let info = state.status().expect("an empty pane shows a status");
        assert_eq!(info.path, at);
        assert_eq!(info.items, 0);
        assert_eq!(info.marks, 1);
        assert_eq!(info.name, "-");
        assert_eq!(info.kind, "-");
        assert_eq!(info.size, None);
        assert_eq!(info.folder_size, None);
        assert_eq!(info.mode, None);
        assert_eq!(info.changed, None);
    }

    #[test]
    fn a_press_moves_the_focus_and_the_cursor() {
        let mut state = two_pane_state();
        assert!(state.press(PaneId(2), 1));
        assert_eq!(state.focus, FocusId::Pane(PaneId(2)));
        assert_eq!(cursor_of(&state, PaneId(2)), 1);
    }

    #[test]
    fn a_press_past_the_last_row_gives_false() {
        let mut state = two_pane_state();
        assert!(!state.press(PaneId(2), 99));
        assert_eq!(state.focus, FocusId::Pane(PaneId(1)));
        assert_eq!(cursor_of(&state, PaneId(2)), 0);
    }

    #[test]
    fn the_task_cursor_clamps_to_the_list_length() {
        let mut state = AppState::default();
        assert_eq!(state.task_cursor, 0);
        state.task_cursor = 4;
        state.clamp_task_cursor(3);
        assert_eq!(state.task_cursor, 2);
        state.clamp_task_cursor(0);
        assert_eq!(state.task_cursor, 0);
    }
}
