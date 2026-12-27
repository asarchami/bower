//! The pane view: one virtualized list of the rows of one directory
//! (design section 5, R-2, N-2).

use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Instant, SystemTime};

use bower_config::{DetailsColumn, LineMode, Theme, ViewMode};
use bower_core::{ColumnSlice, NameQuery, Pane, START_PX, match_indices};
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
    ParentElement, Pixels, Point, Rgba, Role, ScrollHandle, Stateful, StatefulInteractiveElement,
    Styled, TestSupportExt, WeakEntity, Window, div, point, px,
};
use crate::root::Root;
use crate::surface::ResolvedSurface;

/// The height of one row at the default text size, in logical pixels.
pub const ROW_HEIGHT: f32 = 22.0;

/// The zero minimum width that lets a flex child shrink below its content.
pub const ZERO_MIN: Pixels = px(0.0);

/// The number of name lines of one icon tile (R-2).
pub const TILE_NAME_LINES: usize = 2;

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

/// The number of columns of the responsive icon grid (R-2, N-2).
///
/// The count fits whole tiles and the gaps between them. A narrow viewport
/// clamps to one column.
pub fn icon_grid_columns(viewport_width: f32, tile_width: f32, gap: f32) -> usize {
    if !viewport_width.is_finite() || !tile_width.is_finite() || tile_width <= 0.0 {
        return 1;
    }
    let gap = if gap.is_finite() { gap.max(0.0) } else { 0.0 };
    let cols = ((viewport_width + gap) / (tile_width + gap)).floor();
    if cols.is_finite() && cols >= 1.0 {
        cols as usize
    } else {
        1
    }
}

/// The icon grid columns from one viewport width and pane surface (R-2).
pub fn grid_columns_for_surface(viewport_width: f32, surface: &ResolvedSurface) -> usize {
    let padding = 2.0 * surface.shape.padding_x.as_f32();
    icon_grid_columns(
        viewport_width - padding,
        surface.shape.tile_width.as_f32(),
        surface.shape.item_gap.as_f32(),
    )
}

/// The virtualized rows of an icon grid (R-2, N-2).
pub fn grid_row_count(len: usize, cols: usize) -> usize {
    if len == 0 {
        0
    } else {
        len.div_ceil(cols.max(1))
    }
}

/// Step the icon grid cursor one tile left or right (R-2, C-2).
///
/// The step follows the flattened row order and clamps to the item range.
pub fn grid_step_horizontal(cursor: usize, len: usize, delta: isize) -> usize {
    if len == 0 {
        return 0;
    }
    let cursor = cursor.min(len - 1) as isize;
    (cursor + delta).clamp(0, (len - 1) as isize) as usize
}

/// Step the icon grid cursor one row up or down (R-2, C-2).
///
/// One step moves by `cols` items and clamps to the item range.
pub fn grid_step_vertical(cursor: usize, len: usize, cols: usize, delta: isize) -> usize {
    if len == 0 {
        return 0;
    }
    let cursor = cursor.min(len - 1) as isize;
    let step = cols.max(1) as isize;
    (cursor + delta * step).clamp(0, (len - 1) as isize) as usize
}

/// The drawn height of one icon-grid list row (R-2, D-4).
pub fn tile_row_height(surface: &ResolvedSurface) -> f32 {
    surface.shape.tile_height.as_f32() + surface.shape.item_gap.as_f32()
}

/// The tile origin inside one pane, relative to the pane content origin (R-2).
pub fn tile_origin_in_pane(
    index: usize,
    cols: usize,
    scroll_offset: f32,
    surface: &ResolvedSurface,
) -> (f32, f32) {
    let cols = cols.max(1);
    let row = index / cols;
    let col = index % cols;
    let step_x = surface.shape.tile_width.as_f32() + surface.shape.item_gap.as_f32();
    let step_y = tile_row_height(surface);
    (col as f32 * step_x, row as f32 * step_y - scroll_offset)
}

/// The list row that holds one item cursor (R-2, R-4, D-4).
pub fn selection_row(view_mode: ViewMode, cursor: usize, cols: usize) -> usize {
    match view_mode {
        ViewMode::Icons => cursor / cols.max(1),
        ViewMode::Details | ViewMode::Columns => cursor,
    }
}

/// The top-left anchor directly below the selected item (R-5).
///
/// `pane_bounds` is `(left, top, width, height)` in window coordinates.
/// `scroll_offset` is the vertical scroll for `Details` and `Icons`, and the
/// vertical scroll of the active column for `Columns`. For `Icons`, `cols`
/// is the grid column count. For `Columns`, `cols` is the active column
/// index. `Details` ignores `cols`.
///
/// The helper uses the built-in pane surface metrics. A caller with a custom
/// theme uses [`selected_item_anchor_with`].
pub fn selected_item_anchor(
    view_mode: ViewMode,
    cursor: usize,
    scroll_offset: f32,
    pane_bounds: (f32, f32, f32, f32),
    cols: usize,
) -> (f32, f32) {
    let theme = Theme::default();
    let surface = crate::surface::resolve(&theme, "pane");
    selected_item_anchor_with(
        &surface,
        view_mode,
        cursor,
        scroll_offset,
        pane_bounds,
        cols,
    )
}

/// The top-left anchor directly below the selected item for one surface (R-5).
pub fn selected_item_anchor_with(
    surface: &ResolvedSurface,
    kind: ViewMode,
    row: usize,
    offset: f32,
    area: (f32, f32, f32, f32),
    grid: usize,
) -> (f32, f32) {
    let (left, top, width, _height) = area;
    let row_height = row_height(surface);
    match kind {
        ViewMode::Details => (
            left,
            top + row_height + (row as f32 + 1.0) * row_height - offset,
        ),
        ViewMode::Icons => {
            let grid = if grid == 0 {
                grid_columns_for_surface(width, surface)
            } else {
                grid
            };
            let (x, y) = tile_origin_in_pane(row, grid, offset, surface);
            (left + x, top + y + surface.shape.tile_height.as_f32())
        }
        ViewMode::Columns => (
            left + grid as f32 * surface.shape.miller_column_width.as_f32(),
            top + (row as f32 + 1.0) * row_height - offset,
        ),
    }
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
    pub fn width(self, surface: &ResolvedSurface) -> Option<Pixels> {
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
pub fn details_column_width(column: DetailsColumn, surface: &ResolvedSurface) -> Pixels {
    match column {
        DetailsColumn::Size => surface.shape.details_size_width,
        DetailsColumn::Modified => surface.shape.details_modified_width,
        DetailsColumn::Permissions => surface.shape.details_permissions_width,
        DetailsColumn::Owner => surface.shape.details_owner_width,
        DetailsColumn::Group => surface.shape.details_group_width,
        DetailsColumn::Type => surface.shape.details_type_width,
    }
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
pub fn details_header_cells(rows: &RowSource, surface: &ResolvedSurface) -> Vec<DetailsHeaderCell> {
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
pub fn details_row_cells(
    rows: &RowSource,
    index: usize,
    surface: &ResolvedSurface,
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
pub fn details_header_background(surface: &ResolvedSurface, hovered: bool) -> Rgba {
    if hovered {
        surface.hover_bg
    } else {
        surface.bg
    }
}

/// The text colour of one `Details` header cell (R-3).
pub fn details_header_colour(surface: &ResolvedSurface, active: bool) -> Rgba {
    if active { surface.fg } else { surface.muted_fg }
}

/// The background colour of one icon tile (R-2, C-2).
pub fn tile_background(surface: &ResolvedSurface, base: Rgba, hovered: bool) -> Rgba {
    if hovered && base == surface.bg {
        surface.hover_bg
    } else {
        base
    }
}

/// The background colour of one Miller column cell (R-4, C-2).
pub fn column_cell_background(
    surface: &ResolvedSurface,
    active_path: bool,
    cursor: bool,
    hovered: bool,
) -> Rgba {
    if active_path {
        surface.active_bg
    } else if cursor {
        surface.marked_bg
    } else if hovered {
        surface.hover_bg
    } else {
        surface.bg
    }
}

/// One column descriptor of the Miller `Columns` strip (R-4).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ColumnsColumnInfo {
    /// The directory of the column (R-4).
    pub at: Location,
    /// The selected row of the column (R-4).
    pub cursor: usize,
    /// The entry count of the column (R-4).
    pub len: usize,
    /// True for the active pane column (R-4).
    pub active: bool,
    /// The child name on the active path in an ancestor column (R-4).
    pub active_child: Option<String>,
}

/// The direct child name of `child` below `parent` (R-4).
pub fn path_child_name(parent: &Location, child: &Location) -> Option<String> {
    if parent.scheme != child.scheme {
        return None;
    }
    let relative = child.path.strip_prefix(&parent.path).ok()?;
    relative
        .components()
        .next()
        .and_then(|component| component.as_os_str().to_str())
        .map(str::to_string)
}

/// The columns of the Miller strip: cached trail columns, then the active pane (R-4).
pub fn columns_info(rows: &RowSource) -> Vec<ColumnsColumnInfo> {
    let mut out = Vec::with_capacity(rows.columns_trail.len() + 1);
    for (index, slice) in rows.columns_trail.iter().enumerate() {
        let next_at = rows
            .columns_trail
            .get(index + 1)
            .map(|next| &next.at)
            .unwrap_or(&rows.at);
        out.push(ColumnsColumnInfo {
            at: slice.at.clone(),
            cursor: slice.cursor,
            len: slice.listing.len(),
            active: false,
            active_child: path_child_name(&slice.at, next_at),
        });
    }
    out.push(ColumnsColumnInfo {
        at: rows.at.clone(),
        cursor: rows.cursor,
        len: rows.count(),
        active: true,
        active_child: None,
    });
    out
}

/// The virtualized row count of the Miller strip (R-4, N-1).
pub fn columns_row_count(rows: &RowSource) -> usize {
    rows.columns_trail
        .iter()
        .map(|slice| slice.listing.len())
        .max()
        .unwrap_or(0)
        .max(rows.count())
}

/// The full horizontal width of the Miller strip (R-4).
pub fn columns_strip_width(columns: usize, surface: &ResolvedSurface) -> f32 {
    surface.shape.miller_column_width.as_f32() * columns.max(1) as f32
}

/// True when one entry of an ancestor column is on the active path (R-4).
pub fn column_entry_on_active_path(info: &ColumnsColumnInfo, entry: &Entry) -> bool {
    info.active_child
        .as_deref()
        .is_some_and(|name| entry.name_lossy() == name)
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
    /// The directory view mode of the pane (R-2).
    pub view_mode: ViewMode,
    /// The enabled `Details` columns of the pane (R-3).
    pub details_columns: Vec<DetailsColumn>,
    /// The sort key of the pane (R-3).
    pub sort: SortKey,
    /// True when the pane reverses its sort order (R-3).
    pub reverse: bool,
    /// The cached ancestor columns of the Miller `Columns` view (R-4).
    pub columns_trail: Vec<ColumnSlice>,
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
            view_mode: input.pane.view_mode,
            details_columns: input.pane.details_columns.clone(),
            sort: input.pane.sort,
            reverse: input.pane.reverse,
            columns_trail: input.pane.columns_trail.clone(),
            pane_id: input.pane.id,
            owner_names: bower_shared::OwnerNames::default(),
        }
    }

    /// The column count of the Miller strip: cached ancestry plus the active pane (R-4).
    pub fn column_count(&self) -> usize {
        self.columns_trail.len() + 1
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

/// Attach the standard row pointer paths to one stateful item element
/// (R-175, R-176, R-185, R-190, R-198, R-199).
fn attach_pointer_handlers(element: Stateful<Div>, pointer: &RowPointer) -> Stateful<Div> {
    let drag_root = pointer.sink.root.clone();
    let drag = PaneDrag {
        pane: pointer.sink.pane,
        at: pointer.at.clone(),
        is_dir: pointer.is_dir,
    };
    let element = element
        .on_click(row_click_handler(pointer))
        .on_mouse_down(MouseButton::Left, row_press_handler(pointer))
        .on_mouse_move(row_drag_move_handler(pointer))
        .on_drag(drag, |_, _, _, cx| cx.new(|_| Empty))
        .external_drag_payload::<PaneDrag>(move |drag, _window, cx| {
            native_drag_payload(drag_root.clone(), drag, cx)
        });
    element.on_mouse_down(MouseButton::Right, row_right_click_handler(pointer))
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

/// The painted values of one icon tile (R-2, C-2).
struct TilePaint {
    background: Rgba,
    border: Rgba,
    name_colour: Rgba,
    icon_colour: Rgba,
    label: String,
}

/// One Miller column cell target (R-4, C-2).
struct ColumnCellContext<'a> {
    column: usize,
    row: usize,
    entry: &'a Entry,
    info: &'a ColumnsColumnInfo,
    list: &'a WeakEntity<ListState<PaneDelegate>>,
}

/// The painted values of one Miller column cell (R-4, C-2).
struct ColumnCellPaint {
    background: Rgba,
    border: Rgba,
    name_colour: Rgba,
    icon_colour: Rgba,
    label: String,
}

/// One Miller column click handler (R-4, C-2).
fn column_click_handler(
    handler: ColumnEntryHandler,
    column: usize,
    row: usize,
    list: WeakEntity<ListState<PaneDelegate>>,
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    move |event: &ClickEvent, window, cx| {
        let action = click_action(event);
        cx.stop_propagation();
        handler(column, row, action, window, cx);
        let _ = list.update(cx, |state, cx| {
            state.set_right_clicked_index(None, window, cx);
        });
    }
}

/// One Miller column left-press handler (R-4, C-2).
fn column_press_handler(
    handler: ColumnEntryPressHandler,
    column: usize,
    row: usize,
) -> impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static {
    move |event: &MouseDownEvent, window, cx| {
        let (at, mods) = event.drag_args();
        handler(column, row, at, mods, window, cx);
    }
}

/// One Miller column drag move handler (R-4, C-2).
fn column_drag_handler(
    handler: ColumnEntryDragHandler,
    column: usize,
    row: usize,
) -> impl Fn(&MouseMoveEvent, &mut Window, &mut App) + 'static {
    move |event: &MouseMoveEvent, window, cx| {
        let (at, mods) = event.drag_args();
        handler(column, row, at, mods, window, cx);
    }
}

/// One Miller column right-press handler (R-4, C-2).
fn column_right_handler(
    handler: ColumnEntryRightHandler,
    column: usize,
    row: usize,
) -> impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static {
    move |event: &MouseDownEvent, window, cx| {
        cx.stop_propagation();
        let at = pointer_at(event.position.x, event.position.y);
        handler(column, row, at, window, cx);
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

/// The callback of one `Columns` entry press action (R-4, C-2).
pub type ColumnEntryHandler = Rc<dyn Fn(usize, usize, PaneRowClick, &mut Window, &mut App)>;

/// The callback of one `Columns` entry right press (R-4, C-2).
pub type ColumnEntryRightHandler = Rc<dyn Fn(usize, usize, (f32, f32), &mut Window, &mut App)>;

/// The callback of one `Columns` entry left press that can start a drag (R-4, C-2).
pub type ColumnEntryPressHandler =
    Rc<dyn Fn(usize, usize, (f32, f32), DragMods, &mut Window, &mut App)>;

/// The callback of one pointer move over a `Columns` entry during a drag (R-4, C-2).
pub type ColumnEntryDragHandler =
    Rc<dyn Fn(usize, usize, (f32, f32), DragMods, &mut Window, &mut App)>;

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
    /// The `Columns` entry left press action (R-4).
    pub column_entry: Option<ColumnEntryHandler>,
    /// The `Columns` entry right press (R-4).
    pub column_entry_right: Option<ColumnEntryRightHandler>,
    /// The `Columns` entry left press that can start a drag (R-4).
    pub column_entry_press: Option<ColumnEntryPressHandler>,
    /// The pointer move over a `Columns` entry during a drag (R-4).
    pub column_entry_drag: Option<ColumnEntryDragHandler>,
}

impl PaneCallbacks {
    /// True when two callback sets hold the same handlers (C-2).
    pub fn same_handlers(&self, other: &Self) -> bool {
        same_handler(&self.details_sort, &other.details_sort)
            && same_handler(&self.details_columns, &other.details_columns)
            && same_handler(&self.column_entry, &other.column_entry)
            && same_handler(&self.column_entry_right, &other.column_entry_right)
            && same_handler(&self.column_entry_press, &other.column_entry_press)
            && same_handler(&self.column_entry_drag, &other.column_entry_drag)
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
    /// The measured pane content width of the icon grid (R-2).
    pub viewport_width: f32,
    /// The `Details` header under the pointer (R-3, C-2).
    pub hover_header: Option<DetailsHeader>,
    /// The icon tile under the pointer (R-2, C-2).
    pub hover_tile: Option<usize>,
    /// The Miller column entry under the pointer (R-4, C-2).
    pub hover_column_entry: Option<(usize, usize)>,
    /// The horizontal scroll state of the Miller columns strip (R-4).
    pub columns_scroll: ScrollHandle,
    /// The column count that the scroll state last followed (R-4).
    columns_scroll_columns: usize,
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
            viewport_width: 0.0,
            hover_header: None,
            hover_tile: None,
            hover_column_entry: None,
            columns_scroll: ScrollHandle::new(),
            columns_scroll_columns: 0,
        }
    }

    /// The grid column count of the current pane width (R-2, D-4).
    pub fn grid_columns(&self) -> usize {
        grid_columns_for_surface(self.viewport_width, &self.surface)
    }

    /// The icon-grid row count of the current listing (R-2, D-4).
    pub fn grid_rows(&self) -> usize {
        grid_row_count(self.source.count(), self.grid_columns())
    }

    /// Keep the rightmost active Miller column visible (R-4).
    fn sync_columns_scroll(&mut self, columns: usize) -> bool {
        if columns == self.columns_scroll_columns {
            return false;
        }
        let viewport = self.columns_scroll.bounds().size.width.as_f32();
        if viewport <= 0.0 {
            return false;
        }
        self.columns_scroll_columns = columns;
        let total = columns_strip_width(columns, &self.surface);
        let offset_x = (total - viewport).max(0.0);
        let y = self.columns_scroll.offset().y;
        self.columns_scroll.set_offset(point(px(-offset_x), y));
        true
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

    /// The inner content of one `Details` row (R-3).
    fn row_content(&self, index: usize, entry: &Entry) -> impl IntoElement {
        let name_cell = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(self.surface.shape.item_gap)
            .flex_1()
            .overflow_hidden()
            .text_color(self.surface.fg)
            .child(self.row_icon(entry))
            .child(self.row_tag(self.source.clip_at(index)))
            .child(self.row_name(entry))
            .child(self.row_link(entry));
        let mut row = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(self.surface.shape.item_gap)
            .w_full()
            .child(name_cell);
        for column in &self.source.details_columns {
            row = row.child(
                div()
                    .w(details_column_width(*column, &self.surface))
                    .px(self.surface.shape.item_padding_x)
                    .overflow_hidden()
                    .text_color(self.surface.muted_fg)
                    .child(details_cell_text(&self.source, index, *column).unwrap_or_default()),
            );
        }
        row
    }

    /// The painted values of one icon tile (R-2, C-2).
    fn tile_paint(&self, index: usize, entry: &Entry) -> TilePaint {
        let state = self.row_state(index);
        let base = if state.current && self.focused {
            self.surface.active_bg
        } else {
            self.row_background(index, state)
        };
        let background = tile_background(&self.surface, base, self.hover_tile == Some(index));
        let border = if state.current && self.focused {
            self.surface.border.focus_color
        } else {
            background
        };
        let label =
            accessibility::row_label(&self.source.label(index), state.marked, state.current);
        TilePaint {
            background,
            border,
            name_colour: self.name_colour(entry).unwrap_or(self.surface.fg),
            icon_colour: self.entry_icon_colour(entry),
            label,
        }
    }

    /// The styled shell of one icon tile (R-2, C-2).
    fn tile_shell(
        &self,
        index: usize,
        entry: &Entry,
        paint: &TilePaint,
        list: &WeakEntity<ListState<PaneDelegate>>,
    ) -> Stateful<Div> {
        div()
            .id(("tile", index))
            .role(Role::Button)
            .aria_label(paint.label.clone())
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .w(self.surface.shape.tile_width)
            .h(self.surface.shape.tile_height)
            .gap(self.surface.shape.item_gap)
            .bg(paint.background)
            .border(self.surface.border.focus_width)
            .border_color(paint.border)
            .rounded(self.surface.radius)
            .child(
                div()
                    .text_color(paint.icon_colour)
                    .text_size(px(self.surface.shape.tile_icon_size))
                    .child(crate::icons::entry_icon(entry)),
            )
            .child(
                div()
                    .w_full()
                    .text_center()
                    .line_clamp(TILE_NAME_LINES)
                    .text_color(paint.name_colour)
                    .child(entry.name_lossy().into_owned()),
            )
            .on_hover(hover_flag_handler(
                list,
                index,
                |delegate| delegate.hover_tile,
                |delegate, next| delegate.hover_tile = next,
            ))
    }

    /// One icon tile of the virtualized `Icons` grid (R-2, D-4).
    fn tile_element(
        &self,
        index: usize,
        entry: &Entry,
        list: &WeakEntity<ListState<PaneDelegate>>,
    ) -> AnyElement {
        let paint = self.tile_paint(index, entry);
        let mut tile = self.tile_shell(index, entry, &paint, list);
        if let Some(sink) = &self.pointer {
            let pointer = RowPointer {
                sink: sink.clone(),
                list: list.clone(),
                index,
                at: self.source.at.join(&entry.name),
                is_dir: entry.kind == Kind::Dir,
                icon_tile: true,
            };
            tile = attach_pointer_handlers(tile, &pointer);
        }
        tile.test_support().into_any_element()
    }

    /// Apply the pane font to one list row (R-251).
    fn styled_list_row(&self, mut row: ListItem) -> ListItem {
        if let Some(family) = &self.surface.font.family {
            row = row.font_family(family.clone());
        }
        if let Some(weight) = self.surface.font.weight {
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
        let state = self.row_state(index);
        let label =
            accessibility::row_label(&self.source.label(index), state.marked, state.current);
        let background = self.row_background(index, state);
        let surface = &self.surface;
        let row = ListItem::new(("row", index))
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
        let row = self.styled_list_row(row);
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

    /// One virtualized row of the `Icons` grid (R-2, D-4).
    fn grid_row_item(
        &self,
        grid_row: usize,
        cx: &mut Context<ListState<PaneDelegate>>,
    ) -> Option<ListItem> {
        let cols = self.grid_columns();
        let start = grid_row * cols;
        let count = self.source.count();
        if start >= count {
            return None;
        }
        let end = (start + cols).min(count);
        let mut tiles = div()
            .flex()
            .flex_row()
            .items_start()
            .gap(self.surface.shape.item_gap)
            .w_full()
            .h(px(tile_row_height(&self.surface)));
        let list = cx.weak_entity();
        for index in start..end {
            if let Some(entry) = self.source.entry(index) {
                tiles = tiles.child(self.tile_element(index, entry, &list));
            }
        }
        let row = ListItem::new(("grid-row", grid_row))
            .px(ZERO_MIN)
            .py(ZERO_MIN)
            .w_full()
            .h(px(tile_row_height(&self.surface)))
            .text_size(px(self.surface.font.size))
            .text_color(self.surface.fg)
            .child(tiles);
        Some(self.styled_list_row(row))
    }

    /// The row state of one Miller column cell (R-4).
    fn column_row_state(&self, ctx: &ColumnCellContext<'_>) -> RowState {
        if !ctx.info.active {
            return RowState {
                current: false,
                marked: false,
                clip: None,
            };
        }
        RowState {
            current: ctx.row == self.source.cursor,
            marked: self.source.is_marked(ctx.row),
            clip: self.source.clip_at(ctx.row),
        }
    }

    /// The background of one active Miller column cell (R-4, C-2).
    fn active_column_background(&self, row: usize, state: RowState, hovered: bool) -> Rgba {
        let base = if state.current && self.focused {
            self.surface.active_bg
        } else {
            self.row_background(row, state)
        };
        tile_background(&self.surface, base, hovered)
    }

    /// The painted values of one Miller column cell (R-4, C-2).
    fn column_cell_paint(&self, ctx: &ColumnCellContext<'_>) -> ColumnCellPaint {
        let active_column = ctx.info.active;
        let state = self.column_row_state(ctx);
        let active_path = !active_column && column_entry_on_active_path(ctx.info, ctx.entry);
        let hovered = self.hover_column_entry == Some((ctx.column, ctx.row));
        let background = if active_column {
            self.active_column_background(ctx.row, state, hovered)
        } else {
            column_cell_background(
                &self.surface,
                active_path,
                ctx.row == ctx.info.cursor,
                hovered,
            )
        };
        let focused = active_column && state.current && self.focused;
        let label = if active_column {
            accessibility::row_label(&self.source.label(ctx.row), state.marked, state.current)
        } else {
            let name = format!(
                "{}{}",
                ctx.entry.name_lossy(),
                symlink_suffix(ctx.entry).unwrap_or_default()
            );
            accessibility::row_label(&name, false, false)
        };
        ColumnCellPaint {
            background,
            border: if focused {
                self.surface.border.focus_color
            } else {
                background
            },
            name_colour: self.name_colour(ctx.entry).unwrap_or(self.surface.fg),
            icon_colour: self.entry_icon_colour(ctx.entry),
            label,
        }
    }

    /// One entry cell element of one Miller column (R-4).
    fn column_cell_element(
        &self,
        ctx: &ColumnCellContext<'_>,
        paint: &ColumnCellPaint,
    ) -> Stateful<Div> {
        let index = ctx.row * self.source.column_count() + ctx.column;
        let mut cell = div()
            .id(("columns-cell", index))
            .role(Role::Button)
            .aria_label(paint.label.clone())
            .flex()
            .flex_row()
            .items_center()
            .gap(self.surface.shape.item_gap)
            .w(self.surface.shape.miller_column_width)
            .h(px(row_height(&self.surface)))
            .px(self.surface.shape.item_padding_x)
            .overflow_hidden()
            .bg(paint.background)
            .border_l(self.surface.border.focus_width)
            .border_color(paint.border)
            .text_color(paint.name_colour)
            .rounded(self.surface.radius)
            .child(
                div()
                    .text_color(paint.icon_colour)
                    .child(crate::icons::entry_icon(ctx.entry)),
            )
            .child(
                div()
                    .flex_1()
                    .truncate()
                    .child(ctx.entry.name_lossy().into_owned()),
            )
            .on_hover(hover_flag_handler(
                ctx.list,
                (ctx.column, ctx.row),
                |delegate| delegate.hover_column_entry,
                |delegate, next| delegate.hover_column_entry = next,
            ));
        if ctx.entry.kind == Kind::Dir {
            cell = cell.child(
                div()
                    .text_color(self.surface.muted_fg)
                    .child(crate::icons::folder_chevron_icon()),
            );
        }
        cell
    }

    /// Attach the pointer paths of one Miller column cell (R-4, C-2).
    fn attach_column_pointer(
        &self,
        cell: Stateful<Div>,
        ctx: &ColumnCellContext<'_>,
    ) -> Stateful<Div> {
        let callbacks = &self.callbacks;
        let has_callbacks = callbacks.column_entry.is_some()
            || callbacks.column_entry_right.is_some()
            || callbacks.column_entry_press.is_some()
            || callbacks.column_entry_drag.is_some();
        if has_callbacks {
            let mut cell = self.attach_column_callbacks(cell, ctx.column, ctx.row, ctx.list);
            if let Some(sink) = &self.pointer {
                let drag = PaneDrag {
                    pane: self.source.pane_id,
                    at: ctx.info.at.join(&ctx.entry.name),
                    is_dir: ctx.entry.kind == Kind::Dir,
                };
                let drag_root = sink.root.clone();
                cell = cell.on_drag(drag, |_, _, _, cx| cx.new(|_| Empty));
                cell = cell.external_drag_payload::<PaneDrag>(move |drag, _window, cx| {
                    native_drag_payload(drag_root.clone(), drag, cx)
                });
            }
            return cell;
        }
        if ctx.info.active
            && let Some(sink) = &self.pointer
        {
            let pointer = RowPointer {
                sink: sink.clone(),
                list: ctx.list.clone(),
                index: ctx.row,
                at: ctx.info.at.join(&ctx.entry.name),
                is_dir: ctx.entry.kind == Kind::Dir,
                icon_tile: false,
            };
            return attach_pointer_handlers(cell, &pointer);
        }
        cell
    }

    /// One entry cell of one Miller column (R-4).
    fn column_cell(&self, ctx: ColumnCellContext<'_>) -> AnyElement {
        let paint = self.column_cell_paint(&ctx);
        let cell = self.column_cell_element(&ctx, &paint);
        self.attach_column_pointer(cell, &ctx)
            .test_support()
            .into_any_element()
    }

    /// Attach the view-mode callbacks of one Miller column cell (R-4, C-2).
    fn attach_column_callbacks(
        &self,
        cell: Stateful<Div>,
        column: usize,
        row: usize,
        list: &WeakEntity<ListState<PaneDelegate>>,
    ) -> Stateful<Div> {
        let callbacks = self.callbacks.clone();
        let mut cell = cell;
        if let Some(handler) = callbacks.column_entry.clone() {
            cell = cell.on_click(column_click_handler(handler, column, row, list.clone()));
        }
        if let Some(handler) = callbacks.column_entry_press.clone() {
            cell = cell.on_mouse_down(
                MouseButton::Left,
                column_press_handler(handler, column, row),
            );
        }
        if let Some(handler) = callbacks.column_entry_drag.clone() {
            cell = cell.on_mouse_move(column_drag_handler(handler, column, row));
        }
        if let Some(handler) = callbacks.column_entry_right.clone() {
            cell = cell.on_mouse_down(
                MouseButton::Right,
                column_right_handler(handler, column, row),
            );
        }
        cell
    }

    /// One virtualized row of the Miller `Columns` strip (R-4, N-1).
    fn columns_row_item(
        &self,
        row: usize,
        cx: &mut Context<ListState<PaneDelegate>>,
    ) -> Option<ListItem> {
        if row >= columns_row_count(&self.source) {
            return None;
        }
        let info = columns_info(&self.source);
        let columns = info.len();
        let width = px(columns_strip_width(columns, &self.surface));
        let list = cx.weak_entity();
        let mut strip = div()
            .flex()
            .flex_row()
            .w(width)
            .h(px(row_height(&self.surface)));
        for (column, column_info) in info.iter().enumerate() {
            let entry = if column < self.source.columns_trail.len() {
                let slice = &self.source.columns_trail[column];
                slice.listing.entries.get(row)
            } else {
                self.source.entries.get(row)
            };
            let Some(entry) = entry else {
                continue;
            };
            strip = strip.child(self.column_cell(ColumnCellContext {
                column,
                row,
                entry,
                info: column_info,
                list: &list,
            }));
        }
        let base_row = ListItem::new(("columns-row", row))
            .px(ZERO_MIN)
            .py(ZERO_MIN)
            .w(width)
            .h(px(row_height(&self.surface)))
            .text_size(px(self.surface.font.size))
            .text_color(self.surface.fg)
            .child(strip);
        Some(self.styled_list_row(base_row))
    }

    /// The resolved icon colour of one entry (R-2, R-4).
    fn entry_icon_colour(&self, entry: &Entry) -> Rgba {
        let icon = bower_shared::icon::kind_icon(entry).to_string();
        self.surface
            .icon
            .get(&icon)
            .copied()
            .unwrap_or(self.surface.fg)
    }

    /// The icon cell of one row.
    fn row_icon(&self, entry: &Entry) -> impl IntoElement {
        div()
            .w(self.surface.shape.icon_width)
            .text_color(self.entry_icon_colour(entry))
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
        match self.source.view_mode {
            ViewMode::Details => self.source.count(),
            ViewMode::Icons => self.grid_rows(),
            ViewMode::Columns => columns_row_count(&self.source),
        }
    }

    fn render_item(
        &mut self,
        ix: IndexPath,
        _window: &mut Window,
        cx: &mut Context<ListState<Self>>,
    ) -> Option<Self::Item> {
        match self.source.view_mode {
            ViewMode::Details => self.details_item(ix.row, cx),
            ViewMode::Icons => self.grid_row_item(ix.row, cx),
            ViewMode::Columns => self.columns_row_item(ix.row, cx),
        }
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

    /// The list element with its `Details` header and `Columns` scroll strip.
    ///
    /// The root renderer calls this form so the sticky header sits above the
    /// virtualized list and the Miller strip scrolls horizontally (R-2, R-3,
    /// R-4).
    pub fn element_in<C: AppContext>(
        state: &Entity<ListState<PaneDelegate>>,
        cx: &mut C,
    ) -> AnyElement {
        let snapshot = pane_view_snapshot(state, cx);
        let list = List::new(state);
        match snapshot.view_mode {
            ViewMode::Details => {
                let header = details_header_element(&DetailsHeaderContext {
                    state,
                    cells: &snapshot.cells,
                    hover: snapshot.hover,
                    surface: &snapshot.surface,
                    callbacks: &snapshot.callbacks,
                });
                pane_column_element(Some(header), list)
            }
            ViewMode::Icons => pane_column_element(None, list),
            ViewMode::Columns => {
                let (columns, scroll) = state.read_with(cx, |list, _| {
                    (
                        list.delegate().source.column_count(),
                        list.delegate().columns_scroll.clone(),
                    )
                });
                state.update(cx, |list, cx| {
                    if list.delegate_mut().sync_columns_scroll(columns) {
                        cx.notify();
                    }
                });
                columns_strip_element(list, columns, &snapshot.surface, &scroll)
            }
        }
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

    /// Set the measured pane content width used by the `Icons` grid (R-2).
    pub fn set_viewport_width<C: AppContext>(
        state: &Entity<ListState<PaneDelegate>>,
        width: f32,
        cx: &mut C,
    ) -> bool {
        let width = if width.is_finite() {
            width.max(0.0)
        } else {
            0.0
        };
        let same = state.read_with(cx, |list, _| {
            (list.delegate().viewport_width - width).abs() < f32::EPSILON
        });
        if same {
            return false;
        }
        state.update(cx, |list, cx| {
            list.delegate_mut().viewport_width = width;
            cx.notify();
        });
        true
    }

    /// The top-left anchor directly below the selected item (R-5).
    pub fn selected_item_anchor(
        mode: ViewMode,
        item: usize,
        scroll: f32,
        bounds: (f32, f32, f32, f32),
        grid_cols: usize,
    ) -> (f32, f32) {
        selected_item_anchor(mode, item, scroll, bounds, grid_cols)
    }
}

/// The read values of one pane element draw (R-2 to R-4).
struct PaneElementSnapshot {
    view_mode: ViewMode,
    cells: Vec<DetailsHeaderCell>,
    hover: Option<DetailsHeader>,
    surface: ResolvedSurface,
    callbacks: PaneCallbacks,
}

/// Read the element values of one pane list (R-2 to R-4).
fn pane_view_snapshot<C: AppContext>(
    state: &Entity<ListState<PaneDelegate>>,
    cx: &C,
) -> PaneElementSnapshot {
    state.read_with(cx, |list, _| {
        let delegate = list.delegate();
        PaneElementSnapshot {
            view_mode: delegate.source.view_mode,
            cells: details_header_cells(&delegate.source, &delegate.surface),
            hover: delegate.hover_header,
            surface: delegate.surface.clone(),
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

/// The horizontally scrollable Miller columns strip element (R-4).
fn columns_strip_element(
    list: impl IntoElement,
    columns: usize,
    surface: &ResolvedSurface,
    scroll: &ScrollHandle,
) -> AnyElement {
    let width = px(columns_strip_width(columns, surface));
    div()
        .flex()
        .flex_col()
        .size_full()
        .min_w(ZERO_MIN)
        .child(
            div()
                .id("pane-columns-scroll")
                .flex_1()
                .w_full()
                .min_w(ZERO_MIN)
                .overflow_x_scroll()
                .track_scroll(scroll)
                .child(div().w(width).h_full().child(list)),
        )
        .into_any_element()
}

/// The sticky `Details` column header row (R-3, C-2).
struct DetailsHeaderContext<'a> {
    state: &'a Entity<ListState<PaneDelegate>>,
    cells: &'a [DetailsHeaderCell],
    hover: Option<DetailsHeader>,
    surface: &'a ResolvedSurface,
    callbacks: &'a PaneCallbacks,
}

/// The sticky `Details` column header row (R-3, C-2).
fn details_header_element(ctx: &DetailsHeaderContext<'_>) -> Div {
    let surface = ctx.surface;
    let mut bar = div()
        .flex()
        .flex_row()
        .items_center()
        .w_full()
        .h(px(row_height(surface)))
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
    let hovered = ctx.hover == Some(cell.target);
    let mut item = div()
        .id(("details-header", index))
        .role(Role::Button)
        .aria_label(cell.label)
        .flex()
        .flex_row()
        .items_center()
        .gap(surface.shape.item_gap)
        .h(px(row_height(surface)))
        .px(surface.shape.item_padding_x)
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
            view_mode: ViewMode::Details,
            details_columns: Vec::new(),
            sort: SortKey::Name,
            reverse: false,
            columns_trail: Vec::new(),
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

    struct ColumnsFixture {
        rows: RowSource,
        root: Location,
        sub: Location,
        deep: Location,
        sub_entry: Entry,
        other: Entry,
        deep_entry: Entry,
        sibling: Entry,
    }

    fn columns_fixture() -> ColumnsFixture {
        let root = Location::new_local("/tmp/root");
        let sub = root.join("sub");
        let deep = sub.join("deep");
        let mut sub_entry = Entry::file("sub");
        sub_entry.kind = Kind::Dir;
        let other = Entry::file("other.txt");
        let mut deep_entry = Entry::file("deep");
        deep_entry.kind = Kind::Dir;
        let sibling = Entry::file("sibling.txt");
        let mut rows = source_of(vec![Entry::file("file.txt")], LineMode::Name);
        rows.at = deep.clone();
        rows.columns_trail = vec![
            ColumnSlice {
                at: root.clone(),
                listing: Listing {
                    at: root.clone(),
                    entries: Arc::from(vec![sub_entry.clone(), other.clone()]),
                    generation: 0,
                    readable: true,
                    truncated: false,
                },
                cursor: 0,
            },
            ColumnSlice {
                at: sub.clone(),
                listing: Listing {
                    at: sub.clone(),
                    entries: Arc::from(vec![deep_entry.clone(), sibling.clone()]),
                    generation: 0,
                    readable: true,
                    truncated: false,
                },
                cursor: 0,
            },
        ];
        ColumnsFixture {
            rows,
            root,
            sub,
            deep,
            sub_entry,
            other,
            deep_entry,
            sibling,
        }
    }

    #[test]
    fn icon_grid_columns_fits_whole_tiles_and_clamps_to_one() {
        assert_eq!(icon_grid_columns(300.0, 96.0, 6.0), 3);
        assert_eq!(icon_grid_columns(294.0, 96.0, 6.0), 2);
        assert_eq!(icon_grid_columns(96.0, 96.0, 6.0), 1);
        assert_eq!(icon_grid_columns(20.0, 96.0, 6.0), 1);
        assert_eq!(icon_grid_columns(0.0, 96.0, 6.0), 1);
        assert_eq!(icon_grid_columns(-50.0, 96.0, 6.0), 1);
        assert_eq!(icon_grid_columns(300.0, 0.0, 6.0), 1);
        let theme = shipped();
        let style = surface::resolve(&theme, "pane");
        assert_eq!(grid_columns_for_surface(300.0, &style), 3);
        assert_eq!(grid_columns_for_surface(40.0, &style), 1);
        assert_eq!(grid_row_count(10, 4), 3);
        assert_eq!(grid_row_count(0, 4), 0);
        assert_eq!(grid_row_count(5, 0), 5);
    }

    #[test]
    fn grid_steps_move_by_column_and_clamp() {
        assert_eq!(grid_step_horizontal(0, 10, 1), 1);
        assert_eq!(grid_step_horizontal(9, 10, 1), 9);
        assert_eq!(grid_step_horizontal(0, 10, -1), 0);
        assert_eq!(grid_step_horizontal(0, 0, 1), 0);
        assert_eq!(grid_step_vertical(2, 10, 4, 1), 6);
        assert_eq!(grid_step_vertical(5, 10, 4, -1), 1);
        assert_eq!(grid_step_vertical(8, 10, 4, 1), 9);
        assert_eq!(grid_step_vertical(1, 10, 4, -1), 0);
        assert_eq!(grid_step_vertical(1, 0, 4, 1), 0);
        assert_eq!(grid_step_vertical(3, 10, 0, 1), 4);
        assert_eq!(selection_row(ViewMode::Details, 7, 4), 7);
        assert_eq!(selection_row(ViewMode::Icons, 7, 4), 1);
        assert_eq!(selection_row(ViewMode::Columns, 7, 4), 7);
    }

    #[test]
    fn tile_geometry_and_selected_anchor_follow_the_view_mode() {
        let theme = shipped();
        let style = surface::resolve(&theme, "pane");
        let row = row_height(&style);
        assert_eq!(tile_row_height(&style), 94.0);
        assert_eq!(tile_origin_in_pane(6, 4, 10.0, &style), (204.0, 84.0));
        let bounds = (100.0, 50.0, 800.0, 600.0);
        let details = selected_item_anchor_with(&style, ViewMode::Details, 2, 10.0, bounds, 0);
        assert_eq!(details, (100.0, 40.0 + 4.0 * row));
        let icons = selected_item_anchor_with(&style, ViewMode::Icons, 6, 10.0, bounds, 4);
        assert_eq!(icons, (304.0, 50.0 + 84.0 + 88.0));
        let auto_cols = selected_item_anchor_with(&style, ViewMode::Icons, 14, 10.0, bounds, 0);
        let seven_cols = selected_item_anchor_with(&style, ViewMode::Icons, 14, 10.0, bounds, 7);
        let eight_cols = selected_item_anchor_with(&style, ViewMode::Icons, 14, 10.0, bounds, 8);
        assert_eq!(auto_cols, seven_cols);
        assert_ne!(auto_cols, eight_cols);
        let columns = selected_item_anchor_with(&style, ViewMode::Columns, 2, 5.0, bounds, 1);
        assert_eq!(columns, (340.0, 45.0 + 3.0 * row));
        let default_style = surface::resolve(&Theme::default(), "pane");
        assert_eq!(
            selected_item_anchor(ViewMode::Icons, 1, 0.0, bounds, 3),
            selected_item_anchor_with(&default_style, ViewMode::Icons, 1, 0.0, bounds, 3)
        );
        assert_eq!(
            PaneView::selected_item_anchor(ViewMode::Details, 2, 10.0, bounds, 0),
            details
        );
    }

    #[test]
    fn details_headers_show_enabled_columns_and_widths() {
        let theme = shipped();
        let style = surface::resolve(&theme, "pane");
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
        assert_eq!(cells[1].width, Some(style.shape.details_size_width));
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
        let style = surface::resolve(&theme, "pane");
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
        let style = surface::resolve(&theme, "pane");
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
        assert_eq!(cells[6].width, Some(style.shape.details_type_width));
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
        let style = surface::resolve(&theme, "pane");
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
    fn columns_strip_lists_ancestors() {
        let theme = shipped();
        let style = surface::resolve(&theme, "pane");
        let fixture = columns_fixture();
        let info = columns_info(&fixture.rows);
        assert_eq!(info.len(), 3);
        assert_eq!(info[0].at, fixture.root);
        assert_eq!(info[0].active_child.as_deref(), Some("sub"));
        assert_eq!(info[1].at, fixture.sub);
        assert_eq!(info[1].active_child.as_deref(), Some("deep"));
        assert!(info[2].active);
        assert_eq!(info[2].len, 1);
        assert_eq!(info[2].active_child, None);
        assert_eq!(columns_row_count(&fixture.rows), 2);
        assert_eq!(columns_strip_width(3, &style), 720.0);
        assert_eq!(fixture.rows.column_count(), 3);
    }

    #[test]
    fn columns_strip_marks_the_active_path() {
        let fixture = columns_fixture();
        let info = columns_info(&fixture.rows);
        assert!(column_entry_on_active_path(&info[0], &fixture.sub_entry));
        assert!(!column_entry_on_active_path(&info[0], &fixture.other));
        assert!(column_entry_on_active_path(&info[1], &fixture.deep_entry));
        assert!(!column_entry_on_active_path(&info[1], &fixture.sibling));
        assert_eq!(
            path_child_name(&fixture.root, &fixture.deep).as_deref(),
            Some("sub")
        );
        assert_eq!(path_child_name(&fixture.root, &fixture.root), None);
        assert_eq!(path_child_name(&fixture.sub, &fixture.root), None);
    }

    #[test]
    fn hover_states_use_the_theme_hover_tint() {
        let theme = shipped();
        let style = surface::resolve(&theme, "pane");
        assert_eq!(details_header_background(&style, false), style.bg);
        assert_eq!(details_header_background(&style, true), style.hover_bg);
        assert_eq!(details_header_colour(&style, true), style.fg);
        assert_eq!(details_header_colour(&style, false), style.muted_fg);
        assert_eq!(tile_background(&style, style.bg, true), style.hover_bg);
        assert_eq!(
            tile_background(&style, style.marked_bg, true),
            style.marked_bg
        );
        assert_eq!(
            column_cell_background(&style, true, true, true),
            style.active_bg
        );
        assert_eq!(
            column_cell_background(&style, false, true, true),
            style.marked_bg
        );
        assert_eq!(
            column_cell_background(&style, false, false, true),
            style.hover_bg
        );
        assert_eq!(
            column_cell_background(&style, false, false, false),
            style.bg
        );
    }

    #[test]
    fn the_icon_grid_stays_virtualized_by_rows() {
        let theme = shipped();
        let surface_style = surface::resolve(&theme, "pane");
        let mut rows = source(10, LineMode::Name);
        rows.view_mode = ViewMode::Icons;
        let mut delegate = PaneDelegate::new(DelegateInput {
            source: rows,
            surface: surface_style.clone(),
            drag: surface::resolve(&theme, "drag"),
            focused: true,
        });
        delegate.viewport_width = 300.0;
        assert_eq!(delegate.grid_columns(), 3);
        assert_eq!(delegate.grid_rows(), 4);
        assert!(delegate.grid_rows() < delegate.source.count());
        let mut rows = source(10, LineMode::Name);
        rows.view_mode = ViewMode::Icons;
        delegate.source = rows;
        delegate.viewport_width = 40.0;
        assert_eq!(delegate.grid_columns(), 1);
        assert_eq!(delegate.grid_rows(), 10);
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
        let click: ColumnEntryHandler = Rc::new(|_, _, _, _, _| {});
        let one = PaneCallbacks {
            column_entry: Some(click),
            ..one
        };
        assert!(!one.same_handlers(&PaneCallbacks::default()));
    }
}
