//! The layout tree, the panes, and the tabs (design section 3.4).
//!
//! The first release allows one split per tab (R-15, D-9). The view rejects a
//! second split with a notification.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use bower_config::{DetailsColumn, ViewMode};
use bower_fs::{Glob, SortKey, SortOptions, sort_entries_with};
use bower_shared::{
    BowerError, Entry, ErrorKind, Listing, Location, PaneId, Result, SshSession, TabId,
};

use crate::DirHistory;
use crate::ssh::SshSessionEntry;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// The direction of one split.
pub enum Axis {
    /// Two panes side by side.
    Horizontal,
    /// Two panes stacked.
    Vertical,
}

impl Axis {
    /// The axis that moves the focus across this split.
    pub fn crossing(self) -> Crossing {
        match self {
            Axis::Horizontal => Crossing::LeftRight,
            Axis::Vertical => Crossing::UpDown,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// The motion that moves the focus across one split.
pub enum Crossing {
    LeftRight,
    UpDown,
}

#[derive(Clone, Debug, PartialEq)]
/// One node of the pane tree.
pub enum Node {
    Leaf(PaneId),
    Split {
        axis: Axis,
        /// The share of the first pane, clamped to `RATIO`.
        ratio: f32,
        first: Box<Node>,
        second: Box<Node>,
    },
}

/// The ratio limit of one split.
pub const RATIO: std::ops::RangeInclusive<f32> = 0.1..=0.9;

/// One split request for the tree helper (R-148).
struct SplitRequest {
    target: PaneId,
    new: PaneId,
    axis: Axis,
    ratio: f32,
}

impl Node {
    /// The panes under this node, in draw order.
    pub fn leaves(&self) -> Vec<PaneId> {
        let mut out = Vec::new();
        collect_leaves(self, &mut out);
        out
    }

    /// Split one leaf. Returns false when the tree holds no split room.
    pub fn split(&mut self, target: PaneId, new: PaneId, axis: Axis, ratio: f32) -> bool {
        let request = SplitRequest {
            target,
            new,
            axis,
            ratio: ratio.clamp(*RATIO.start(), *RATIO.end()),
        };
        split_node(self, &request)
    }

    /// Drop one leaf and give its space to the other leaf.
    pub fn remove(&mut self, target: PaneId) -> bool {
        remove_leaf(self, target)
    }

    /// The axis of the split that holds one pane.
    pub fn axis_of(&self, target: PaneId) -> Option<Axis> {
        axis_of_leaf(self, target)
    }
}

/// Add each leaf of `node` to `out` in draw order.
fn collect_leaves(node: &Node, out: &mut Vec<PaneId>) {
    match node {
        Node::Leaf(id) => out.push(*id),
        Node::Split { first, second, .. } => {
            collect_leaves(first, out);
            collect_leaves(second, out);
        }
    }
}

/// Split one leaf in `node` from one request.
fn split_node(node: &mut Node, request: &SplitRequest) -> bool {
    match node {
        Node::Leaf(id) if *id == request.target => {
            let first = Box::new(Node::Leaf(*id));
            let second = Box::new(Node::Leaf(request.new));
            *node = Node::Split {
                axis: request.axis,
                ratio: request.ratio,
                first,
                second,
            };
            true
        }
        Node::Leaf(_) => false,
        Node::Split { first, second, .. } => {
            split_node(first, request) || split_node(second, request)
        }
    }
}

/// Drop one leaf in `node` and give its space to the other leaf.
fn remove_leaf(node: &mut Node, target: PaneId) -> bool {
    match node {
        Node::Leaf(_) => false,
        Node::Split { first, second, .. } => {
            let first_hit = leaf_matches(first, target);
            let second_hit = leaf_matches(second, target);
            if first_hit {
                let keep = second.as_ref().clone();
                *node = keep;
                return true;
            }
            if second_hit {
                let keep = first.as_ref().clone();
                *node = keep;
                return true;
            }
            remove_leaf(first, target) || remove_leaf(second, target)
        }
    }
}

/// True when `node` is the leaf of `target`.
fn leaf_matches(node: &Node, target: PaneId) -> bool {
    matches!(node, Node::Leaf(id) if *id == target)
}

/// The axis of the split that holds `target` in `node`.
fn axis_of_leaf(node: &Node, target: PaneId) -> Option<Axis> {
    match node {
        Node::Leaf(_) => None,
        Node::Split {
            axis,
            first,
            second,
            ..
        } => {
            if holds_pane(first, target) || holds_pane(second, target) {
                Some(*axis)
            } else {
                None
            }
        }
    }
}

/// True when the tree of `node` holds `target`.
fn holds_pane(node: &Node, target: PaneId) -> bool {
    node.leaves().contains(&target)
}

#[derive(Clone, Debug, PartialEq, Eq)]
/// The initial view flags of a new pane (R-6).
pub struct PaneDefaults {
    /// Show hidden entries.
    pub show_hidden: bool,
    /// The sort key.
    pub sort: SortKey,
    /// Reverse the sort order.
    pub reverse: bool,
    /// The optional sort behaviours of a new pane (R-3, A-1).
    pub sort_options: SortOptions,
    /// The directory view mode of a new pane (R-2, D-2).
    pub view_mode: ViewMode,
    /// The enabled `Details` columns of a new pane (R-3, D-2).
    pub details_columns: Vec<DetailsColumn>,
}

impl Default for PaneDefaults {
    fn default() -> Self {
        Self {
            show_hidden: false,
            sort: SortKey::Name,
            reverse: false,
            sort_options: SortOptions::default(),
            view_mode: ViewMode::Details,
            details_columns: vec![DetailsColumn::Size, DetailsColumn::Modified],
        }
    }
}

/// One cached directory slice of the Miller `Columns` view (R-4).
#[derive(Clone, Debug, PartialEq)]
pub struct ColumnSlice {
    pub at: Location,
    pub listing: Listing,
    pub cursor: usize,
}

/// Map one config sort name to a pane sort key (R-6).
pub fn sort_key_from(name: bower_config::SortName) -> SortKey {
    match name {
        bower_config::SortName::Name => SortKey::Name,
        bower_config::SortName::Size => SortKey::Size,
        bower_config::SortName::Mtime => SortKey::Mtime,
        bower_config::SortName::Ext => SortKey::Ext,
    }
}

#[derive(Clone, Debug)]
/// The state of one pane (design section 3.4, R-12).
pub struct Pane {
    pub id: PaneId,
    pub at: Location,
    pub listing: Listing,
    /// Every row of the last read. `listing.entries` holds the drawn rows
    /// (R-32, R-33, R-35).
    pub full: Arc<[Entry]>,
    pub cursor: usize,
    pub scroll: f32,
    pub sort: SortKey,
    pub reverse: bool,
    /// The optional sort behaviours of the pane (R-3, A-1).
    pub sort_options: SortOptions,
    pub filter: Option<Glob>,
    pub show_hidden: bool,
    /// The directory view mode of this pane (R-2, D-2).
    pub view_mode: ViewMode,
    /// The enabled `Details` columns of this pane (R-3, D-2).
    pub details_columns: Vec<DetailsColumn>,
    /// The cached ancestor and child slices of the `Columns` view (R-4).
    pub columns_trail: Vec<ColumnSlice>,
    /// The selected item of the breadcrumb line (R-12).
    pub breadcrumb_cursor: usize,
    pub history: DirHistory,
    /// The last eight listings, for an instant paint on a back step (R-10).
    pub back_stack: Vec<Listing>,
    /// True while the pane reads through the elevated storage (R-103, R-108).
    ///
    /// This flag stays in memory only. The session file never stores it
    /// (AG-12).
    pub root: bool,
}

impl Pane {
    /// One pane with its id, initial listing, and the view defaults (R-6).
    pub fn with_defaults(id: PaneId, listing: Listing, defaults: PaneDefaults) -> Self {
        let full = Arc::clone(&listing.entries);
        let mut pane = Self {
            id,
            at: listing.at.clone(),
            listing,
            full,
            cursor: 0,
            scroll: 0.0,
            sort: defaults.sort,
            reverse: defaults.reverse,
            sort_options: defaults.sort_options,
            filter: None,
            show_hidden: defaults.show_hidden,
            view_mode: defaults.view_mode,
            details_columns: defaults.details_columns,
            columns_trail: Vec::new(),
            breadcrumb_cursor: 0,
            history: DirHistory::default(),
            back_stack: Vec::new(),
            root: false,
        };
        // The drawn rows follow `show_hidden` from the first frame, so the dot
        // key reveals the hidden entries (R-35).
        pane.resort();
        pane
    }

    /// One pane with its id and initial listing.
    pub fn new(id: PaneId, listing: Listing) -> Self {
        Self::with_defaults(id, listing, PaneDefaults::default())
    }

    /// The entry under the cursor.
    pub fn current(&self) -> Option<&Entry> {
        self.listing.get(self.cursor)
    }

    /// Build the drawn rows from the last read (R-32, R-33, R-35).
    ///
    /// `full` keeps every row of the read, so a hidden toggle and an empty
    /// pattern give the rows back. A hidden row drops when `show_hidden` is
    /// false, and a row that the glob rejects drops. The sort runs last.
    pub fn resort(&mut self) {
        let mut rows: Vec<Entry> = self
            .full
            .iter()
            .filter(|entry| self.show_hidden || !entry.hidden)
            .filter(|entry| self.filter.as_ref().is_none_or(|glob| glob.matches(entry)))
            .cloned()
            .collect();
        sort_entries_with(&mut rows, self.sort, self.reverse, self.sort_options);
        self.listing.entries = Arc::from(rows);
        self.clamp_cursor();
    }

    /// Toggle one `Details` column and report its new state (R-3).
    ///
    /// The enabled columns keep the enum order of [`DetailsColumn`].
    pub fn toggle_details_column(&mut self, column: DetailsColumn) -> bool {
        if let Some(index) = self
            .details_columns
            .iter()
            .position(|enabled| *enabled == column)
        {
            self.details_columns.remove(index);
            return false;
        }
        let rank = |enabled: DetailsColumn| match enabled {
            DetailsColumn::Size => 0,
            DetailsColumn::Modified => 1,
            DetailsColumn::Permissions => 2,
            DetailsColumn::Owner => 3,
            DetailsColumn::Group => 4,
            DetailsColumn::Type => 5,
        };
        let at = self
            .details_columns
            .iter()
            .position(|enabled| rank(*enabled) > rank(column))
            .unwrap_or(self.details_columns.len());
        self.details_columns.insert(at, column);
        true
    }

    /// Keep the cursor inside the row count.
    pub fn clamp_cursor(&mut self) {
        self.cursor = self.listing.clamp_cursor(self.cursor);
    }

    /// Move the directory and record the jump in the history (R-10).
    pub fn move_to(&mut self, to: Location, listing: Listing) {
        self.history.visit(self.at.clone());
        self.full = Arc::clone(&listing.entries);
        self.back_stack
            .push(std::mem::replace(&mut self.listing, listing));
        if self.back_stack.len() > 8 {
            self.back_stack.remove(0);
        }
        self.at = to;
        self.cursor = 0;
        self.scroll = 0.0;
        // A new directory read passes the hidden flag, the sort key, and the
        // filter before the frame draws it (R-33, R-35).
        self.resort();
    }

    /// Step back in the history. Returns the place to read.
    pub fn step_back(&mut self) -> Option<Location> {
        let current = self.at.clone();
        self.history.back(current)
    }

    /// Step forward in the history. Returns the place to read.
    pub fn step_forward(&mut self) -> Option<Location> {
        let current = self.at.clone();
        self.history.forward(current)
    }
}

#[derive(Clone, Debug)]
/// One tab: one pane tree and one focus (D-13).
pub struct Tab {
    pub id: TabId,
    pub root: Node,
    pub panes: BTreeMap<PaneId, Pane>,
    pub focus: PaneId,
    pub title: String,
    /// The SSH sessions that this tab owns, keyed by session id (R-5, D-13).
    pub ssh_sessions: HashMap<SshSession, SshSessionEntry>,
}

impl Tab {
    /// A tab with one pane.
    pub fn new(id: TabId, pane: Pane) -> Self {
        let focus = pane.id;
        let title = pane
            .at
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "/".to_string());
        let mut panes = BTreeMap::new();
        panes.insert(focus, pane);
        Self {
            id,
            root: Node::Leaf(focus),
            panes,
            focus,
            title,
            ssh_sessions: HashMap::new(),
        }
    }

    /// The number of panes in the tab.
    pub fn len(&self) -> usize {
        self.panes.len()
    }

    /// True when the tab holds no pane.
    pub fn is_empty(&self) -> bool {
        self.panes.is_empty()
    }

    /// The pane that holds the focus.
    pub fn focused(&self) -> Option<&Pane> {
        self.panes.get(&self.focus)
    }

    /// The pane that holds the focus, for a change.
    pub fn focused_mut(&mut self) -> Option<&mut Pane> {
        self.panes.get_mut(&self.focus)
    }

    /// Split the focused pane. A second split fails (R-15, D-9).
    pub fn split(&mut self, axis: Axis, ratio: f32) -> Result<PaneId> {
        if self.panes.len() >= 2 {
            return Err(BowerError::new(
                ErrorKind::Conflict,
                "the first release holds two panes",
            ));
        }
        let focused = self
            .panes
            .get(&self.focus)
            .cloned()
            .ok_or_else(|| BowerError::new(ErrorKind::NotFound, "the focused pane is gone"))?;
        let new_id = PaneId(focused.id.0 + 1);
        let mut sibling = focused.clone();
        sibling.id = new_id;
        sibling.at = focused.at.clone();
        sibling.listing = Listing::empty(focused.at.clone(), focused.listing.generation);
        sibling.history = DirHistory::default();
        sibling.back_stack.clear();
        sibling.cursor = 0;
        sibling.columns_trail.clear();
        sibling.breadcrumb_cursor = 0;
        self.panes.insert(new_id, sibling);
        self.root.split(self.focus, new_id, axis, ratio);
        Ok(new_id)
    }

    /// Swap the two panes of the tab (R-11).
    ///
    /// Each pane keeps its listing, its cursor, and its history. The tree
    /// swaps the two leaves, and the focus stays on its pane.
    pub fn swap_panes(&mut self) -> bool {
        match &mut self.root {
            Node::Split { first, second, .. } => {
                std::mem::swap(first, second);
                true
            }
            Node::Leaf(_) => false,
        }
    }

    /// Close one pane and give its space to the other (R-16).
    pub fn close(&mut self, id: PaneId) -> Result<()> {
        if self.panes.len() < 2 {
            return Err(BowerError::new(
                ErrorKind::Conflict,
                "the last pane stays open",
            ));
        }
        if !self.panes.contains_key(&id) {
            return Err(BowerError::new(ErrorKind::NotFound, "the pane is gone"));
        }
        self.panes.remove(&id);
        self.root.remove(id);
        if self.focus == id {
            self.focus = *self
                .panes
                .keys()
                .next()
                .expect("one pane stays after a close");
        }
        Ok(())
    }

    /// Move the focus across the split that holds it (R-13).
    pub fn focus_step(&mut self, crossing: Crossing, forward: bool) -> bool {
        let Some(axis) = self.root.axis_of(self.focus) else {
            return false;
        };
        if axis.crossing() != crossing {
            return false;
        }
        let leaves = self.root.leaves();
        let Some(index) = leaves.iter().position(|id| *id == self.focus) else {
            return false;
        };
        // The split answers only a step that has a pane on that side, so the
        // region walk takes the edge (R-13).
        let other = if forward {
            leaves.get(index + 1)
        } else {
            index.checked_sub(1).and_then(|at| leaves.get(at))
        };
        let Some(other) = other else {
            return false;
        };
        self.focus = *other;
        true
    }

    /// The share of the first pane.
    pub fn ratio(&self) -> f32 {
        match &self.root {
            Node::Split { ratio, .. } => *ratio,
            Node::Leaf(_) => 1.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pane(id: u64) -> Pane {
        let at = Location::new_local("/tmp");
        Pane::new(PaneId(id), Listing::empty(at, 0))
    }

    fn tab() -> Tab {
        Tab::new(TabId(1), pane(1))
    }

    /// One listing of `names` in `/tmp`.
    fn listing(names: &[&str]) -> Listing {
        Listing {
            at: Location::new_local("/tmp"),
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

    /// The drawn names of one pane.
    fn names(pane: &Pane) -> Vec<String> {
        pane.listing
            .entries
            .iter()
            .map(|entry| entry.name_lossy().into_owned())
            .collect()
    }

    #[test]
    fn one_split_makes_two_leaves() {
        let mut tab = tab();
        let new_id = tab.split(Axis::Horizontal, 0.5).unwrap();
        assert_eq!(tab.root.leaves(), vec![PaneId(1), new_id]);
        assert_eq!(tab.len(), 2);
        assert_eq!(tab.ratio(), 0.5);
    }

    #[test]
    fn a_second_split_fails() {
        let mut tab = tab();
        tab.split(Axis::Horizontal, 0.5).unwrap();
        let error = tab.split(Axis::Vertical, 0.5).unwrap_err();
        assert_eq!(error.kind, ErrorKind::Conflict);
        assert_eq!(tab.len(), 2);
    }

    #[test]
    fn a_close_gives_the_space_back() {
        let mut tab = tab();
        let new_id = tab.split(Axis::Vertical, 0.5).unwrap();
        tab.close(new_id).unwrap();
        assert_eq!(tab.len(), 1);
        assert_eq!(tab.root, Node::Leaf(PaneId(1)));
        assert_eq!(tab.focus, PaneId(1));
    }

    #[test]
    fn the_last_pane_stays_open() {
        let mut tab = tab();
        let error = tab.close(PaneId(1)).unwrap_err();
        assert_eq!(error.kind, ErrorKind::Conflict);
    }

    #[test]
    fn the_ratio_is_clamped() {
        let mut tab = tab();
        tab.split(Axis::Horizontal, 4.0).unwrap();
        assert_eq!(tab.ratio(), 0.9);
    }

    #[test]
    fn the_focus_crosses_its_own_axis_only() {
        let mut tab = tab();
        let new_id = tab.split(Axis::Horizontal, 0.5).unwrap();
        assert!(!tab.focus_step(Crossing::UpDown, true));
        assert!(tab.focus_step(Crossing::LeftRight, true));
        assert_eq!(tab.focus, new_id);
        assert!(!tab.focus_step(Crossing::LeftRight, true));
        assert_eq!(tab.focus, new_id);
        assert!(tab.focus_step(Crossing::LeftRight, false));
        assert_eq!(tab.focus, PaneId(1));
        assert!(!tab.focus_step(Crossing::LeftRight, false));
    }

    #[test]
    fn a_jump_records_the_history_and_the_back_cache() {
        let mut pane = pane(1);
        let next = Location::new_local("/var");
        pane.move_to(next.clone(), Listing::empty(next, 1));
        assert_eq!(pane.history.back_len(), 1);
        assert_eq!(pane.back_stack.len(), 1);
        assert_eq!(pane.cursor, 0);
        assert_eq!(pane.step_back().unwrap().path, std::path::Path::new("/tmp"));
    }

    #[test]
    fn a_hidden_toggle_gives_every_row_back() {
        let mut pane = Pane::new(PaneId(1), listing(&["a", ".b"]));
        pane.resort();
        assert_eq!(names(&pane), ["a"]);
        pane.show_hidden = true;
        pane.resort();
        assert_eq!(names(&pane), [".b", "a"]);
    }

    #[test]
    fn a_filter_drops_a_row_and_an_empty_pattern_gives_it_back() {
        let mut pane = Pane::new(PaneId(1), listing(&["a.txt", "b.rs"]));
        pane.filter = Some(Glob::parse("*.txt").expect("the pattern parses"));
        pane.resort();
        assert_eq!(names(&pane), ["a.txt"]);
        pane.filter = None;
        pane.resort();
        assert_eq!(names(&pane), ["a.txt", "b.rs"]);
    }

    #[test]
    fn a_reverse_flips_the_sorted_rows() {
        let mut pane = Pane::new(PaneId(1), listing(&["a", "b"]));
        pane.reverse = true;
        pane.resort();
        assert_eq!(names(&pane), ["b", "a"]);
    }

    #[test]
    fn with_defaults_applies_hidden_sort_and_reverse() {
        let mut small = Entry::file("small");
        small.size = 1;
        let mut big = Entry::file("big");
        big.size = 3;
        let hidden = Entry::file(".hidden");
        let listing = Listing {
            at: Location::new_local("/tmp"),
            entries: Arc::from(vec![small, big, hidden]),
            generation: 0,
            readable: true,
            truncated: false,
        };
        let defaults = PaneDefaults {
            show_hidden: true,
            sort: SortKey::Size,
            reverse: true,
            sort_options: SortOptions::default(),
            view_mode: ViewMode::Icons,
            details_columns: vec![DetailsColumn::Size, DetailsColumn::Permissions],
        };
        let pane = Pane::with_defaults(PaneId(1), listing, defaults);
        assert!(pane.show_hidden);
        assert_eq!(pane.sort, SortKey::Size);
        assert!(pane.reverse);
        assert_eq!(pane.view_mode, ViewMode::Icons);
        assert_eq!(
            pane.details_columns,
            vec![DetailsColumn::Size, DetailsColumn::Permissions]
        );
        assert_eq!(names(&pane), ["big", "small", ".hidden"]);
    }

    #[test]
    fn with_defaults_applies_the_sort_options() {
        let mut zero = Entry::file("file10");
        zero.size = 1;
        let mut two = Entry::file("file2");
        two.size = 1;
        let mut upper = Entry::file("Beta");
        upper.size = 1;
        let mut dir = Entry::file("alpha");
        dir.kind = bower_shared::Kind::Dir;
        dir.size = 1;
        let listing = Listing {
            at: Location::new_local("/tmp"),
            entries: Arc::from(vec![zero, two, upper, dir]),
            generation: 0,
            readable: true,
            truncated: false,
        };
        let defaults = PaneDefaults {
            show_hidden: false,
            sort: SortKey::Name,
            reverse: false,
            sort_options: SortOptions {
                dirs_first: true,
                natural: true,
                case_insensitive: true,
            },
            view_mode: ViewMode::Details,
            details_columns: vec![DetailsColumn::Size, DetailsColumn::Modified],
        };
        let pane = Pane::with_defaults(PaneId(1), listing, defaults.clone());
        assert_eq!(pane.sort_options, defaults.sort_options);
        assert_eq!(names(&pane), ["alpha", "Beta", "file2", "file10"]);
    }

    #[test]
    fn the_details_columns_toggle_keep_the_enum_order() {
        let mut pane = Pane::new(PaneId(1), Listing::empty(Location::new_local("/tmp"), 0));
        assert_eq!(
            pane.details_columns,
            vec![DetailsColumn::Size, DetailsColumn::Modified]
        );
        let with_permissions = vec![
            DetailsColumn::Size,
            DetailsColumn::Modified,
            DetailsColumn::Permissions,
        ];
        assert!(pane.toggle_details_column(DetailsColumn::Permissions));
        assert_eq!(pane.details_columns, with_permissions);
        assert!(!pane.toggle_details_column(DetailsColumn::Size));
        assert_eq!(
            pane.details_columns,
            vec![DetailsColumn::Modified, DetailsColumn::Permissions]
        );
        assert!(pane.toggle_details_column(DetailsColumn::Size));
        assert_eq!(pane.details_columns, with_permissions);
    }

    #[test]
    fn a_new_pane_starts_with_the_default_view_mode_and_columns() {
        let pane = pane(1);
        assert_eq!(pane.view_mode, ViewMode::Details);
        assert_eq!(
            pane.details_columns,
            vec![DetailsColumn::Size, DetailsColumn::Modified]
        );
        assert!(pane.columns_trail.is_empty());
        assert_eq!(pane.breadcrumb_cursor, 0);
    }

    #[test]
    fn a_split_pane_inherits_the_view_mode_and_starts_with_no_trail() {
        let mut tab = tab();
        {
            let pane = tab.panes.get_mut(&PaneId(1)).expect("the first pane");
            pane.view_mode = ViewMode::Columns;
            pane.details_columns = vec![DetailsColumn::Size];
            pane.columns_trail = vec![ColumnSlice {
                at: Location::new_local("/tmp"),
                listing: Listing::empty(Location::new_local("/tmp"), 0),
                cursor: 0,
            }];
            pane.breadcrumb_cursor = 2;
        }
        let new_id = tab.split(Axis::Vertical, 0.5).unwrap();
        let sibling = tab.panes.get(&new_id).expect("the split pane");
        assert_eq!(sibling.view_mode, ViewMode::Columns);
        assert_eq!(sibling.details_columns, vec![DetailsColumn::Size]);
        assert!(sibling.columns_trail.is_empty());
        assert_eq!(sibling.breadcrumb_cursor, 0);
    }

    #[test]
    fn the_sort_name_maps_to_the_pane_sort_key() {
        assert_eq!(sort_key_from(bower_config::SortName::Name), SortKey::Name);
        assert_eq!(sort_key_from(bower_config::SortName::Size), SortKey::Size);
        assert_eq!(sort_key_from(bower_config::SortName::Mtime), SortKey::Mtime);
        assert_eq!(sort_key_from(bower_config::SortName::Ext), SortKey::Ext);
    }
}
