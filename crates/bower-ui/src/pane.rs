//! The pane view: one virtualized list of the rows of one directory
//! (design section 5, R-2, N-2).

use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;
use std::time::{Instant, SystemTime};

use bower_config::{LineMode, Theme};
use bower_core::{NameQuery, Pane, START_PX, match_indices};
use bower_shared::format::stamp_label;
use bower_shared::{Entry, Kind, Location, PaneId};

use crate::accessibility;
use crate::drag_ui::DragMods;
use crate::gpui_prelude::component::IndexPath;
use crate::gpui_prelude::component::list::{List, ListDelegate, ListItem, ListState};
use crate::gpui_prelude::{
    App, AppContext, ClickEvent, Context, Empty, Entity, ExternalDragPayload, FontWeight,
    IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent, ParentElement, Rgba,
    StatefulInteractiveElement, Styled, WeakEntity, Window, div, px,
};
use crate::root::Root;
use crate::surface::ResolvedSurface;

/// The height of one row at the default text size, in logical pixels.
pub const ROW_HEIGHT: f32 = 22.0;

/// The character width of the permissions column of `LineMode::All` (R-4, A-5).
const PERMISSION_COLUMN: usize = 9;
/// The character width of the size column of `LineMode::All` (R-4, A-5).
const SIZE_COLUMN: usize = 10;
/// The character width of the modified column of `LineMode::All` (R-4, A-5).
const MODIFIED_COLUMN: usize = 16;

/// The height of one row from the resolved pane surface, in logical pixels
/// (D-262).
pub fn row_height(style: &ResolvedSurface) -> f32 {
    style.shape.row_height.as_f32()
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// The cut or copy flag of one row (R-109).
pub enum ClipFlag {
    /// The row is staged for a cut (R-109).
    Cut,
    /// The row is staged for a copy (R-109).
    Copy,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// The look of one drop target (R-190).
pub enum DropLook {
    /// The zone accepts the drop.
    Accept,
    /// The zone rejects the drop.
    Reject,
    /// The zone makes a keep-both duplicate.
    Duplicate,
}

/// The text of one row, for the current column mode (R-35).
pub struct RowSource {
    /// The entries of the listing, in draw order.
    pub entries: Arc<[Entry]>,
    /// The column mode of the rows (R-35).
    pub linemode: LineMode,
    /// The cursor row of the pane.
    pub cursor: usize,
    /// The marked state of each row.
    pub marked: Vec<bool>,
    /// The computed folder sizes by location (R-126).
    pub sizes: HashMap<Location, u64>,
    /// The location of the pane, for the row path (R-126).
    pub at: Location,
    /// The Trash origin and deletion metadata by item path (R-9).
    pub trash_meta: HashMap<Location, (Option<Location>, Option<SystemTime>)>,
    /// The cut or copy flag of each row (R-109).
    pub clip: Vec<Option<ClipFlag>>,
    /// The compiled query that marks matching name characters (R-219).
    pub highlight: Option<NameQuery>,
}

/// The inputs of one row source (R-148).
pub struct RowInput<'a> {
    /// The pane that holds the listing and the cursor.
    pub pane: &'a Pane,
    /// The column mode of the rows (R-35).
    pub linemode: LineMode,
    /// The marked state of each row.
    pub marked: Vec<bool>,
    /// The computed folder sizes by location (R-126).
    pub sizes: HashMap<Location, u64>,
    /// The location of the pane, for the row path (R-126).
    pub at: Location,
}

impl RowSource {
    /// Build the row source from one input group (R-148).
    fn from_input(input: RowInput<'_>) -> Self {
        Self {
            entries: input.pane.listing.entries.clone(),
            linemode: input.linemode,
            cursor: input.pane.cursor,
            marked: input.marked,
            sizes: input.sizes,
            at: input.at,
            trash_meta: HashMap::new(),
            clip: Vec::new(),
            highlight: None,
        }
    }

    /// Build one row source from one input group (R-35, R-148).
    pub fn new(input: RowInput<'_>) -> Self {
        Self::from_input(input)
    }

    /// Add the cut or copy flag of each row (R-109).
    pub fn with_clip(mut self, clip: Vec<Option<ClipFlag>>) -> Self {
        self.clip = clip;
        self
    }

    /// Add the Trash metadata that enriches a Trash pane (R-9).
    pub fn with_trash_meta(
        mut self,
        trash_meta: HashMap<Location, (Option<Location>, Option<SystemTime>)>,
    ) -> Self {
        self.trash_meta = trash_meta;
        self
    }

    /// Add the compiled query that marks matching name characters (R-219).
    pub fn with_highlight(mut self, highlight: Option<NameQuery>) -> Self {
        self.highlight = highlight;
        self
    }

    /// The cut or copy flag of one row (R-109).
    pub fn clip_at(&self, index: usize) -> Option<ClipFlag> {
        self.clip.get(index).copied().flatten()
    }

    /// The count of the entries in the row source.
    pub fn count(&self) -> usize {
        self.entries.len()
    }

    /// The entry at `index`, or `None` past the row count.
    pub fn entry(&self, index: usize) -> Option<&Entry> {
        self.entries.get(index)
    }

    /// True when the row at `index` is marked.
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
        let primary = match self.linemode {
            LineMode::Name => None,
            LineMode::Permissions => Some(entry.perms.map(|p| p.symbols()).unwrap_or_default()),
            LineMode::Size => Some(self.size_text(entry)),
            LineMode::Time => Some(age_label(SystemTime::now(), entry.modified)),
            LineMode::All => Some(self.all_columns(entry)),
        };
        match (primary, self.trash_label(index)) {
            (Some(primary), Some(trash)) => {
                if primary.is_empty() {
                    Some(trash)
                } else {
                    Some(format!("{primary}  {trash}"))
                }
            }
            (Some(primary), None) => Some(primary),
            (None, Some(trash)) => Some(trash),
            (None, None) => None,
        }
    }

    /// The aligned metadata columns of `LineMode::All` (R-4, A-5).
    fn all_columns(&self, entry: &Entry) -> String {
        let permissions = entry
            .perms
            .map(|perms| perms.symbols())
            .unwrap_or_else(|| "-".to_string());
        let size = self.size_text(entry);
        let modified = stamp_label(entry.modified);
        format!(
            "{permissions:<permission_column$}  {size:>size_column$}  {modified:<modified_column$}",
            permission_column = PERMISSION_COLUMN,
            size_column = SIZE_COLUMN,
            modified_column = MODIFIED_COLUMN,
        )
    }

    /// The Trash metadata text of one row (R-9).
    pub fn trash_label(&self, index: usize) -> Option<String> {
        let entry = self.entry(index)?;
        let at = self.at.join(&entry.name);
        let (original, deleted_at) = self.trash_meta.get(&at)?;
        trash_meta_label(original.as_ref(), *deleted_at)
    }

    /// The screen reader name of one row (design section 14).
    pub fn label(&self, index: usize) -> String {
        let Some(entry) = self.entry(index) else {
            return String::new();
        };
        let name = format!(
            "{}{}",
            entry.name_lossy(),
            symlink_suffix(entry).unwrap_or_default()
        );
        match self.columns(index) {
            Some(columns) if !columns.is_empty() => format!("{name} {columns}"),
            _ => name,
        }
    }
}

/// The symlink target suffix of one row (R-4).
pub fn symlink_suffix(entry: &Entry) -> Option<String> {
    if entry.kind != Kind::Symlink {
        return None;
    }
    Some(match entry.link_to.as_ref() {
        Some(target) => format!(" -> {target}"),
        None => " -> (broken symlink)".to_string(),
    })
}

/// The Trash origin and deletion text of one metadata value (R-9).
pub(crate) fn trash_meta_label(
    original: Option<&Location>,
    deleted_at: Option<SystemTime>,
) -> Option<String> {
    match (original, deleted_at) {
        (Some(original), Some(deleted_at)) => Some(format!(
            "from {original} · deleted {}",
            stamp_label(Some(deleted_at))
        )),
        (Some(original), None) => Some(format!("from {original} · deleted unknown")),
        (None, Some(deleted_at)) => Some(format!("deleted {}", stamp_label(Some(deleted_at)))),
        (None, None) => None,
    }
}

/// Split one name into plain runs and matched runs (R-219, D-215).
///
/// The matched flag is true for each char that `match_indices` accepts.
pub(crate) fn name_segments(name: &str, query: &NameQuery) -> Vec<(String, bool)> {
    let Some(indexes) = match_indices(query, name) else {
        return single_segment(name);
    };
    let mut flags = vec![false; name.chars().count()];
    for index in indexes {
        if let Some(flag) = flags.get_mut(index) {
            *flag = true;
        }
    }
    if !flags.iter().any(|flag| *flag) {
        return single_segment(name);
    }
    let mut segments: Vec<(String, bool)> = Vec::new();
    for (character, matched) in name.chars().zip(flags) {
        let same = segments.last().is_some_and(|(_, last)| *last == matched);
        if same {
            if let Some((part, _)) = segments.last_mut() {
                part.push(character);
            }
        } else {
            segments.push((character.to_string(), matched));
        }
    }
    segments
}

/// One unmatched segment for a name (R-219).
fn single_segment(name: &str) -> Vec<(String, bool)> {
    if name.is_empty() {
        Vec::new()
    } else {
        vec![(name.to_string(), false)]
    }
}

/// The dragged value of one pane row for the native drag hook (R-5).
#[derive(Clone)]
pub(crate) struct PaneDrag {
    /// The pane that holds the dragged row.
    pub pane: PaneId,
    /// The location of the dragged row.
    pub at: Location,
    /// True when the dragged row is a directory.
    pub is_dir: bool,
}

/// Resolve the native drag payload through the root entity (R-5).
fn native_drag_payload(
    root: WeakEntity<Root>,
    drag: &PaneDrag,
    cx: &mut App,
) -> Option<ExternalDragPayload> {
    let root = root.upgrade()?;
    root.update(cx, |root, _| root.external_drag_payload_for(drag))
}

/// The root callback of one pane list row (R-175, R-176).
#[derive(Clone)]
pub struct PanePointerSink {
    /// The root view that receives the row pointer actions.
    pub root: WeakEntity<Root>,
    /// The pane that the rows show.
    pub pane: PaneId,
}

impl PanePointerSink {
    /// Build the sink of one pane list (R-175, R-176).
    pub fn new(root: WeakEntity<Root>, pane: PaneId) -> Self {
        Self { root, pane }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// The action of one pane row left click (R-175, R-185, R-198, R-199).
pub enum PaneRowClick {
    /// The kit selects the row and the root syncs the cursor (R-175).
    Selection,
    /// Mark every row from the anchor to the clicked row (R-198).
    RangeMark,
    /// Toggle the mark of the row and move the cursor to it (R-185, R-199).
    ToggleMark,
    /// Run `pane:enter` for the row (R-175).
    Enter,
}

/// The action of one pane row left click (R-175, R-185, R-198, R-199,
/// AG-30).
///
/// A single click without `Shift` or `Ctrl` leaves the selection to the kit,
/// so the row hook and `sync_list_selection` run one selection. A `Shift` or
/// `Ctrl` click past `START_PX` leaves the click path for the drag of W4.
pub fn row_click_action(
    click_count: usize,
    ctrl: bool,
    shift: bool,
    moved_past_start: bool,
) -> PaneRowClick {
    if click_count >= 2 {
        return PaneRowClick::Enter;
    }
    if shift && !moved_past_start {
        return PaneRowClick::RangeMark;
    }
    if ctrl && !moved_past_start {
        return PaneRowClick::ToggleMark;
    }
    PaneRowClick::Selection
}

/// True when the press and release points differ by `START_PX` (R-185).
pub fn click_moved_past_start(event: &ClickEvent) -> bool {
    match event {
        ClickEvent::Mouse(click) => {
            let dx = (click.up.position.x - click.down.position.x).as_f32();
            let dy = (click.up.position.y - click.down.position.y).as_f32();
            (dx * dx + dy * dy).sqrt() >= START_PX
        }
        ClickEvent::Keyboard(_) | ClickEvent::Touch(_) => false,
    }
}

/// The inputs of one pane delegate (R-148).
struct DelegateInput {
    source: RowSource,
    surface: ResolvedSurface,
    drag: ResolvedSurface,
    focused: bool,
}

/// The state of one row that sets its colours (D-57).
#[derive(Clone, Copy)]
struct RowState {
    current: bool,
    marked: bool,
    clip: Option<ClipFlag>,
}

/// The list delegate of one pane. The row set stays stable across a frame.
pub struct PaneDelegate {
    /// The text and the flags of the rows.
    pub source: RowSource,
    /// The selected row of the kit, or `None` when the pane has no focus.
    pub selected: Option<usize>,
    /// The resolved style of the pane (R-251 to R-263).
    pub surface: ResolvedSurface,
    /// The resolved style of the pane drop marks (R-251 to R-263).
    pub drag: ResolvedSurface,
    /// True when the pane holds the app focus (D-55).
    pub focused: bool,
    /// The row under the pointer (D-57).
    pub hover: Option<usize>,
    /// The root callback of the row pointer handlers (R-175, R-176).
    pub pointer: Option<PanePointerSink>,
    /// The row under a drag and the look of its target (R-190).
    pub drop_highlight: Option<(usize, DropLook)>,
}

impl PaneDelegate {
    /// Build the pane delegate from one input group (R-148).
    fn new(input: DelegateInput) -> Self {
        let selected = Some(input.source.cursor);
        Self {
            source: input.source,
            selected,
            surface: input.surface,
            drag: input.drag,
            focused: input.focused,
            hover: None,
            pointer: None,
            drop_highlight: None,
        }
    }

    /// The state of one row (D-57).
    fn row_state(&self, index: usize) -> RowState {
        RowState {
            current: index == self.source.cursor,
            marked: self.source.is_marked(index),
            clip: self.source.clip_at(index),
        }
    }

    /// The background colour of one row (D-57, R-190).
    fn row_background(&self, index: usize, state: RowState) -> Rgba {
        if let Some((row, look)) = self.drop_highlight
            && row == index
        {
            return match look {
                DropLook::Accept => self.drag.marked_bg,
                DropLook::Reject => self.drag.rejected,
                DropLook::Duplicate => self.drag.accent,
            };
        }
        let marked = (state.current && !self.focused) || state.marked || state.clip.is_some();
        if marked {
            self.surface.marked_bg
        } else {
            self.surface.bg
        }
    }

    /// The left border colour of one row (D-57).
    fn row_border(&self, state: RowState, background: Rgba) -> Rgba {
        if state.current && self.focused {
            self.surface.border.focus_color
        } else {
            background
        }
    }

    /// The inner content of one row (R-109).
    fn row_content(&self, index: usize, entry: &Entry) -> impl IntoElement {
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap(self.surface.shape.item_gap)
            .w_full()
            .text_color(self.surface.fg)
            .child(self.row_icon(entry))
            .child(self.row_tag(self.source.clip_at(index)))
            .child(self.row_name(entry))
            .child(self.row_link(entry))
            .child(self.row_columns(index))
    }

    /// The icon cell of one row.
    fn row_icon(&self, entry: &Entry) -> impl IntoElement {
        let icon = bower_shared::icon::kind_icon(entry).to_string();
        let colour = self
            .surface
            .icon
            .get(&icon)
            .copied()
            .unwrap_or(self.surface.fg);
        div()
            .w(self.surface.shape.icon_width)
            .text_color(colour)
            .child(crate::icons::entry_icon(entry))
    }

    /// The cut or copy tag of one row (R-109).
    fn row_tag(&self, clip: Option<ClipFlag>) -> impl IntoElement {
        div().text_color(self.surface.accent).child(clip_tag(clip))
    }

    /// The broken-symlink foreground colour (R-4).
    fn broken_colour(&self) -> Rgba {
        self.surface
            .icon
            .get("broken")
            .copied()
            .unwrap_or(self.surface.rejected)
    }

    /// The name foreground colour of one row, when the row overrides it (R-4).
    fn name_colour(&self, entry: &Entry) -> Option<Rgba> {
        if entry.kind == Kind::Symlink && entry.link_to.is_none() {
            Some(self.broken_colour())
        } else if entry.hidden {
            Some(self.surface.hidden_fg)
        } else {
            None
        }
    }

    /// The colour of the symlink target suffix of one row (R-4).
    fn link_colour(&self, entry: &Entry) -> Rgba {
        if entry.link_to.is_none() {
            self.broken_colour()
        } else {
            self.surface
                .icon
                .get("symlink")
                .copied()
                .unwrap_or(self.surface.muted_fg)
        }
    }

    /// The name cell of one row (R-219).
    fn row_name(&self, entry: &Entry) -> impl IntoElement {
        let name = entry.name_lossy().into_owned();
        let colour = self.name_colour(entry);
        let segments = self
            .source
            .highlight
            .as_ref()
            .map(|query| name_segments(&name, query))
            .filter(|segments| segments.iter().any(|(_, matched)| *matched));
        let text = if let Some(segments) = segments {
            let mut text = match colour {
                Some(colour) => div().text_color(colour).flex().flex_row(),
                None => div().flex().flex_row(),
            };
            for (part, matched) in segments {
                let span = if matched {
                    div().text_color(self.surface.accent).child(part)
                } else {
                    div().child(part)
                };
                text = text.child(span);
            }
            text
        } else if let Some(colour) = colour {
            div().text_color(colour).child(name)
        } else {
            div().child(name)
        };
        div().flex_1().overflow_hidden().child(text)
    }

    /// The symlink target cell of one row (R-4).
    fn row_link(&self, entry: &Entry) -> impl IntoElement {
        let mut cell = div();
        if let Some(suffix) = symlink_suffix(entry) {
            cell = cell.text_color(self.link_colour(entry)).child(suffix);
        }
        cell
    }

    /// The extra column cell of one row.
    fn row_columns(&self, index: usize) -> impl IntoElement {
        match self.source.columns(index) {
            Some(columns) => div().text_color(self.surface.muted_fg).child(columns),
            None => div(),
        }
    }
}

/// The cut or copy tag text of one row (R-109).
fn clip_tag(clip: Option<ClipFlag>) -> &'static str {
    match clip {
        Some(ClipFlag::Cut) => "cut",
        Some(ClipFlag::Copy) => "copy",
        None => "",
    }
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
        cx: &mut Context<ListState<Self>>,
    ) -> Option<Self::Item> {
        let index = ix.row;
        let entry = self.source.entry(index)?;
        // The app cursor names the current row. The kit selection is separate,
        // because an unfocused pane holds no kit selection (D-57).
        let state = self.row_state(index);
        let label =
            accessibility::row_label(&self.source.label(index), state.marked, state.current);
        let surface = &self.surface;
        // One element holds the row, so the kit hover, the cursor tint, and the
        // surface meet at the same edge (D-57).
        // The kit paints the selected row from `list_active`, and the root
        // sets that token to the cursor tint. The row paints the other states
        // itself, so two layers never stack (D-57).
        let background = self.row_background(index, state);
        let mut row = ListItem::new(("row", index))
            .accessibility_label(label)
            .h(px(row_height(surface)))
            .text_size(px(surface.font.size))
            .text_color(surface.fg)
            .bg(background)
            .selected(state.current && self.focused)
            .border_l(surface.border.focus_width)
            .border_color(self.row_border(state, background))
            .rounded(surface.radius)
            .child(self.row_content(index, entry));
        if let Some(family) = &surface.font.family {
            row = row.font_family(family.clone());
        }
        if let Some(weight) = surface.font.weight {
            row = row.font_weight(FontWeight(weight));
        }
        if let Some(sink) = self.pointer.clone() {
            let click_sink = sink.clone();
            row = row.on_click(move |event: &ClickEvent, window, cx| {
                let modifiers = event.modifiers();
                let action = row_click_action(
                    event.click_count(),
                    modifiers.control,
                    modifiers.shift,
                    click_moved_past_start(event),
                );
                let Some(root) = click_sink.root.upgrade() else {
                    return;
                };
                let suppressed = root.update(cx, |root, cx| {
                    if root.take_drag_suppress_click() {
                        return true;
                    }
                    root.handle_pane_row_click(click_sink.pane, index, action, window, cx);
                    false
                });
                if suppressed || action == PaneRowClick::Enter {
                    cx.stop_propagation();
                }
            });
            let left_sink = sink.clone();
            row = row.on_mouse_down(
                MouseButton::Left,
                move |event: &MouseDownEvent, _window, cx| {
                    let Some(root) = left_sink.root.upgrade() else {
                        return;
                    };
                    let at = (event.position.x.as_f32(), event.position.y.as_f32());
                    let mods = DragMods {
                        shift: event.modifiers.shift,
                        ctrl: event.modifiers.control,
                    };
                    let pane = left_sink.pane;
                    root.update(cx, |root, cx| {
                        root.begin_pane_drag(pane, index, at, mods);
                        root.sync_drag_lists(cx);
                        cx.notify();
                    });
                },
            );
            let move_sink = sink.clone();
            row = row.on_mouse_enter(move |event: &MouseMoveEvent, _window, cx| {
                let Some(root) = move_sink.root.upgrade() else {
                    return;
                };
                let at = (event.position.x.as_f32(), event.position.y.as_f32());
                let mods = DragMods {
                    shift: event.modifiers.shift,
                    ctrl: event.modifiers.control,
                };
                let pane = move_sink.pane;
                root.update(cx, |root, cx| {
                    if root.drag.is_none() {
                        return;
                    }
                    root.drag_pane_row(pane, index, at, mods, Instant::now());
                    root.sync_drag_lists(cx);
                    cx.notify();
                });
            });
            let drag_root = sink.root.clone();
            let drag = PaneDrag {
                pane: sink.pane,
                at: self.source.at.join(&entry.name),
                is_dir: entry.kind == Kind::Dir,
            };
            row = row
                .on_drag(drag, |_, _, _, cx| cx.new(|_| Empty))
                .external_drag_payload::<PaneDrag>(move |drag, _window, cx| {
                    native_drag_payload(drag_root.clone(), drag, cx)
                });
            let right_sink = sink;
            let list = cx.weak_entity();
            row = row.on_mouse_down(
                MouseButton::Right,
                move |event: &MouseDownEvent, window, cx| {
                    let Some(root) = right_sink.root.upgrade() else {
                        return;
                    };
                    let at = (event.position.x.as_f32(), event.position.y.as_f32());
                    cx.stop_propagation();
                    root.update(cx, |root, cx| {
                        root.handle_right_click_pane_row(right_sink.pane, index, at, window, cx);
                    });
                    let _ = list.update(cx, |state, cx| {
                        state.set_right_clicked_index(None, window, cx);
                    });
                },
            );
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

/// The inputs of one pane view (R-148).
struct PaneConfig<'a> {
    rows: RowInput<'a>,
    clip: Vec<Option<ClipFlag>>,
    surface: ResolvedSurface,
    drag: ResolvedSurface,
    focused: bool,
}

/// The inputs of one pane view (R-148).
pub struct PaneViewInput<'a> {
    /// The pane that holds the listing and the cursor.
    pub pane: &'a Pane,
    /// The column mode of the rows (R-35).
    pub linemode: LineMode,
    /// The marked state of each row.
    pub marked: Vec<bool>,
    /// The cut or copy flag of each row (R-109).
    pub clip: Vec<Option<ClipFlag>>,
    /// The computed folder sizes by location (R-126).
    pub sizes: HashMap<Location, u64>,
    /// The location of the pane, for the row path (R-126).
    pub at: Location,
    /// The theme of the window.
    pub theme: Theme,
    /// True when the pane holds the app focus (D-55).
    pub focused: bool,
}

/// The pane view: one list over one listing.
pub struct PaneView {
    /// The text and the flags of the rows.
    pub rows: RowSource,
    /// The resolved style of the pane (R-251 to R-263).
    pub surface: ResolvedSurface,
    /// The resolved style of the pane drop marks (R-251 to R-263).
    pub drag: ResolvedSurface,
    /// True when the pane holds the app focus (D-55).
    pub focused: bool,
}

impl PaneView {
    /// Build the pane view from one input group (R-148).
    fn from_config(config: PaneConfig<'_>) -> Self {
        let rows = RowSource::from_input(config.rows).with_clip(config.clip);
        Self {
            rows,
            surface: config.surface,
            drag: config.drag,
            focused: config.focused,
        }
    }

    /// Build the pane view from one input group (R-148).
    pub fn new(input: PaneViewInput<'_>) -> Self {
        let surface = crate::surface::resolve(&input.theme, "pane");
        let drag = crate::surface::resolve(&input.theme, "drag");
        Self::from_config(PaneConfig {
            rows: RowInput {
                pane: input.pane,
                linemode: input.linemode,
                marked: input.marked,
                sizes: input.sizes,
                at: input.at,
            },
            clip: input.clip,
            surface,
            drag,
            focused: input.focused,
        })
    }

    /// Build the list state for one window.
    pub fn state(
        self,
        window: &mut Window,
        cx: &mut impl AppContext,
    ) -> Entity<ListState<PaneDelegate>> {
        let delegate = PaneDelegate::new(DelegateInput {
            source: self.rows,
            surface: self.surface,
            drag: self.drag,
            focused: self.focused,
        });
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
    use crate::colour::{hex, radius, token};
    use crate::gpui_prelude::{Modifiers, MouseClickEvent, MouseUpEvent, point};
    use crate::surface;
    use bower_shared::{Listing, Location, PaneId};
    use std::path::Path;
    use std::sync::Arc;

    fn inline(text: &str) -> Theme {
        Theme::from_text(Path::new("/tmp/pane-theme.toml"), text).expect("the inline theme parses")
    }

    fn shipped() -> Theme {
        Theme::from_text(
            Path::new("/tmp/theme.toml"),
            bower_config::defaults::THEME_TEXT,
        )
        .expect("the shipped theme parses")
    }

    fn delegate_of(theme: &Theme) -> PaneDelegate {
        PaneDelegate::new(DelegateInput {
            source: source(4, LineMode::Name),
            surface: surface::resolve(theme, "pane"),
            drag: surface::resolve(theme, "drag"),
            focused: true,
        })
    }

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
            trash_meta: HashMap::new(),
            clip: Vec::new(),
            highlight: None,
        }
    }

    fn source_of(entries: Vec<Entry>, linemode: LineMode) -> RowSource {
        RowSource {
            entries: Arc::from(entries),
            linemode,
            cursor: 0,
            marked: Vec::new(),
            sizes: HashMap::new(),
            at: Location::new_local("/tmp"),
            trash_meta: HashMap::new(),
            clip: Vec::new(),
            highlight: None,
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
        let style = surface::resolve(&theme, "pane");
        assert_eq!(row_height(&style), ROW_HEIGHT);
        let mut larger = theme.clone();
        larger.text.size = 15.0;
        let style = surface::resolve(&larger, "pane");
        assert_eq!(row_height(&style), 24.0);
    }

    #[test]
    fn the_default_pane_surface_matches_the_current_look() {
        let theme = shipped();
        let style = surface::resolve(&theme, "pane");
        let drag = surface::resolve(&theme, "drag");
        assert_eq!(style.bg, token(&theme, "region", "pane_bg"));
        assert_eq!(style.fg, token(&theme, "row", "name"));
        assert_eq!(style.muted_fg, token(&theme, "row", "meta"));
        assert_eq!(style.hidden_fg, token(&theme, "row", "hidden"));
        assert_eq!(style.accent, token(&theme, "palette", "accent"));
        assert_eq!(style.marked_bg, token(&theme, "row", "marked_bg"));
        assert_eq!(style.border.focus_color, token(&theme, "palette", "accent"));
        assert_eq!(style.border.focus_width, px(theme.border.focus_width));
        assert_eq!(style.radius, radius(&theme, "row"));
        assert_eq!(style.font.size, theme.text.size);
        assert_eq!(style.shape.row_height, px(ROW_HEIGHT));
        assert_eq!(style.shape.item_gap, px(6.0));
        assert_eq!(style.shape.icon_width, px(14.0));
        assert_eq!(style.icon.get("dir"), Some(&token(&theme, "icon", "dir")));

        let mut delegate = delegate_of(&theme);
        let plain = RowState {
            current: false,
            marked: false,
            clip: None,
        };
        assert_eq!(delegate.row_background(0, plain), style.bg);
        let marked = RowState {
            current: false,
            marked: true,
            clip: None,
        };
        assert_eq!(delegate.row_background(0, marked), style.marked_bg);
        let current = RowState {
            current: true,
            marked: false,
            clip: None,
        };
        assert_eq!(
            delegate.row_border(current, style.bg),
            style.border.focus_color
        );
        for (look, colour) in [
            (DropLook::Accept, drag.marked_bg),
            (DropLook::Reject, drag.rejected),
            (DropLook::Duplicate, drag.accent),
        ] {
            delegate.drop_highlight = Some((0, look));
            assert_eq!(delegate.row_background(0, plain), colour);
        }
    }

    #[test]
    fn a_pane_override_changes_the_row_style_and_row_height() {
        let theme = inline(
            "[surface.pane]\n\
             bg = \"#010203\"\n\
             fg = \"#040506\"\n\
             muted_fg = \"#0d0e0f\"\n\
             accent = \"#0a0b0c\"\n\
             hidden_fg = \"#101112\"\n\
             marked_bg = \"#070809\"\n\
             icon.dir = \"#131415\"\n\
             font.family = \"monospace\"\n\
             font.size = 15.0\n\
             font.weight = 500.0\n\
             border.focus_color = \"#161718\"\n\
             border.focus_width = 3.0\n\
             radius = 4.0\n\
             shape.row_height = 26.0\n\
             shape.item_gap = 8.0\n\
             shape.icon_width = 18.0\n",
        );
        let style = surface::resolve(&theme, "pane");
        assert_eq!(style.bg, hex("#010203"));
        assert_eq!(style.fg, hex("#040506"));
        assert_eq!(style.muted_fg, hex("#0d0e0f"));
        assert_eq!(style.accent, hex("#0a0b0c"));
        assert_eq!(style.hidden_fg, hex("#101112"));
        assert_eq!(style.marked_bg, hex("#070809"));
        assert_eq!(style.icon.get("dir"), Some(&hex("#131415")));
        assert_eq!(style.font.family.as_deref(), Some("monospace"));
        assert_eq!(style.font.size, 15.0);
        assert_eq!(style.font.weight, Some(500.0));
        assert_eq!(style.border.focus_color, hex("#161718"));
        assert_eq!(style.border.focus_width, px(3.0));
        assert_eq!(style.radius, px(4.0));
        assert_eq!(style.shape.item_gap, px(8.0));
        assert_eq!(style.shape.icon_width, px(18.0));
        assert_eq!(row_height(&style), 26.0);

        let drag = surface::resolve(&theme, "drag");
        assert_eq!(drag.marked_bg, token(&theme, "row", "marked_bg"));
        let delegate = delegate_of(&theme);
        let plain = RowState {
            current: false,
            marked: false,
            clip: None,
        };
        assert_eq!(delegate.row_background(0, plain), style.bg);
        let current = RowState {
            current: true,
            marked: false,
            clip: None,
        };
        assert_eq!(
            delegate.row_border(current, style.bg),
            style.border.focus_color
        );
    }

    #[test]
    fn pane_drop_marks_read_the_drag_surface() {
        let theme = inline(
            "[surface.pane]\nbg = \"#010203\"\n\
             \n[surface.drag]\n\
             marked_bg = \"#111213\"\n\
             rejected = \"#212223\"\n\
             accent = \"#313233\"\n",
        );
        let pane = surface::resolve(&theme, "pane");
        let mut delegate = delegate_of(&theme);
        let plain = RowState {
            current: false,
            marked: false,
            clip: None,
        };
        for (look, colour) in [
            (DropLook::Accept, hex("#111213")),
            (DropLook::Reject, hex("#212223")),
            (DropLook::Duplicate, hex("#313233")),
        ] {
            delegate.drop_highlight = Some((0, look));
            assert_eq!(delegate.row_background(0, plain), colour);
            assert_eq!(delegate.row_background(1, plain), pane.bg);
        }
        delegate.drop_highlight = None;
        assert_eq!(delegate.row_background(0, plain), pane.bg);
    }

    #[test]
    fn a_pane_view_resolves_the_surfaces_that_it_receives() {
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
        let view = PaneView::new(PaneViewInput {
            pane: &pane,
            linemode: LineMode::Name,
            marked: Vec::new(),
            clip: Vec::new(),
            sizes: HashMap::new(),
            at: Location::new_local("/tmp"),
            theme: theme.clone(),
            focused: true,
        });
        assert_eq!(view.surface, surface::resolve(&theme, "pane"));
        assert_eq!(view.drag, surface::resolve(&theme, "drag"));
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
        let rows = RowSource::new(RowInput {
            pane: &pane,
            linemode: LineMode::Size,
            marked: Vec::new(),
            sizes,
            at,
        });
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

    fn click_event(from: (f32, f32), to: (f32, f32)) -> ClickEvent {
        let down = MouseDownEvent {
            button: MouseButton::Left,
            position: point(px(from.0), px(from.1)),
            modifiers: Modifiers::default(),
            click_count: 1,
            first_mouse: false,
        };
        let up = MouseUpEvent {
            button: MouseButton::Left,
            position: point(px(to.0), px(to.1)),
            modifiers: Modifiers::default(),
            click_count: 1,
        };
        ClickEvent::Mouse(MouseClickEvent { down, up })
    }

    #[test]
    fn a_pane_row_click_maps_to_one_action() {
        assert_eq!(
            row_click_action(1, false, false, false),
            PaneRowClick::Selection
        );
        assert_eq!(
            row_click_action(1, true, false, false),
            PaneRowClick::ToggleMark
        );
        assert_eq!(
            row_click_action(1, false, true, false),
            PaneRowClick::RangeMark
        );
        assert_eq!(
            row_click_action(1, true, true, false),
            PaneRowClick::RangeMark
        );
        assert_eq!(
            row_click_action(1, true, false, true),
            PaneRowClick::Selection
        );
        assert_eq!(
            row_click_action(1, false, true, true),
            PaneRowClick::Selection
        );
        assert_eq!(
            row_click_action(2, false, false, false),
            PaneRowClick::Enter
        );
        assert_eq!(row_click_action(2, false, true, false), PaneRowClick::Enter);
    }

    #[test]
    fn a_short_press_is_a_click_and_a_long_one_passes_the_drag_start() {
        assert!(!click_moved_past_start(&click_event(
            (0.0, 0.0),
            (3.0, 0.0)
        )));
        assert!(click_moved_past_start(&click_event((0.0, 0.0), (4.0, 0.0))));
        assert!(click_moved_past_start(&click_event((0.0, 0.0), (3.0, 3.0))));
    }

    fn segments(name: &str, query: &str) -> Vec<(String, bool)> {
        name_segments(name, &bower_core::compile_query(query))
    }

    #[test]
    fn name_segments_split_plain_and_wildcard_matches() {
        assert_eq!(
            segments("alpha.txt", "al"),
            vec![("al".to_string(), true), ("pha.txt".to_string(), false)]
        );
        assert_eq!(
            segments("beta.txt", "ta"),
            vec![
                ("be".to_string(), false),
                ("ta".to_string(), true),
                (".txt".to_string(), false)
            ]
        );
        assert_eq!(
            segments("gamma.txt", "gm"),
            vec![
                ("g".to_string(), true),
                ("a".to_string(), false),
                ("m".to_string(), true),
                ("ma.txt".to_string(), false)
            ]
        );
        assert_eq!(
            segments("notes.txt", "*.TXT"),
            vec![("notes".to_string(), false), (".txt".to_string(), true)]
        );
        assert_eq!(
            segments("axc.txt", "a%c*"),
            vec![("axc".to_string(), true), (".txt".to_string(), false)]
        );
    }

    #[test]
    fn name_segments_follow_case_unicode_and_the_no_match_rule() {
        assert_eq!(
            segments("Notes.txt", "NOTE"),
            vec![("Note".to_string(), true), ("s.txt".to_string(), false)]
        );
        assert_eq!(
            segments("äöü.txt", "txt"),
            vec![("äöü.".to_string(), false), ("txt".to_string(), true)]
        );
        assert_eq!(
            segments("notes.txt", "zzz"),
            vec![("notes.txt".to_string(), false)]
        );
        assert_eq!(
            segments("notes.txt", "*"),
            vec![("notes.txt".to_string(), false)]
        );
        assert_eq!(
            segments("notes.txt", ""),
            vec![("notes.txt".to_string(), false)]
        );
    }

    #[test]
    fn a_row_source_keeps_an_optional_highlight() {
        let rows = source(2, LineMode::Name);
        assert_eq!(rows.highlight, None);
        let query = bower_core::compile_query("f");
        let rows = rows.with_highlight(Some(query.clone()));
        assert_eq!(rows.highlight, Some(query));
    }

    #[test]
    fn a_symlink_row_shows_its_target_and_a_broken_marker() {
        let mut live = Entry::file("live");
        live.kind = Kind::Symlink;
        live.link_to = Some(Location::new_local("/tmp/target"));
        let mut broken = Entry::file("broken");
        broken.kind = Kind::Symlink;
        let rows = source_of(vec![live, broken], LineMode::Name);
        assert_eq!(rows.label(0), "live -> /tmp/target");
        assert_eq!(rows.label(1), "broken -> (broken symlink)");
        assert_eq!(
            symlink_suffix(rows.entry(0).expect("the live row")).as_deref(),
            Some(" -> /tmp/target")
        );
        assert_eq!(
            symlink_suffix(rows.entry(1).expect("the broken row")).as_deref(),
            Some(" -> (broken symlink)")
        );
    }

    #[test]
    fn a_broken_symlink_uses_the_broken_theme_token() {
        let theme = shipped();
        let delegate = delegate_of(&theme);
        let mut broken = entry("broken", 0);
        broken.kind = Kind::Symlink;
        let mut live = entry("live", 0);
        live.kind = Kind::Symlink;
        live.link_to = Some(Location::new_local("/tmp/target"));
        assert_eq!(
            delegate.name_colour(&broken),
            Some(token(&theme, "icon", "broken"))
        );
        assert_eq!(delegate.name_colour(&live), None);
        assert_eq!(
            delegate.link_colour(&broken),
            token(&theme, "icon", "broken")
        );
        assert_eq!(
            delegate.link_colour(&live),
            token(&theme, "icon", "symlink")
        );
        assert_ne!(delegate.link_colour(&broken), delegate.link_colour(&live));
    }

    #[test]
    fn the_all_columns_align_permissions_size_and_modified() {
        let at_millis =
            std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_709_210_096);
        let mut alpha = Entry::file("alpha.txt");
        alpha.size = 1536;
        alpha.perms = Some(bower_shared::Perms::new(0o644));
        alpha.modified = Some(at_millis);
        let mut beta = Entry::file("beta.txt");
        beta.size = 512;
        beta.perms = Some(bower_shared::Perms::new(0o755));
        beta.modified = Some(at_millis);
        let rows = source_of(vec![alpha, beta], LineMode::All);
        let first = rows.columns(0).expect("the all columns show");
        let second = rows.columns(1).expect("the all columns show");
        assert_eq!(
            first,
            format!(
                "{:<9}  {:>10}  {:<16}",
                "rw-r--r--", "1.5 KiB", "2024-02-29 12:34"
            )
        );
        assert_eq!(
            second,
            format!(
                "{:<9}  {:>10}  {:<16}",
                "rwxr-xr-x", "512 B", "2024-02-29 12:34"
            )
        );
        assert_eq!(first.find("2024-02-29"), second.find("2024-02-29"));
    }

    #[test]
    fn a_trash_row_shows_its_origin_and_deletion_date() {
        let at = Location::new_local("/tmp/trash/files");
        let original = Location::new_local("/home/ada/gone.txt");
        let deleted_at =
            std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_709_210_096);
        let mut meta = HashMap::new();
        meta.insert(at.join("gone.txt"), (Some(original), Some(deleted_at)));
        let mut gone = Entry::file("gone.txt");
        gone.size = 512;
        let mut rows = source_of(vec![gone], LineMode::Name);
        rows.at = at;
        rows = rows.with_trash_meta(meta);
        assert_eq!(
            rows.trash_label(0).as_deref(),
            Some("from /home/ada/gone.txt · deleted 2024-02-29 12:34")
        );
        assert_eq!(
            rows.columns(0).as_deref(),
            Some("from /home/ada/gone.txt · deleted 2024-02-29 12:34")
        );
        assert_eq!(
            rows.label(0),
            "gone.txt from /home/ada/gone.txt · deleted 2024-02-29 12:34"
        );
        rows.linemode = LineMode::Size;
        assert_eq!(
            rows.columns(0).as_deref(),
            Some("512 B  from /home/ada/gone.txt · deleted 2024-02-29 12:34")
        );
        assert_eq!(
            trash_meta_label(None, Some(deleted_at)).as_deref(),
            Some("deleted 2024-02-29 12:34")
        );
        assert_eq!(trash_meta_label(None, None), None);
    }
}
