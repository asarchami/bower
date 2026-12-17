//! The `Render` impl, main column, pane box, status, and notification area.

use std::time::{Duration, Instant};

use bower_core::Axis;
use bower_shared::{Location, PaneId};

use crate::colour::token;
use crate::drag_ui::DragMods;
use crate::gpui_prelude::component::IndexPath;
use crate::gpui_prelude::component::list::ListState;
use crate::gpui_prelude::{
    AnyElement, ClickEvent, Context, Div, Entity, InteractiveElement, IntoElement, KeyDownEvent,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, Point,
    Render, Rgba, ScrollEvent, ScrollStrategy, StatefulInteractiveElement, Styled, Window, div, px,
    relative,
};
use crate::notification::{self, NotificationArea};
use crate::pane::{PaneDelegate, PaneView};
use crate::shell::STATUS_HEIGHT;
use crate::status::StatusView;

use super::Root;
use super::drag::walk_drag;
use super::keys::{KeyPress, key_of_event, walk_hint};
use super::model::{focus_pane, pane_header_text, split_plan};
use super::root_mode::walk_root_mode;
use super::search::walk_search;

/// The width share of the sidebar (R-1).
const SIDEBAR_SHARE: f32 = 0.18;

/// The time between two task poll ticks (R-102, R-126).
const TASK_POLL: Duration = Duration::from_millis(100);

/// The colours and width of one window region (R-1).
struct RegionSpec {
    share: f32,
    background: Rgba,
    border: Rgba,
    border_width: Pixels,
    left_edge: bool,
}

impl Root {
    /// Add the archive or root header row to one pane box (R-125, R-103).
    fn add_pane_header(&self, boxed: Div, pane: Option<&(Location, bool)>) -> Div {
        let (at, root) = match pane {
            Some((at, root)) => (Some(at), *root),
            None => (None, false),
        };
        match pane_header_text(at, root) {
            Some(text) => boxed.child(
                div()
                    .flex()
                    .flex_row()
                    .px(px(8.0))
                    .py(px(2.0))
                    .text_size(px(12.0))
                    .text_color(token(&self.theme, "row", "meta"))
                    .child(text),
            ),
            None => boxed,
        }
    }

    /// Add one pane list below its header row (R-125, R-11, R-176, R-177).
    #[allow(deprecated)]
    fn pane_box(
        &self,
        boxed: Div,
        pane: Option<(PaneId, Location, bool)>,
        list: &Entity<ListState<PaneDelegate>>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let header = pane.as_ref().map(|(_, at, root)| (at.clone(), *root));
        let pane_id = pane.as_ref().map(|(id, _, _)| *id);
        let mut boxed = boxed;
        if let Some(id) = pane_id
            && let Some(colour) = self.pane_body_colour(id)
        {
            boxed = boxed
                .border(px(self.theme.border.width))
                .border_color(colour);
        }
        let body = self
            .add_pane_header(boxed, header.as_ref())
            .child(PaneView::element(list));
        let Some(pane_id) = pane_id else {
            return body.into_any_element();
        };
        let context: &Context<Self> = cx;
        let right_list = list.clone();
        let scroll_list = list.clone();
        body.id(("pane-box", pane_id.0))
            .on_mouse_down(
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
            .on_mouse_move(
                context.listener(move |root, event: &MouseMoveEvent, _window, cx| {
                    if root.drag.is_none() {
                        return;
                    }
                    let at = anchor_of(event.position);
                    let mods = DragMods {
                        shift: event.modifiers.shift,
                        ctrl: event.modifiers.control,
                    };
                    root.drag_pane_body(pane_id, at, mods, Instant::now());
                    root.sync_drag_lists(cx);
                    cx.notify();
                }),
            )
            .on_scroll_wheel(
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
            .into_any_element()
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
    fn main_column(&self, text_colour: Rgba, cx: &mut Context<Self>) -> Div {
        let body = match (&self.list, &self.second) {
            // Two panes draw side by side or stacked, at the split ratio (R-11).
            (Some(list), Some((id, second))) => self.split_column(list, *id, second, cx),
            (Some(list), None) => self.single_column(list, cx),
            (None, _) => self.empty_column(text_colour),
        };
        let mut column = div()
            .flex()
            .flex_col()
            .flex_1()
            .child(self.tab_bar_element(cx))
            .child(body);
        if let Some(prompt) = self.prompt_row() {
            column = column.child(prompt);
        }
        column
    }

    /// Build the body of a split tab from its two pane lists (R-11, R-93).
    fn split_column(
        &self,
        list: &Entity<ListState<PaneDelegate>>,
        id: PaneId,
        second: &Entity<ListState<PaneDelegate>>,
        cx: &mut Context<Self>,
    ) -> Div {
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
        let near = relative(ratio);
        let far = relative(1.0 - ratio);
        let near_pane = self.pane_state_of_leaf(0);
        let far_pane = self.pane_state_of_leaf(1);
        let horizontal = axis == Axis::Horizontal;
        let near_box = if horizontal {
            div().flex().flex_col().w(near).h_full()
        } else {
            div().flex().flex_col().h(near).w_full()
        };
        let far_box = if horizontal {
            div().flex().flex_col().w(far).h_full()
        } else {
            div().flex().flex_col().h(far).w_full()
        };
        let split = div().flex().flex_1();
        let split = if horizontal {
            split.flex_row()
        } else {
            split.flex_col()
        };
        split
            .child(self.pane_box(near_box, near_pane, near_list, cx))
            .child(self.pane_box(far_box, far_pane, far_list, cx))
    }

    /// Build the body of a tab with one pane (R-11).
    fn single_column(&self, list: &Entity<ListState<PaneDelegate>>, cx: &mut Context<Self>) -> Div {
        let pane = focus_pane(&self.state).map(|pane| (pane.id, pane.at.clone(), pane.root));
        div().flex().flex_col().flex_1().child(self.pane_box(
            div().flex().flex_col().flex_1(),
            pane,
            list,
            cx,
        ))
    }

    /// Build the body of a tab before the first list builds (design section 5).
    fn empty_column(&self, text_colour: Rgba) -> Div {
        let at = focus_pane(&self.state)
            .map(|pane| pane.at.to_string())
            .unwrap_or_default();
        div()
            .flex()
            .flex_col()
            .flex_1()
            .px(px(8.0))
            .py(px(4.0))
            .text_size(px(12.0))
            .text_color(text_colour)
            .child(at)
    }

    /// The prompt row of the bottom bar, when one prompt waits (R-70).
    fn prompt_row(&self) -> Option<Div> {
        let prompt = self.prompt_text()?;
        let accent = self.colour("palette", "accent");
        Some(
            div()
                .h(px(20.0))
                .px(px(8.0))
                .text_size(px(12.0))
                .text_color(accent)
                .child(prompt),
        )
    }
}

impl Root {
    /// The status bar of the cursor entry (R-135, N-24).
    ///
    /// The bar reads `AppState::status` on each draw, so a cursor move and a
    /// mark change reach the same frame.
    fn status_bar(&self) -> Div {
        StatusView::new(self.state.status()).element(&self.theme, STATUS_HEIGHT)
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
        Some(
            div()
                .absolute()
                .right(px(8.0))
                .bottom(px(STATUS_HEIGHT + 8.0))
                .child(self.panel().child(area.element_with(cx))),
        )
    }

    /// Build the sidebar with the row press and hover handlers (R-8, R-72,
    /// R-173, R-174, D-47, D-57).
    fn sidebar_element(&self, cx: &mut Context<Self>) -> Div {
        let context: &Context<Self> = cx;
        let drop_mark = self.sidebar_drop_mark();
        let heading_drop = self.sidebar_heading_drop_mark();
        self.sidebar.element_with(
            |index, row| {
                let row = if let Some((mark, colour)) = drop_mark
                    && mark == index
                {
                    row.bg(colour)
                } else {
                    row
                };
                row.id(("sidebar-row", index))
                    .on_click(context.listener(move |root, _: &ClickEvent, window, cx| {
                        root.click_sidebar(index);
                        if root.needs_rebuild() {
                            root.rebuild_views(window, cx);
                        }
                        cx.notify();
                    }))
                    .on_mouse_down(
                        MouseButton::Right,
                        context.listener(move |root, event: &MouseDownEvent, window, cx| {
                            root.right_click_sidebar(index, anchor_of(event.position));
                            if root.needs_rebuild() {
                                root.rebuild_views(window, cx);
                            }
                            cx.notify();
                        }),
                    )
                    .on_mouse_move(context.listener(
                        move |root, event: &MouseMoveEvent, _window, cx| {
                            if root.drag.is_none() {
                                return;
                            }
                            let at = anchor_of(event.position);
                            let mods = DragMods {
                                shift: event.modifiers.shift,
                                ctrl: event.modifiers.control,
                            };
                            root.drag_sidebar_row(index, at, mods, Instant::now());
                            root.sync_drag_lists(cx);
                            cx.notify();
                        },
                    ))
                    // A row under the pointer takes the light hover tint (D-57).
                    .on_hover(context.listener(move |root, hovered: &bool, _window, cx| {
                        if std::env::var_os("BOWER_KEY_LOG").is_some() {
                            eprintln!("bower hover: row {index} hovered={hovered}");
                        }
                        let next = hovered.then_some(index);
                        if root.sidebar.hover != next {
                            root.sidebar.hover = next;
                            cx.notify();
                        }
                    }))
                    .into_any_element()
            },
            |anchor, heading| {
                let heading = if let Some((mark, colour)) = heading_drop
                    && mark == anchor
                {
                    heading.bg(colour)
                } else {
                    heading
                };
                heading
                    .id(("sidebar-heading", anchor))
                    .on_mouse_move(context.listener(
                        move |root, event: &MouseMoveEvent, _window, cx| {
                            if root.drag.is_none() {
                                return;
                            }
                            let at = anchor_of(event.position);
                            let mods = DragMods {
                                shift: event.modifiers.shift,
                                ctrl: event.modifiers.control,
                            };
                            root.drag_sidebar_heading(anchor, at, mods, Instant::now());
                            cx.notify();
                        },
                    ))
                    .into_any_element()
            },
        )
    }

    /// Build the tab bar with the chip and bar pointer handlers (R-178,
    /// R-183).
    fn tab_bar_element(&self, cx: &mut Context<Self>) -> AnyElement {
        let context: &Context<Self> = cx;
        let chip_drop = self.tab_chip_drop_mark();
        self.tabbar.element_with(
            |index, chip| {
                let chip = if let Some((mark, colour)) = chip_drop
                    && mark == index
                {
                    chip.bg(colour)
                } else {
                    chip
                };
                chip.id(("tab-chip", index))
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
                    .on_mouse_move(context.listener(
                        move |root, event: &MouseMoveEvent, _window, cx| {
                            if root.drag.is_none() {
                                return;
                            }
                            let at = anchor_of(event.position);
                            let mods = DragMods {
                                shift: event.modifiers.shift,
                                ctrl: event.modifiers.control,
                            };
                            root.drag_tab_chip(index, at, mods, Instant::now());
                            root.sync_drag_lists(cx);
                            cx.notify();
                        },
                    ))
                    .on_hover(context.listener(move |root, hovered: &bool, _window, cx| {
                        let next = hovered.then_some(index);
                        if root.tabbar.hover != next {
                            root.tabbar.hover = next;
                            cx.notify();
                        }
                    }))
                    .into_any_element()
            },
            |bar| {
                bar.id("tab-bar")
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
            },
        )
    }
}

impl Root {
    /// Sync the frame prerequisites before the window draws (design section 5,
    /// R-42, D-56, D-57).
    fn prepare_frame(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // The quit command sets one flag, and the window closes (R-42). The
        // session saves before the window closes (R-152, D-149).
        if self.state.quit_requested {
            self.save_session();
            cx.quit();
        }
        // The first frame builds the list one time. A later rebuild runs in
        // the key listener, because an entity build inside `render` starts a
        // second render and the loop never ends (design section 5).
        if self.root_focus.is_none() {
            let handle = cx.focus_handle();
            handle.focus(window, cx);
            self.root_focus = Some(handle);
        }
        if !self.built {
            self.built = true;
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
    }

    /// Set the list hover and active tokens from the theme (D-57).
    fn set_hover_tokens(&mut self, cx: &mut Context<Self>) {
        let colour = token(&self.theme, "row", "hover_bg");
        let hsla: crate::gpui_prelude::Hsla = colour.into();
        let cursor = token(&self.theme, "row", "cursor_bg");
        let cursor: crate::gpui_prelude::Hsla = cursor.into();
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
        let surface = self.colour("region", "pane_bg");
        let sidebar_bg = self.colour("region", "sidebar_bg");
        let border = self.colour("region", "border");
        let border_width = px(self.theme.border.width);
        let regions = div()
            .flex()
            .flex_row()
            .flex_1()
            .w_full()
            .bg(surface)
            .child(region(
                RegionSpec {
                    share: SIDEBAR_SHARE,
                    background: sidebar_bg,
                    border,
                    border_width,
                    left_edge: false,
                },
                sidebar,
            ))
            .child(main);
        // The status bar is the bottom row of the window (R-135, D-110).
        let content = div()
            .flex()
            .flex_col()
            .size_full()
            .child(regions)
            .child(self.status_bar());
        let mut root = div().relative().size_full();
        if let Some(handle) = &self.root_focus {
            root = root.track_focus(handle);
        }
        root = root.child(content);
        // The notification area sits above the status bar and covers no row
        // (R-41).
        if let Some(notices) = self.notification_element(cx) {
            root = root.child(notices);
        }
        // The overlay sits above the regions and holds no layout space (R-82).
        if let Some(overlay) = self.overlay_element_for(cx) {
            root = root.child(overlay);
        }
        root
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
        // A directory hover waits on the frame loop for the spring-load delay
        // (R-187, D-178).
        if self.drag_walking() && !self.drag_frame_scheduled {
            self.drag_frame_scheduled = true;
            let entity = cx.entity();
            window.on_next_frame(move |window, cx| walk_drag(entity, window, cx));
        }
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
        let main = self.main_column(self.colour("row", "name"), cx);
        // gpui binds a key listener to an element, so the root element holds
        // the handler. A prefix waits and a command run redraws the frame.
        let keys = cx.listener(|root, event: &KeyDownEvent, window, cx| {
            root.handle_key_down(event, window, cx);
        });
        let root = self.frame_element(sidebar, main, cx);
        self.schedule_frames(window, cx);
        root.on_key_down(keys)
            .on_mouse_move(cx.listener(|root, event: &MouseMoveEvent, _window, cx| {
                if root.drag.is_none() {
                    return;
                }
                let at = anchor_of(event.position);
                let mods = DragMods {
                    shift: event.modifiers.shift,
                    ctrl: event.modifiers.control,
                };
                root.drag_move(at, mods, Instant::now());
                root.sync_drag_lists(cx);
                cx.notify();
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|root, event: &MouseUpEvent, _window, cx| {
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
                    cx.notify();
                }),
            )
    }
}
