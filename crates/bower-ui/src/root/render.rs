//! The `Render` impl, main column, pane box, status, and notification area.

use std::rc::Rc;
use std::time::{Duration, Instant};

use bower_config::{DetailsColumn, Theme};
use bower_core::{Axis, FocusId, SidebarSection, section_of};
use bower_fs::SortKey;
use bower_shared::{Location, PaneId};

use crate::drag_ui::DragMods;
use crate::gpui_prelude::assets::IconName;
use crate::gpui_prelude::component::IndexPath;
use crate::gpui_prelude::component::list::ListState;
use crate::gpui_prelude::{
    AnyElement, App, ClickEvent, Context, Div, Entity, ExternalPaths, FontWeight,
    InteractiveElement, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, ParentElement, Pixels, Point, Render, Rgba, Role, ScrollEvent, ScrollStrategy,
    Stateful, StatefulInteractiveElement, Styled, TestSupportExt, WeakEntity, Window, div, px,
    relative,
};
use crate::layout_metrics::{LayoutMetrics, LayoutRole, RoleMetrics};
use crate::notification::{self, NotificationArea};
use crate::pane::{
    DetailsColumnsHandler, DetailsHeader, DetailsSortHandler, PaneCallbacks, PaneDelegate, PaneView,
};
use crate::status::StatusView;
use crate::surface::{ResolvedSection, SectionId, resolve_section};

use super::Root;
use super::drag::{RESIZE_GUTTER_WIDTH, ResizeTarget, walk_drag, walk_sidebar_tooltip};
use super::events::walk_mount_refresh;
use super::frecency::{PATH_BAR_KEY_CONTEXT, PathBarComplete};
use super::keys::{KeyPress, key_of_event, walk_hint};
use super::model::{RETRY_LABEL, focus_pane, split_plan};
use super::root_mode::walk_root_mode;
use super::search::walk_search;

/// The time between two task poll ticks (R-102, R-126).
const TASK_POLL: Duration = Duration::from_millis(100);

/// The drop marks and hover colour shared by one sidebar draw.
#[derive(Clone, Copy)]
struct SidebarPaint {
    drop_mark: Option<(usize, Rgba)>,
    heading_drop: Option<(usize, Rgba)>,
    hover_bg: Rgba,
}

/// The time between two external event poll ticks (R-2, A-10).
const EXTERNAL_EVENT_POLL: Duration = Duration::from_millis(50);

/// True when one section override sets a border key (D-255, R-256).
fn border_key_set(style: &bower_config::theme::SectionStyle) -> bool {
    style.border_width.is_some() || style.border_color.is_some()
}

/// True when a section override sets a border key on the section or its parent.
fn border_override_set(theme: &Theme, section: SectionId) -> bool {
    let own = match section {
        SectionId::Window => &theme.window,
        SectionId::MainHeader => &theme.main.header,
        SectionId::MainPane => &theme.main.pane,
        SectionId::MainStatus => &theme.main.status,
        _ => return false,
    };
    let parent = matches!(
        section,
        SectionId::MainHeader | SectionId::MainPane | SectionId::MainStatus
    ) && border_key_set(&theme.main.base);
    parent || border_key_set(own)
}

/// Apply the resolved body font of one section to an element (D-258).
fn apply_section_font(element: Div, style: &ResolvedSection) -> Div {
    let mut element = element.text_size(px(style.font.size));
    if let Some(family) = &style.font.family {
        element = element.font_family(family.clone());
    }
    match style.font.weight {
        Some(weight) => element.font_weight(FontWeight(weight)),
        None => element,
    }
}

/// Apply the rounded surface shell and padding of one section to an element.
fn surface_box(element: Div, style: &ResolvedSection, padding_x: Pixels, padding_y: Pixels) -> Div {
    let element = element
        .px(padding_x)
        .py(padding_y)
        .bg(style.bg)
        .rounded(style.radius)
        .opacity(style.opacity)
        .shadow(style.shadow.boxes.clone())
        .text_color(style.fg);
    apply_section_font(element, style)
}

/// Apply the border, background, and text shell of one floating element.
fn floating_box(element: Div, style: &ResolvedSection) -> Div {
    let element = element
        .border(style.border.width)
        .border_color(style.border.color)
        .bg(style.bg);
    let element = element.rounded(style.radius).opacity(style.opacity);
    let element = element
        .shadow(style.shadow.boxes.clone())
        .text_color(style.fg);
    apply_section_font(element, style)
}

/// Build one floating panel from its resolved section and role (D-62).
fn panel_box(style: &ResolvedSection, role: &RoleMetrics) -> Div {
    let panel = div().flex().flex_col();
    let panel = panel.gap(role.gap).px(role.padding_x).py(role.padding_y);
    floating_box(panel, style)
}

/// Style one text field from its resolved section and role (R-257, R-258).
fn field_box(field: Div, style: &ResolvedSection, role: &RoleMetrics) -> Div {
    let field = field
        .min_h(role.min_height)
        .px(role.padding_x)
        .py(role.padding_y);
    floating_box(field, style)
}

/// The caret box of one resolved section (R-258).
fn caret_box(style: &ResolvedSection) -> Div {
    div()
        .w(style.caret.width)
        .h(style.caret.height)
        .bg(style.caret.color)
}

/// Build the styled pane header row without its text (R-125, R-103).
fn pane_header_shell(theme: &Theme) -> (Div, ResolvedSection, RoleMetrics) {
    let style = resolve_section(theme, SectionId::MainHeader);
    let role = LayoutMetrics::for_text_size(style.font.size).pane_header();
    let header = surface_box(
        div().flex().flex_row(),
        &style,
        role.padding_x,
        role.padding_y,
    );
    let header = if border_override_set(theme, SectionId::MainHeader) {
        header
            .border(style.border.width)
            .border_color(style.border.color)
    } else {
        header
    };
    (header, style, role)
}

/// Build one pane header row from the resolved `main.header` section
/// (R-125, R-103).
fn pane_header_element(theme: &Theme, text: String) -> Div {
    let (header, _, _) = pane_header_shell(theme);
    header.child(text)
}

/// Build the empty pane column from the resolved `main.pane` section
/// (design section 5).
fn pane_empty_element(theme: &Theme, at: String) -> Div {
    let style = resolve_section(theme, SectionId::MainPane);
    let role = LayoutMetrics::for_text_size(style.font.size).role(LayoutRole::PaneEmpty);
    let column = surface_box(
        div().flex().flex_col().flex_1(),
        &style,
        role.padding_x,
        role.padding_y,
    );
    let column = if border_override_set(theme, SectionId::MainPane) {
        column
            .border(style.border.width)
            .border_color(style.border.color)
    } else {
        column
    };
    column.child(at)
}

/// Build the prompt row from the resolved `main.status` section (R-70).
fn prompt_element(theme: &Theme, prompt: String) -> Div {
    let style = resolve_section(theme, SectionId::MainStatus);
    let role = LayoutMetrics::for_text_size(style.font.size).role(LayoutRole::Prompt);
    let row = surface_box(div().h(role.height), &style, role.padding_x, role.padding_y)
        .text_color(style.accent);
    let row = if border_override_set(theme, SectionId::MainStatus) {
        row.border(style.border.width)
            .border_color(style.border.color)
    } else {
        row
    };
    row.child(prompt)
}

/// The height of the status row from the resolved `main.status` section
/// (R-135).
fn status_bar_height(theme: &Theme) -> f32 {
    let style = resolve_section(theme, SectionId::MainStatus);
    LayoutMetrics::for_text_size(style.font.size)
        .status()
        .height
        .as_f32()
}

/// Build one breadcrumb separator with its padding (R-1).
fn breadcrumb_separator(colour: Rgba, padding_x: Pixels) -> Div {
    div().px(padding_x).text_color(colour).child("›")
}

/// Build the styled breadcrumb bar shell without its items (R-1).
fn breadcrumb_shell(theme: &Theme) -> (Div, ResolvedSection, RoleMetrics) {
    let (bar, style, role) = pane_header_shell(theme);
    let mut bar = bar
        .items_center()
        .gap(role.gap)
        .border_b(style.border.width)
        .border_color(style.border.color);
    if border_override_set(theme, SectionId::MainHeader) {
        bar = bar
            .border(style.border.width)
            .border_color(style.border.color);
    }
    (bar, style, role)
}

/// The paint inputs of one breadcrumb segment (R-1).
struct BreadcrumbItem<'a> {
    pane_id: PaneId,
    index: usize,
    label: &'a str,
    at: &'a Location,
    last: bool,
    focused: bool,
    hovered: bool,
    style: &'a ResolvedSection,
    role: &'a RoleMetrics,
}

/// The label and glyph of one right-side breadcrumb toolbar button (R-1).
fn toolbar_button_spec(offset: usize) -> Option<(&'static str, IconName)> {
    match offset {
        0 => Some(("Split vertically", crate::icons::split_vertical_icon())),
        1 => Some(("Split horizontally", crate::icons::split_horizontal_icon())),
        2 => Some(("Search", crate::icons::search_icon())),
        3 => Some(("View settings", crate::icons::view_settings_icon())),
        _ => None,
    }
}

/// The tooltip text of one right-side breadcrumb toolbar button (R-1).
fn toolbar_tooltip(offset: usize) -> Option<&'static str> {
    toolbar_button_spec(offset).map(|(label, _)| label)
}

/// The screen-reader label of one toolbar button (R-1, C-2).
///
/// The Search button keeps a distinct label so the search dialog field owns
/// the shared `Search` name.
fn toolbar_aria_label(label: &'static str) -> &'static str {
    match label {
        "Search" => "Search here",
        other => other,
    }
}

/// The paint inputs of one breadcrumb toolbar row (R-1, R-12).
struct BreadcrumbToolbar<'a> {
    pane_id: PaneId,
    segment_count: usize,
    focused_cursor: Option<usize>,
    style: &'a ResolvedSection,
    role: &'a RoleMetrics,
}

/// The inputs of one pane box draw (R-125, R-176).
struct PaneBoxInput<'a> {
    boxed: Div,
    pane: Option<(PaneId, Location, bool)>,
    list: &'a Entity<ListState<PaneDelegate>>,
    width: f32,
}

/// The inputs of one split pane column draw (R-11).
struct SplitColumnInput<'a> {
    list: &'a Entity<ListState<PaneDelegate>>,
    id: PaneId,
    second: &'a Entity<ListState<PaneDelegate>>,
    width: f32,
}

/// The colours and width of one window region (R-1).
struct RegionSpec {
    share: f32,
    background: Rgba,
    border: Rgba,
    border_width: Pixels,
    left_edge: bool,
}

impl Root {
    /// Add the clickable breadcrumb bar or the editable path bar above one
    /// pane (R-1).
    fn add_breadcrumb_header(
        &self,
        boxed: Div,
        pane_id: Option<PaneId>,
        cx: &mut Context<Self>,
    ) -> Div {
        let Some(pane_id) = pane_id else {
            return boxed;
        };
        let Some(tab) = self.state.active_tab() else {
            return boxed;
        };
        if !tab.panes.contains_key(&pane_id) {
            return boxed;
        }
        if self.path_bar.active && self.path_bar.pane == Some(pane_id) {
            return boxed.child(self.path_bar_element(pane_id));
        }
        boxed.child(self.breadcrumb_element(pane_id, cx))
    }

    /// Build one clickable breadcrumb bar from the resolved `pane_header`
    /// surface (R-1).
    fn breadcrumb_element(&self, pane_id: PaneId, cx: &mut Context<Self>) -> AnyElement {
        let (mut bar, style, role) = breadcrumb_shell(&self.theme);
        let segments = self.breadcrumb_segments(pane_id);
        let segment_count = segments.len();
        let last_index = segment_count.saturating_sub(1);
        let cursor = self
            .state
            .active_tab()
            .and_then(|tab| tab.panes.get(&pane_id))
            .map_or(0, |pane| pane.breadcrumb_cursor);
        let focused_cursor = (self.state.focus == FocusId::Breadcrumb(pane_id))
            .then_some(cursor.min(segment_count + 3));
        for (index, segment) in segments.iter().enumerate() {
            if index > 0 {
                bar = bar.child(breadcrumb_separator(style.muted, role.item_padding_x));
            }
            let item = BreadcrumbItem {
                pane_id,
                index,
                label: &segment.label,
                at: &segment.at,
                last: index == last_index,
                focused: focused_cursor == Some(index),
                hovered: self.breadcrumb_hover == Some((pane_id, index)),
                style: &style,
                role: &role,
            };
            bar = bar.child(self.breadcrumb_segment_element(item, cx));
        }
        bar = bar.child(self.breadcrumb_empty_element(pane_id, &style, cx));
        let toolbar = BreadcrumbToolbar {
            pane_id,
            segment_count,
            focused_cursor,
            style: &style,
            role: &role,
        };
        let bar = self.breadcrumb_toolbar_element(bar, &toolbar, cx);
        Self::attach_breadcrumb_bar_events(bar, pane_id, cx)
    }

    /// Attach the bar click and right click of the breadcrumb line (R-1).
    fn attach_breadcrumb_bar_events(
        bar: Div,
        pane_id: PaneId,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let bar = bar
            .id(format!("breadcrumb-bar-{}", pane_id.0))
            .on_click(cx.listener(move |root, _: &ClickEvent, _window, cx| {
                root.enter_path_bar(Some(pane_id));
                cx.notify();
            }));
        Self::attach_breadcrumb_bar_right_click(bar, pane_id, cx)
            .test_support()
            .into_any_element()
    }

    /// Attach the right press of the breadcrumb bar or its empty space (R-1).
    fn attach_breadcrumb_bar_right_click(
        bar: Stateful<Div>,
        pane_id: PaneId,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        bar.on_mouse_down(
            MouseButton::Right,
            cx.listener(move |root, event: &MouseDownEvent, _window, cx| {
                cx.stop_propagation();
                root.right_click_breadcrumb_bar(
                    pane_id,
                    (event.position.x.as_f32(), event.position.y.as_f32()),
                );
                cx.notify();
            }),
        )
    }

    /// Build one clickable breadcrumb segment (R-1).
    fn breadcrumb_segment_element(
        &self,
        item: BreadcrumbItem<'_>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let pane_id = item.pane_id;
        let index = item.index;
        let drop_at = item.at.clone();
        let style = item.style;
        let mut line = div()
            .px(item.role.item_padding_x)
            .py(item.role.item_padding_y)
            .child(item.label.to_string());
        if item.last {
            line = line.text_color(style.fg);
        }
        if item.focused {
            line = line.bg(style.active_bg).text_color(style.fg);
        } else if item.hovered {
            line = line.bg(style.hover_bg);
        }
        let line = attach_breadcrumb_segment_click(
            line.id(format!("breadcrumb-{}-{}", pane_id.0, index))
                .role(Role::Button),
            pane_id,
            index,
            cx,
        );
        line.on_drop(cx.listener(move |root, paths: &ExternalPaths, window, cx| {
            cx.stop_propagation();
            root.drop_external_on_location(drop_at.clone(), paths, window, cx);
        }))
        .test_support()
        .into_any_element()
    }

    /// Build the breadcrumb empty-space click target (R-1).
    fn breadcrumb_empty_element(
        &self,
        pane_id: PaneId,
        style: &ResolvedSection,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut empty = div().flex_1().h_full();
        if self.breadcrumb_bar_hover == Some(pane_id) {
            empty = empty.bg(style.hover_bg);
        }
        let empty = empty
            .id(format!("breadcrumb-empty-{}", pane_id.0))
            .on_click(cx.listener(move |root, _: &ClickEvent, _window, cx| {
                root.enter_path_bar(Some(pane_id));
                cx.notify();
            }))
            .on_hover(cx.listener(move |root, hovered: &bool, _window, cx| {
                root.hover_breadcrumb_bar(pane_id, *hovered);
                cx.notify();
            }));
        Self::attach_breadcrumb_bar_right_click(empty, pane_id, cx)
            .test_support()
            .into_any_element()
    }

    /// Append the four right-side breadcrumb toolbar buttons (R-1, R-12).
    fn breadcrumb_toolbar_element(
        &self,
        mut bar: Div,
        toolbar: &BreadcrumbToolbar<'_>,
        cx: &mut Context<Self>,
    ) -> Div {
        for offset in 0..4 {
            if let Some(button) = self.breadcrumb_toolbar_button(offset, toolbar, cx) {
                bar = bar.child(button);
            }
        }
        bar
    }

    /// Build one right-side breadcrumb toolbar button (R-1, R-12).
    fn breadcrumb_toolbar_button(
        &self,
        offset: usize,
        toolbar: &BreadcrumbToolbar<'_>,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let (label, icon) = toolbar_button_spec(offset)?;
        let pane_id = toolbar.pane_id;
        let index = toolbar.segment_count + offset;
        let style = toolbar.style;
        let role = toolbar.role;
        let mut button = div()
            .id(format!("breadcrumb-{}-{}", pane_id.0, index))
            .flex()
            .flex_row()
            .items_center()
            .justify_center()
            .w(role.toolbar_button_size)
            .h(role.toolbar_button_size)
            .rounded(style.radius)
            .text_size(px(style.icon_size))
            .text_color(style.fg)
            .role(Role::Button)
            .aria_label(toolbar_aria_label(label))
            .child(icon);
        if toolbar.focused_cursor == Some(index) {
            button = button.bg(style.active_bg);
        } else if self.breadcrumb_hover == Some((pane_id, index)) {
            button = button.bg(style.hover_bg);
        }
        Some(
            Self::attach_toolbar_button_events(button, pane_id, index, cx)
                .test_support()
                .into_any_element(),
        )
    }

    /// Attach the pointer events of one breadcrumb toolbar button (R-1).
    fn attach_toolbar_button_events(
        button: Stateful<Div>,
        pane_id: PaneId,
        index: usize,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let button = button.on_click(cx.listener(move |root, _: &ClickEvent, window, cx| {
            cx.stop_propagation();
            let _ = root.activate_breadcrumb_item(pane_id, index);
            refresh_pane_views(root, window, cx);
        }));
        attach_breadcrumb_hover(button, pane_id, index, cx).on_mouse_down(
            MouseButton::Right,
            cx.listener(|_root, _: &MouseDownEvent, _window, cx| {
                cx.stop_propagation();
            }),
        )
    }

    /// Build the editable path bar from the resolved `main.header` and
    /// `overlay.input` sections (R-1).
    fn path_bar_element(&self, pane_id: PaneId) -> impl IntoElement + use<> {
        let style = resolve_section(&self.theme, SectionId::MainHeader);
        let role = LayoutMetrics::for_text_size(style.font.size).pane_header();
        let field_style = resolve_section(&self.theme, SectionId::OverlayInput);
        let field_role = LayoutMetrics::for_text_size(field_style.font.size).input_field();
        let mut bar = surface_box(
            div().flex().flex_row().items_center().gap(role.item_gap),
            &style,
            role.padding_x,
            role.padding_y,
        );
        if border_override_set(&self.theme, SectionId::MainHeader) {
            bar = bar
                .border(style.border.width)
                .border_color(style.border.color);
        }
        let chars: Vec<char> = self.path_bar.text.chars().collect();
        let cursor = self.path_bar.cursor.min(chars.len());
        let before: String = chars[..cursor].iter().collect();
        let after: String = chars[cursor..].iter().collect();
        let field = field_box(
            div().flex().flex_row().items_center().w_full(),
            &field_style,
            &field_role,
        )
        .child(div().child(before))
        .child(caret_box(&field_style))
        .child(div().child(after));
        bar.child(
            field
                .id(format!("path-bar-field-{}", pane_id.0))
                .test_support(),
        )
        .id(format!("path-bar-{}", pane_id.0))
        .test_support()
    }

    /// The colour of one resize gutter from the resolved `pane` surface
    /// (R-5).
    pub(super) fn resize_gutter_colour(&self, target: ResizeTarget) -> Rgba {
        let style = resolve_section(&self.theme, SectionId::MainPane);
        let hovered = match target {
            ResizeTarget::Sidebar => self.sidebar_gutter_hover,
            ResizeTarget::Split(_) => self.split_gutter_hover,
        };
        if hovered {
            style.accent
        } else {
            style.border.color
        }
    }

    /// Build one draggable resize gutter with its hover accent (R-5).
    fn resize_gutter_element(
        &self,
        target: ResizeTarget,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let colour = self.resize_gutter_colour(target);
        let mut gutter = match target {
            ResizeTarget::Sidebar | ResizeTarget::Split(Axis::Horizontal) => {
                div().w(px(RESIZE_GUTTER_WIDTH)).h_full()
            }
            ResizeTarget::Split(Axis::Vertical) => div().h(px(RESIZE_GUTTER_WIDTH)).w_full(),
        };
        let id = match target {
            ResizeTarget::Sidebar => "sidebar-gutter",
            ResizeTarget::Split(_) => "split-gutter",
        };
        gutter = gutter.bg(colour);
        gutter
            .id(id)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |root, event: &MouseDownEvent, window, cx| {
                    if event.click_count >= 2 {
                        root.reset_resize(target);
                        cx.notify();
                        return;
                    }
                    let viewport = window.viewport_size();
                    root.begin_resize(
                        target,
                        anchor_of(event.position),
                        (viewport.width.as_f32(), viewport.height.as_f32()),
                    );
                    cx.notify();
                }),
            )
            .on_hover(cx.listener(move |root, hovered: &bool, _window, cx| {
                root.set_resize_hover(target, *hovered);
                cx.notify();
            }))
            .test_support()
    }

    /// Add the archive, root, or remote header row to one pane box (R-125,
    /// R-103, R-15).
    fn add_pane_header(&self, boxed: Div, pane_id: Option<PaneId>, cx: &mut Context<Self>) -> Div {
        let Some(pane_id) = pane_id else {
            return boxed;
        };
        let Some(tab) = self.state.active_tab() else {
            return boxed;
        };
        let Some(pane) = tab.panes.get(&pane_id) else {
            return boxed;
        };
        let Some((text, retry)) = self.ssh_header_state(tab, pane) else {
            return boxed;
        };
        if !retry {
            return boxed.child(pane_header_element(&self.theme, text));
        }
        let (header, style, role) = pane_header_shell(&self.theme);
        let header = header.child(text);
        let hovered = self.retry_hovered(pane_id);
        let button = div()
            .px(role.control_padding_x)
            .py(role.control_padding_y)
            .bg(if hovered {
                style.hover_bg
            } else {
                style.active_bg
            })
            .text_color(style.fg)
            .child(RETRY_LABEL)
            .id(("pane-retry", pane_id.0))
            .role(Role::Button)
            .aria_label(RETRY_LABEL)
            .on_click(cx.listener(move |root, _: &ClickEvent, window, cx| {
                cx.stop_propagation();
                root.click_pane_retry(pane_id);
                if root.needs_rebuild() {
                    root.rebuild_views(window, cx);
                }
                cx.notify();
            }))
            .on_hover(cx.listener(move |root, hovered: &bool, _window, cx| {
                root.hover_pane_retry(pane_id, *hovered);
                cx.notify();
            }))
            .test_support();
        boxed.child(header.child(button))
    }

    /// Add one pane list below its header row (R-125, R-11, R-176, R-177).
    #[allow(deprecated)]
    fn pane_box(&self, input: PaneBoxInput<'_>, cx: &mut Context<Self>) -> AnyElement {
        let PaneBoxInput {
            boxed,
            pane,
            list,
            width,
        } = input;
        let pane_id = pane.as_ref().map(|(id, _, _)| *id);
        let mut boxed = boxed;
        if let Some(id) = pane_id
            && let Some((colour, mark_width)) = self.pane_body_mark(id)
        {
            boxed = boxed.border(mark_width).border_color(colour);
        }
        self.sync_pane_view(list, width, cx);
        let boxed = self.add_breadcrumb_header(boxed, pane_id, cx);
        let body = self
            .add_pane_header(boxed, pane_id, cx)
            .child(PaneView::element_in(list, cx));
        let Some(pane_id) = pane_id else {
            return body.into_any_element();
        };
        let context: &Context<Self> = cx;
        let body = body.id(("pane-box", pane_id.0)).on_drop(context.listener(
            move |root, paths: &ExternalPaths, window, cx| {
                root.drop_external_on_pane(pane_id, paths, window, cx);
            },
        ));
        let body = attach_pane_box_right_click(body, pane_id, list, context);
        let body = attach_pane_box_move(body, pane_id, context);
        attach_pane_box_scroll(body, pane_id, list, context).into_any_element()
    }

    /// The location and root flag of the pane at one leaf of the active tab
    /// (R-125, R-103).
    fn pane_state_of_leaf(&self, index: usize) -> Option<(PaneId, Location, bool)> {
        let tab = self.state.active_tab()?;
        let leaves = tab.root.leaves();
        let id = *leaves.get(index)?;
        tab.panes
            .get(&id)
            .map(|pane| (pane.id, pane.at.clone(), pane.root))
    }

    /// The middle column: the tab bar over the pane list.
    fn main_column(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let width = self.main_content_width(window);
        let body = match (&self.list, &self.second) {
            // Two panes draw side by side or stacked, at the split ratio (R-11).
            (Some(list), Some((id, second))) => self.split_column(
                SplitColumnInput {
                    list,
                    id: *id,
                    second,
                    width,
                },
                cx,
            ),
            (Some(list), None) => self.single_column(list, width, cx),
            (None, _) => self.empty_column(),
        };
        let mut column = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w(crate::pane::ZERO_MIN);
        if self.tab_bar_visible() {
            column = column.child(self.tab_bar_element(cx));
        }
        column = column.child(body);
        if let Some(prompt) = self.prompt_row() {
            column = column.child(prompt);
        }
        column
    }

    /// The available width of the main column (R-2, R-11).
    fn main_content_width(&self, window: &Window) -> f32 {
        let viewport = window.viewport_size().width.as_f32();
        let sidebar = viewport * self.sidebar_share;
        (viewport - sidebar - RESIZE_GUTTER_WIDTH).max(0.0)
    }

    /// True when the tab bar draws (R-10).
    pub(super) fn tab_bar_visible(&self) -> bool {
        !(self.state.auto_hide_single_tab && self.state.tabs.len() <= 1)
    }

    /// Build the body of a split tab from its two pane lists (R-11, R-93).
    fn split_column(&self, input: SplitColumnInput<'_>, cx: &mut Context<Self>) -> Div {
        let SplitColumnInput {
            list,
            id,
            second,
            width,
        } = input;
        let (axis, ratio) = split_plan(&self.state).unwrap_or((Axis::Horizontal, 0.5));
        // The tree names the order, so a swap moves the panes (R-93).
        let first = self
            .state
            .active_tab()
            .and_then(|tab| tab.root.leaves().first().copied());
        let (near_list, far_list) = if first == Some(id) {
            (second, list)
        } else {
            (list, second)
        };
        let near_pane = self.pane_state_of_leaf(0);
        let far_pane = self.pane_state_of_leaf(1);
        let horizontal = axis == Axis::Horizontal;
        let (near_width, far_width) = split_widths(horizontal, ratio, width);
        let (near_box, far_box, split) = split_layout(horizontal, ratio);
        split
            .child(self.pane_box(
                PaneBoxInput {
                    boxed: near_box,
                    pane: near_pane,
                    list: near_list,
                    width: near_width,
                },
                cx,
            ))
            .child(self.resize_gutter_element(ResizeTarget::Split(axis), cx))
            .child(self.pane_box(
                PaneBoxInput {
                    boxed: far_box,
                    pane: far_pane,
                    list: far_list,
                    width: far_width,
                },
                cx,
            ))
    }

    /// Build the body of a tab with one pane (R-11).
    fn single_column(
        &self,
        list: &Entity<ListState<PaneDelegate>>,
        width: f32,
        cx: &mut Context<Self>,
    ) -> Div {
        let pane = focus_pane(&self.state).map(|pane| (pane.id, pane.at.clone(), pane.root));
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w(crate::pane::ZERO_MIN)
            .child(
                self.pane_box(
                    PaneBoxInput {
                        boxed: div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w(crate::pane::ZERO_MIN),
                        pane,
                        list,
                        width,
                    },
                    cx,
                ),
            )
    }

    /// Build the body of a tab before the first list builds (design section 5).
    fn empty_column(&self) -> Div {
        let at = focus_pane(&self.state)
            .map(|pane| pane.at.to_string())
            .unwrap_or_default();
        pane_empty_element(&self.theme, at)
    }

    /// The prompt row of the bottom bar, when one prompt waits (R-70).
    fn prompt_row(&self) -> Option<Div> {
        let prompt = self.prompt_text()?;
        Some(prompt_element(&self.theme, prompt))
    }

    /// Bind the pane callbacks and grid width before one pane draws (R-2 to
    /// R-4, C-2).
    fn sync_pane_view(
        &self,
        list: &Entity<ListState<PaneDelegate>>,
        _viewport_width: f32,
        cx: &mut Context<Self>,
    ) {
        let bound = list.read_with(cx, |state, _| {
            let callbacks = &state.delegate().callbacks;
            callbacks.details_sort.is_some() && callbacks.details_columns.is_some()
        });
        if !bound {
            let callbacks = pane_callbacks(cx.weak_entity(), list.downgrade());
            PaneView::bind(list, callbacks, cx);
        }
    }

    /// The visible floating tooltip text and id (R-1, R-9).
    fn active_pane_tooltip(&self) -> Option<(&'static str, &'static str)> {
        if let Some((pane_id, index)) = self.breadcrumb_hover {
            let segments = self.breadcrumb_segments(pane_id).len();
            if index >= segments
                && let Some(text) = toolbar_tooltip(index - segments)
            {
                return Some(("breadcrumb-tooltip", text));
            }
        }
        if self.tab_bar_visible()
            && self.tabbar.add_hover
            && let Some(text) = self.tabbar.add_tooltip()
        {
            return Some(("tab-add-tooltip", text));
        }
        None
    }

    /// Build the floating full-name tooltip of a truncated pane row (R-2).
    fn pane_item_tooltip_element(&self, window_size: (f32, f32)) -> Option<AnyElement> {
        let (_, _, name, anchor) = self.pane_hover_tooltip.as_ref()?;
        let style = resolve_section(&self.theme, SectionId::OverlayTooltip);
        let role = LayoutMetrics::for_text_size(style.font.size).tooltip();
        let (x, y) = tooltip_origin(&style, name, *anchor, window_size);
        let tooltip = panel_box(&style, &role)
            .absolute()
            .left(px(x))
            .top(px(y))
            .child(name.clone())
            .id("pane-name-tooltip")
            .test_support()
            .into_any_element();
        Some(tooltip)
    }

    /// Build the floating tooltip of a hovered toolbar or tab button (R-1,
    /// R-9).
    fn pane_tooltip_element(
        &self,
        window_size: (f32, f32),
        pointer: (f32, f32),
    ) -> Option<AnyElement> {
        let (id, text) = self.active_pane_tooltip()?;
        let style = resolve_section(&self.theme, SectionId::OverlayTooltip);
        let role = LayoutMetrics::for_text_size(style.font.size).tooltip();
        let (x, y) = tooltip_origin(&style, text, pointer, window_size);
        let tooltip = panel_box(&style, &role)
            .absolute()
            .left(px(x))
            .top(px(y))
            .child(text)
            .id(id)
            .test_support()
            .into_any_element();
        Some(tooltip)
    }
}

impl Root {
    /// The status bar of the cursor entry (R-135, N-24).
    ///
    /// The bar reads `AppState::status` on each draw, so a cursor move and a
    /// mark change reach the same frame.
    fn status_bar(&self) -> Div {
        StatusView::new(self.state.status()).element(&self.theme, status_bar_height(&self.theme))
    }

    /// The rows of the notification area (R-41).
    pub fn notification_rows(&self) -> Vec<String> {
        notification::rows(&self.notifier.snapshot())
    }

    /// The notification area above the status bar (R-41).
    ///
    /// The layer stays absolute, so it covers no row of the layout.
    fn notification_element(&self, cx: &mut Context<Self>) -> Option<Div> {
        let notices = self.notifier.snapshot();
        if notices.is_empty() {
            return None;
        }
        let area = NotificationArea {
            notices,
            theme: self.theme.clone(),
        };
        let notices_style = resolve_section(&self.theme, SectionId::OverlayNotice);
        let notices_role = LayoutMetrics::for_text_size(notices_style.font.size).notices();
        let status = resolve_section(&self.theme, SectionId::MainStatus);
        let status_height = LayoutMetrics::for_text_size(status.font.size)
            .status()
            .height;
        Some(
            div()
                .absolute()
                .right(px(8.0))
                .bottom(status_height + px(8.0))
                .child(
                    panel_box(&notices_style, &notices_role)
                        .child(area.element_with_style(cx, &notices_style)),
                ),
        )
    }

    /// Build the sidebar with the row press, hover, heading, eject, and
    /// reorder handlers (R-7, R-8, R-9, R-11, R-13, R-15, C-2, D-47, D-57).
    fn sidebar_element(&self, cx: &mut Context<Self>) -> Div {
        let context: &Context<Self> = cx;
        let paint = SidebarPaint {
            drop_mark: self.sidebar_drop_mark(),
            heading_drop: self.sidebar_heading_drop_mark(),
            hover_bg: resolve_section(&self.theme, SectionId::Sidebar).hover_bg,
        };
        let place_sections: Vec<SidebarSection> = self
            .state
            .sidebar
            .places
            .iter()
            .map(|place| section_of(place.kind))
            .collect();
        self.sidebar.element_with_eject(
            |index, row| Self::sidebar_row_element(context, index, row, paint),
            |anchor, heading| {
                let section = place_sections
                    .get(anchor)
                    .copied()
                    .unwrap_or(SidebarSection::Places);
                Self::sidebar_heading_element(context, heading, paint, (anchor, section))
            },
            |index, control| Self::sidebar_eject_element(context, index, control, paint.hover_bg),
        )
    }

    /// Attach row pointer and hover handlers to one sidebar row.
    fn sidebar_row_element(
        context: &Context<Self>,
        index: usize,
        mut row: Div,
        paint: SidebarPaint,
    ) -> AnyElement {
        if let Some((mark, colour)) = paint.drop_mark
            && mark == index
        {
            row = row.bg(colour);
        }
        let row = row.id(("sidebar-row", index));
        let row = Self::attach_sidebar_row_click(row, context, index);
        let row = Self::attach_sidebar_row_left_press(row, context, index);
        let row = Self::attach_sidebar_row_middle_press(row, context, index);
        let row = Self::attach_sidebar_row_right_press(row, context, index);
        let row = Self::attach_sidebar_row_move(row, context, index);
        let row = Self::attach_sidebar_row_hover(row, context, index, paint.hover_bg);
        row.test_support().into_any_element()
    }

    /// Attach the left click navigation to one sidebar row.
    fn attach_sidebar_row_click(
        row: Stateful<Div>,
        context: &Context<Self>,
        index: usize,
    ) -> Stateful<Div> {
        row.on_click(context.listener(move |root, _: &ClickEvent, window, cx| {
            if root.take_drag_suppress_click() {
                cx.stop_propagation();
                return;
            }
            root.click_sidebar(index);
            if root.needs_rebuild() {
                root.rebuild_views(window, cx);
            }
            cx.notify();
        }))
    }

    /// Attach the armed reorder press to one sidebar row.
    fn attach_sidebar_row_left_press(
        row: Stateful<Div>,
        context: &Context<Self>,
        index: usize,
    ) -> Stateful<Div> {
        row.on_mouse_down(
            MouseButton::Left,
            context.listener(move |root, event: &MouseDownEvent, _window, cx| {
                if root.begin_sidebar_reorder(index, anchor_of(event.position)) {
                    cx.notify();
                }
            }),
        )
    }

    /// Attach the middle click new-tab action to one sidebar row.
    fn attach_sidebar_row_middle_press(
        row: Stateful<Div>,
        context: &Context<Self>,
        index: usize,
    ) -> Stateful<Div> {
        row.on_mouse_down(
            MouseButton::Middle,
            context.listener(move |root, _: &MouseDownEvent, window, cx| {
                root.middle_click_sidebar(index);
                if root.needs_rebuild() {
                    root.rebuild_views(window, cx);
                }
                cx.notify();
            }),
        )
    }

    /// Attach the right click context menu to one sidebar row.
    fn attach_sidebar_row_right_press(
        row: Stateful<Div>,
        context: &Context<Self>,
        index: usize,
    ) -> Stateful<Div> {
        row.on_mouse_down(
            MouseButton::Right,
            context.listener(move |root, event: &MouseDownEvent, window, cx| {
                root.right_click_sidebar(index, anchor_of(event.position));
                if root.needs_rebuild() {
                    root.rebuild_views(window, cx);
                }
                cx.notify();
            }),
        )
    }

    /// Attach drag reorder, file drop hover, and tooltip updates to a row.
    fn attach_sidebar_row_move(
        row: Stateful<Div>,
        context: &Context<Self>,
        index: usize,
    ) -> Stateful<Div> {
        row.on_mouse_move(
            context.listener(move |root, event: &MouseMoveEvent, window, cx| {
                let at = anchor_of(event.position);
                if root.drag.is_some() {
                    let mods = DragMods {
                        shift: event.modifiers.shift,
                        ctrl: event.modifiers.control,
                    };
                    root.drag_sidebar_row(index, at, mods, Instant::now());
                    root.sync_drag_lists(cx);
                    cx.notify();
                    return;
                }
                if root.sidebar_reorder.is_some() {
                    root.sidebar_reorder_row(index, at);
                    cx.notify();
                    return;
                }
                let size = window.viewport_size();
                root.update_sidebar_hover_tooltip(
                    index,
                    at,
                    (size.width.as_f32(), size.height.as_f32()),
                );
                cx.notify();
            }),
        )
    }

    /// Attach the sidebar row hover tint and tooltip state.
    fn attach_sidebar_row_hover(
        row: Stateful<Div>,
        context: &Context<Self>,
        index: usize,
        hover_bg: Rgba,
    ) -> Stateful<Div> {
        row.on_hover(context.listener(move |root, hovered: &bool, window, cx| {
            if std::env::var_os("BOWER_KEY_LOG").is_some() {
                eprintln!("bower hover: row {index} hovered={hovered}");
            }
            let mouse = window.mouse_position();
            let viewport = window.viewport_size();
            if root.update_sidebar_row_hover(
                index,
                *hovered,
                (mouse.x.as_f32(), mouse.y.as_f32()),
                (viewport.width.as_f32(), viewport.height.as_f32()),
            ) {
                cx.notify();
            }
        }))
        .hover(move |style| style.bg(hover_bg))
    }

    /// Build one sidebar section heading with its drop and collapse handlers.
    fn sidebar_heading_element(
        context: &Context<Self>,
        mut heading: Div,
        paint: SidebarPaint,
        spot: (usize, SidebarSection),
    ) -> AnyElement {
        let (anchor, section) = spot;
        heading = if let Some((mark, colour)) = paint.heading_drop
            && mark == anchor
        {
            heading.bg(colour)
        } else {
            let hover_bg = paint.hover_bg;
            heading.hover(move |style| style.bg(hover_bg))
        };
        heading
            .id(("sidebar-heading", anchor))
            .on_click(context.listener(move |root, _: &ClickEvent, window, cx| {
                root.toggle_sidebar_section(section);
                if root.needs_rebuild() {
                    root.rebuild_views(window, cx);
                }
                cx.notify();
            }))
            .on_mouse_move(
                context.listener(move |root, event: &MouseMoveEvent, _window, cx| {
                    let (at, mods) = drag_pointer(event);
                    root.drag_sidebar_heading(anchor, at, mods, Instant::now());
                    cx.notify();
                }),
            )
            .test_support()
            .into_any_element()
    }

    /// Build one hover eject/unmount control of a sidebar device row.
    fn sidebar_eject_element(
        context: &Context<Self>,
        index: usize,
        control: Stateful<Div>,
        hover_bg: Rgba,
    ) -> AnyElement {
        control
            .role(Role::Button)
            .on_mouse_down(
                MouseButton::Left,
                context.listener(|_, _: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                }),
            )
            .on_click(
                context.listener(move |root, event: &ClickEvent, window, cx| {
                    cx.stop_propagation();
                    root.eject_sidebar_device(index, event.modifiers().shift);
                    if root.needs_rebuild() {
                        root.rebuild_views(window, cx);
                    }
                    cx.notify();
                }),
            )
            .hover(move |style| style.bg(hover_bg))
            .test_support()
            .into_any_element()
    }

    /// Build the tab bar with the chip, bar, and add pointer handlers
    /// (R-178, R-183, R-9).
    fn tab_bar_element(&self, cx: &mut Context<Self>) -> AnyElement {
        let context: &Context<Self> = cx;
        let chip_drop = self.tab_chip_drop_mark();
        self.tabbar.element_with_add(
            |index, chip| Self::tab_chip_element(index, chip, chip_drop, context),
            |bar| Self::tab_bar_row_element(bar, context),
            |add| Self::tab_add_element(add, context),
        )
    }

    /// Build one tab chip with its pointer handlers (R-178, R-183).
    fn tab_chip_element(
        index: usize,
        chip: Div,
        chip_drop: Option<(usize, Rgba)>,
        context: &Context<Self>,
    ) -> AnyElement {
        let chip = if let Some((mark, colour)) = chip_drop
            && mark == index
        {
            chip.bg(colour)
        } else {
            chip
        };
        let chip = Self::attach_tab_chip_press(chip.id(("tab-chip", index)), index, context);
        Self::attach_tab_chip_drag(chip, index, context)
    }

    /// Attach the drop, click, and menu presses of one tab chip (R-178).
    fn attach_tab_chip_press(
        chip: Stateful<Div>,
        index: usize,
        context: &Context<Self>,
    ) -> Stateful<Div> {
        chip.on_drop(
            context.listener(move |root, paths: &ExternalPaths, window, cx| {
                root.drop_external_on_tab_bar(paths, window, cx);
            }),
        )
        .on_click(context.listener(move |root, _: &ClickEvent, window, cx| {
            root.click_tab(index);
            if root.needs_rebuild() {
                root.rebuild_views(window, cx);
            }
            cx.notify();
        }))
        .on_mouse_down(
            MouseButton::Middle,
            context.listener(move |root, _: &MouseDownEvent, window, cx| {
                root.middle_click_tab(index);
                if root.needs_rebuild() {
                    root.rebuild_views(window, cx);
                }
                cx.notify();
            }),
        )
        .on_mouse_down(
            MouseButton::Right,
            context.listener(move |root, event: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                root.right_click_tab(index, anchor_of(event.position));
                if root.needs_rebuild() {
                    root.rebuild_views(window, cx);
                }
                cx.notify();
            }),
        )
    }

    /// Attach the drag and hover states of one tab chip (R-187, R-183).
    fn attach_tab_chip_drag(
        chip: Stateful<Div>,
        index: usize,
        context: &Context<Self>,
    ) -> AnyElement {
        chip.on_mouse_move(
            context.listener(move |root, event: &MouseMoveEvent, _window, cx| {
                if root.drag.is_none() {
                    return;
                }
                let (at, mods) = drag_pointer(event);
                root.drag_tab_chip(index, at, mods, Instant::now());
                root.sync_drag_lists(cx);
                cx.notify();
            }),
        )
        .on_hover(context.listener(move |root, hovered: &bool, _window, cx| {
            let next = hovered.then_some(index);
            if root.tabbar.hover != next {
                root.tabbar.hover = next;
                cx.notify();
            }
        }))
        .test_support()
        .into_any_element()
    }

    /// Build the tab bar row with its drop and right-click handlers (R-178).
    fn tab_bar_row_element(bar: Div, context: &Context<Self>) -> AnyElement {
        bar.id("tab-bar")
            .on_drop(context.listener(|root, paths: &ExternalPaths, window, cx| {
                root.drop_external_on_tab_bar(paths, window, cx);
            }))
            .on_mouse_down(
                MouseButton::Right,
                context.listener(move |root, event: &MouseDownEvent, window, cx| {
                    root.right_click_tab_bar(anchor_of(event.position));
                    if root.needs_rebuild() {
                        root.rebuild_views(window, cx);
                    }
                    cx.notify();
                }),
            )
            .into_any_element()
    }

    /// Build the new-tab button with its hover, click, and tooltip state
    /// (R-9).
    fn tab_add_element(add: Stateful<Div>, context: &Context<Self>) -> AnyElement {
        add.on_click(context.listener(move |root, _: &ClickEvent, window, cx| {
            cx.stop_propagation();
            root.run_command(bower_core::CommandId("tab:new"), None);
            if root.needs_rebuild() {
                root.rebuild_views(window, cx);
            }
            cx.notify();
        }))
        .on_hover(context.listener(move |root, hovered: &bool, _window, cx| {
            if root.tabbar.add_hover != *hovered {
                root.tabbar.add_hover = *hovered;
                cx.notify();
            }
        }))
        .on_mouse_down(
            MouseButton::Right,
            context.listener(|_root, _: &MouseDownEvent, _window, cx| {
                cx.stop_propagation();
            }),
        )
        .test_support()
        .into_any_element()
    }
}

impl Root {
    /// Sync the frame prerequisites before the window draws (design section 5,
    /// R-42, D-56, D-57).
    fn prepare_frame(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        super::frecency::install_key_bindings(cx);
        self.poll_path_completion();
        self.record_frecency_visits();
        // The quit command sets one flag, and the window closes (R-42). The
        // session saves before the window closes (R-152, D-149).
        if self.state.quit_requested {
            self.save_session();
            cx.quit();
        }
        // The first frame builds the list one time. A later rebuild runs in
        // the key listener, because an entity build inside `render` starts a
        // second render and the loop never ends (design section 5).
        let mounts_changed = self.poll_mount_refresh();
        self.sync_pane_watchers();
        if self.root_focus.is_none() {
            let handle = cx.focus_handle();
            handle.focus(window, cx);
            self.root_focus = Some(handle);
        }
        if !self.built {
            self.built = true;
            self.rebuild_views(window, cx);
        } else if mounts_changed && self.needs_rebuild() {
            self.rebuild_views(window, cx);
        }
        // The kit paints its own row hover from a near-white accent. One write
        // sets both copies of the token to the soft tint (D-57).
        if !self.hover_token_set {
            self.set_hover_tokens(cx);
        }
        // A window without the compositor focus keeps the quiet cursor, so the
        // app says which window answers (D-56).
        let active = window.is_window_active();
        if active != self.window_active {
            self.window_active = active;
            self.rebuild_views(window, cx);
        }
        // The kit owns the row selection of the list. The root reads it, so a
        // press on a row moves the app cursor and the focus (R-72, D-47).
        self.sync_list_selection(cx);
        self.sync_pane_scroll_offsets(cx);
    }

    /// Store the live scroll offsets of each drawn pane list (R-5).
    fn sync_pane_scroll_offsets(&mut self, cx: &App) {
        self.pane_scroll.clear();
        let mut record = |list: &Entity<ListState<PaneDelegate>>| {
            let (pane_id, offset) = list.read_with(cx, |state, _| {
                let id = state.delegate().source.pane_id;
                let y = state.scroll_handle().offset().y.as_f32();
                (id, (0.0, y))
            });
            self.pane_scroll.insert(pane_id, offset);
        };
        if let Some(list) = &self.list {
            record(list);
        }
        if let Some((_, list)) = &self.second {
            record(list);
        }
    }

    /// Set the list hover and active tokens from the resolved pane surface
    /// (D-57, D-263).
    fn set_hover_tokens(&mut self, cx: &mut Context<Self>) {
        let pane = resolve_section(&self.theme, SectionId::MainPane);
        let hsla: crate::gpui_prelude::Hsla = pane.hover_bg.into();
        let cursor: crate::gpui_prelude::Hsla = pane.active_bg.into();
        let theme = crate::gpui_prelude::component::Theme::global_mut(cx);
        theme.colors.list_hover = hsla;
        theme.tokens.list_hover = hsla.into();
        theme.colors.list_active = cursor;
        theme.tokens.list_active = cursor.into();
        theme.colors.list_active_border = cursor;
        theme.tokens.list_active_border = cursor.into();
        self.hover_token_set = true;
    }

    /// Handle one key event of the root element (design section 9, R-42).
    fn handle_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (key, shift) = key_of_event(event);
        let press = KeyPress {
            key: &key,
            ctrl: event.keystroke.modifiers.control,
            shift,
            alt: event.keystroke.modifiers.alt,
        };
        if std::env::var_os("BOWER_KEY_LOG").is_some() {
            eprintln!(
                "bower key: report={} char={:?} key={} shift={} ctrl={} alt={}",
                event.keystroke.key,
                event.keystroke.key_char,
                press.key,
                press.shift,
                press.ctrl,
                press.alt
            );
        }
        // A press on a row comes before the key, so the key moves from the
        // row that the user pressed (R-72, D-47).
        self.sync_list_selection(cx);
        let handled = self.on_key_press(press);
        // The list holds a copy of the rows, so a command that changed the
        // pane rebuilds it here, where the window handle lives.
        if handled && self.needs_rebuild() {
            self.rebuild_views(window, cx);
        }
        self.sync_pane_watchers();
        // The gpui focus follows the region. A focused list eats `Enter`
        // before the root listener sees it, so the sidebar blurs it and a
        // pane gives it back (R-8, R-72).
        self.sync_keyboard_focus(window, cx);
        // The hint timer adds one step per frame until the delay passes
        // (R-67, D-60, N-11).
        if self.hint_walking() {
            let entity = cx.entity();
            window.on_next_frame(move |window, cx| walk_hint(entity, window, cx));
        }
        cx.notify();
        if handled {
            cx.stop_propagation();
        }
    }
}

impl Root {
    /// Build the window frame around the sidebar and the main column (R-1).
    fn frame_element(&self, sidebar: Div, main: Div, cx: &mut Context<Self>) -> Div {
        let style = resolve_section(&self.theme, SectionId::Window);
        let surface = style.bg;
        let sidebar_bg = resolve_section(&self.theme, SectionId::Sidebar).bg;
        let border = style.border.color;
        let border_width = style.border.width;
        let regions = div()
            .flex()
            .flex_row()
            .flex_1()
            .w_full()
            .bg(surface)
            .child(region(
                RegionSpec {
                    share: self.sidebar_share,
                    background: sidebar_bg,
                    border,
                    border_width,
                    left_edge: false,
                },
                sidebar,
            ))
            .child(self.resize_gutter_element(ResizeTarget::Sidebar, cx))
            .child(main);
        // The status bar is the bottom row of the window (R-135, D-110).
        let content = div()
            .flex()
            .flex_col()
            .size_full()
            .child(regions)
            .child(self.status_bar());
        let mut root = div()
            .relative()
            .size_full()
            .bg(surface)
            .opacity(style.opacity)
            .shadow(style.shadow.boxes.clone())
            .text_color(style.fg);
        if border_override_set(&self.theme, SectionId::Window) {
            root = root
                .border(style.border.width)
                .border_color(style.border.color);
        }
        let mut root = apply_section_font(root, &style);
        if let Some(handle) = &self.root_focus {
            root = root.track_focus(handle);
        }
        let root = root.child(content);
        self.frame_attachments(root, cx)
    }

    /// Attach the notification, overlay, menu, and drag layers to the frame
    /// (R-41, R-82).
    fn frame_attachments(&self, root: Div, cx: &mut Context<Self>) -> Div {
        let root = match self.notification_element(cx) {
            Some(notices) => root.child(notices),
            None => root,
        };
        let root = match self.overlay_element_for(cx) {
            Some(overlay) => root.child(overlay),
            None => root,
        };
        let root = match self.nav_menu_element_for(cx) {
            Some(menu) => root.child(menu),
            None => root,
        };
        match self.drag_ghost_element() {
            Some(ghost) => root.child(ghost),
            None => root,
        }
    }

    /// Build the translucent chip that follows the pointer during one drag.
    fn drag_ghost_element(&self) -> Option<Div> {
        let label = self.drag_ghost_text()?;
        let drag = self.drag.as_ref()?;
        let style = resolve_section(&self.theme, SectionId::OverlayTooltip);
        let role = LayoutMetrics::for_text_size(style.font.size).tooltip();
        let ghost = div()
            .absolute()
            .left(px(drag.pointer.0))
            .top(px(drag.pointer.1))
            .px(role.padding_x)
            .py(role.padding_y)
            .bg(style.bg)
            .border(style.border.width)
            .border_color(style.accent)
            .rounded(style.radius)
            .text_color(style.fg)
            .opacity(style.opacity)
            .shadow(style.shadow.boxes.clone())
            .child(label);
        Some(apply_section_font(ghost, &style))
    }

    /// Schedule the next frame work of the task list and root mode (R-27,
    /// R-102, R-110, N-16).
    fn schedule_frames(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // A task tick changes the rows and the notices, and a rebuild needs
        // the window, so the next frame applies it (R-27, R-110).
        if self.task_walk {
            self.task_walk = false;
            let entity = cx.entity();
            window.on_next_frame(move |window, cx| {
                entity.update(cx, |root, cx| {
                    if root.needs_rebuild() {
                        root.rebuild_views(window, cx);
                    }
                    cx.notify();
                });
            });
        }
        // A probe or a root-mode read waits on a worker, so the frame loop
        // polls its result without a block (N-16).
        if self.background_pending() {
            let entity = cx.entity();
            window.on_next_frame(move |window, cx| walk_root_mode(entity, window, cx));
        }
        // A mount read waits on a worker, so the frame loop polls it too
        // (R-2, N-2).
        if self.mount_pending {
            let entity = cx.entity();
            window.on_next_frame(move |window, cx| walk_mount_refresh(entity, window, cx));
        }
        // A search filter waits on a worker, and a stale snapshot needs a
        // refresh, so the frame loop polls it without a block (N-40).
        if self.search_walking() {
            let entity = cx.entity();
            window.on_next_frame(move |window, cx| walk_search(entity, window, cx));
        }
        // A running task polls its result every 100 ms, and a notice polls
        // until its time ends (R-102, R-126, R-41).
        if self.task_tick_active() && !self.task_poll_active {
            self.start_task_poll(cx);
        }
        self.poll_events_if_needed(window, cx);
        // A path completion waits on a worker, so the frame loop polls it
        // without a block (R-1, N-2).
        if self.path_completion_pending() {
            let entity = cx.entity();
            window.on_next_frame(move |window, cx| {
                entity.update(cx, |root, cx| {
                    root.poll_path_completion();
                    if root.needs_rebuild() {
                        root.rebuild_views(window, cx);
                    }
                    cx.notify();
                });
            });
        }
        // A directory hover waits on the frame loop for the spring-load delay
        // (R-187, D-178).
        if self.drag_walking() && !self.drag_frame_scheduled {
            self.drag_frame_scheduled = true;
            let entity = cx.entity();
            window.on_next_frame(move |window, cx| walk_drag(entity, window, cx));
        }
        // A user favorite waits for the path tooltip delay (R-9).
        self.schedule_sidebar_tooltip_frame(window, cx);
    }

    /// Schedule one frame for the delayed favorite path tooltip (R-9).
    fn schedule_sidebar_tooltip_frame(&self, window: &mut Window, cx: &mut Context<Self>) {
        if self.sidebar_tooltip_walking() {
            let entity = cx.entity();
            window.on_next_frame(move |window, cx| walk_sidebar_tooltip(entity, window, cx));
        }
    }

    /// Start the external event poll loop when one receiver is present.
    fn poll_events_if_needed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if (self.events.is_some() || !self.pane_watchers.is_empty()) && !self.events_poll_active {
            self.start_event_poll(window, cx);
        }
    }

    /// Start the external event poll loop for the window (R-2, N-2, A-10,
    /// D-6).
    fn start_event_poll(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.events_poll_active = true;
        let entity = cx.weak_entity();
        window
            .spawn(cx, async move |cx| {
                loop {
                    cx.background_executor().timer(EXTERNAL_EVENT_POLL).await;
                    let running = cx
                        .update(|window, app| {
                            entity
                                .update(app, |root, cx| root.poll_external_events(window, cx))
                                .unwrap_or(false)
                        })
                        .unwrap_or(false);
                    if !running {
                        break;
                    }
                }
            })
            .detach();
    }

    /// Start the background task poll loop for the window (R-102, R-126,
    /// R-41).
    fn start_task_poll(&mut self, cx: &mut Context<Self>) {
        self.task_poll_active = true;
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(TASK_POLL).await;
                let Ok(active) = this.update(cx, |root, cx| {
                    root.tick_tasks();
                    cx.notify();
                    root.task_tick_active()
                }) else {
                    break;
                };
                if !active {
                    let _ = this.update(cx, |root, _| {
                        root.task_poll_active = false;
                    });
                    break;
                }
            }
        })
        .detach();
    }
}

/// The window position of one pointer event as `(x, y)` (R-181, D-174).
fn anchor_of(position: Point<Pixels>) -> (f32, f32) {
    (position.x.as_f32(), position.y.as_f32())
}

/// Attach the click, hover, and right press of one breadcrumb segment (R-1).
fn attach_breadcrumb_segment_click(
    line: Stateful<Div>,
    pane_id: PaneId,
    index: usize,
    cx: &mut Context<Root>,
) -> Stateful<Div> {
    let line = line.on_click(cx.listener(move |root, event: &ClickEvent, window, cx| {
        cx.stop_propagation();
        if event.click_count() >= 2 {
            root.enter_path_bar(Some(pane_id));
        } else {
            root.click_breadcrumb_segment(pane_id, index);
        }
        refresh_pane_views(root, window, cx);
    }));
    attach_breadcrumb_hover(line, pane_id, index, cx).on_mouse_down(
        MouseButton::Right,
        cx.listener(move |root, event: &MouseDownEvent, _window, cx| {
            cx.stop_propagation();
            root.right_click_breadcrumb_segment(
                pane_id,
                index,
                (event.position.x.as_f32(), event.position.y.as_f32()),
            );
            cx.notify();
        }),
    )
}

/// Attach the segment hover state of one breadcrumb item (R-1).
fn attach_breadcrumb_hover(
    element: Stateful<Div>,
    pane_id: PaneId,
    index: usize,
    cx: &mut Context<Root>,
) -> Stateful<Div> {
    element.on_hover(cx.listener(move |root, hovered: &bool, _window, cx| {
        root.hover_breadcrumb_segment(pane_id, index, *hovered);
        cx.notify();
    }))
}

/// The clamped top-left origin of one floating tooltip (R-1, R-9).
fn tooltip_origin(
    style: &ResolvedSection,
    text: &str,
    pointer: (f32, f32),
    window_size: (f32, f32),
) -> (f32, f32) {
    let role = LayoutMetrics::for_text_size(style.font.size).tooltip();
    let padding_x = role.padding_x.as_f32();
    let padding_y = role.padding_y.as_f32();
    let width = text.chars().count() as f32 * style.font.size + padding_x + padding_x;
    let height = style.font.size + padding_y + padding_y;
    let offset = role.gap.as_f32();
    let at = (pointer.0 + offset, pointer.1 + offset);
    crate::menu::clamp_menu_origin(at, (width, height), window_size)
}

/// The boxes and flex direction of one split pane layout (R-11).
fn split_layout(horizontal: bool, ratio: f32) -> (Div, Div, Div) {
    let near = relative(ratio);
    let near_box = if horizontal {
        div().flex().flex_col().w(near).h_full()
    } else {
        div().flex().flex_col().h(near).w_full()
    };
    let far_box = if horizontal {
        div().flex().flex_col().flex_1().h_full()
    } else {
        div().flex().flex_col().flex_1().w_full()
    };
    let split = div().flex().flex_1();
    let split = if horizontal {
        split.flex_row()
    } else {
        split.flex_col()
    };
    (near_box, far_box, split)
}

/// The two pane widths of one split column (R-2, R-11).
fn split_widths(horizontal: bool, ratio: f32, width: f32) -> (f32, f32) {
    if !horizontal {
        return (width, width);
    }
    let near = (width * ratio).max(0.0);
    let far = (width - near - RESIZE_GUTTER_WIDTH).max(0.0);
    (near, far)
}

/// Attach the empty-area right click to one pane box (R-176).
fn attach_pane_box_right_click(
    body: Stateful<Div>,
    pane_id: PaneId,
    list: &Entity<ListState<PaneDelegate>>,
    context: &Context<Root>,
) -> Stateful<Div> {
    let right_list = list.clone();
    body.on_mouse_down(
        MouseButton::Right,
        context.listener(move |root, event: &MouseDownEvent, window, cx| {
            cx.stop_propagation();
            root.right_click_pane_empty(pane_id, anchor_of(event.position));
            right_list.update(cx, |state, cx| {
                state.set_right_clicked_index(None, window, cx);
            });
            if root.needs_rebuild() {
                root.rebuild_views(window, cx);
            }
            cx.notify();
        }),
    )
}

/// Attach the drag move to one pane box (R-187, R-191).
fn attach_pane_box_move(
    body: Stateful<Div>,
    pane_id: PaneId,
    context: &Context<Root>,
) -> Stateful<Div> {
    body.on_mouse_move(
        context.listener(move |root, event: &MouseMoveEvent, _window, cx| {
            if root.drag.is_none() {
                return;
            }
            let (at, mods) = drag_pointer(event);
            root.drag_pane_body(pane_id, at, mods, Instant::now());
            root.sync_drag_lists(cx);
            cx.notify();
        }),
    )
}

/// Attach the wheel scroll to one pane box (R-177, D-169).
#[allow(deprecated)]
fn attach_pane_box_scroll(
    body: Stateful<Div>,
    pane_id: PaneId,
    list: &Entity<ListState<PaneDelegate>>,
    context: &Context<Root>,
) -> Stateful<Div> {
    let scroll_list = list.clone();
    body.on_scroll_wheel(
        context.listener(move |root, event: &ScrollEvent, window, cx| {
            cx.stop_propagation();
            let changed = root.scroll_pane(pane_id, event.delta);
            if changed && root.needs_rebuild() {
                root.rebuild_views(window, cx);
            }
            let cursor = root
                .state
                .active_tab()
                .and_then(|tab| tab.panes.get(&pane_id))
                .map(|pane| pane.cursor);
            if let Some(cursor) = cursor {
                scroll_list.update(cx, |state, cx| {
                    state.scroll_to_item(
                        IndexPath::new(cursor),
                        ScrollStrategy::Nearest,
                        window,
                        cx,
                    );
                });
            }
            cx.notify();
        }),
    )
}

/// The pane id of one pane list entity (R-2 to R-4).
fn pane_id_from_list(list: &WeakEntity<ListState<PaneDelegate>>, cx: &App) -> Option<PaneId> {
    list.read_with(cx, |state, _| state.delegate().source.pane_id)
        .ok()
}

/// Run one pane callback with the live root and pane id (R-3, R-4).
fn with_pane_root(
    root: WeakEntity<Root>,
    list: WeakEntity<ListState<PaneDelegate>>,
    cx: &mut App,
    apply: impl FnOnce(&mut Root, PaneId, &mut Context<Root>),
) {
    let Some(root) = root.upgrade() else {
        return;
    };
    let Some(pane_id) = pane_id_from_list(&list, cx) else {
        return;
    };
    root.update(cx, |root, cx| apply(root, pane_id, cx));
}

/// Rebuild the views after one pane pointer action and repaint (R-3, R-4).
fn refresh_pane_views(root: &mut Root, window: &mut Window, cx: &mut Context<Root>) {
    if root.needs_rebuild() {
        root.rebuild_views(window, cx);
    }
    cx.notify();
}

/// The `Details` header sort key of one header target (R-3).
fn details_sort_key(target: DetailsHeader) -> Option<SortKey> {
    match target {
        DetailsHeader::Name => Some(SortKey::Name),
        DetailsHeader::Column(DetailsColumn::Size) => Some(SortKey::Size),
        DetailsHeader::Column(DetailsColumn::Modified) => Some(SortKey::Mtime),
        DetailsHeader::Column(DetailsColumn::Permissions) => Some(SortKey::Permissions),
        DetailsHeader::Column(DetailsColumn::Owner) => Some(SortKey::Owner),
        DetailsHeader::Column(DetailsColumn::Group) => Some(SortKey::Group),
        DetailsHeader::Column(DetailsColumn::Type) => Some(SortKey::Type),
    }
}

/// The pointer callbacks of one pane list (R-3, R-4, C-2).
fn pane_callbacks(
    root: WeakEntity<Root>,
    list: WeakEntity<ListState<PaneDelegate>>,
) -> PaneCallbacks {
    PaneCallbacks {
        details_sort: Some(details_sort_handler(root.clone(), list.clone())),
        details_columns: Some(details_columns_handler(root, list)),
    }
}

/// The `Details` header sort handler of one pane list (R-3).
fn details_sort_handler(
    root: WeakEntity<Root>,
    list: WeakEntity<ListState<PaneDelegate>>,
) -> DetailsSortHandler {
    Rc::new(move |header, window, cx| {
        let Some(key) = details_sort_key(header) else {
            return;
        };
        with_pane_root(root.clone(), list.clone(), cx, |root, pane_id, cx| {
            root.toggle_sort_key(pane_id, key);
            refresh_pane_views(root, window, cx);
        });
    })
}

/// The `Details` header column-menu handler of one pane list (R-3).
fn details_columns_handler(
    root: WeakEntity<Root>,
    list: WeakEntity<ListState<PaneDelegate>>,
) -> DetailsColumnsHandler {
    Rc::new(move |_header, at, window, cx| {
        with_pane_root(root.clone(), list.clone(), cx, |root, pane_id, cx| {
            let _ = root.open_view_settings(pane_id, at);
            refresh_pane_views(root, window, cx);
        });
    })
}

/// The pointer anchor and drag modifiers of one mouse move event.
fn drag_pointer(event: &MouseMoveEvent) -> ((f32, f32), DragMods) {
    (
        anchor_of(event.position),
        DragMods {
            shift: event.modifiers.shift,
            ctrl: event.modifiers.control,
        },
    )
}

/// One region of the window (R-1).
///
/// `left_edge` marks the region with a left border. The sidebar draws none, so
/// the window edge stays clean.
fn region(spec: RegionSpec, body: Div) -> Div {
    let RegionSpec {
        share,
        background,
        border,
        border_width,
        left_edge,
    } = spec;
    let mut region = div()
        .flex()
        .flex_col()
        .h_full()
        .w(relative(share))
        .bg(background);
    if left_edge {
        region = region.border_l(border_width).border_color(border);
    }
    region.child(body)
}

impl Render for Root {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.prepare_frame(window, cx);
        let sidebar = self.sidebar_element(cx);
        let main = self.main_column(window, cx);
        // gpui binds a key listener to an element, so the root element holds
        // the handler. A prefix waits and a command run redraws the frame.
        let keys = cx.listener(|root, event: &KeyDownEvent, window, cx| {
            root.handle_key_down(event, window, cx);
        });
        let root = self.frame_element(sidebar, main, cx);
        self.schedule_frames(window, cx);
        let window_size = {
            let size = window.viewport_size();
            (size.width.as_f32(), size.height.as_f32())
        };
        let pointer = window.mouse_position();
        let pointer = (pointer.x.as_f32(), pointer.y.as_f32());
        let root = self.attach_path_bar_completion(root, cx);
        let root = Self::attach_root_pointer_events(root.on_key_down(keys), cx);
        self.attach_frame_tooltips(root, window_size, pointer)
    }
}

impl Root {
    /// Attach the path-bar key completion to the root element (R-1).
    fn attach_path_bar_completion(&self, root: Div, cx: &mut Context<Self>) -> Div {
        if !self.path_bar.active {
            return root;
        }
        root.key_context(PATH_BAR_KEY_CONTEXT)
            .on_action(cx.listener(|root, _: &PathBarComplete, window, cx| {
                root.start_path_completion();
                if root.needs_rebuild() {
                    root.rebuild_views(window, cx);
                }
                cx.notify();
            }))
    }

    /// Attach the root pointer move and release handlers (R-5, R-186).
    fn attach_root_pointer_events(root: Div, cx: &mut Context<Self>) -> Div {
        let root = root.on_mouse_move(cx.listener(|root, event: &MouseMoveEvent, _window, cx| {
            let at = anchor_of(event.position);
            if root.resize.is_some() {
                root.resize_move(at);
                cx.notify();
            }
            if root.sidebar_reorder.is_some() {
                root.sidebar_reorder_move(at);
                cx.notify();
            }
            if root.drag.is_none() {
                return;
            }
            let mods = DragMods {
                shift: event.modifiers.shift,
                ctrl: event.modifiers.control,
            };
            root.drag_move(at, mods, Instant::now());
            root.sync_drag_lists(cx);
            cx.notify();
        }));
        Self::attach_root_release(root, cx)
    }

    /// Attach the root pointer release handler (R-5, R-186).
    fn attach_root_release(root: Div, cx: &mut Context<Self>) -> Div {
        root.on_mouse_up(
            MouseButton::Left,
            cx.listener(|root, event: &MouseUpEvent, window, cx| {
                if root.resize_release() {
                    cx.notify();
                }
                if root.sidebar_reorder.is_some() {
                    root.sidebar_reorder_release();
                    if root.needs_rebuild() {
                        root.rebuild_views(window, cx);
                    }
                    cx.notify();
                }
                if root.drag.is_none() {
                    return;
                }
                let at = anchor_of(event.position);
                let mods = DragMods {
                    shift: event.modifiers.shift,
                    ctrl: event.modifiers.control,
                };
                root.drag_release(at, mods);
                root.sync_drag_lists(cx);
                if root.needs_rebuild() {
                    root.rebuild_views(window, cx);
                }
                cx.notify();
            }),
        )
    }

    /// Attach the pane and sidebar floating tooltips (R-1, R-9).
    fn attach_frame_tooltips(
        &self,
        root: Div,
        window_size: (f32, f32),
        pointer: (f32, f32),
    ) -> Div {
        let root = match self.pane_tooltip_element(window_size, pointer) {
            Some(tooltip) => root.child(tooltip),
            None => root,
        };
        let root = match self.pane_item_tooltip_element(window_size) {
            Some(tooltip) => root.child(tooltip),
            None => root,
        };
        match self.sidebar.tooltip_element(window_size) {
            Some(tooltip) => root.child(tooltip),
            None => root,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::colour::hex;
    use crate::gpui_prelude::{FontWeight, Styled};
    use bower_fs::Storage;

    fn theme_with(text: &str) -> Theme {
        Theme::from_text(Path::new("/tmp/theme-render.toml"), text).expect("the theme text parses")
    }

    fn no_shadow(style: &crate::gpui_prelude::StyleRefinement) -> bool {
        style.box_shadow.as_ref().is_none_or(Vec::is_empty)
    }

    fn shadow_count(style: &crate::gpui_prelude::StyleRefinement) -> usize {
        style.box_shadow.as_ref().map_or(0, Vec::len)
    }

    #[test]
    fn the_default_pane_header_empty_column_and_prompt_keep_the_look() {
        let theme = Theme::default();
        let header_style = resolve_section(&theme, SectionId::MainHeader);
        let pane_style = resolve_section(&theme, SectionId::MainPane);
        let status_style = resolve_section(&theme, SectionId::MainStatus);
        let mut header = pane_header_element(&theme, "archive:/tmp/a.zip:/inner".to_string());
        let style = header.style();
        assert_eq!(style.background, Some(header_style.bg.into()));
        assert_eq!(style.text.color, Some(header_style.fg.into()));
        assert_eq!(style.text.font_size, Some(px(13.0).into()));
        assert_eq!(style.padding.left, Some(px(8.0).into()));
        assert_eq!(style.padding.top, Some(px(2.0).into()));
        assert_eq!(style.border_widths.left, None);
        assert!(no_shadow(style));

        let mut empty = pane_empty_element(&theme, "/tmp/one".to_string());
        let style = empty.style();
        assert_eq!(style.background, Some(pane_style.bg.into()));
        assert_eq!(style.text.color, Some(pane_style.fg.into()));
        assert_eq!(style.text.font_size, Some(px(13.0).into()));
        assert_eq!(style.padding.left, Some(px(8.0).into()));
        assert_eq!(style.padding.top, Some(px(4.0).into()));
        assert!(no_shadow(style));

        let mut prompt = prompt_element(&theme, "go".to_string());
        let style = prompt.style();
        assert_eq!(style.size.height, Some(px(20.0).into()));
        assert_eq!(style.padding.left, Some(px(8.0).into()));
        assert_eq!(style.text.color, Some(status_style.accent.into()));
        assert_eq!(style.text.font_size, Some(px(13.0).into()));
        assert!(no_shadow(style));
        assert_eq!(status_bar_height(&theme), crate::shell::STATUS_HEIGHT);
    }

    #[test]
    fn a_section_override_reaches_the_header_empty_column_and_prompt() {
        let theme = theme_with(
            "[main.header]\n\
             bg = \"#101112\"\n\
             fg = \"#202122\"\n\
             border_color = \"#303132\"\n\
             border_width = 2.0\n\
             font_family = \"Iosevka\"\n\
             font_size = 14.0\n\
             font_weight = 500.0\n\
             \n[main.pane]\n\
             bg = \"#404142\"\n\
             fg = \"#505152\"\n\
             font_size = 15.0\n\
             \n[main.status]\n\
             bg = \"#606162\"\n\
             accent = \"#707172\"\n\
             font_size = 16.0\n",
        );
        let mut header = pane_header_element(&theme, "header".to_string());
        let style = header.style();
        assert_eq!(style.background, Some(hex("#101112").into()));
        assert_eq!(style.text.color, Some(hex("#202122").into()));
        assert_eq!(style.text.font_family.as_deref(), Some("Iosevka"));
        assert_eq!(style.text.font_weight, Some(FontWeight(500.0)));
        assert_eq!(style.text.font_size, Some(px(14.0).into()));
        assert_eq!(style.padding.left, Some(px(8.0).into()));
        assert_eq!(style.padding.top, Some(px(2.0).into()));
        assert_eq!(style.border_widths.left, Some(px(2.0).into()));
        assert_eq!(style.border_color, Some(hex("#303132").into()));

        let mut empty = pane_empty_element(&theme, "/tmp/one".to_string());
        let style = empty.style();
        assert_eq!(style.background, Some(hex("#404142").into()));
        assert_eq!(style.text.color, Some(hex("#505152").into()));
        assert_eq!(style.padding.left, Some(px(8.0).into()));
        assert_eq!(style.padding.top, Some(px(4.0).into()));
        assert_eq!(style.text.font_size, Some(px(15.0).into()));

        let mut prompt = prompt_element(&theme, "go".to_string());
        let style = prompt.style();
        assert_eq!(style.background, Some(hex("#606162").into()));
        assert_eq!(style.text.color, Some(hex("#707172").into()));
        assert_eq!(style.size.height, Some(px(20.0).into()));
        assert_eq!(style.padding.left, Some(px(8.0).into()));
        assert_eq!(style.text.font_size, Some(px(16.0).into()));
        assert_eq!(status_bar_height(&theme), crate::shell::STATUS_HEIGHT);
    }

    #[test]
    fn the_metrics_shadow_reaches_every_section_and_an_explicit_shadow_draws() {
        let global =
            theme_with("[metrics.shadow]\ncolor = \"#11223380\"\noffset_y = 2.0\nblur = 4.0\n");
        let mut header = pane_header_element(&global, "header".to_string());
        assert_eq!(shadow_count(header.style()), 1);
        let mut empty = pane_empty_element(&global, "/tmp/one".to_string());
        assert_eq!(shadow_count(empty.style()), 1);
        let mut prompt = prompt_element(&global, "go".to_string());
        assert_eq!(shadow_count(prompt.style()), 1);

        let explicit = theme_with(
            "[main.pane]\n\
             shadow = { color = \"#11223380\", offset_y = 2.0, blur = 4.0 }\n\
             \n[main.header]\n\
             shadow = { color = \"#11223380\", offset_y = 2.0, blur = 4.0 }\n",
        );
        let mut empty = pane_empty_element(&explicit, "/tmp/one".to_string());
        assert_eq!(shadow_count(empty.style()), 1);
        let mut header = pane_header_element(&explicit, "header".to_string());
        assert_eq!(shadow_count(header.style()), 1);
        let mut prompt = prompt_element(&explicit, "go".to_string());
        assert!(no_shadow(prompt.style()));
    }

    #[test]
    fn the_drag_ghost_uses_the_resolved_tooltip_style_and_opacity() {
        let dir = tempfile::tempdir().expect("a temp directory");
        let storage = bower_fs::Local::new();
        let at = Location::new_local(dir.path());
        storage.write(&at.join("a.txt"), b"a").expect("the file");
        let mut root = crate::root::test_root_over(&storage, &at);
        root.theme = theme_with("[overlay.tooltip]\nopacity = 0.55\nbg = \"#010203\"\n");
        let mods = DragMods {
            shift: false,
            ctrl: false,
        };
        assert!(root.begin_pane_drag(PaneId(1), 0, (10.0, 10.0), mods));
        assert!(root.drag_move((20.0, 20.0), mods, Instant::now()));
        let mut ghost = root.drag_ghost_element().expect("the drag ghost");
        let style = ghost.style();
        let tooltip = resolve_section(&root.theme, SectionId::OverlayTooltip);
        assert_eq!(style.opacity, Some(0.55));
        assert_eq!(style.background, Some(hex("#010203").into()));
        assert_eq!(style.border_color, Some(tooltip.accent.into()));
    }
}
