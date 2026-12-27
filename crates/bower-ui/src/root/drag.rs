//! Drag navigation, modifiers, drop, and cancel (design sections 11 to 14,
//! R-186 to R-191).
//!
//! The module holds the `Root` drag helpers. It reads and writes the state and
//! calls the storage and task seams, so it makes no file system call (N-35).

use std::time::{Duration, Instant, SystemTime};

use bower_core::{
    Axis, ConflictChoice, ConflictPolicy, ConflictPrompt, DragAction, Node, Pane, Place, PlaceKind,
    Plan, PlanKind, PlanRequest, Priority, START_PX, SidebarSection, build_plan, keep_both_name,
    section_of,
};
use bower_fs::Storage;
use bower_shared::{Kind, Location, PaneId, Scheme};

use crate::drag_ui::{DragHover, DragMods, DragUi};
use crate::dropzone::{self, ZoneAnswer, plan_for};
use crate::gpui_prelude::component::list::ListState;
use crate::gpui_prelude::{
    App, Context, Entity, ExternalDragPayload, ExternalPaths, Pixels, Rgba, Window,
};
use crate::layout_metrics::LayoutMetrics;
use crate::pane::{DropLook, PaneDelegate, PaneDrag};
use crate::surface::{ResolvedSection, SectionId, resolve_section};

use super::Root;
use super::model::{focus_pane, pane_mut_by_id, split_plan};

/// The command id of the drag drop conflict row (R-27).
pub(super) const DRAG_DROP_COMMAND: &str = "drag:drop";

/// The one message of an external drop on an SSH pane (R-5).
const SSH_DROP_MESSAGE: &str = "not supported inside an ssh pane";

/// The width of one resize gutter (R-5).
pub(super) const RESIZE_GUTTER_WIDTH: f32 = 4.0;

/// The minimum sidebar share (R-5).
const SIDEBAR_MIN_SHARE: f32 = 0.10;

/// The maximum sidebar share (R-5).
const SIDEBAR_MAX_SHARE: f32 = 0.45;

/// The minimum split ratio (R-5).
const SPLIT_MIN_RATIO: f32 = 0.15;

/// The maximum split ratio (R-5).
const SPLIT_MAX_RATIO: f32 = 0.85;

/// The reset split ratio of a double click (R-5).
const SPLIT_RESET_RATIO: f32 = 0.5;

/// One resize gutter of the window (R-5).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ResizeTarget {
    /// The gutter between the sidebar and the main column.
    Sidebar,
    /// The gutter between the two split panes on one axis.
    Split(Axis),
}

/// The active resize gutter drag (R-5).
#[derive(Clone, Copy, Debug)]
pub(super) struct ResizeDrag {
    target: ResizeTarget,
    start_ratio: f32,
    start_at: f32,
    span: f32,
}

/// The armed or active sidebar row reorder drag (R-7, C-2).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct SidebarReorderDrag {
    /// The section that owns the dragged row.
    pub(super) section: SidebarSection,
    /// The row index of the left press.
    pub(super) from_index: usize,
    /// The pointer position of the left press.
    pub(super) start_at: (f32, f32),
    /// True once the pointer moved past `START_PX`.
    pub(super) active: bool,
    /// The same-section row under the pointer.
    pub(super) target_index: Option<usize>,
}

/// The approximate width of one sidebar name character in ems (R-9).
const SIDEBAR_NAME_WIDTH_EM: f32 = 0.6;

/// The approximate width of one pane row name character in ems (R-2).
const PANE_NAME_WIDTH_EM: f32 = 0.6;

/// The delay before a user-added favorite row shows its full path (R-9).
const SIDEBAR_PATH_TOOLTIP_DELAY: Duration = Duration::from_millis(600);

/// The displayed sidebar tooltip: row index, text, and pointer anchor (R-9).
type SidebarTooltip = (usize, String, (f32, f32));

/// The pending full-path tooltip of one hovered favorite row (R-9).
#[derive(Clone, Debug, PartialEq)]
pub(super) struct SidebarTooltipTimer {
    index: usize,
    path: String,
    anchor: (f32, f32),
    due: Instant,
}

/// The sources and target of one external copy drop.
struct ExternalCopy {
    sources: Vec<Location>,
    target: Location,
}

/// The drop target under the pointer during a drag (R-187, R-191).
#[derive(Clone, Debug, PartialEq)]
pub(super) enum DragTarget {
    /// The body of one pane (R-191).
    PaneBody { pane: PaneId, at: Location },
    /// One row of one pane (R-187, R-191).
    PaneRow {
        pane: PaneId,
        index: usize,
        row: Location,
        pane_at: Location,
        dir: bool,
    },
    /// One sidebar place row (R-187, R-191).
    SidebarRow {
        index: usize,
        at: Location,
        kind: PlaceKind,
    },
    /// One sidebar `Places` heading anchor row (R-1, A-4, R-224).
    SidebarPlacesHeading { anchor: usize },
    /// One tab chip (R-191).
    TabChip { index: usize, at: Location },
}

impl DragTarget {
    /// True when the target accepts a favorite addition (R-223).
    fn adds_favorite(&self) -> bool {
        match self {
            DragTarget::SidebarPlacesHeading { .. } => true,
            DragTarget::SidebarRow { kind, .. } => {
                matches!(kind, PlaceKind::FavoriteFile | PlaceKind::FavoriteFilesMore)
            }
            _ => false,
        }
    }

    /// True when the row rejects a drop (R-191).
    fn rejects(&self) -> bool {
        match self {
            DragTarget::SidebarRow { at, kind, .. } => {
                !matches!(kind, PlaceKind::FavoriteFile | PlaceKind::FavoriteFilesMore)
                    && at.scheme != Scheme::Local
            }
            DragTarget::SidebarPlacesHeading { .. } => false,
            _ => false,
        }
    }

    /// The directory that takes the drop (R-191).
    fn directory(&self) -> Location {
        match self {
            DragTarget::PaneBody { at, .. } => at.clone(),
            DragTarget::PaneRow {
                row, pane_at, dir, ..
            } => {
                if *dir {
                    row.clone()
                } else {
                    pane_at.clone()
                }
            }
            DragTarget::SidebarRow { at, .. } => at.clone(),
            DragTarget::SidebarPlacesHeading { .. } => Location::new_local(""),
            DragTarget::TabChip { at, .. } => at.clone(),
        }
    }

    /// The directory that starts the spring-load timer (R-187).
    fn hover_directory(&self) -> Option<Location> {
        match self {
            DragTarget::PaneRow { row, dir: true, .. } => Some(row.clone()),
            DragTarget::SidebarRow { at, kind, .. }
                if matches!(kind, PlaceKind::Fixed | PlaceKind::Favorite)
                    && at.scheme == Scheme::Local =>
            {
                Some(at.clone())
            }
            _ => None,
        }
    }

    /// The sidebar row that the drag highlights.
    fn sidebar_index(&self) -> Option<usize> {
        match self {
            DragTarget::SidebarRow { index, .. } => Some(*index),
            _ => None,
        }
    }

    /// The sidebar heading anchor that the drag highlights.
    fn heading_index(&self) -> Option<usize> {
        match self {
            DragTarget::SidebarPlacesHeading { anchor } => Some(*anchor),
            _ => None,
        }
    }
}

/// The drop data that waits for a conflict answer (R-27).
pub(super) struct PendingDrop {
    pub(super) kind: PlanKind,
    pub(super) entries: Vec<Location>,
    pub(super) target: Location,
}

/// The look of one drop target from its zone answer (R-190).
fn look_of(answer: &ZoneAnswer) -> DropLook {
    if !answer.accepts {
        DropLook::Reject
    } else if answer.duplicate {
        DropLook::Duplicate
    } else {
        DropLook::Accept
    }
}

/// True when one directory lives inside an archive (R-122).
fn in_archive(at: &Location) -> bool {
    matches!(at.scheme, Scheme::Archive { .. })
}

/// The accepting answer of one favorite drop target (R-223).
fn favorites_answer(shift: bool) -> ZoneAnswer {
    ZoneAnswer {
        kind: dropzone::ZoneKind::Place,
        target: Location::new_local(""),
        accepts: true,
        duplicate: false,
        action: if shift {
            DragAction::Move
        } else {
            DragAction::Copy
        },
        message: None,
    }
}

/// The zone answer of one target with the modifier and source rules applied
/// (R-188, R-189, D-179, D-185).
fn answer_for(drag: &DragUi, target: &DragTarget) -> ZoneAnswer {
    let session = &drag.session;
    let shift = drag.mods.shift;
    let ctrl = drag.mods.ctrl;
    if target.adds_favorite() {
        return favorites_answer(shift);
    }
    let base = match target {
        DragTarget::PaneBody { at, .. } => dropzone::pane_zone(session, at, shift),
        DragTarget::PaneRow { .. } => dropzone::pane_zone(session, &target.directory(), shift),
        DragTarget::SidebarRow { at, .. } => dropzone::place_zone(session, at, shift),
        DragTarget::SidebarPlacesHeading { .. } => favorites_answer(shift),
        DragTarget::TabChip { at, .. } => dropzone::tab_zone(session, at, shift),
    };
    let mut answer = dropzone::with_ctrl(base, session, ctrl);
    if target.rejects() {
        answer.accepts = false;
        answer.duplicate = false;
        return answer;
    }
    let target_dir = answer.target.clone();
    let archive = in_archive(&target_dir);
    if target_dir == drag.original && !archive {
        if ctrl {
            answer.accepts = true;
        } else {
            answer.accepts = false;
            answer.duplicate = false;
        }
    }
    answer.duplicate = answer.accepts && !archive && drag.duplicate(&answer.target);
    answer
}

impl Root {
    /// Start dragging one resize gutter (R-5).
    pub(super) fn begin_resize(
        &mut self,
        target: ResizeTarget,
        at: (f32, f32),
        viewport: (f32, f32),
    ) -> bool {
        let (start_ratio, start_at, span) = match target {
            ResizeTarget::Sidebar => (self.sidebar_share, at.0, viewport.0.max(1.0)),
            ResizeTarget::Split(axis) => {
                let Some((_, ratio)) = split_plan(&self.state) else {
                    return false;
                };
                let (start_at, span) = match axis {
                    Axis::Horizontal => (
                        at.0,
                        (viewport.0 * (1.0 - self.sidebar_share) - RESIZE_GUTTER_WIDTH).max(1.0),
                    ),
                    Axis::Vertical => (at.1, (viewport.1 - RESIZE_GUTTER_WIDTH).max(1.0)),
                };
                (ratio, start_at, span)
            }
        };
        self.resize = Some(ResizeDrag {
            target,
            start_ratio,
            start_at,
            span,
        });
        true
    }

    /// Move the active resize gutter with the pointer (R-5).
    pub(super) fn resize_move(&mut self, at: (f32, f32)) -> bool {
        let Some(resize) = self.resize else {
            return false;
        };
        let coordinate = match resize.target {
            ResizeTarget::Sidebar => at.0,
            ResizeTarget::Split(Axis::Horizontal) => at.0,
            ResizeTarget::Split(Axis::Vertical) => at.1,
        };
        let raw = resize.start_ratio + (coordinate - resize.start_at) / resize.span.max(1.0);
        match resize.target {
            ResizeTarget::Sidebar => {
                let next = raw.clamp(SIDEBAR_MIN_SHARE, SIDEBAR_MAX_SHARE);
                if (next - self.sidebar_share).abs() <= f32::EPSILON {
                    return false;
                }
                self.sidebar_share = next;
                self.stale = true;
                true
            }
            ResizeTarget::Split(axis) => {
                let next = raw.clamp(SPLIT_MIN_RATIO, SPLIT_MAX_RATIO);
                self.set_split_ratio_on(axis, next)
            }
        }
    }

    /// End the active resize gutter drag (R-5).
    pub(super) fn resize_release(&mut self) -> bool {
        self.resize.take().is_some()
    }

    /// Reset one resize gutter with a double click (R-5).
    pub(super) fn reset_resize(&mut self, target: ResizeTarget) -> bool {
        self.resize = None;
        match target {
            ResizeTarget::Sidebar => {
                self.sidebar_share = self.sidebar_default_share;
                self.stale = true;
                true
            }
            ResizeTarget::Split(_) => self.set_split_ratio(SPLIT_RESET_RATIO),
        }
    }

    /// Set the split ratio of the active tab on one axis (R-5).
    pub(super) fn set_split_ratio(&mut self, ratio: f32) -> bool {
        let Some((axis, _)) = split_plan(&self.state) else {
            return false;
        };
        let next = ratio.clamp(SPLIT_MIN_RATIO, SPLIT_MAX_RATIO);
        self.set_split_ratio_on(axis, next)
    }

    /// Set the split ratio on one axis and report a change (R-5).
    fn set_split_ratio_on(&mut self, axis: Axis, ratio: f32) -> bool {
        let Some(tab) = self.state.active_tab_mut() else {
            return false;
        };
        if !set_node_ratio(&mut tab.root, axis, ratio) {
            return false;
        }
        self.stale = true;
        true
    }

    /// Set the hover state of one resize gutter (R-5).
    pub(super) fn set_resize_hover(&mut self, target: ResizeTarget, hovered: bool) {
        match target {
            ResizeTarget::Sidebar => self.sidebar_gutter_hover = hovered,
            ResizeTarget::Split(_) => self.split_gutter_hover = hovered,
        }
    }
}

impl Root {
    /// True when `anchor` is the `Places` heading row (R-1, A-4).
    fn places_heading_anchor(&self, anchor: usize) -> bool {
        let places = &self.state.sidebar.places;
        if places.is_empty() {
            return anchor == 0;
        }
        places.get(anchor).is_some_and(|place| {
            section_of(place.kind) == SidebarSection::Places
                && places[..anchor]
                    .iter()
                    .all(|earlier| section_of(earlier.kind) != SidebarSection::Places)
        })
    }

    /// Arm a sidebar row reorder drag on a left press (R-7, C-2).
    pub fn begin_sidebar_reorder(&mut self, index: usize, at: (f32, f32)) -> bool {
        let Some(place) = self.state.sidebar.places.get(index) else {
            return false;
        };
        if place.kind == PlaceKind::FavoriteFilesMore {
            return false;
        }
        self.sidebar_reorder = Some(SidebarReorderDrag {
            section: section_of(place.kind),
            from_index: index,
            start_at: at,
            active: false,
            target_index: None,
        });
        self.drag_target_at = None;
        self.drag_suppress_click = false;
        self.sidebar.reorder_target = None;
        self.clear_sidebar_tooltip();
        true
    }

    /// Activate an armed sidebar reorder drag after `START_PX` (R-7).
    fn activate_sidebar_reorder(&mut self, at: (f32, f32)) -> bool {
        let Some(drag) = self.sidebar_reorder else {
            return false;
        };
        if drag.active {
            return false;
        }
        let distance = (at.0 - drag.start_at.0).hypot(at.1 - drag.start_at.1);
        if distance < START_PX {
            return false;
        }
        if let Some(drag) = self.sidebar_reorder.as_mut() {
            drag.active = true;
        }
        self.clear_sidebar_tooltip();
        true
    }

    /// Record a pointer move over one sidebar row during a reorder drag
    /// (R-7).
    pub fn sidebar_reorder_row(&mut self, index: usize, at: (f32, f32)) -> bool {
        if self.sidebar_reorder.is_none() {
            return false;
        }
        self.drag_target_at = Some(at);
        let section = self.sidebar_reorder.map(|drag| drag.section);
        let same_section = section.is_some_and(|section| {
            self.state.sidebar.places.get(index).is_some_and(|place| {
                place.kind != PlaceKind::FavoriteFilesMore && section_of(place.kind) == section
            })
        });
        let mut changed = self.activate_sidebar_reorder(at);
        let active = self.sidebar_reorder.is_some_and(|drag| drag.active);
        let target = (active && same_section).then_some(index);
        if let Some(drag) = self.sidebar_reorder.as_mut()
            && drag.target_index != target
        {
            drag.target_index = target;
            changed = true;
        }
        if self.sidebar.reorder_target != target {
            self.sidebar.reorder_target = target;
            changed = true;
        }
        changed
    }

    /// Record a pointer move outside the sidebar rows during a reorder drag
    /// (R-7).
    pub fn sidebar_reorder_move(&mut self, at: (f32, f32)) -> bool {
        if self.sidebar_reorder.is_none() || self.drag_target_at == Some(at) {
            return false;
        }
        self.drag_target_at = Some(at);
        let mut changed = self.activate_sidebar_reorder(at);
        if let Some(drag) = self.sidebar_reorder.as_mut()
            && drag.target_index.take().is_some()
        {
            changed = true;
        }
        if self.sidebar.reorder_target.take().is_some() {
            changed = true;
        }
        if self.sidebar.hover_tooltip.take().is_some()
            || self.sidebar_tooltip_timer.take().is_some()
        {
            changed = true;
        }
        changed
    }

    /// Complete one sidebar reorder drag on mouse up (R-7, C-2).
    pub fn sidebar_reorder_release(&mut self) -> bool {
        let Some(drag) = self.sidebar_reorder.take() else {
            return false;
        };
        self.settle_sidebar_reorder(drag);
        if drag.active
            && let Some(to) = drag.target_index
            && to != drag.from_index
        {
            return self.reorder_sidebar(drag.from_index, to);
        }
        false
    }

    /// Cancel one sidebar reorder drag on `Esc` (R-7, C-2).
    pub fn cancel_sidebar_reorder(&mut self) -> bool {
        let Some(drag) = self.sidebar_reorder.take() else {
            return false;
        };
        self.settle_sidebar_reorder(drag);
        self.stale = true;
        true
    }

    /// Clear the shared state of a finished sidebar reorder drag (R-7).
    fn settle_sidebar_reorder(&mut self, drag: SidebarReorderDrag) {
        self.drag_target_at = None;
        self.sidebar.reorder_target = None;
        self.clear_sidebar_tooltip();
        self.drag_suppress_click = drag.active;
    }

    /// The full name of one sidebar row when its drawn name truncates (R-9).
    fn sidebar_truncated_name(&self, index: usize, window_size: (f32, f32)) -> Option<String> {
        let place = self.state.sidebar.places.get(index)?;
        let style = resolve_section(&self.theme, SectionId::Sidebar);
        let available = self.sidebar_available_width(place, &style, window_size);
        if available <= 0.0 {
            return Some(place.name.clone());
        }
        let width = place.name.chars().count() as f32 * style.font.size * SIDEBAR_NAME_WIDTH_EM;
        (width > available).then(|| place.name.clone())
    }

    /// The horizontal space left for one sidebar row name (R-9, AG-2).
    fn sidebar_available_width(
        &self,
        place: &Place,
        style: &ResolvedSection,
        window_size: (f32, f32),
    ) -> f32 {
        let role = LayoutMetrics::for_text_size(style.font.size).sidebar();
        let mut available = window_size.0 * self.sidebar_share
            - role.padding_x.as_f32() * 2.0
            - role.icon_width.as_f32()
            - role.item_gap.as_f32()
            - style.border.focus_width.as_f32();
        let em = |text: &str, size: f32| text.chars().count() as f32 * size * SIDEBAR_NAME_WIDTH_EM;
        if place.kind == PlaceKind::Device {
            available -= role.icon_width.as_f32() + role.item_gap.as_f32();
            if let Some(free) = self.state.sidebar.device_free.get(&place.at) {
                available -= em(&crate::sidebar::free_space_label(*free), style.heading_size)
                    + role.item_gap.as_f32();
            }
        }
        if matches!(place.at.scheme, Scheme::Ssh { .. }) {
            available -= em(crate::sidebar::SSH_BADGE, style.heading_size) + role.item_gap.as_f32();
        }
        let connected = place.kind == PlaceKind::Server
            && match &place.at.scheme {
                Scheme::Ssh { destination, .. } => {
                    self.sidebar.connected_destinations.contains(destination)
                }
                _ => false,
            };
        let trash = place.icon.as_str() == "trash" && self.state.sidebar.trash_has_items;
        if connected || trash {
            available -= role.indicator_size.as_f32() + role.indicator_gap.as_f32();
        }
        available
    }

    /// Update the floating tooltip of one hovered pane row (R-2).
    pub fn update_pane_item_hover(
        &mut self,
        pane_id: PaneId,
        index: usize,
        name: &str,
        hovered: bool,
        mouse: (f32, f32),
    ) -> bool {
        if hovered {
            let truncated = self.pane_item_truncated(pane_id, name);
            let next = truncated.then(|| (pane_id, index, name.to_string(), mouse));
            if self.pane_hover_tooltip != next {
                self.pane_hover_tooltip = next;
                return true;
            }
            return false;
        }
        let cleared = self
            .pane_hover_tooltip
            .as_ref()
            .is_some_and(|(pane, _, _, _)| *pane == pane_id);
        if cleared {
            self.pane_hover_tooltip = None;
        }
        cleared
    }

    /// True when one detail row name truncates at the available width (R-2).
    fn pane_item_truncated(&self, pane_id: PaneId, name: &str) -> bool {
        let style = resolve_section(&self.theme, SectionId::MainPane);
        let role = LayoutMetrics::for_text_size(style.font.size).pane();
        let Some(pane) = self
            .state
            .active_tab()
            .and_then(|tab| tab.panes.get(&pane_id))
        else {
            return false;
        };
        let Some(bounds) = self.pane_content_bounds(pane_id) else {
            return false;
        };
        let mut available = bounds.2
            - role.padding_x.as_f32() * 2.0
            - role.icon_width.as_f32()
            - role.item_gap.as_f32()
            - style.border.focus_width.as_f32();
        for column in &pane.details_columns {
            available -= crate::pane::details_column_width(*column, &style).as_f32()
                + role.item_padding_x.as_f32() * 2.0
                + role.item_gap.as_f32();
        }
        if available <= 0.0 {
            return true;
        }
        let width = name.chars().count() as f32 * style.font.size * PANE_NAME_WIDTH_EM;
        width > available
    }

    /// Update the hover row and tooltip from one sidebar hover event.
    pub fn update_sidebar_row_hover(
        &mut self,
        index: usize,
        hovered: bool,
        mouse: (f32, f32),
        viewport: (f32, f32),
    ) -> bool {
        let mut changed = false;
        let next = hovered.then_some(index);
        if self.sidebar.hover != next {
            self.sidebar.hover = next;
            changed = true;
        }
        if hovered {
            if self.drag.is_none() && self.sidebar_reorder.is_none() {
                changed |= self.update_sidebar_hover_tooltip(index, mouse, viewport);
            }
        } else {
            changed |= self.clear_sidebar_hover_tooltip(index);
        }
        changed
    }

    /// Update the floating tooltip of one hovered sidebar row (R-9, AG-2).
    pub fn update_sidebar_hover_tooltip(
        &mut self,
        index: usize,
        anchor: (f32, f32),
        window_size: (f32, f32),
    ) -> bool {
        self.update_sidebar_hover_tooltip_at(index, anchor, window_size, Instant::now())
    }

    /// Update the floating tooltip at one given time (R-9, AG-2).
    pub fn update_sidebar_hover_tooltip_at(
        &mut self,
        index: usize,
        anchor: (f32, f32),
        window_size: (f32, f32),
        now: Instant,
    ) -> bool {
        if self.drag.is_some() || self.sidebar_reorder.is_some() {
            let changed =
                self.sidebar.hover_tooltip.is_some() || self.sidebar_tooltip_timer.is_some();
            self.clear_sidebar_tooltip();
            return changed;
        }
        if self.sidebar.state.places.get(index).is_none() {
            let changed =
                self.sidebar.hover_tooltip.is_some() || self.sidebar_tooltip_timer.is_some();
            self.clear_sidebar_tooltip();
            return changed;
        }
        let (next_tooltip, next_timer) = self.next_sidebar_tooltip(index, anchor, window_size, now);
        let changed =
            self.sidebar.hover_tooltip != next_tooltip || self.sidebar_tooltip_timer != next_timer;
        self.sidebar.hover_tooltip = next_tooltip;
        self.sidebar_tooltip_timer = next_timer;
        changed
    }

    /// The tooltip content and pending path timer of one hovered row (R-9).
    fn next_sidebar_tooltip(
        &self,
        index: usize,
        anchor: (f32, f32),
        window_size: (f32, f32),
        now: Instant,
    ) -> (Option<SidebarTooltip>, Option<SidebarTooltipTimer>) {
        let name = self.sidebar_truncated_name(index, window_size);
        let path = self.sidebar_path_tooltip_text(index);
        let path_shown = self
            .sidebar
            .hover_tooltip
            .as_ref()
            .is_some_and(|(row, text, _)| *row == index && path.as_deref() == Some(text.as_str()));
        let mut tooltip = name.map(|name| (index, name, anchor));
        let mut timer = None;
        let Some(path) = path else {
            return (tooltip, timer);
        };
        if path_shown {
            return (Some((index, path, anchor)), timer);
        }
        let due = self
            .sidebar_tooltip_timer
            .as_ref()
            .filter(|timer| timer.index == index && timer.path == path)
            .map(|timer| timer.due)
            .unwrap_or(now + SIDEBAR_PATH_TOOLTIP_DELAY);
        if now >= due {
            tooltip = Some((index, path, anchor));
        } else {
            timer = Some(SidebarTooltipTimer {
                index,
                path,
                anchor,
                due,
            });
        }
        (tooltip, timer)
    }

    /// Clear the floating tooltip when its hovered row leaves (R-9).
    pub fn clear_sidebar_hover_tooltip(&mut self, index: usize) -> bool {
        let cleared_tooltip = self
            .sidebar
            .hover_tooltip
            .as_ref()
            .is_some_and(|(row, _, _)| *row == index);
        let cleared_timer = self
            .sidebar_tooltip_timer
            .as_ref()
            .is_some_and(|timer| timer.index == index);
        if cleared_tooltip {
            self.sidebar.hover_tooltip = None;
        }
        if cleared_timer {
            self.sidebar_tooltip_timer = None;
        }
        cleared_tooltip || cleared_timer
    }

    /// Clear the hover tooltip and its pending timer.
    fn clear_sidebar_tooltip(&mut self) {
        self.sidebar.hover_tooltip = None;
        self.sidebar_tooltip_timer = None;
    }

    /// The full path text of one user-added favorite row (R-9).
    fn sidebar_path_tooltip_text(&self, index: usize) -> Option<String> {
        let place = self.state.sidebar.places.get(index)?;
        matches!(place.kind, PlaceKind::Favorite | PlaceKind::FavoriteFile)
            .then(|| place.at.to_string())
    }

    /// Drop hover tooltip state that points at a hidden or removed row (R-9).
    pub(super) fn prune_sidebar_hover(&mut self) {
        let visible = bower_core::sidebar::visible_indices(&self.state.sidebar);
        if self
            .sidebar
            .hover
            .is_some_and(|index| !visible.contains(&index))
        {
            self.sidebar.hover = None;
        }
        if self
            .sidebar
            .hover_tooltip
            .as_ref()
            .is_some_and(|(index, _, _)| !visible.contains(index))
        {
            self.sidebar.hover_tooltip = None;
        }
        if self
            .sidebar_tooltip_timer
            .as_ref()
            .is_some_and(|timer| !visible.contains(&timer.index))
        {
            self.sidebar_tooltip_timer = None;
        }
    }

    /// True while the delayed path tooltip still waits for its frame (R-9).
    pub(super) fn sidebar_tooltip_walking(&self) -> bool {
        self.sidebar_tooltip_timer.is_some()
    }

    /// Show the full-path tooltip once its delay ends (R-9).
    pub(super) fn tick_sidebar_tooltip(&mut self, now: Instant) -> bool {
        let Some(timer) = self.sidebar_tooltip_timer.as_ref() else {
            return false;
        };
        if now < timer.due {
            return false;
        }
        let Some(timer) = self.sidebar_tooltip_timer.take() else {
            return false;
        };
        if self.sidebar.hover != Some(timer.index) {
            return false;
        }
        let next = (timer.index, timer.path, timer.anchor);
        let changed = self.sidebar.hover_tooltip.as_ref() != Some(&next);
        self.sidebar.hover_tooltip = Some(next);
        changed
    }
}

/// Set the ratio of the first split on one axis and report a change (R-5).
fn set_node_ratio(node: &mut Node, axis: Axis, ratio: f32) -> bool {
    match node {
        Node::Leaf(_) => false,
        Node::Split {
            axis: node_axis,
            ratio: node_ratio,
            first,
            second,
        } => {
            if *node_axis == axis {
                if (*node_ratio - ratio).abs() <= f32::EPSILON {
                    return false;
                }
                *node_ratio = ratio;
                return true;
            }
            set_node_ratio(first, axis, ratio) || set_node_ratio(second, axis, ratio)
        }
    }
}

impl Root {
    /// The location of one pane across every tab.
    fn pane_at_of(&self, id: PaneId) -> Option<Location> {
        self.state
            .tabs
            .iter()
            .flat_map(|tab| tab.panes.values())
            .find(|pane| pane.id == id)
            .map(|pane| pane.at.clone())
    }

    /// Start a pending drag on a pane row left press (R-186).
    pub fn begin_pane_drag(
        &mut self,
        pane: PaneId,
        index: usize,
        at: (f32, f32),
        mods: DragMods,
    ) -> bool {
        let Some(tab) = self.state.active_tab() else {
            return false;
        };
        let Some(pane_state) = tab.panes.get(&pane) else {
            return false;
        };
        let Some(entry) = pane_state.listing.entries.get(index) else {
            return false;
        };
        let press_row = pane_state.at.join(&entry.name);
        let marked = self.state.marks.sorted();
        self.drag = Some(DragUi::start(
            pane,
            pane_state.at.clone(),
            press_row,
            &marked,
            at,
            mods,
        ));
        self.drag_target = None;
        self.drag_answer = None;
        self.drag_target_at = None;
        self.drag_restore.clear();
        self.drag_suppress_click = false;
        self.drag_frame_scheduled = false;
        self.sidebar.drag_leave();
        self.clear_sidebar_tooltip();
        true
    }

    /// Resolve the native drag payload of one pane row drag (R-5).
    ///
    /// A drag of marked rows exports the mark set. An unmarked row exports
    /// one entry. A local entry gives its path and its directory flag, and an
    /// archive or SSH entry gives no payload.
    pub(crate) fn external_drag_payload_for(
        &mut self,
        drag: &PaneDrag,
    ) -> Option<ExternalDragPayload> {
        let entries: Vec<(Location, bool)> = match self.drag.as_ref() {
            Some(active) => active
                .session
                .entries
                .iter()
                .map(|at| (at.clone(), self.drag_entry_is_dir(at, drag)))
                .collect(),
            None => vec![(drag.at.clone(), drag.is_dir)],
        };
        let payload = crate::native_drag::external_drag_payload(&entries)?;
        self.drag = None;
        self.drag_target = None;
        self.drag_answer = None;
        self.drag_target_at = None;
        self.drag_restore.clear();
        self.sidebar.drag_leave();
        self.drag_suppress_click = false;
        Some(payload)
    }

    /// True when one dragged location is a directory.
    fn drag_entry_is_dir(&self, at: &Location, drag: &PaneDrag) -> bool {
        if *at == drag.at {
            return drag.is_dir;
        }
        let entry_in = |pane: &Pane| {
            pane.listing
                .entries
                .iter()
                .find(|entry| pane.at.join(&entry.name) == *at)
                .map(|entry| entry.kind == Kind::Dir)
        };
        let panes = || self.state.tabs.iter().flat_map(|tab| tab.panes.values());
        if let Some(is_dir) = panes().find(|pane| pane.id == drag.pane).and_then(entry_in) {
            return is_dir;
        }
        if let Some(is_dir) = panes()
            .filter(|pane| pane.id != drag.pane)
            .find_map(entry_in)
        {
            return is_dir;
        }
        matches!(at.scheme, Scheme::Local)
            && self
                .storage
                .stat(at)
                .is_ok_and(|entry| entry.kind == Kind::Dir)
    }

    /// Copy local dropped paths into one pane directory (R-5).
    ///
    /// An archive or SSH pane rejects the drop with a notice. A conflicting
    /// target opens the same conflict prompt as an internal drop.
    pub(super) fn drop_external_on_pane(
        &mut self,
        pane_id: PaneId,
        paths: &ExternalPaths,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(target) = self.pane_at_of(pane_id) else {
            return;
        };
        self.drop_external_on_location(target, paths, _window, cx);
    }

    /// Drop external paths onto one directory location (R-1, R-5).
    pub(super) fn drop_external_on_location(
        &mut self,
        target: Location,
        paths: &ExternalPaths,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.reject_nonlocal_drop(&target.scheme, cx) || paths.paths().is_empty() {
            return;
        }
        let sources: Vec<Location> = paths.paths().iter().map(Location::new_local).collect();
        self.submit_external_copy(ExternalCopy { sources, target }, cx);
    }

    /// Reject a drop onto an archive or SSH target with one notice.
    fn reject_nonlocal_drop(&mut self, scheme: &Scheme, cx: &mut Context<Self>) -> bool {
        let message = match scheme {
            Scheme::Archive { .. } => dropzone::ARCHIVE_DROP_MESSAGE,
            Scheme::Ssh { .. } => SSH_DROP_MESSAGE,
            Scheme::Local => return false,
        };
        self.notify_error(message);
        cx.notify();
        true
    }

    /// Build and submit one external copy plan (R-5).
    fn submit_external_copy(&mut self, copy: ExternalCopy, cx: &mut Context<Self>) {
        let ExternalCopy { sources, target } = copy;
        let request = PlanRequest {
            kind: PlanKind::Copy,
            sources: sources.clone(),
            target: target.clone(),
            policy: ConflictPolicy::Ask,
            storage: self.storage.as_ref(),
        };
        let mut plan = match build_plan(&request) {
            Ok(plan) if plan.is_empty() => return,
            Ok(plan) => plan,
            Err(error) => {
                self.notify_error(error.to_string());
                cx.notify();
                return;
            }
        };
        let conflict = plan
            .items
            .iter()
            .any(|item| self.storage.stat(&item.to).is_ok());
        if conflict {
            self.start_drag_conflict(&sources, target, PlanKind::Copy);
            self.stale = true;
            cx.notify();
            return;
        }
        clear_ask_policy(&mut plan);
        self.tasks.submit(plan, Priority::User);
        self.stale = true;
        cx.notify();
    }

    /// Open each local path dropped on the tab bar in a new tab (R-5, A-11).
    ///
    /// A directory opens at itself. A file opens its parent with the cursor
    /// on the file. A missing or unreadable path shows one notice.
    pub(super) fn drop_external_on_tab_bar(
        &mut self,
        paths: &ExternalPaths,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut opened = false;
        for path in paths.paths() {
            let at = Location::new_local(path);
            let entry = match self.storage.stat(&at) {
                Ok(entry) => entry,
                Err(error) => {
                    self.notify_error(error.to_string());
                    continue;
                }
            };
            let (dir, cursor) = if entry.kind == Kind::Dir {
                (at, None)
            } else {
                let Some(parent) = at.parent() else {
                    self.notify_error("the dropped path holds no parent");
                    continue;
                };
                let cursor = at.file_name().map(|name| name.to_os_string());
                (parent, cursor)
            };
            self.open_path_tab(dir, cursor.as_deref());
            opened = true;
        }
        if opened {
            self.rebuild_views(window, cx);
        }
        cx.notify();
    }

    /// The drop target of one pane body.
    fn pane_body_drag_target(&self, pane_id: PaneId) -> Option<DragTarget> {
        let tab = self.state.active_tab()?;
        let pane = tab.panes.get(&pane_id)?;
        Some(DragTarget::PaneBody {
            pane: pane_id,
            at: pane.at.clone(),
        })
    }

    /// The drop target of one pane row.
    fn pane_row_drag_target(&self, pane_id: PaneId, index: usize) -> Option<DragTarget> {
        let tab = self.state.active_tab()?;
        let pane = tab.panes.get(&pane_id)?;
        let entry = pane.listing.entries.get(index)?;
        Some(DragTarget::PaneRow {
            pane: pane_id,
            index,
            row: pane.at.join(&entry.name),
            pane_at: pane.at.clone(),
            dir: entry.kind == Kind::Dir,
        })
    }

    /// The drop target of one sidebar row.
    fn sidebar_target(&self, index: usize) -> Option<DragTarget> {
        let place = self.state.sidebar.places.get(index)?;
        Some(DragTarget::SidebarRow {
            index,
            at: place.at.clone(),
            kind: place.kind,
        })
    }

    /// The drop target of one tab chip (R-191).
    fn tab_chip_target(&self, index: usize) -> Option<DragTarget> {
        let tab = self.state.tabs.get(index)?;
        let pane = tab.focused()?;
        Some(DragTarget::TabChip {
            index,
            at: pane.at.clone(),
        })
    }

    /// Update the drag pointer, modifiers, target, and answer (R-186 to R-190).
    fn apply_drag_move(
        &mut self,
        target: Option<DragTarget>,
        at: (f32, f32),
        mods: DragMods,
        now: Instant,
    ) -> bool {
        let Some(drag) = self.drag.as_mut() else {
            return false;
        };
        let started = drag.moved(at);
        drag.set_mods(mods);
        let action = drag.effective_action();
        drag.session.set_action(action);
        if started {
            self.drag_suppress_click = true;
        }
        if !drag.session.started() {
            self.drag_target = None;
            self.drag_answer = None;
            drag.set_hover(None, now);
            self.sidebar.drag_leave();
            return false;
        }
        let answer = target.as_ref().map(|target| answer_for(drag, target));
        let hover = target
            .as_ref()
            .and_then(DragTarget::hover_directory)
            .map(DragHover::directory);
        drag.set_hover(hover, now);
        let sidebar_index = target.as_ref().and_then(DragTarget::sidebar_index);
        let heading_index = target.as_ref().and_then(DragTarget::heading_index);
        self.drag_target = target;
        self.drag_answer = answer;
        self.sidebar.drag_leave();
        self.clear_sidebar_tooltip();
        if let Some(index) = sidebar_index {
            self.sidebar.drag_over(index);
        }
        if let Some(index) = heading_index {
            self.sidebar.drag_over_heading(index);
        }
        true
    }

    /// Handle a full-window pointer move (R-187, R-188).
    pub fn drag_move(&mut self, at: (f32, f32), mods: DragMods, now: Instant) -> bool {
        if self.drag.is_none() {
            self.drag_target_at = None;
            return false;
        }
        if self.drag_target_at == Some(at) {
            return false;
        }
        self.drag_target_at = Some(at);
        self.apply_drag_move(None, at, mods, now)
    }

    /// Handle a pointer move over the body of one pane (R-191).
    pub fn drag_pane_body(
        &mut self,
        pane: PaneId,
        at: (f32, f32),
        mods: DragMods,
        now: Instant,
    ) -> bool {
        if self.drag.is_none() {
            return false;
        }
        if self.drag_target_at == Some(at) {
            return false;
        }
        self.drag_target_at = Some(at);
        let target = self.pane_body_drag_target(pane);
        self.apply_drag_move(target, at, mods, now)
    }

    /// Handle a pointer move over one pane row (R-187, R-191).
    pub fn drag_pane_row(
        &mut self,
        pane: PaneId,
        index: usize,
        at: (f32, f32),
        mods: DragMods,
        now: Instant,
    ) -> bool {
        if self.drag.is_none() {
            return false;
        }
        self.drag_target_at = Some(at);
        let target = self.pane_row_drag_target(pane, index);
        self.apply_drag_move(target, at, mods, now)
    }

    /// Handle a pointer move over one sidebar row (R-187, R-191).
    pub fn drag_sidebar_row(
        &mut self,
        index: usize,
        at: (f32, f32),
        mods: DragMods,
        now: Instant,
    ) -> bool {
        if self.drag.is_none() {
            return false;
        }
        self.drag_target_at = Some(at);
        let target = self.sidebar_target(index);
        self.apply_drag_move(target, at, mods, now)
    }

    /// Handle a pointer move over the `Places` heading (R-1, A-4, R-224).
    ///
    /// The other section headings take no favorite drop.
    pub fn drag_sidebar_heading(
        &mut self,
        anchor: usize,
        at: (f32, f32),
        mods: DragMods,
        now: Instant,
    ) -> bool {
        if self.drag.is_none() || !self.places_heading_anchor(anchor) {
            return false;
        }
        self.drag_target_at = Some(at);
        let target = Some(DragTarget::SidebarPlacesHeading { anchor });
        self.apply_drag_move(target, at, mods, now)
    }

    /// Handle a pointer move over one tab chip (R-191).
    pub fn drag_tab_chip(
        &mut self,
        index: usize,
        at: (f32, f32),
        mods: DragMods,
        now: Instant,
    ) -> bool {
        if self.drag.is_none() {
            return false;
        }
        self.drag_target_at = Some(at);
        let target = self.tab_chip_target(index);
        self.apply_drag_move(target, at, mods, now)
    }

    /// Handle a left button release and complete the drop (R-187, R-189 to
    /// R-191).
    pub fn drag_release(&mut self, at: (f32, f32), mods: DragMods) -> bool {
        let Some(mut drag) = self.drag.take() else {
            self.drag_target_at = None;
            return false;
        };
        let was_started = drag.session.started();
        let mut dropped = false;
        if was_started {
            drag.moved(at);
            drag.set_mods(mods);
            let action = drag.effective_action();
            drag.session.set_action(action);
            let target = self.drag_target.take();
            let answer = target.as_ref().map(|target| answer_for(&drag, target));
            if let Some(answer) = answer {
                if answer.accepts {
                    if let Some(DragTarget::TabChip { index, .. }) = target {
                        self.select_tab(index);
                    }
                    dropped = if target.as_ref().is_some_and(DragTarget::adds_favorite) {
                        self.drop_favorites(&drag.session.entries)
                    } else {
                        self.submit_drop_plan(&drag, &answer)
                    };
                } else if let Some(message) = answer.message.clone() {
                    self.notify_error(message);
                }
            }
        }
        self.drag_target = None;
        self.drag_answer = None;
        self.drag_target_at = None;
        self.drag_restore.clear();
        self.sidebar.drag_leave();
        self.drag_suppress_click = was_started;
        if was_started || dropped {
            self.stale = true;
        }
        dropped
    }

    /// Add each dropped entry to its matching favorite list and save once
    /// (R-223, N-45).
    fn drop_favorites(&mut self, entries: &[Location]) -> bool {
        let mut added = false;
        let mut duplicate = false;
        let mut errors = Vec::new();
        for at in entries {
            let kind = match self.storage.stat(at) {
                Ok(entry) => entry.kind,
                Err(error) => {
                    errors.push(error.to_string());
                    continue;
                }
            };
            let name = at
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| at.to_string());
            let inserted = if kind == Kind::Dir {
                bower_core::sidebar::add_favorite(&mut self.state.sidebar, &name, at)
            } else {
                bower_core::sidebar::add_favorite_file(&mut self.state.sidebar, &name, at)
            };
            if inserted {
                added = true;
            } else {
                duplicate = true;
            }
        }
        if added {
            (self.persist).favorites(
                &bower_core::sidebar::favorite_rows(&self.state.sidebar),
                &bower_core::sidebar::favorite_file_rows(&self.state.sidebar),
            );
            self.stale = true;
        } else if duplicate {
            self.notify_error("the entry is already a favorite");
        }
        for message in errors {
            self.notify_error(message);
        }
        added
    }

    /// Submit the plan of one accepted drop (R-188 to R-190, D-179).
    fn submit_drop_plan(&mut self, drag: &DragUi, answer: &ZoneAnswer) -> bool {
        if answer.duplicate {
            let request = PlanRequest {
                kind: PlanKind::Copy,
                sources: drag.session.entries.clone(),
                target: answer.target.clone(),
                policy: ConflictPolicy::KeepBoth,
                storage: self.storage.as_ref(),
            };
            return match build_plan(&request) {
                Ok(plan) if !plan.is_empty() => {
                    self.tasks.submit(plan, Priority::User);
                    true
                }
                Ok(_) => false,
                Err(error) => {
                    self.notify_error(error.to_string());
                    false
                }
            };
        }
        let Some(mut plan) = plan_for(&drag.session, answer) else {
            return false;
        };
        if plan.is_empty() {
            return false;
        }
        let conflict = plan
            .items
            .iter()
            .any(|item| self.storage.stat(&item.to).is_ok());
        if conflict {
            self.start_drag_conflict(&drag.session.entries, answer.target.clone(), plan.kind);
            return false;
        }
        clear_ask_policy(&mut plan);
        self.tasks.submit(plan, Priority::User);
        true
    }

    /// Open the conflict modal for one drop (R-6, R-27, R-189).
    fn start_drag_conflict(&mut self, entries: &[Location], target: Location, kind: PlanKind) {
        let prompt = conflict_prompt_of_drop(self.storage.as_ref(), entries, &target);
        self.pending_drop = Some(PendingDrop {
            kind,
            entries: entries.to_vec(),
            target,
        });
        self.open_conflict_modal(prompt, bower_core::CommandId(DRAG_DROP_COMMAND));
    }

    /// Apply one conflict answer to the waiting drop (R-27).
    pub(super) fn submit_drag_conflict(&mut self, answer: &str) -> bool {
        let Some(pending) = self.pending_drop.take() else {
            return false;
        };
        let Some(choice) = conflict_choice(answer) else {
            self.notify_error("the answer names no conflict policy");
            return false;
        };
        if choice.apply_all {
            let request = PlanRequest {
                kind: pending.kind,
                sources: pending.entries,
                target: pending.target,
                policy: choice.policy,
                storage: self.storage.as_ref(),
            };
            return self.submit_drag_plan(build_plan(&request));
        }
        let ask = PlanRequest {
            kind: pending.kind,
            sources: pending.entries.clone(),
            target: pending.target.clone(),
            policy: ConflictPolicy::Ask,
            storage: self.storage.as_ref(),
        };
        let mut plan = match build_plan(&ask) {
            Ok(plan) => plan,
            Err(error) => {
                self.notify_error(error.to_string());
                return false;
            }
        };
        let Some(index) = plan
            .items
            .iter()
            .position(|item| item.policy == ConflictPolicy::Ask)
        else {
            return self.submit_drag_plan(Ok(plan));
        };
        match choice.policy {
            ConflictPolicy::Replace => plan.items[index].policy = ConflictPolicy::Replace,
            ConflictPolicy::Skip => {
                plan.items.remove(index);
            }
            ConflictPolicy::KeepBoth => {
                let item = &mut plan.items[index];
                let Some(parent) = item.to.parent() else {
                    self.notify_error("the conflict target has no parent folder");
                    return false;
                };
                let Some(name) = item.to.file_name() else {
                    self.notify_error("the conflict target has no name");
                    return false;
                };
                let taken = |candidate: &std::ffi::OsStr| {
                    self.storage.stat(&parent.join(candidate)).is_ok()
                };
                item.to = parent.join(keep_both_name(name, &taken));
                item.policy = ConflictPolicy::Replace;
            }
            ConflictPolicy::Ask => {
                self.notify_error("the answer names no conflict policy");
                return false;
            }
        }
        let remaining: Vec<(Location, Location)> = plan
            .items
            .iter()
            .filter(|item| item.policy == ConflictPolicy::Ask)
            .map(|item| (item.from.clone(), item.to.clone()))
            .collect();
        let remaining_len = remaining.len();
        if let Some((source, target)) = remaining.into_iter().next() {
            let (source_size, source_mtime) =
                drop_conflict_metadata(self.storage.as_ref(), &source);
            let (target_size, target_mtime) =
                drop_conflict_metadata(self.storage.as_ref(), &target);
            let prompt = ConflictPrompt {
                source,
                target,
                source_size,
                source_mtime,
                target_size,
                target_mtime,
                remaining: remaining_len,
            };
            self.pending_drop = Some(pending);
            self.open_conflict_modal(prompt, bower_core::CommandId(DRAG_DROP_COMMAND));
            self.stale = true;
            return false;
        }
        self.submit_drag_plan(Ok(plan))
    }

    /// Submit one drag plan or show its error (R-27).
    fn submit_drag_plan(&mut self, result: bower_shared::Result<Plan>) -> bool {
        match result {
            Ok(plan) if !plan.is_empty() => {
                self.tasks.submit(plan, Priority::User);
                self.stale = true;
                true
            }
            Ok(_) => false,
            Err(error) => {
                self.notify_error(error.to_string());
                false
            }
        }
    }

    /// Cancel one drag and restore the original pane directories (R-187,
    /// AG-31, D-181).
    pub fn cancel_drag(&mut self) -> bool {
        let Some(mut drag) = self.drag.take() else {
            self.drag_target_at = None;
            return false;
        };
        let was_started = drag.session.started();
        drag.cancel();
        let mut restores = std::mem::take(&mut self.drag_restore);
        if restores.is_empty()
            && was_started
            && self
                .pane_at_of(drag.press_pane)
                .is_some_and(|at| at != drag.original)
        {
            restores.push((drag.press_pane, drag.original.clone()));
        }
        for (pane, original) in restores {
            match self.storage.read_dir(&original) {
                Ok(listing) => {
                    if let Some(pane) = pane_mut_by_id(&mut self.state, pane)
                        && pane.at != original
                    {
                        pane.move_to(original, listing);
                    }
                }
                Err(error) => self.notify_error(error.to_string()),
            }
        }
        self.drag_target = None;
        self.drag_answer = None;
        self.drag_target_at = None;
        self.sidebar.drag_leave();
        self.drag_suppress_click = was_started;
        self.stale = true;
        true
    }

    /// True while the spring-load timer needs a frame tick (R-187, D-178).
    pub fn drag_walking(&self) -> bool {
        self.drag.as_ref().is_some_and(|drag| {
            drag.session.started() && drag.hover.is_some() && !drag.spring_opened
        })
    }

    /// Open the hovered directory after `SPRING_LOAD_DELAY` (R-187, N-38).
    pub fn tick_drag(&mut self, now: Instant) -> bool {
        let Some(drag) = self.drag.as_ref() else {
            return false;
        };
        if !drag.spring_due(now) {
            return false;
        }
        let Some(hover) = drag.hover.clone() else {
            return false;
        };
        let dir = hover.target;
        let press_pane = drag.press_pane;
        let target_pane = match self.drag_target.as_ref() {
            Some(DragTarget::PaneRow { pane, .. }) => *pane,
            Some(DragTarget::SidebarRow { .. }) => press_pane,
            _ => press_pane,
        };
        let before_at = self.pane_at_of(target_pane);
        let listing = match self.storage.read_dir(&dir) {
            Ok(listing) => listing,
            Err(error) => {
                if let Some(drag) = self.drag.as_mut() {
                    drag.set_hover(None, now);
                }
                self.notify_error(error.to_string());
                return false;
            }
        };
        let mut moved = false;
        if let Some(current) = &before_at
            && *current != dir
        {
            if !self.drag_restore.iter().any(|(id, _)| *id == target_pane) {
                self.drag_restore.push((target_pane, current.clone()));
            }
            if let Some(pane) = pane_mut_by_id(&mut self.state, target_pane) {
                pane.move_to(dir.clone(), listing);
                moved = true;
            }
        }
        if let Some(drag) = self.drag.as_mut() {
            drag.nested_open();
        }
        let target = match self.drag_target.as_ref() {
            Some(DragTarget::PaneRow { pane, .. }) if *pane == target_pane => {
                Some(DragTarget::PaneBody {
                    pane: target_pane,
                    at: dir,
                })
            }
            Some(other) => Some(other.clone()),
            None => None,
        };
        let answer = match (&self.drag, &target) {
            (Some(drag), Some(target)) => Some(answer_for(drag, target)),
            _ => None,
        };
        self.drag_target = target;
        self.drag_answer = answer;
        if moved {
            self.stale = true;
        }
        moved
    }

    /// The label of the translucent drag ghost when a drag runs.
    pub(crate) fn drag_ghost_text(&self) -> Option<String> {
        let drag = self.drag.as_ref()?;
        if !drag.session.started() || drag.session.entries.is_empty() {
            return None;
        }
        Some(drag_ghost_label(&drag.session.entries))
    }

    /// The look of the target under the pointer (R-190).
    pub fn drag_look(&self) -> Option<DropLook> {
        self.drag_answer.as_ref().map(look_of)
    }

    /// The theme colour of one drag highlight from the `drag` surface
    /// (R-190).
    pub(crate) fn drag_colour(&self, look: DropLook) -> Rgba {
        let style = resolve_section(&self.theme, SectionId::MainPane);
        drag_colour_from(&style, look)
    }

    /// The highlighted pane row with its look (R-190).
    pub(crate) fn pane_row_highlight(&self) -> Option<(PaneId, usize, DropLook)> {
        let look = self.drag_look()?;
        match self.drag_target.as_ref()? {
            DragTarget::PaneRow { pane, index, .. } => Some((*pane, *index, look)),
            _ => None,
        }
    }

    /// The highlighted sidebar row and colour (R-190).
    pub(crate) fn sidebar_drop_mark(&self) -> Option<(usize, Rgba)> {
        let look = self.drag_look()?;
        match self.drag_target.as_ref()? {
            DragTarget::SidebarRow { index, .. } => Some((*index, self.drag_colour(look))),
            _ => None,
        }
    }

    /// The highlighted sidebar heading anchor and colour (R-224).
    pub(crate) fn sidebar_heading_drop_mark(&self) -> Option<(usize, Rgba)> {
        let look = self.drag_look()?;
        match self.drag_target.as_ref()? {
            DragTarget::SidebarPlacesHeading { anchor } => Some((*anchor, self.drag_colour(look))),
            _ => None,
        }
    }

    /// The highlighted tab chip and colour (R-190).
    pub(crate) fn tab_chip_drop_mark(&self) -> Option<(usize, Rgba)> {
        let look = self.drag_look()?;
        match self.drag_target.as_ref()? {
            DragTarget::TabChip { index, .. } => Some((*index, self.drag_colour(look))),
            _ => None,
        }
    }

    /// The highlight colour and border width of one pane body (R-190).
    pub(crate) fn pane_body_mark(&self, pane: PaneId) -> Option<(Rgba, Pixels)> {
        let style = resolve_section(&self.theme, SectionId::MainPane);
        let look = self.drag_look()?;
        match self.drag_target.as_ref()? {
            DragTarget::PaneBody { pane: target, .. } if *target == pane => {
                Some((drag_colour_from(&style, look), style.border.width))
            }
            _ => None,
        }
    }

    /// The highlight colour of one pane body (R-190).
    #[cfg(test)]
    pub(crate) fn pane_body_colour(&self, pane: PaneId) -> Option<Rgba> {
        self.pane_body_mark(pane).map(|(colour, _)| colour)
    }

    /// Sync the pane list delegates with the drag highlight (R-190).
    pub(crate) fn sync_drag_lists(&self, cx: &mut Context<Root>) {
        let highlight = self.pane_row_highlight();
        if let Some(list) = self.list.clone() {
            let focused = focus_pane(&self.state).map(|pane| pane.id);
            let row = highlight
                .and_then(|(pane, index, look)| (Some(pane) == focused).then_some((index, look)));
            update_delegate_highlight(&list, row, cx);
        }
        if let Some((id, list)) = self.second.clone() {
            let row =
                highlight.and_then(|(pane, index, look)| (pane == id).then_some((index, look)));
            update_delegate_highlight(&list, row, cx);
        }
    }
}

/// The translucent drag chip text for one drag session.
pub(super) fn drag_ghost_label(entries: &[Location]) -> String {
    let Some(first) = entries.first() else {
        return String::new();
    };
    let name = first
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| first.to_string());
    if entries.len() > 1 {
        format!("{name} (+{})", entries.len() - 1)
    } else {
        name
    }
}

/// The colour of one drag look from the resolved `drag` surface (R-190).
fn drag_colour_from(style: &ResolvedSection, look: DropLook) -> Rgba {
    match look {
        DropLook::Accept => style.marked_bg,
        DropLook::Reject => style.danger,
        DropLook::Duplicate => style.accent,
    }
}

/// A free drop target needs no conflict policy (R-4).
fn clear_ask_policy(plan: &mut Plan) {
    for item in &mut plan.items {
        if item.policy == ConflictPolicy::Ask {
            item.policy = ConflictPolicy::Replace;
        }
    }
}

/// One conflict choice from a typed answer (R-27, DR-9).
fn conflict_choice(answer: &str) -> Option<ConflictChoice> {
    let lower = answer.trim().to_ascii_lowercase();
    let (choice, apply_all) = match lower.strip_suffix(":all") {
        Some(choice) => (choice.trim(), true),
        None => (lower.as_str(), false),
    };
    let policy = match choice {
        "replace" => ConflictPolicy::Replace,
        "keep both" | "keep-both" => ConflictPolicy::KeepBoth,
        "skip" => ConflictPolicy::Skip,
        _ => return None,
    };
    Some(ConflictChoice { policy, apply_all })
}

/// One conflict policy from a typed answer (R-27, DR-9).
#[cfg(test)]
fn conflict_policy(answer: &str) -> Option<ConflictPolicy> {
    conflict_choice(answer).map(|choice| choice.policy)
}

/// Build the structured conflict prompt of one drop (R-6, D-3).
fn conflict_prompt_of_drop(
    storage: &dyn Storage,
    entries: &[Location],
    target: &Location,
) -> ConflictPrompt {
    let mut remaining = 0usize;
    let mut first: Option<(Location, Location)> = None;
    for entry in entries {
        let Some(name) = entry.file_name() else {
            continue;
        };
        let to = target.join(name);
        if storage.stat(&to).is_ok() {
            remaining += 1;
            if first.is_none() {
                first = Some((entry.clone(), to));
            }
        }
    }
    let (source, target_at) = first.unwrap_or_else(|| {
        let source = entries.first().cloned().unwrap_or_else(|| target.clone());
        let to = source
            .file_name()
            .map_or_else(|| target.clone(), |name| target.join(name));
        (source, to)
    });
    let (source_size, source_mtime) = drop_conflict_metadata(storage, &source);
    let (target_size, target_mtime) = drop_conflict_metadata(storage, &target_at);
    ConflictPrompt {
        source,
        target: target_at,
        source_size,
        source_mtime,
        target_size,
        target_mtime,
        remaining: remaining.max(1),
    }
}

/// Read the size and modification time of one local drop conflict path.
fn drop_conflict_metadata(
    storage: &dyn Storage,
    at: &Location,
) -> (Option<u64>, Option<SystemTime>) {
    if !matches!(at.scheme, Scheme::Local) {
        return (None, None);
    }
    match storage.stat(at) {
        Ok(entry) => (Some(entry.size), entry.modified),
        Err(_) => (None, None),
    }
}

/// Update one pane list delegate with the drag highlight (R-190).
fn update_delegate_highlight(
    list: &Entity<ListState<PaneDelegate>>,
    highlight: Option<(usize, DropLook)>,
    cx: &mut Context<Root>,
) {
    list.update(cx, |state, cx| {
        if state.delegate().drop_highlight != highlight {
            state.delegate_mut().drop_highlight = highlight;
            cx.notify();
        }
    });
}

/// Walk one frame of the spring-load timer (R-187, D-178).
pub(super) fn walk_drag(entity: Entity<Root>, window: &mut Window, cx: &mut App) {
    entity.update(cx, |root, cx| {
        root.drag_frame_scheduled = false;
        let moved = root.tick_drag(Instant::now());
        if moved {
            root.rebuild_views(window, cx);
        }
        root.sync_drag_lists(cx);
        cx.notify();
    });
    if entity.read(cx).drag_walking() {
        entity.update(cx, |root, _| {
            root.drag_frame_scheduled = true;
        });
        window.on_next_frame(move |window, cx| walk_drag(entity, window, cx));
    }
}

/// Walk one frame of the delayed favorite path tooltip (R-9).
pub(super) fn walk_sidebar_tooltip(entity: Entity<Root>, window: &mut Window, cx: &mut App) {
    let changed = entity.update(cx, |root, cx| {
        let changed = root.tick_sidebar_tooltip(Instant::now());
        if changed {
            cx.notify();
        }
        changed
    });
    let _ = changed;
    if entity.read(cx).sidebar_tooltip_walking() {
        window.on_next_frame(move |window, cx| walk_sidebar_tooltip(entity, window, cx));
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use bower_config::Theme;

    use super::*;
    use crate::colour::hex;
    use crate::gpui_prelude::px;

    fn theme_with(text: &str) -> Theme {
        Theme::from_text(Path::new("/tmp/theme-drag.toml"), text).expect("the theme text parses")
    }

    #[test]
    fn the_default_drag_marks_keep_the_row_and_palette_colours() {
        let theme = Theme::default();
        let style = resolve_section(&theme, SectionId::MainPane);
        assert_eq!(drag_colour_from(&style, DropLook::Accept), style.marked_bg);
        assert_eq!(drag_colour_from(&style, DropLook::Reject), style.danger);
        assert_eq!(drag_colour_from(&style, DropLook::Duplicate), style.accent);
        assert_eq!(
            style.border.width,
            px(theme.metrics.border_width.unwrap_or(1.0))
        );
        assert!(style.shadow.boxes.is_empty());
    }

    #[test]
    fn a_pane_section_override_sets_the_drag_marks() {
        let theme = theme_with(
            "[main.pane]\n\
             marked_bg = \"#101112\"\n\
             accent = \"#202122\"\n\
             danger = \"#303132\"\n\
             border_width = 3.0\n",
        );
        let style = resolve_section(&theme, SectionId::MainPane);
        assert_eq!(drag_colour_from(&style, DropLook::Accept), hex("#101112"));
        assert_eq!(drag_colour_from(&style, DropLook::Reject), hex("#303132"));
        assert_eq!(
            drag_colour_from(&style, DropLook::Duplicate),
            hex("#202122")
        );
        assert_eq!(style.border.width, px(3.0));
        let pane = resolve_section(&theme, SectionId::MainPane);
        assert_eq!(pane.marked_bg, hex("#101112"));
        assert_eq!(pane.accent, hex("#202122"));
    }

    #[test]
    fn conflict_policy_rejects_ask_each() {
        assert_eq!(conflict_policy("replace"), Some(ConflictPolicy::Replace));
        assert_eq!(conflict_policy("keep both"), Some(ConflictPolicy::KeepBoth));
        assert_eq!(conflict_policy("keep-both"), Some(ConflictPolicy::KeepBoth));
        assert_eq!(conflict_policy("skip"), Some(ConflictPolicy::Skip));
        assert_eq!(conflict_policy("ask each"), None);
        assert_eq!(conflict_policy("ask-each"), None);
        assert_eq!(conflict_policy("unknown"), None);
    }

    #[test]
    fn the_drag_marks_follow_the_main_pane_section_under_a_global_shadow() {
        let theme =
            theme_with("[metrics.shadow]\ncolor = \"#11223380\"\noffset_y = 2.0\nblur = 4.0\n");
        let style = resolve_section(&theme, SectionId::MainPane);
        assert_eq!(style.shadow.boxes.len(), 1);
        assert_eq!(drag_colour_from(&style, DropLook::Accept), style.marked_bg);
        assert_eq!(drag_colour_from(&style, DropLook::Reject), style.danger);
        assert_eq!(drag_colour_from(&style, DropLook::Duplicate), style.accent);
    }
}
