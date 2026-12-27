//! The pane view: one virtualized list of the rows of one directory
//! (design section 5, R-2, N-2).

use std::collections::{BTreeMap, HashMap};
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Instant, SystemTime};

use bower_config::{DetailsColumn, LineMode, Theme};
use bower_core::{NameQuery, Pane, START_PX, match_indices};
use bower_fs::SortKey;
use bower_shared::format::stamp_label;
use bower_shared::{Entry, Kind, Location, PaneId};

use crate::accessibility;
use crate::drag_ui::DragMods;
use crate::gpui_prelude::assets::IconName;
use crate::gpui_prelude::component::IndexPath;
use crate::gpui_prelude::component::list::{List, ListDelegate, ListItem, ListState};
use crate::gpui_prelude::{
    AnyElement, App, AppContext, ClickEvent, Context, Div, Empty, Entity, ExternalDragPayload,
    FontWeight, InteractiveElement, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent,
    ParentElement, Pixels, Point, Rgba, Role, Stateful, StatefulInteractiveElement, Styled,
    TestSupportExt, WeakEntity, Window, div, px,
};
use crate::layout_metrics::{LayoutMetrics, LayoutRole, RoleMetrics};
use crate::root::Root;
use crate::surface::{
    ResolvedHeading, ResolvedIcons, ResolvedSection, ResolvedShape, ResolvedSurface, SectionId,
    resolve_section,
};

/// The height of one row at the default text size, in logical pixels.
pub const ROW_HEIGHT: f32 = 22.0;

/// The zero minimum width that lets a flex child shrink below its content.
pub const ZERO_MIN: Pixels = px(0.0);

/// The character width of the permissions column of `LineMode::All` (R-4, A-5).
const PERMISSION_COLUMN: usize = 9;
/// The character width of the size column of `LineMode::All` (R-4, A-5).
const SIZE_COLUMN: usize = 10;
/// The character width of the modified column of `LineMode::All` (R-4, A-5).
const MODIFIED_COLUMN: usize = 16;

/// The layout queries of one pane style.
///
/// This trait bridges the old flat surface for the W5 callers.
pub trait PaneStyle {
    /// The height of one row.
    fn pane_row_height(&self) -> Pixels;

    /// The width of one `Details` column.
    fn pane_details_width(&self, column: DetailsColumn) -> Pixels;

    /// The background colour of one `Details` header cell.
    fn pane_header_background(&self, hovered: bool) -> Rgba;

    /// The text colour of one `Details` header cell.
    fn pane_header_colour(&self, active: bool) -> Rgba;
}

impl PaneStyle for ResolvedSection {
    fn pane_row_height(&self) -> Pixels {
        LayoutMetrics::for_text_size(self.font.size)
            .pane()
            .row_height
    }

    fn pane_details_width(&self, column: DetailsColumn) -> Pixels {
        let role = LayoutMetrics::for_text_size(self.font.size).pane();
        match column {
            DetailsColumn::Size => role.details_size_width,
            DetailsColumn::Modified => role.details_modified_width,
            DetailsColumn::Permissions => role.details_permissions_width,
            DetailsColumn::Owner => role.details_owner_width,
            DetailsColumn::Group => role.details_group_width,
            DetailsColumn::Type => role.details_type_width,
        }
    }

    fn pane_header_background(&self, hovered: bool) -> Rgba {
        if hovered { self.hover_bg } else { self.bg }
    }

    fn pane_header_colour(&self, active: bool) -> Rgba {
        if active { self.fg } else { self.muted }
    }
}

impl PaneStyle for ResolvedSurface {
    fn pane_row_height(&self) -> Pixels {
        self.shape.row_height
    }

    fn pane_details_width(&self, column: DetailsColumn) -> Pixels {
        match column {
            DetailsColumn::Size => self.shape.details_size_width,
            DetailsColumn::Modified => self.shape.details_modified_width,
            DetailsColumn::Permissions => self.shape.details_permissions_width,
            DetailsColumn::Owner => self.shape.details_owner_width,
            DetailsColumn::Group => self.shape.details_group_width,
            DetailsColumn::Type => self.shape.details_type_width,
        }
    }

    fn pane_header_background(&self, hovered: bool) -> Rgba {
        if hovered { self.hover_bg } else { self.bg }
    }

    fn pane_header_colour(&self, active: bool) -> Rgba {
        if active { self.fg } else { self.muted_fg }
    }
}

/// The icon map of one old flat surface (W5 compatibility).
fn icon_map(icons: &ResolvedIcons) -> BTreeMap<String, Rgba> {
    [
        ("dir", icons.dir),
        ("file", icons.file),
        ("symlink", icons.symlink),
        ("broken", icons.broken),
        ("sidebar", icons.sidebar),
    ]
    .into_iter()
    .map(|(class, colour)| (class.to_string(), colour))
    .collect()
}

/// Build an old flat surface from one resolved section (W5 compatibility).
fn compat_surface(section: &ResolvedSection, role: RoleMetrics) -> ResolvedSurface {
    let metrics = LayoutMetrics::for_text_size(section.font.size);
    let heading = ResolvedHeading {
        size: section.heading_size,
        color: section.muted,
        margin_top: metrics.heading_margin_top,
        padding_top: metrics.heading_padding_top,
        border_color: section.border.color,
        border_width: section.border.width,
    };
    ResolvedSurface {
        bg: section.bg,
        fg: section.fg,
        accent: section.accent,
        muted_fg: section.muted,
        hidden_fg: section.hidden,
        rejected: section.danger,
        hover_bg: section.hover_bg,
        active_bg: section.active_bg,
        marked_bg: section.marked_bg,
        opacity: section.opacity,
        icon: icon_map(&section.icons),
        font: section.font.clone(),
        heading,
        border: section.border.clone(),
        radius: section.radius,
        shape: ResolvedShape {
            metrics: role,
            icon_size: section.icon_size,
        },
        caret: section.caret.clone(),
        separator: section.separator.clone(),
        shadow: section.shadow.clone(),
    }
}

/// Read one resolved pane section from an old flat surface (W5 compatibility).
fn section_from_surface(surface: &ResolvedSurface) -> ResolvedSection {
    let icons = ResolvedIcons {
        dir: surface.icon.get("dir").copied().unwrap_or(surface.fg),
        file: surface.icon.get("file").copied().unwrap_or(surface.fg),
        symlink: surface
            .icon
            .get("symlink")
            .copied()
            .unwrap_or(surface.muted_fg),
        broken: surface
            .icon
            .get("broken")
            .copied()
            .unwrap_or(surface.rejected),
        sidebar: surface
            .icon
            .get("sidebar")
            .copied()
            .unwrap_or(surface.muted_fg),
    };
    ResolvedSection {
        bg: surface.bg,
        fg: surface.fg,
        muted: surface.muted_fg,
        hidden: surface.hidden_fg,
        accent: surface.accent,
        danger: surface.rejected,
        clear: crate::colour::clear(),
        hover_bg: surface.hover_bg,
        active_bg: surface.active_bg,
        marked_bg: surface.marked_bg,
        opacity: surface.opacity,
        radius: surface.radius,
        font: surface.font.clone(),
        small_size: surface.font.size,
        heading_size: surface.heading.size,
        icon_size: surface.shape.icon_size,
        icons,
        border: surface.border.clone(),
        caret: surface.caret.clone(),
        separator: surface.separator.clone(),
        shadow: surface.shadow.clone(),
    }
}

/// The height of one row from the resolved pane surface, in logical pixels
/// (D-262).
pub fn row_height<S: PaneStyle + ?Sized>(style: &S) -> f32 {
    style.pane_row_height().as_f32()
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

/// The top-left anchor directly below the selected row (R-5).
///
/// The helper uses the built-in pane surface metrics. A caller with a custom
/// theme uses [`selected_item_anchor_with`].
pub fn selected_item_anchor(
    cursor: usize,
    scroll_offset: f32,
    pane_bounds: (f32, f32, f32, f32),
) -> (f32, f32) {
    let theme = Theme::default();
    let surface = resolve_section(&theme, SectionId::MainPane);
    selected_item_anchor_with(&surface, cursor, scroll_offset, pane_bounds)
}

/// The top-left anchor directly below the selected row for one surface (R-5).
pub fn selected_item_anchor_with<S: PaneStyle + ?Sized>(
    surface: &S,
    row: usize,
    offset: f32,
    area: (f32, f32, f32, f32),
) -> (f32, f32) {
    let (left, top, _width, _height) = area;
    let row_height = row_height(surface);
    (
        left,
        top + row_height + (row as f32 + 1.0) * row_height - offset,
    )
}

/// One `Details` column header of the pane (R-3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DetailsHeader {
    /// The always-visible name column (R-3).
    Name,
    /// One enabled `Details` column (R-3).
    Column(DetailsColumn),
}

impl DetailsHeader {
    /// The label text of one header (R-3).
    pub fn label(self) -> &'static str {
        match self {
            Self::Name => "Name",
            Self::Column(column) => details_column_label(column),
        }
    }

    /// The fixed column width, or `None` for the flex name column (R-3).
    pub fn width<S: PaneStyle + ?Sized>(self, surface: &S) -> Option<Pixels> {
        match self {
            Self::Name => None,
            Self::Column(column) => Some(details_column_width(column, surface)),
        }
    }
}

/// The label text of one configurable `Details` column (R-3).
pub fn details_column_label(column: DetailsColumn) -> &'static str {
    match column {
        DetailsColumn::Size => "Size",
        DetailsColumn::Modified => "Modified",
        DetailsColumn::Permissions => "Permissions",
        DetailsColumn::Owner => "Owner",
        DetailsColumn::Group => "Group",
        DetailsColumn::Type => "Type",
    }
}

/// The aligned width of one configurable `Details` column (R-3).
pub fn details_column_width<S: PaneStyle + ?Sized>(column: DetailsColumn, surface: &S) -> Pixels {
    surface.pane_details_width(column)
}

/// The active `Details` header of one sort key (R-3).
pub fn active_details_header(sort: SortKey) -> Option<DetailsHeader> {
    match sort {
        SortKey::Name => Some(DetailsHeader::Name),
        SortKey::Size => Some(DetailsHeader::Column(DetailsColumn::Size)),
        SortKey::Mtime => Some(DetailsHeader::Column(DetailsColumn::Modified)),
        SortKey::Permissions => Some(DetailsHeader::Column(DetailsColumn::Permissions)),
        SortKey::Owner => Some(DetailsHeader::Column(DetailsColumn::Owner)),
        SortKey::Group => Some(DetailsHeader::Column(DetailsColumn::Group)),
        SortKey::Type => Some(DetailsHeader::Column(DetailsColumn::Type)),
        SortKey::Ext => None,
    }
}

/// One drawn `Details` column header (R-3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DetailsHeaderCell {
    /// The clicked header target (R-3).
    pub target: DetailsHeader,
    /// The header text label (R-3).
    pub label: &'static str,
    /// The aligned width, or `None` for the flex name header (R-3).
    pub width: Option<Pixels>,
    /// True when this column is the active sort column (R-3).
    pub active: bool,
    /// The sort chevron of the active column (R-3).
    pub chevron: Option<IconName>,
}

/// The header cells of one `Details` pane (R-3).
pub fn details_header_cells<S: PaneStyle + ?Sized>(
    rows: &RowSource,
    surface: &S,
) -> Vec<DetailsHeaderCell> {
    let active = active_details_header(rows.sort);
    let mut cells = Vec::with_capacity(rows.details_columns.len() + 1);
    let targets = std::iter::once(DetailsHeader::Name).chain(
        rows.details_columns
            .iter()
            .copied()
            .map(DetailsHeader::Column),
    );
    for target in targets {
        let is_active = active == Some(target);
        cells.push(DetailsHeaderCell {
            target,
            label: target.label(),
            width: target.width(surface),
            active: is_active,
            chevron: is_active.then(|| crate::icons::sort_chevron_icon(rows.reverse)),
        });
    }
    cells
}

/// The text of one aligned `Details` row cell (R-3).
pub fn details_cell_text(rows: &RowSource, index: usize, column: DetailsColumn) -> Option<String> {
    let entry = rows.entry(index)?;
    let text = match column {
        DetailsColumn::Size => rows.size_text(entry),
        DetailsColumn::Modified => stamp_label(entry.modified),
        DetailsColumn::Permissions => entry
            .perms
            .map(|perms| perms.symbols())
            .unwrap_or_else(|| "-".to_string()),
        DetailsColumn::Owner => owner_name(&rows.owner_names.users, entry.uid),
        DetailsColumn::Group => owner_name(&rows.owner_names.groups, entry.gid),
        DetailsColumn::Type => entry.kind.label().to_string(),
    };
    Some(text)
}

/// One drawn `Details` row cell (R-3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DetailsRowCell {
    /// The matching column target (R-3).
    pub target: DetailsHeader,
    /// The cell text (R-3).
    pub text: String,
    /// The aligned width, or `None` for the flex name cell (R-3).
    pub width: Option<Pixels>,
}

/// The account name for one id, or the numeric id when the table misses it.
fn owner_name(names: &std::collections::HashMap<u32, String>, id: u32) -> String {
    names.get(&id).cloned().unwrap_or_else(|| id.to_string())
}

/// The aligned cells of one `Details` row (R-3).
pub fn details_row_cells<S: PaneStyle + ?Sized>(
    rows: &RowSource,
    index: usize,
    surface: &S,
) -> Option<Vec<DetailsRowCell>> {
    let entry = rows.entry(index)?;
    let mut cells = Vec::with_capacity(rows.details_columns.len() + 1);
    cells.push(DetailsRowCell {
        target: DetailsHeader::Name,
        text: entry.name_lossy().into_owned(),
        width: None,
    });
    for column in &rows.details_columns {
        let text = details_cell_text(rows, index, *column)?;
        cells.push(DetailsRowCell {
            target: DetailsHeader::Column(*column),
            text,
            width: Some(details_column_width(*column, surface)),
        });
    }
    Some(cells)
}

/// The background colour of one `Details` header cell (R-3, C-2).
pub fn details_header_background<S: PaneStyle + ?Sized>(surface: &S, hovered: bool) -> Rgba {
    surface.pane_header_background(hovered)
}

/// The text colour of one `Details` header cell (R-3).
pub fn details_header_colour<S: PaneStyle + ?Sized>(surface: &S, active: bool) -> Rgba {
    surface.pane_header_colour(active)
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
    /// The enabled `Details` columns of the pane (R-3).
    pub details_columns: Vec<DetailsColumn>,
    /// The sort key of the pane (R-3).
    pub sort: SortKey,
    /// True when the pane reverses its sort order (R-3).
    pub reverse: bool,
    /// The pane that holds the rows (R-5).
    pub pane_id: PaneId,
    /// The owner and group names for the Details columns (R-3).
    pub owner_names: bower_shared::OwnerNames,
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
            details_columns: input.pane.details_columns.clone(),
            sort: input.pane.sort,
            reverse: input.pane.reverse,
            pane_id: input.pane.id,
            owner_names: bower_shared::OwnerNames::default(),
        }
    }

    /// Build one row source from one input group (R-35, R-148).
    pub fn new(input: RowInput<'_>) -> Self {
        Self::from_input(input)
    }

    /// Add the owner and group names for the Details columns (R-3).
    pub fn with_owner_names(mut self, names: bower_shared::OwnerNames) -> Self {
        self.owner_names = names;
        self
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

/// Attach the standard row pointer paths to one list item (R-175, R-176).
fn attach_list_pointer_handlers(mut row: ListItem, pointer: &RowPointer) -> ListItem {
    let drag_root = pointer.sink.root.clone();
    let drag = PaneDrag {
        pane: pointer.sink.pane,
        at: pointer.at.clone(),
        is_dir: pointer.is_dir,
    };
    row = row
        .on_click(row_click_handler(pointer))
        .on_mouse_down(MouseButton::Left, row_press_handler(pointer))
        .on_mouse_enter(row_drag_move_handler(pointer))
        .on_drag(drag, |_, _, _, cx| cx.new(|_| Empty))
        .external_drag_payload::<PaneDrag>(move |drag, _window, cx| {
            native_drag_payload(drag_root.clone(), drag, cx)
        });
    row.on_mouse_down(MouseButton::Right, row_right_click_handler(pointer))
}

/// The pointer target of one pane item element (R-175, R-190, C-2).
struct RowPointer {
    sink: PanePointerSink,
    list: WeakEntity<ListState<PaneDelegate>>,
    index: usize,
    at: Location,
    is_dir: bool,
    icon_tile: bool,
}

/// One pointer position in logical pixels (R-175).
fn pointer_at(x: Pixels, y: Pixels) -> (f32, f32) {
    (x.as_f32(), y.as_f32())
}

/// The drag modifiers and position of one pointer event (R-188, R-189).
fn drag_args(position: Point<Pixels>, shift: bool, ctrl: bool) -> ((f32, f32), DragMods) {
    (pointer_at(position.x, position.y), DragMods { shift, ctrl })
}

/// One pointer event with a position and modifiers (R-188, R-189).
trait DragEvent {
    /// The drag position and modifiers of this event (R-188, R-189).
    fn drag_args(&self) -> ((f32, f32), DragMods);
}

impl DragEvent for MouseDownEvent {
    fn drag_args(&self) -> ((f32, f32), DragMods) {
        drag_args(self.position, self.modifiers.shift, self.modifiers.control)
    }
}

impl DragEvent for MouseMoveEvent {
    fn drag_args(&self) -> ((f32, f32), DragMods) {
        drag_args(self.position, self.modifiers.shift, self.modifiers.control)
    }
}

/// The click action of one pointer event (R-175, R-185, R-198, R-199).
fn click_action(event: &ClickEvent) -> PaneRowClick {
    let modifiers = event.modifiers();
    row_click_action(
        event.click_count(),
        modifiers.control,
        modifiers.shift,
        click_moved_past_start(event),
    )
}

/// The click path of one pane item pointer target (R-175, R-185).
fn row_click_handler(
    pointer: &RowPointer,
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    let sink = pointer.sink.clone();
    let index = pointer.index;
    let icon_tile = pointer.icon_tile;
    move |event: &ClickEvent, window, cx| {
        let action = click_action(event);
        let Some(root) = sink.root.upgrade() else {
            return;
        };
        let suppressed = root.update(cx, |root, cx| {
            if root.take_drag_suppress_click() {
                return true;
            }
            if icon_tile {
                root.click_row_in(sink.pane, index);
            }
            root.handle_pane_row_click(sink.pane, index, action, window, cx);
            false
        });
        if suppressed || action == PaneRowClick::Enter || icon_tile {
            cx.stop_propagation();
        }
    }
}

/// The left-press drag start of one pane item pointer target (R-186).
fn row_press_handler(
    pointer: &RowPointer,
) -> impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static {
    let sink = pointer.sink.clone();
    let index = pointer.index;
    move |event: &MouseDownEvent, _window, cx| {
        let Some(root) = sink.root.upgrade() else {
            return;
        };
        let (at, mods) = event.drag_args();
        let pane = sink.pane;
        root.update(cx, |root, cx| {
            root.begin_pane_drag(pane, index, at, mods);
            root.sync_drag_lists(cx);
            cx.notify();
        });
    }
}

/// The drag move path of one pane item pointer target (R-187, R-191).
fn row_drag_move_handler(
    pointer: &RowPointer,
) -> impl Fn(&MouseMoveEvent, &mut Window, &mut App) + 'static {
    let sink = pointer.sink.clone();
    let index = pointer.index;
    move |event: &MouseMoveEvent, _window, cx| {
        let Some(root) = sink.root.upgrade() else {
            return;
        };
        let (at, mods) = event.drag_args();
        let pane = sink.pane;
        root.update(cx, |root, cx| {
            if root.drag.is_none() {
                return;
            }
            root.drag_pane_row(pane, index, at, mods, Instant::now());
            root.sync_drag_lists(cx);
            cx.notify();
        });
    }
}

/// The right-click path of one pane item pointer target (R-176).
fn row_right_click_handler(
    pointer: &RowPointer,
) -> impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static {
    let sink = pointer.sink.clone();
    let list = pointer.list.clone();
    let index = pointer.index;
    move |event: &MouseDownEvent, window, cx| {
        let Some(root) = sink.root.upgrade() else {
            return;
        };
        let at = pointer_at(event.position.x, event.position.y);
        cx.stop_propagation();
        root.update(cx, |root, cx| {
            root.handle_right_click_pane_row(sink.pane, index, at, window, cx);
        });
        let _ = list.update(cx, |state, cx| {
            state.set_right_clicked_index(None, window, cx);
        });
    }
}

/// The hover handler that shows a full pane row name in a tooltip (R-2).
fn pane_row_hover_handler(
    sink: PanePointerSink,
    index: usize,
    name: String,
) -> impl Fn(&bool, &mut Window, &mut App) + 'static {
    move |hovered, window, cx| {
        let Some(root) = sink.root.upgrade() else {
            return;
        };
        let mouse = window.mouse_position();
        let at = (mouse.x.as_f32(), mouse.y.as_f32());
        let hovered = *hovered;
        let name = name.clone();
        let pane = sink.pane;
        root.update(cx, |root, cx| {
            if root.update_pane_item_hover(pane, index, &name, hovered, at) {
                cx.notify();
            }
        });
    }
}

/// The hover handler of one pane item hover flag (C-2).
fn hover_flag_handler<T: Copy + PartialEq + 'static>(
    list: &WeakEntity<ListState<PaneDelegate>>,
    value: T,
    get: fn(&PaneDelegate) -> Option<T>,
    set: fn(&mut PaneDelegate, Option<T>),
) -> impl Fn(&bool, &mut Window, &mut App) + 'static {
    let list = list.clone();
    move |hovered, _window, cx| {
        let hovered = *hovered;
        let _ = list.update(cx, |state, cx| {
            let current = get(state.delegate());
            let next = if hovered {
                Some(value)
            } else if current == Some(value) {
                None
            } else {
                current
            };
            if next != current {
                set(state.delegate_mut(), next);
                cx.notify();
            }
        });
    }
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

/// The callback of one `Details` header sort press (R-3, C-2).
pub type DetailsSortHandler = Rc<dyn Fn(DetailsHeader, &mut Window, &mut App)>;

/// The callback of one `Details` header right press (R-3, C-2).
pub type DetailsColumnsHandler = Rc<dyn Fn(DetailsHeader, (f32, f32), &mut Window, &mut App)>;

/// The pointer callbacks of one pane view (R-3, R-4, C-2).
///
/// The root sets the callbacks that need pane state changes. A row press that
/// uses the kit selection still uses [`PanePointerSink`].
#[derive(Clone, Default)]
pub struct PaneCallbacks {
    /// The `Details` header left press: sort or reverse by the target (R-3).
    pub details_sort: Option<DetailsSortHandler>,
    /// The `Details` header right press: open the column toggles (R-3).
    pub details_columns: Option<DetailsColumnsHandler>,
}

impl PaneCallbacks {
    /// True when two callback sets hold the same handlers (C-2).
    pub fn same_handlers(&self, other: &Self) -> bool {
        same_handler(&self.details_sort, &other.details_sort)
            && same_handler(&self.details_columns, &other.details_columns)
    }
}

/// True when two optional handlers hold the same allocation (C-2).
fn same_handler<T: ?Sized>(a: &Option<Rc<T>>, b: &Option<Rc<T>>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => Rc::ptr_eq(a, b),
        _ => false,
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
    /// The view-mode and column callbacks (R-3, R-4, C-2).
    pub callbacks: PaneCallbacks,
    /// The `Details` header under the pointer (R-3, C-2).
    pub hover_header: Option<DetailsHeader>,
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
            callbacks: PaneCallbacks::default(),
            hover_header: None,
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
    fn row_background(
        &self,
        style: &ResolvedSection,
        drag: &ResolvedSection,
        index: usize,
        state: RowState,
    ) -> Rgba {
        if let Some((row, look)) = self.drop_highlight
            && row == index
        {
            return match look {
                DropLook::Accept => drag.marked_bg,
                DropLook::Reject => drag.danger,
                DropLook::Duplicate => drag.accent,
            };
        }
        let marked = (state.current && !self.focused) || state.marked || state.clip.is_some();
        if marked { style.marked_bg } else { style.bg }
    }

    /// The left border colour of one row (D-57).
    fn row_border(&self, style: &ResolvedSection, state: RowState, background: Rgba) -> Rgba {
        if state.current && self.focused {
            style.border.focus_color
        } else {
            background
        }
    }

    /// The inner content of one `Details` row (R-3).
    fn row_content(
        &self,
        style: &ResolvedSection,
        role: &RoleMetrics,
        index: usize,
        entry: &Entry,
    ) -> Div {
        let name_cell = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(role.item_gap)
            .flex_1()
            .overflow_hidden()
            .text_color(style.fg)
            .child(self.row_icon(style, role, entry))
            .child(self.row_tag(style, self.source.clip_at(index)))
            .child(self.row_name(style, entry))
            .child(self.row_link(style, entry));
        let mut row = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(role.item_gap)
            .w_full()
            .child(name_cell);
        for column in &self.source.details_columns {
            row = row.child(
                div()
                    .w(details_column_width(*column, style))
                    .px(role.item_padding_x)
                    .overflow_hidden()
                    .text_color(style.muted)
                    .child(details_cell_text(&self.source, index, *column).unwrap_or_default()),
            );
        }
        row
    }

    /// Apply the pane font to one list row (R-251).
    fn styled_list_row(&self, style: &ResolvedSection, mut row: ListItem) -> ListItem {
        if let Some(family) = &style.font.family {
            row = row.font_family(family.clone());
        }
        if let Some(weight) = style.font.weight {
            row = row.font_weight(FontWeight(weight));
        }
        row
    }

    /// One `Details` row of the virtualized list (R-3).
    fn details_item(
        &self,
        index: usize,
        cx: &mut Context<ListState<PaneDelegate>>,
    ) -> Option<ListItem> {
        let entry = self.source.entry(index)?;
        let style = section_from_surface(&self.surface);
        let drag = section_from_surface(&self.drag);
        let role = LayoutMetrics::for_text_size(style.font.size).pane();
        let state = self.row_state(index);
        let label =
            accessibility::row_label(&self.source.label(index), state.marked, state.current);
        let background = self.row_background(&style, &drag, index, state);
        let mut row = ListItem::new(("row", index))
            .accessibility_label(label)
            .h(px(row_height(&style)))
            .text_size(px(style.font.size))
            .text_color(style.fg)
            .bg(background)
            .selected(state.current && self.focused)
            .border_l(style.border.focus_width)
            .border_color(self.row_border(&style, state, background))
            .rounded(style.radius)
            .child(self.row_content(&style, &role, index, entry));
        if let Some(sink) = &self.pointer {
            row = row.on_hover(pane_row_hover_handler(
                sink.clone(),
                index,
                entry.name_lossy().into_owned(),
            ));
        }
        let row = self.styled_list_row(&style, row);
        let Some(sink) = self.pointer.clone() else {
            return Some(row);
        };
        let pointer = RowPointer {
            sink,
            list: cx.weak_entity(),
            index,
            at: self.source.at.join(&entry.name),
            is_dir: entry.kind == Kind::Dir,
            icon_tile: false,
        };
        Some(attach_list_pointer_handlers(row, &pointer))
    }

    /// The resolved icon colour of one entry (R-2, R-4).
    fn entry_icon_colour(&self, style: &ResolvedSection, entry: &Entry) -> Rgba {
        let icon = bower_shared::icon::kind_icon(entry);
        style.icons.colour_for(icon.as_str())
    }

    /// The icon cell of one row.
    fn row_icon(
        &self,
        style: &ResolvedSection,
        role: &RoleMetrics,
        entry: &Entry,
    ) -> impl IntoElement {
        div()
            .w(role.icon_width)
            .text_color(self.entry_icon_colour(style, entry))
            .child(crate::icons::entry_icon(entry))
    }

    /// The cut or copy tag of one row (R-109).
    fn row_tag(&self, style: &ResolvedSection, clip: Option<ClipFlag>) -> impl IntoElement {
        div().text_color(style.accent).child(clip_tag(clip))
    }

    /// The broken-symlink foreground colour (R-4).
    fn broken_colour(&self, style: &ResolvedSection) -> Rgba {
        style.icons.broken
    }

    /// The name foreground colour of one row, when the row overrides it (R-4).
    fn name_colour(&self, style: &ResolvedSection, entry: &Entry) -> Option<Rgba> {
        if entry.kind == Kind::Symlink && entry.link_to.is_none() {
            Some(self.broken_colour(style))
        } else if entry.hidden {
            Some(style.hidden)
        } else {
            None
        }
    }

    /// The colour of the symlink target suffix of one row (R-4).
    fn link_colour(&self, style: &ResolvedSection, entry: &Entry) -> Rgba {
        if entry.link_to.is_none() {
            self.broken_colour(style)
        } else {
            style.icons.symlink
        }
    }

    /// The name cell of one row (R-219).
    fn row_name(&self, style: &ResolvedSection, entry: &Entry) -> impl IntoElement {
        let name = entry.name_lossy().into_owned();
        let colour = self.name_colour(style, entry);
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
                    div().text_color(style.accent).child(part)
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
        div().flex_1().truncate().child(text)
    }

    /// The symlink target cell of one row (R-4).
    fn row_link(&self, style: &ResolvedSection, entry: &Entry) -> impl IntoElement {
        let mut cell = div();
        if let Some(suffix) = symlink_suffix(entry) {
            cell = cell
                .text_color(self.link_colour(style, entry))
                .child(suffix);
        }
        cell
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
        self.details_item(ix.row, cx)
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
        let pane = resolve_section(&input.theme, SectionId::MainPane);
        let metrics = LayoutMetrics::for_text_size(pane.font.size);
        let surface = compat_surface(&pane, metrics.pane());
        let drag = compat_surface(&pane, metrics.role(LayoutRole::Drag));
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

    /// The list element with its sticky `Details` header (R-2, R-3).
    pub fn element_in<C: AppContext>(
        state: &Entity<ListState<PaneDelegate>>,
        cx: &mut C,
    ) -> AnyElement {
        let snapshot = pane_view_snapshot(state, cx);
        let list = List::new(state);
        let header = details_header_element(&DetailsHeaderContext {
            state,
            cells: &snapshot.cells,
            hover: snapshot.hover,
            surface: &snapshot.surface,
            callbacks: &snapshot.callbacks,
        });
        pane_column_element(Some(header), list)
    }

    /// Set the pointer callbacks of one pane list only when they change (C-2).
    pub fn bind<C: AppContext>(
        state: &Entity<ListState<PaneDelegate>>,
        callbacks: PaneCallbacks,
        cx: &mut C,
    ) -> bool {
        let same = state.read_with(cx, |list, _| {
            list.delegate().callbacks.same_handlers(&callbacks)
        });
        if same {
            return false;
        }
        state.update(cx, |list, _cx| {
            list.delegate_mut().callbacks = callbacks;
        });
        true
    }

    /// The top-left anchor directly below the selected row (R-5).
    pub fn selected_item_anchor(
        item: usize,
        scroll: f32,
        bounds: (f32, f32, f32, f32),
    ) -> (f32, f32) {
        selected_item_anchor(item, scroll, bounds)
    }
}

/// The read values of one pane element draw (R-2 to R-4).
struct PaneElementSnapshot {
    cells: Vec<DetailsHeaderCell>,
    hover: Option<DetailsHeader>,
    surface: ResolvedSection,
    callbacks: PaneCallbacks,
}

/// Read the element values of one pane list (R-2 to R-4).
fn pane_view_snapshot<C: AppContext>(
    state: &Entity<ListState<PaneDelegate>>,
    cx: &C,
) -> PaneElementSnapshot {
    state.read_with(cx, |list, _| {
        let delegate = list.delegate();
        let surface = section_from_surface(&delegate.surface);
        PaneElementSnapshot {
            cells: details_header_cells(&delegate.source, &surface),
            hover: delegate.hover_header,
            surface,
            callbacks: delegate.callbacks.clone(),
        }
    })
}

/// One pane list column, with an optional sticky header (R-3).
fn pane_column_element(header: Option<Div>, list: impl IntoElement) -> AnyElement {
    let mut column = div().flex().flex_col().size_full();
    if let Some(header) = header {
        column = column.child(header);
    }
    column
        .child(div().flex_1().overflow_hidden().child(list))
        .into_any_element()
}

/// The sticky `Details` column header row (R-3, C-2).
struct DetailsHeaderContext<'a> {
    state: &'a Entity<ListState<PaneDelegate>>,
    cells: &'a [DetailsHeaderCell],
    hover: Option<DetailsHeader>,
    surface: &'a ResolvedSection,
    callbacks: &'a PaneCallbacks,
}

/// The sticky `Details` column header row (R-3, C-2).
fn details_header_element(ctx: &DetailsHeaderContext<'_>) -> Div {
    let surface = ctx.surface;
    let role = LayoutMetrics::for_text_size(surface.font.size).pane();
    let mut bar = div()
        .flex()
        .flex_row()
        .items_center()
        .w_full()
        .h(role.row_height)
        .bg(surface.bg)
        .border_b(surface.border.width)
        .border_color(surface.border.color);
    for (index, cell) in ctx.cells.iter().enumerate() {
        bar = bar.child(details_header_cell(ctx, index, cell));
    }
    bar
}

/// The styled shell of one `Details` column header cell (R-3, C-2).
fn details_header_cell_shell(
    ctx: &DetailsHeaderContext<'_>,
    index: usize,
    cell: &DetailsHeaderCell,
) -> Stateful<Div> {
    let surface = ctx.surface;
    let role = LayoutMetrics::for_text_size(surface.font.size).pane();
    let hovered = ctx.hover == Some(cell.target);
    let mut item = div()
        .id(("details-header", index))
        .role(Role::Button)
        .aria_label(cell.label)
        .flex()
        .flex_row()
        .items_center()
        .gap(role.item_gap)
        .h(role.row_height)
        .px(role.item_padding_x)
        .overflow_hidden()
        .bg(details_header_background(surface, hovered))
        .text_color(details_header_colour(surface, cell.active))
        .child(div().truncate().child(cell.label));
    if cell.target == DetailsHeader::Name {
        item = item.flex_1();
    } else if let Some(width) = cell.width {
        item = item.w(width);
    }
    if let Some(icon) = cell.chevron {
        item = item.child(div().text_color(surface.accent).child(icon));
    }
    item
}

/// One `Details` column header cell with its pointer callbacks (R-3, C-2).
fn details_header_cell(
    ctx: &DetailsHeaderContext<'_>,
    index: usize,
    cell: &DetailsHeaderCell,
) -> AnyElement {
    let target = cell.target;
    let mut item = details_header_cell_shell(ctx, index, cell);
    item = item.on_hover(hover_flag_handler(
        &ctx.state.downgrade(),
        target,
        |delegate| delegate.hover_header,
        |delegate, next| delegate.hover_header = next,
    ));
    if let Some(handler) = ctx.callbacks.details_sort.clone() {
        item = item.on_click(move |_event: &ClickEvent, window, cx| {
            cx.stop_propagation();
            handler(target, window, cx);
        });
    }
    if let Some(handler) = ctx.callbacks.details_columns.clone() {
        item = item.on_mouse_down(
            MouseButton::Right,
            move |event: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                let at = pointer_at(event.position.x, event.position.y);
                handler(target, at, window, cx);
            },
        );
    }
    item.test_support().into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::colour::hex;
    use crate::gpui_prelude::{Modifiers, MouseClickEvent, MouseUpEvent, point};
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
        let pane = resolve_section(theme, SectionId::MainPane);
        let metrics = LayoutMetrics::for_text_size(pane.font.size);
        PaneDelegate::new(DelegateInput {
            source: source(4, LineMode::Name),
            surface: compat_surface(&pane, metrics.pane()),
            drag: compat_surface(&pane, metrics.role(LayoutRole::Drag)),
            focused: true,
        })
    }

    fn delegate_styles(theme: &Theme) -> (ResolvedSection, ResolvedSection) {
        (
            resolve_section(theme, SectionId::MainPane),
            resolve_section(theme, SectionId::MainPane),
        )
    }

    fn row_state(current: bool, marked: bool) -> RowState {
        RowState {
            current,
            marked,
            clip: None,
        }
    }

    fn entry(name: &str, size: u64) -> Entry {
        let mut entry = Entry::file(name);
        entry.size = size;
        entry.modified = Some(std::time::SystemTime::now());
        entry
    }

    fn rows_of(entries: Vec<Entry>, linemode: LineMode, at: Location) -> RowSource {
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
            details_columns: Vec::new(),
            sort: SortKey::Name,
            reverse: false,
            pane_id: PaneId(1),
            owner_names: bower_shared::OwnerNames::default(),
        }
    }

    fn source(count: usize, linemode: LineMode) -> RowSource {
        let at = Location::new_local("/tmp");
        let entries: Vec<Entry> = (0..count)
            .map(|i| entry(&format!("file{i:06}.txt"), i as u64))
            .collect();
        let _ = Listing::empty(at.clone(), 0);
        rows_of(entries, linemode, at)
    }

    fn source_of(entries: Vec<Entry>, linemode: LineMode) -> RowSource {
        rows_of(entries, linemode, Location::new_local("/tmp"))
    }

    fn stamped_entry(name: &str, size: u64, mode: u32) -> Entry {
        let stamp =
            std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_709_210_096);
        let mut item = Entry::file(name);
        item.size = size;
        item.perms = Some(bower_shared::Perms::new(mode));
        item.modified = Some(stamp);
        item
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
        let style = resolve_section(&theme, SectionId::MainPane);
        assert_eq!(row_height(&style), ROW_HEIGHT);
        let mut larger = theme.clone();
        larger.typography.size = Some(15.0);
        let style = resolve_section(&larger, SectionId::MainPane);
        assert_eq!(row_height(&style), 24.0);
    }

    #[test]
    fn the_default_pane_surface_matches_the_current_look() {
        let theme = shipped();
        let style = resolve_section(&theme, SectionId::MainPane);
        let role = LayoutMetrics::for_text_size(style.font.size).pane();
        assert_eq!(style.bg, hex("#14161a"));
        assert_eq!(style.fg, hex("#e8e6e3"));
        assert_eq!(style.muted, hex("#9aa0a6"));
        assert_eq!(style.hidden, hex("#9aa0a6"));
        assert_eq!(style.accent, hex("#d7a86e"));
        assert_eq!(style.marked_bg, hex("#2a2f37"));
        assert_eq!(style.border.focus_color, hex("#d7a86e"));
        assert_eq!(style.border.focus_width, px(2.0));
        assert_eq!(style.radius, px(0.0));
        assert_eq!(style.font.size, 13.0);
        assert_eq!(role.row_height, px(ROW_HEIGHT));
        assert_eq!(role.item_gap, px(6.0));
        assert_eq!(role.icon_width, px(14.0));
        assert_eq!(style.icons.dir, hex("#d7a86e"));
    }

    #[test]
    fn the_default_pane_delegate_uses_the_section_colours() {
        let theme = shipped();
        let (style, drag) = delegate_styles(&theme);
        let mut delegate = delegate_of(&theme);
        let plain = row_state(false, false);
        assert_eq!(delegate.row_background(&style, &drag, 0, plain), style.bg);
        let marked = row_state(false, true);
        assert_eq!(
            delegate.row_background(&style, &drag, 0, marked),
            style.marked_bg
        );
        let current = row_state(true, false);
        assert_eq!(
            delegate.row_border(&style, current, style.bg),
            style.border.focus_color
        );
        for (look, colour) in [
            (DropLook::Accept, drag.marked_bg),
            (DropLook::Reject, drag.danger),
            (DropLook::Duplicate, drag.accent),
        ] {
            delegate.drop_highlight = Some((0, look));
            assert_eq!(delegate.row_background(&style, &drag, 0, plain), colour);
        }
    }

    fn pane_override_theme() -> Theme {
        inline(
            "[icons]\ndir = \"#131415\"\n\
             \n[main.pane]\n\
             bg = \"#010203\"\n\
             fg = \"#040506\"\n\
             muted = \"#0d0e0f\"\n\
             accent = \"#0a0b0c\"\n\
             hidden = \"#101112\"\n\
             marked_bg = \"#070809\"\n\
             font_family = \"monospace\"\n\
             font_size = 17.0\n\
             font_weight = 500.0\n\
             focus_color = \"#161718\"\n\
             focus_width = 3.0\n\
             radius = 4.0\n",
        )
    }

    #[test]
    fn a_pane_override_changes_the_row_style_and_row_height() {
        let theme = pane_override_theme();
        let style = resolve_section(&theme, SectionId::MainPane);
        let role = LayoutMetrics::for_text_size(style.font.size).pane();
        assert_eq!(style.bg, hex("#010203"));
        assert_eq!(style.fg, hex("#040506"));
        assert_eq!(style.muted, hex("#0d0e0f"));
        assert_eq!(style.accent, hex("#0a0b0c"));
        assert_eq!(style.hidden, hex("#101112"));
        assert_eq!(style.marked_bg, hex("#070809"));
        assert_eq!(style.icons.dir, hex("#131415"));
        assert_eq!(style.font.family.as_deref(), Some("monospace"));
        assert_eq!(style.font.size, 17.0);
        assert_eq!(style.font.weight, Some(500.0));
        assert_eq!(style.border.focus_color, hex("#161718"));
        assert_eq!(style.border.focus_width, px(3.0));
        assert_eq!(style.radius, px(4.0));
        assert_eq!(role.item_gap, px(6.0));
        assert_eq!(role.icon_width, px(14.0));
        assert_eq!(row_height(&style), 26.0);
    }

    #[test]
    fn a_pane_override_reaches_the_drag_and_delegate() {
        let theme = pane_override_theme();
        let (style, drag) = delegate_styles(&theme);
        assert_eq!(drag.marked_bg, style.marked_bg);
        let delegate = delegate_of(&theme);
        let plain = row_state(false, false);
        assert_eq!(delegate.row_background(&style, &drag, 0, plain), style.bg);
        let current = row_state(true, false);
        assert_eq!(
            delegate.row_border(&style, current, style.bg),
            style.border.focus_color
        );
    }

    #[test]
    fn pane_drop_marks_read_the_pane_section() {
        let theme = inline(
            "[main.pane]\nbg = \"#010203\"\n\
             marked_bg = \"#111213\"\n\
             danger = \"#212223\"\n\
             accent = \"#313233\"\n",
        );
        let pane = resolve_section(&theme, SectionId::MainPane);
        let mut delegate = delegate_of(&theme);
        let plain = row_state(false, false);
        for (look, colour) in [
            (DropLook::Accept, hex("#111213")),
            (DropLook::Reject, hex("#212223")),
            (DropLook::Duplicate, hex("#313233")),
        ] {
            delegate.drop_highlight = Some((0, look));
            assert_eq!(delegate.row_background(&pane, &pane, 0, plain), colour);
            assert_eq!(delegate.row_background(&pane, &pane, 1, plain), pane.bg);
        }
        delegate.drop_highlight = None;
        assert_eq!(delegate.row_background(&pane, &pane, 0, plain), pane.bg);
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
        let expected = resolve_section(&theme, SectionId::MainPane);
        let surface = section_from_surface(&view.surface);
        assert_eq!(surface.bg, expected.bg);
        assert_eq!(surface.fg, expected.fg);
        assert_eq!(surface.muted, expected.muted);
        assert_eq!(surface.hidden, expected.hidden);
        assert_eq!(surface.accent, expected.accent);
        assert_eq!(surface.danger, expected.danger);
        assert_eq!(surface.marked_bg, expected.marked_bg);
        assert_eq!(surface.icons, expected.icons);
        assert_eq!(surface.border, expected.border);
        assert_eq!(surface.font, expected.font);
        let drag = section_from_surface(&view.drag);
        assert_eq!(drag.bg, expected.bg);
        assert_eq!(drag.marked_bg, expected.marked_bg);
        assert_eq!(drag.font, expected.font);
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
    fn a_broken_symlink_uses_the_broken_icon_colour() {
        let theme = shipped();
        let style = resolve_section(&theme, SectionId::MainPane);
        let delegate = delegate_of(&theme);
        let mut broken = entry("broken", 0);
        broken.kind = Kind::Symlink;
        let mut live = entry("live", 0);
        live.kind = Kind::Symlink;
        live.link_to = Some(Location::new_local("/tmp/target"));
        assert_eq!(
            delegate.name_colour(&style, &broken),
            Some(style.icons.broken)
        );
        assert_eq!(delegate.name_colour(&style, &live), None);
        assert_eq!(delegate.link_colour(&style, &broken), style.icons.broken);
        assert_eq!(delegate.link_colour(&style, &live), style.icons.symlink);
        assert_ne!(
            delegate.link_colour(&style, &broken),
            delegate.link_colour(&style, &live)
        );
    }

    #[test]
    fn the_all_columns_align_permissions_size_and_modified() {
        let rows = source_of(
            vec![
                stamped_entry("alpha.txt", 1536, 0o644),
                stamped_entry("beta.txt", 512, 0o755),
            ],
            LineMode::All,
        );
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

    fn details_source() -> RowSource {
        let mut alpha = stamped_entry("alpha.txt", 1536, 0o644);
        alpha.uid = 1000;
        alpha.gid = 100;
        let mut beta = stamped_entry("beta.txt", 512, 0o755);
        beta.kind = Kind::Dir;
        let mut rows = source_of(vec![alpha, beta], LineMode::Name);
        rows.details_columns = vec![
            DetailsColumn::Size,
            DetailsColumn::Modified,
            DetailsColumn::Permissions,
            DetailsColumn::Owner,
            DetailsColumn::Group,
            DetailsColumn::Type,
        ];
        rows
    }

    #[test]
    fn selected_anchor_sits_below_the_selected_details_row() {
        let theme = shipped();
        let style = resolve_section(&theme, SectionId::MainPane);
        let row = row_height(&style);
        let bounds = (100.0, 50.0, 800.0, 600.0);
        let details = selected_item_anchor_with(&style, 2, 10.0, bounds);
        assert_eq!(details, (100.0, 40.0 + 4.0 * row));
        let default_style = resolve_section(&Theme::default(), SectionId::MainPane);
        assert_eq!(
            selected_item_anchor(1, 0.0, bounds),
            selected_item_anchor_with(&default_style, 1, 0.0, bounds)
        );
        assert_eq!(PaneView::selected_item_anchor(2, 10.0, bounds), details);
    }

    #[test]
    fn details_headers_show_enabled_columns_and_widths() {
        let theme = shipped();
        let style = resolve_section(&theme, SectionId::MainPane);
        let role = LayoutMetrics::for_text_size(style.font.size).pane();
        let rows = details_source();
        let cells = details_header_cells(&rows, &style);
        assert_eq!(cells.len(), 7);
        let labels: Vec<&str> = cells.iter().map(|cell| cell.label).collect();
        assert_eq!(
            labels,
            vec![
                "Name",
                "Size",
                "Modified",
                "Permissions",
                "Owner",
                "Group",
                "Type"
            ]
        );
        assert_eq!(cells[0].target, DetailsHeader::Name);
        assert_eq!(cells[0].width, None);
        assert!(cells[0].active);
        assert_eq!(cells[1].width, Some(role.details_size_width));
        assert!(!cells[1].active);
        assert_eq!(cells[1].chevron, None);
        let mut narrow = rows;
        narrow.details_columns = vec![DetailsColumn::Size];
        let cells = details_header_cells(&narrow, &style);
        assert_eq!(cells.len(), 2);
        assert_eq!(cells[1].label, "Size");
    }

    #[test]
    fn details_headers_show_sort_chevrons() {
        let theme = shipped();
        let style = resolve_section(&theme, SectionId::MainPane);
        let mut rows = details_source();
        let cells = details_header_cells(&rows, &style);
        assert_eq!(
            cells[0].chevron,
            Some(crate::icons::sort_chevron_icon(false))
        );
        rows.reverse = true;
        let cells = details_header_cells(&rows, &style);
        assert_eq!(
            cells[0].chevron,
            Some(crate::icons::sort_chevron_icon(true))
        );
        rows.sort = SortKey::Mtime;
        let cells = details_header_cells(&rows, &style);
        assert!(!cells[0].active);
        assert!(cells[2].active);
        assert_eq!(
            cells[2].target,
            DetailsHeader::Column(DetailsColumn::Modified)
        );
        assert_eq!(
            cells[2].chevron,
            Some(crate::icons::sort_chevron_icon(true))
        );
        rows.sort = SortKey::Ext;
        assert!(
            details_header_cells(&rows, &style)
                .iter()
                .all(|cell| !cell.active)
        );
    }

    #[test]
    fn details_row_cells_align_values_and_widths() {
        let theme = shipped();
        let style = resolve_section(&theme, SectionId::MainPane);
        let role = LayoutMetrics::for_text_size(style.font.size).pane();
        let rows = details_source();
        let cells = details_row_cells(&rows, 0, &style).expect("the first row holds cells");
        assert_eq!(cells.len(), 7);
        assert_eq!(cells[0].target, DetailsHeader::Name);
        assert_eq!(cells[0].text, "alpha.txt");
        assert_eq!(cells[0].width, None);
        assert_eq!(cells[1].text, "1.5 KiB");
        assert_eq!(
            cells[1].width,
            Some(details_column_width(DetailsColumn::Size, &style))
        );
        assert_eq!(cells[2].text, "2024-02-29 12:34");
        assert_eq!(cells[3].text, "rw-r--r--");
        assert_eq!(cells[4].text, "1000");
        assert_eq!(cells[5].text, "100");
        assert_eq!(cells[6].text, "file");
        assert_eq!(cells[6].width, Some(role.details_type_width));
        let dir = details_row_cells(&rows, 1, &style).expect("the second row holds cells");
        assert_eq!(dir[6].text, "directory");
        assert_eq!(details_row_cells(&rows, 9, &style), None);
        assert_eq!(
            details_cell_text(&rows, 0, DetailsColumn::Owner).as_deref(),
            Some("1000")
        );
        assert_eq!(
            details_cell_text(&rows, 0, DetailsColumn::Permissions).as_deref(),
            Some("rw-r--r--")
        );
    }

    #[test]
    fn details_owner_group_names_and_all_sort_headers_work() {
        let theme = shipped();
        let style = resolve_section(&theme, SectionId::MainPane);
        let mut rows = rows_of(
            vec![{
                let mut entry = Entry::file("alpha.txt");
                entry.uid = 1000;
                entry.gid = 100;
                entry
            }],
            LineMode::All,
            Location::new_local("/tmp"),
        );
        rows.details_columns = vec![
            DetailsColumn::Permissions,
            DetailsColumn::Owner,
            DetailsColumn::Group,
            DetailsColumn::Type,
        ];
        rows.owner_names.users.insert(1000, "alice".to_string());
        rows.owner_names.groups.insert(100, "staff".to_string());
        assert_eq!(
            details_cell_text(&rows, 0, DetailsColumn::Owner).as_deref(),
            Some("alice")
        );
        assert_eq!(
            details_cell_text(&rows, 0, DetailsColumn::Group).as_deref(),
            Some("staff")
        );
        for (key, target) in [
            (SortKey::Permissions, DetailsColumn::Permissions),
            (SortKey::Owner, DetailsColumn::Owner),
            (SortKey::Group, DetailsColumn::Group),
            (SortKey::Type, DetailsColumn::Type),
        ] {
            assert_eq!(
                active_details_header(key),
                Some(DetailsHeader::Column(target))
            );
        }
        let cells = details_row_cells(&rows, 0, &style).expect("the row cells");
        assert_eq!(cells.len(), 1 + rows.details_columns.len());
    }

    #[test]
    fn hover_states_use_the_theme_hover_tint() {
        let theme = shipped();
        let style = resolve_section(&theme, SectionId::MainPane);
        assert_eq!(details_header_background(&style, false), style.bg);
        assert_eq!(details_header_background(&style, true), style.hover_bg);
        assert_eq!(details_header_colour(&style, true), style.fg);
        assert_eq!(details_header_colour(&style, false), style.muted);
    }

    #[test]
    fn pane_callbacks_compare_handler_identity() {
        let a = PaneCallbacks::default();
        let b = PaneCallbacks::default();
        assert!(a.same_handlers(&b));
        let handler: DetailsSortHandler = Rc::new(|_, _, _| {});
        let one = PaneCallbacks {
            details_sort: Some(handler.clone()),
            ..Default::default()
        };
        let mut two = PaneCallbacks {
            details_sort: Some(handler),
            ..Default::default()
        };
        assert!(one.same_handlers(&two));
        two.details_sort = Some(Rc::new(|_, _, _| {}));
        assert!(!one.same_handlers(&two));
        let columns: DetailsColumnsHandler = Rc::new(|_, _, _, _| {});
        let one = PaneCallbacks {
            details_columns: Some(columns),
            ..one
        };
        assert!(!one.same_handlers(&PaneCallbacks::default()));
    }
}
