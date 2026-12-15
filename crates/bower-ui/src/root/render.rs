//! The `Render` impl, main column, pane box, status, and notification area.

use std::time::Duration;

use bower_core::Axis;
use bower_shared::Location;

use crate::colour::token;
use crate::gpui_prelude::{
    ClickEvent, Context, Div, InteractiveElement, IntoElement, KeyDownEvent, ParentElement, Render,
    Rgba, StatefulInteractiveElement, Styled, Window, div, px, relative,
};
use crate::notification::{self, NotificationArea};
use crate::pane::PaneView;
use crate::shell::STATUS_HEIGHT;
use crate::status::StatusView;

use super::Root;
use super::keys::{key_name, walk_hint};
use super::model::{focus_pane, pane_header_text, split_plan};
use super::root_mode::walk_root_mode;

/// The width share of the sidebar (R-1).
const SIDEBAR_SHARE: f32 = 0.18;

/// The time between two task poll ticks (R-102, R-126).
const TASK_POLL: Duration = Duration::from_millis(100);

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

    /// The middle column: the tab bar over the pane list.
    fn main_column(&self, text_colour: Rgba) -> Div {
        let body = match (&self.list, &self.second) {
            // Two panes draw side by side or stacked, at the split ratio (R-11).
            (Some(list), Some((id, second))) => {
                let (axis, ratio) = split_plan(&self.state).unwrap_or((Axis::Horizontal, 0.5));
                // The tree names the order, so a swap moves the panes (R-93).
                let first = self
                    .state
                    .active_tab()
                    .and_then(|tab| tab.root.leaves().first().copied());
                let (near_list, far_list) = if first == Some(*id) {
                    (second, list)
                } else {
                    (list, second)
                };
                let near = relative(ratio);
                let far = relative(1.0 - ratio);
                let near_pane = self.pane_state_of_leaf(0);
                let far_pane = self.pane_state_of_leaf(1);
                let mut split = div().flex().flex_1();
                let (first, other) = if axis == Axis::Horizontal {
                    split = split.flex_row();
                    (
                        self.add_pane_header(
                            div().flex().flex_col().w(near).h_full(),
                            near_pane.as_ref(),
                        )
                        .child(PaneView::element(near_list)),
                        self.add_pane_header(
                            div().flex().flex_col().w(far).h_full(),
                            far_pane.as_ref(),
                        )
                        .child(PaneView::element(far_list)),
                    )
                } else {
                    split = split.flex_col();
                    (
                        self.add_pane_header(
                            div().flex().flex_col().h(near).w_full(),
                            near_pane.as_ref(),
                        )
                        .child(PaneView::element(near_list)),
                        self.add_pane_header(
                            div().flex().flex_col().h(far).w_full(),
                            far_pane.as_ref(),
                        )
                        .child(PaneView::element(far_list)),
                    )
                };
                split.child(first).child(other)
            }
            (Some(list), None) => {
                let pane = focus_pane(&self.state).map(|pane| (pane.at.clone(), pane.root));
                self.add_pane_header(div().flex().flex_col().flex_1(), pane.as_ref())
                    .child(PaneView::element(list))
            }
            (None, _) => {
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
        };
        let mut column = div()
            .flex()
            .flex_col()
            .flex_1()
            .child(self.tabbar.element())
            .child(body);
        if let Some(prompt) = self.prompt_text() {
            let accent = self.colour("palette", "accent");
            column = column.child(
                div()
                    .h(px(20.0))
                    .px(px(8.0))
                    .text_size(px(12.0))
                    .text_color(accent)
                    .child(prompt),
            );
        }
        column
    }

    /// The location and root flag of the pane at one leaf of the active tab
    /// (R-125, R-103).
    fn pane_state_of_leaf(&self, index: usize) -> Option<(Location, bool)> {
        let tab = self.state.active_tab()?;
        let leaves = tab.root.leaves();
        let id = leaves.get(index)?;
        tab.panes.get(id).map(|pane| (pane.at.clone(), pane.root))
    }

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
    fn notification_element(&self) -> Option<Div> {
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
                .child(self.panel().child(area.element())),
        )
    }
}

/// One region of the window (R-1).
///
/// `left_edge` marks the region with a left border. The sidebar draws none, so
/// the window edge stays clean.
fn region(share: f32, background: Rgba, border: Rgba, left_edge: bool, body: Div) -> Div {
    let mut region = div()
        .flex()
        .flex_col()
        .h_full()
        .w(relative(share))
        .bg(background);
    if left_edge {
        region = region.border_l_1().border_color(border);
    }
    region.child(body)
}

impl Render for Root {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The quit command sets one flag, and the window closes (R-42).
        if self.state.quit_requested {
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
            let colour = self
                .theme
                .color("row", "hover_bg")
                .map_or_else(|| crate::colour::hex("#1b1e24"), crate::colour::hex);
            let hsla: crate::gpui_prelude::Hsla = colour.into();
            let cursor = self
                .theme
                .color("row", "cursor_bg")
                .map_or_else(|| crate::colour::hex("#382f24"), crate::colour::hex);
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
        let surface = self.colour("region", "pane_bg");
        let sidebar_bg = self.colour("region", "sidebar_bg");
        let border = self.colour("region", "border");
        let text_colour = self.colour("row", "name");
        // One press on a row names the sidebar and the row cursor (R-8, D-47).
        let sidebar = self.sidebar.element_with(|index, row| {
            row.id(("sidebar-row", index))
                .on_click(cx.listener(move |root, _: &ClickEvent, window, cx| {
                    root.click_sidebar(index);
                    if root.needs_rebuild() {
                        root.rebuild_views(window, cx);
                    }
                    cx.notify();
                }))
                // A row under the pointer takes the light hover tint (D-57).
                .on_hover(cx.listener(move |root, hovered: &bool, _window, cx| {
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
        });
        let main = self.main_column(text_colour);
        // gpui binds a key listener to an element, so the root element holds
        // the handler. A prefix waits and a command run redraws the frame.
        let keys = cx.listener(|root, event: &KeyDownEvent, window, cx| {
            let keystroke = &event.keystroke;
            // A printable key names itself through `key_char`, so `.` and `,`
            // reach the keymap whatever name the platform reports (D-51).
            let typed = keystroke
                .key_char
                .clone()
                .filter(|text| text.chars().count() == 1);
            let (key, shift) = match typed {
                Some(text)
                    if text == " " && !keystroke.modifiers.control && !keystroke.modifiers.alt =>
                {
                    ("Space".to_string(), false)
                }
                Some(text) if !keystroke.modifiers.control && !keystroke.modifiers.alt => {
                    (text, false)
                }
                _ => key_name(&keystroke.key, keystroke.modifiers.shift),
            };
            if std::env::var_os("BOWER_KEY_LOG").is_some() {
                eprintln!(
                    "bower key: report={} char={:?} key={} shift={} ctrl={} alt={}",
                    keystroke.key,
                    keystroke.key_char,
                    key,
                    shift,
                    keystroke.modifiers.control,
                    keystroke.modifiers.alt
                );
            }
            // A press on a row comes before the key, so the key moves from the
            // row that the user pressed (R-72, D-47).
            root.sync_list_selection(cx);
            let handled = root.on_key(
                &key,
                keystroke.modifiers.control,
                shift,
                keystroke.modifiers.alt,
            );
            // The list holds a copy of the rows, so a command that changed the
            // pane rebuilds it here, where the window handle lives.
            if handled && root.needs_rebuild() {
                root.rebuild_views(window, cx);
            }
            // The gpui focus follows the region. A focused list eats `Enter`
            // before the root listener sees it, so the sidebar blurs it and a
            // pane gives it back (R-8, R-72).
            root.sync_keyboard_focus(window, cx);
            // The hint timer adds one step per frame until the delay passes
            // (R-67, D-60, N-11).
            if root.hint_walking() {
                let entity = cx.entity();
                window.on_next_frame(move |window, cx| walk_hint(entity, window, cx));
            }
            cx.notify();
            if handled {
                cx.stop_propagation();
            }
        });
        let regions = div()
            .flex()
            .flex_row()
            .flex_1()
            .w_full()
            .bg(surface)
            .child(region(SIDEBAR_SHARE, sidebar_bg, border, false, sidebar))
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
        if let Some(notices) = self.notification_element() {
            root = root.child(notices);
        }
        // The overlay sits above the regions and holds no layout space (R-82).
        if let Some(overlay) = self.overlay_element_for(cx) {
            root = root.child(overlay);
        }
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
        // A running task polls its result every 100 ms, and a notice polls
        // until its time ends (R-102, R-126, R-41).
        if self.task_tick_active() && !self.task_poll_active {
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
        root.on_key_down(keys)
    }
}
