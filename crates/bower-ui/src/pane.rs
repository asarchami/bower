//! The pane view: one virtualized list of the rows of one directory
//! (design section 5, R-2, N-2).

use std::ops::Range;
use std::sync::Arc;
use std::time::SystemTime;

use bower_config::LineMode;
use bower_core::Pane;
use bower_shared::Entry;

use crate::gpui_prelude::component::IndexPath;
use crate::gpui_prelude::component::list::{List, ListDelegate, ListItem, ListState};
use crate::gpui_prelude::{
    App, AppContext, Context, Entity, IntoElement, ParentElement, Styled, Window, div, px,
};

/// The height of one row, in logical pixels.
pub const ROW_HEIGHT: f32 = 22.0;

/// The rows that one viewport shows, with the overscan of the kit.
///
/// The list draws only this range, so a 100 000 row directory builds about
/// forty rows per frame (N-2).
pub fn visible_rows(scroll: f32, height: f32, row_height: f32, len: usize) -> Range<usize> {
    if len == 0 || row_height <= 0.0 || height <= 0.0 {
        return 0..0;
    }
    let first = (scroll / row_height).floor().max(0.0) as usize;
    let count = (height / row_height).ceil() as usize + 1;
    let first = first.min(len);
    let last = (first + count).min(len);
    first..last
}

/// A byte count with its unit, for the size column (design section 5).
pub fn size_label(bytes: u64) -> String {
    const UNITS: [&str; 6] = ["B", "KiB", "MiB", "GiB", "TiB", "PiB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

/// A short age, for the time column (design section 5).
pub fn age_label(now: SystemTime, modified: Option<SystemTime>) -> String {
    let Some(modified) = modified else {
        return String::new();
    };
    let Ok(age) = now.duration_since(modified) else {
        return "now".to_string();
    };
    let seconds = age.as_secs();
    if seconds < 60 {
        format!("{seconds}s")
    } else if seconds < 3_600 {
        format!("{}m", seconds / 60)
    } else if seconds < 86_400 {
        format!("{}h", seconds / 3_600)
    } else {
        format!("{}d", seconds / 86_400)
    }
}

/// The text of one row, for the current column mode (R-35).
pub struct RowSource {
    pub entries: Arc<[Entry]>,
    pub linemode: LineMode,
    pub cursor: usize,
    pub marked: Vec<bool>,
}

impl RowSource {
    pub fn new(pane: &Pane, linemode: LineMode, marked: Vec<bool>) -> Self {
        Self {
            entries: pane.listing.entries.clone(),
            linemode,
            cursor: pane.cursor,
            marked,
        }
    }

    pub fn count(&self) -> usize {
        self.entries.len()
    }

    pub fn entry(&self, index: usize) -> Option<&Entry> {
        self.entries.get(index)
    }

    pub fn is_marked(&self, index: usize) -> bool {
        self.marked.get(index).copied().unwrap_or(false)
    }

    /// The extra column text of one row.
    pub fn columns(&self, index: usize) -> Option<String> {
        let entry = self.entry(index)?;
        match self.linemode {
            LineMode::Name => None,
            LineMode::Permissions => Some(entry.perms.map(|p| p.symbols()).unwrap_or_default()),
            LineMode::Size => Some(size_label(entry.size)),
            LineMode::Time => Some(age_label(SystemTime::now(), entry.modified)),
        }
    }

    /// The screen reader name of one row (design section 14).
    pub fn label(&self, index: usize) -> String {
        let Some(entry) = self.entry(index) else {
            return String::new();
        };
        match self.columns(index) {
            Some(columns) if !columns.is_empty() => {
                format!("{} {columns}", entry.name_lossy())
            }
            _ => entry.name_lossy().into_owned(),
        }
    }
}

/// The list delegate of one pane. The row set stays stable across a frame.
pub struct PaneDelegate {
    pub source: RowSource,
    pub selected: Option<usize>,
}

impl ListDelegate for PaneDelegate {
    type Item = ListItem;

    fn items_count(&self, _section: usize, _cx: &App) -> usize {
        self.source.count()
    }

    fn render_item(
        &mut self,
        ix: IndexPath,
        _window: &mut Window,
        _cx: &mut Context<ListState<Self>>,
    ) -> Option<Self::Item> {
        let index = ix.row;
        let entry = self.source.entry(index)?;
        let label = self.source.label(index);
        let mut row = ListItem::new(("row", index))
            .accessibility_label(label)
            .selected(Some(index) == self.selected)
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap(px(6.0))
                    .child(entry.name_lossy().into_owned()),
            );
        if let Some(columns) = self.source.columns(index) {
            row = row.child(div().child(columns));
        }
        if self.source.is_marked(index) {
            row = row.child(div().child("*"));
        }
        Some(row)
    }

    fn set_selected_index(
        &mut self,
        ix: Option<IndexPath>,
        _window: &mut Window,
        _cx: &mut Context<ListState<Self>>,
    ) {
        self.selected = ix.map(|path| path.row);
    }
}

/// The pane view: one list over one listing.
pub struct PaneView {
    pub rows: RowSource,
}

impl PaneView {
    pub fn new(pane: &Pane, linemode: LineMode, marked: Vec<bool>) -> Self {
        Self {
            rows: RowSource::new(pane, linemode, marked),
        }
    }

    /// Build the list state for one window.
    pub fn state(
        self,
        window: &mut Window,
        cx: &mut Context<ListState<PaneDelegate>>,
    ) -> Entity<ListState<PaneDelegate>> {
        let selected = Some(self.rows.cursor);
        let delegate = PaneDelegate {
            source: self.rows,
            selected,
        };
        cx.new(|cx| ListState::new(delegate, window, cx))
    }

    /// The list element for one pane.
    pub fn element(state: &Entity<ListState<PaneDelegate>>) -> impl IntoElement {
        List::new(state)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bower_shared::{Listing, Location};
    use std::sync::Arc;

    fn entry(name: &str, size: u64) -> Entry {
        let mut entry = Entry::file(name);
        entry.size = size;
        entry.modified = Some(std::time::SystemTime::now());
        entry
    }

    fn source(count: usize, linemode: LineMode) -> RowSource {
        let at = Location::new_local("/tmp");
        let entries: Vec<Entry> = (0..count)
            .map(|i| entry(&format!("file{i:06}.txt"), i as u64))
            .collect();
        let _ = Listing::empty(at, 0);
        RowSource {
            entries: Arc::from(entries),
            linemode,
            cursor: 0,
            marked: Vec::new(),
        }
    }

    #[test]
    fn a_large_directory_builds_a_small_window() {
        let rows = visible_rows(0.0, 880.0, ROW_HEIGHT, 100_000);
        assert_eq!(rows.len(), 41);
        assert_eq!(rows.start, 0);
        let scrolled = visible_rows(220.0, 880.0, ROW_HEIGHT, 100_000);
        assert_eq!(scrolled.start, 10);
        assert!(scrolled.len() <= 42);
        assert_eq!(visible_rows(0.0, 0.0, ROW_HEIGHT, 100), 0..0);
    }

    #[test]
    fn the_row_source_counts_every_entry() {
        let rows = source(100_000, LineMode::Name);
        assert_eq!(rows.count(), 100_000);
        assert_eq!(rows.label(0), "file000000.txt");
        assert!(!rows.is_marked(3));
    }

    #[test]
    fn each_column_mode_adds_its_text() {
        let mut rows = source(3, LineMode::Size);
        assert_eq!(rows.columns(2).as_deref(), Some("2 B"));
        rows.linemode = LineMode::Permissions;
        assert!(rows.columns(0).unwrap().is_empty() || rows.columns(0).unwrap().len() == 9);
        rows.linemode = LineMode::Time;
        assert!(!rows.columns(0).unwrap().is_empty());
        rows.linemode = LineMode::Name;
        assert!(rows.columns(0).is_none());
    }

    #[test]
    fn a_size_carries_its_unit() {
        assert_eq!(size_label(0), "0 B");
        assert_eq!(size_label(512), "512 B");
        assert_eq!(size_label(1536), "1.5 KiB");
        assert_eq!(size_label(2 * 1024 * 1024), "2.0 MiB");
    }

    #[test]
    fn an_age_reads_in_its_largest_unit() {
        let now = SystemTime::now();
        let at = |seconds: u64| Some(now - std::time::Duration::from_secs(seconds));
        assert_eq!(age_label(now, at(5)), "5s");
        assert_eq!(age_label(now, at(90)), "1m");
        assert_eq!(age_label(now, at(7_300)), "2h");
        assert_eq!(age_label(now, at(3 * 86_400)), "3d");
        assert_eq!(age_label(now, None), "");
    }

    #[test]
    fn a_marked_row_reads_true() {
        let mut rows = source(4, LineMode::Name);
        rows.marked = vec![false, true, false, false];
        assert!(rows.is_marked(1));
        assert!(!rows.is_marked(0));
        assert!(!rows.is_marked(99));
    }
}
