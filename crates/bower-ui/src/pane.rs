//! The pane view: one virtualized list of the rows of one directory
//! (design section 5, R-2, N-2).

use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;
use std::time::SystemTime;

use bower_config::{LineMode, Theme};
use bower_core::Pane;
use bower_shared::{Entry, Kind, Location};

use crate::accessibility;
use crate::colour::token;
use crate::gpui_prelude::component::IndexPath;
use crate::gpui_prelude::component::list::{List, ListDelegate, ListItem, ListState};
use crate::gpui_prelude::{
    App, AppContext, Context, Entity, IntoElement, ParentElement, Styled, Window, div, px,
};

/// The height of one row at the default text size, in logical pixels.
pub const ROW_HEIGHT: f32 = 22.0;

/// The height of one row for a theme, in logical pixels.
///
/// The text size of the theme sets the height, and 9.0 remains for the space
/// above and below the text.
pub fn row_height(theme: &Theme) -> f32 {
    theme.text.size + 9.0
}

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

// The size text and the short age live in `bower-shared`, so a row and the
// preview panel render one value the same way (R-17, R-35). The re-export
// keeps the wave 2 path.
pub use bower_shared::format::{age_label, size_label};

/// The cut or copy flag of one row (R-109).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClipFlag {
    Cut,
    Copy,
}

/// The text of one row, for the current column mode (R-35).
pub struct RowSource {
    pub entries: Arc<[Entry]>,
    pub linemode: LineMode,
    pub cursor: usize,
    pub marked: Vec<bool>,
    /// The computed folder sizes by location (R-126).
    pub sizes: HashMap<Location, u64>,
    /// The location of the pane, for the row path (R-126).
    pub at: Location,
    /// The cut or copy flag of each row (R-109).
    pub clip: Vec<Option<ClipFlag>>,
}

impl RowSource {
    pub fn new(
        pane: &Pane,
        linemode: LineMode,
        marked: Vec<bool>,
        sizes: HashMap<Location, u64>,
        at: Location,
    ) -> Self {
        Self {
            entries: pane.listing.entries.clone(),
            linemode,
            cursor: pane.cursor,
            marked,
            sizes,
            at,
            clip: Vec::new(),
        }
    }

    /// Add the cut or copy flag of each row (R-109).
    pub fn with_clip(mut self, clip: Vec<Option<ClipFlag>>) -> Self {
        self.clip = clip;
        self
    }

    /// The cut or copy flag of one row (R-109).
    pub fn clip_at(&self, index: usize) -> Option<ClipFlag> {
        self.clip.get(index).copied().flatten()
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

    /// The size text of one entry (R-126).
    ///
    /// A directory that the map holds shows its computed folder size. Each
    /// other entry shows its own size.
    pub fn size_text(&self, entry: &Entry) -> String {
        if entry.kind == Kind::Dir
            && let Some(size) = self.sizes.get(&self.at.join(&entry.name))
        {
            return size_label(*size);
        }
        size_label(entry.size)
    }

    /// The extra column text of one row.
    pub fn columns(&self, index: usize) -> Option<String> {
        let entry = self.entry(index)?;
        match self.linemode {
            LineMode::Name => None,
            LineMode::Permissions => Some(entry.perms.map(|p| p.symbols()).unwrap_or_default()),
            LineMode::Size => Some(self.size_text(entry)),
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
    pub theme: Theme,
    /// True when the pane holds the app focus (D-55).
    pub focused: bool,
    /// The row under the pointer (D-57).
    pub hover: Option<usize>,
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
        let marked = self.source.is_marked(index);
        let clip = self.source.clip_at(index);
        // The app cursor names the current row. The kit selection is separate,
        // because an unfocused pane holds no kit selection (D-57).
        let current = index == self.source.cursor;
        let label = accessibility::row_label(&self.source.label(index), marked, current);
        let theme = &self.theme;
        let text = token(theme, "row", "name");
        let meta = token(theme, "row", "meta");
        let accent = token(theme, "palette", "accent");
        // One element holds the row, so the kit hover, the cursor tint, and the
        // surface meet at the same edge (D-57).
        // The kit paints the selected row from `list_active`, and the root
        // sets that token to the cursor tint. The row paints the other states
        // itself, so two layers never stack (D-57).
        let background = if (current && !self.focused) || marked || clip.is_some() {
            token(theme, "row", "marked_bg")
        } else {
            token(theme, "region", "pane_bg")
        };
        let row = ListItem::new(("row", index))
            .accessibility_label(label)
            .h(px(row_height(theme)))
            .text_size(px(theme.text.size))
            .text_color(text)
            .bg(background)
            .selected(current && self.focused)
            .border_l(px(2.0))
            .border_color(if current && self.focused {
                accent
            } else {
                background
            })
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.0))
                    .w_full()
                    .text_color(text)
                    // A mark shows as a dot in a fixed column, so the text
                    // layout stays stable (R-25).
                    .child(div().w(px(10.0)).text_color(accent).child(if marked {
                        "●"
                    } else {
                        ""
                    }))
                    .child(
                        div()
                            .w(px(14.0))
                            .text_color(token(
                                theme,
                                "icon",
                                &bower_shared::icon::kind_icon(entry).to_string(),
                            ))
                            .child(crate::icons::entry_icon(entry)),
                    )
                    // A cut or copy item shows one short tag right after the
                    // icon, so the tag stays visible (R-109).
                    .child(
                        div().text_color(accent).child(match clip {
                            Some(ClipFlag::Cut) => "cut",
                            Some(ClipFlag::Copy) => "copy",
                            None => "",
                        }),
                    )
                    .child(div().flex_1().overflow_hidden().child(if entry.hidden {
                        div()
                            .text_color(token(theme, "row", "hidden"))
                            .child(entry.name_lossy().into_owned())
                    } else {
                        div().child(entry.name_lossy().into_owned())
                    }))
                    .child(match self.source.columns(index) {
                        Some(columns) => div().text_color(meta).child(columns),
                        None => div(),
                    }),
            );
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
    pub theme: Theme,
    pub focused: bool,
}

impl PaneView {
    pub fn new(
        pane: &Pane,
        linemode: LineMode,
        marked: Vec<bool>,
        clip: Vec<Option<ClipFlag>>,
        sizes: HashMap<Location, u64>,
        at: Location,
        theme: Theme,
        focused: bool,
    ) -> Self {
        Self {
            rows: RowSource::new(pane, linemode, marked, sizes, at).with_clip(clip),
            theme,
            focused,
        }
    }

    /// Build the list state for one window.
    pub fn state(
        self,
        window: &mut Window,
        cx: &mut impl AppContext,
    ) -> Entity<ListState<PaneDelegate>> {
        let selected = Some(self.rows.cursor);
        let delegate = PaneDelegate {
            source: self.rows,
            selected,
            theme: self.theme,
            focused: self.focused,
            hover: None,
        };
        // A press on a row sets the kit selection, and the root mirrors that
        // selection into the app cursor (R-72, D-47).
        cx.new(|cx| ListState::new(delegate, window, cx).selectable(true))
    }

    /// The list element for one pane.
    pub fn element(state: &Entity<ListState<PaneDelegate>>) -> impl IntoElement {
        List::new(state)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bower_shared::{Listing, Location, PaneId};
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
        let _ = Listing::empty(at.clone(), 0);
        RowSource {
            entries: Arc::from(entries),
            linemode,
            cursor: 0,
            marked: Vec::new(),
            sizes: HashMap::new(),
            at,
            clip: Vec::new(),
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
    fn a_row_holds_the_theme_text_and_the_row_space() {
        let theme = Theme::default();
        assert_eq!(row_height(&theme), ROW_HEIGHT);
        let mut larger = theme.clone();
        larger.text.size = 15.0;
        assert_eq!(row_height(&larger), 24.0);
    }

    #[test]
    fn a_pane_view_keeps_the_theme_that_it_receives() {
        let at = Location::new_local("/tmp");
        let listing = Listing {
            at,
            entries: Arc::from(vec![entry("alpha.txt", 0)]),
            generation: 0,
            readable: true,
            truncated: false,
        };
        let pane = Pane::new(PaneId(1), listing);
        let theme = Theme::default();
        let view = PaneView::new(
            &pane,
            LineMode::Name,
            Vec::new(),
            Vec::new(),
            HashMap::new(),
            Location::new_local("/tmp"),
            theme.clone(),
            true,
        );
        assert_eq!(view.theme, theme);
        assert_eq!(view.rows.count(), 1);
    }

    #[test]
    fn the_row_source_counts_every_entry() {
        let rows = source(100_000, LineMode::Name);
        assert_eq!(rows.count(), 100_000);
        assert_eq!(rows.label(0), "file000000.txt");
        assert!(!rows.is_marked(3));
    }

    #[test]
    fn a_directory_row_shows_its_computed_size() {
        let at = Location::new_local("/tmp");
        let mut folder = Entry::file("sub");
        folder.kind = Kind::Dir;
        folder.size = 0;
        let mut file = Entry::file("notes.txt");
        file.size = 512;
        let listing = Listing {
            at: at.clone(),
            entries: Arc::from(vec![folder, file]),
            generation: 0,
            readable: true,
            truncated: false,
        };
        let pane = Pane::new(PaneId(1), listing);
        let mut sizes = HashMap::new();
        sizes.insert(at.join("sub"), 2048);
        let rows = RowSource::new(&pane, LineMode::Size, Vec::new(), sizes, at);
        let folder_index = rows
            .entries
            .iter()
            .position(|entry| entry.name_lossy() == "sub")
            .expect("the listing holds the folder");
        let file_index = rows
            .entries
            .iter()
            .position(|entry| entry.name_lossy() == "notes.txt")
            .expect("the listing holds the file");
        assert_eq!(rows.columns(folder_index).as_deref(), Some("2.0 KiB"));
        assert_eq!(rows.columns(file_index).as_deref(), Some("512 B"));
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
