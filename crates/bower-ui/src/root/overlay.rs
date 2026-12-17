//! The overlay state, overlay elements, and the centered overlay layer.

use std::time::Instant;

use bower_core::{PlanKind, TaskState, TaskView, compile_query};

use crate::accessibility;
use crate::colour;
use crate::favorite_files::{EMPTY_ROW, FavoriteFilesPanel};
use crate::gpui_prelude::{
    ClickEvent, Context, Div, InteractiveElement, IntoElement, MouseButton, MouseDownEvent,
    ParentElement, Rgba, Role, ScrollEvent, StatefulInteractiveElement, Styled, TestSupportExt,
    Window, anchored, deferred, div, point, px, relative,
};

use crate::menu::{MENU_WINDOW_ROWS, MenuEntry};
use crate::properties::{ChecksumPanel, PropertiesPanel};
use crate::tasks::TaskPanel;
use crate::undo::HistoryPanel;

use super::{Root, SearchHover, SearchMode};

/// The label of the yes button of a confirm row (R-70).
const YES_LABEL: &str = "Yes";

/// The label of the cancel button of a confirm row (R-70).
const NO_LABEL: &str = "Cancel";

/// The label of the accept button of a text input row (R-70).
const OK_LABEL: &str = "OK";

/// One clickable button of an input row (R-70).
struct InputButton {
    label: &'static str,
    id: &'static str,
    key: &'static str,
    accent: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// The one overlay above the two regions and the status row (docs/overlays/design.md, D-59).
///
/// `Root` derives the value from the state flags on each rebuild, so a command
/// writes a flag and no view field.
pub enum Overlay {
    /// No overlay is open.
    None,
    /// The command palette (R-42, R-70).
    Palette,
    /// The full favorite-file list (R-164, R-165).
    FavoriteFiles,
    /// The task list panel (R-30).
    Tasks,
    /// The undo history (R-129).
    History,
    /// The properties of the item list (R-114).
    Properties,
    /// The checksum rows of the last checksum task (R-117).
    Checksum,
    /// The context menu (R-40, R-143).
    Menu,
    /// The hint panel (R-67).
    Hints,
    /// The input row (R-70).
    Input,
    /// The current-directory search dialog (R-201).
    CurrentSearch,
    /// The recursive search modal (R-208).
    RecursiveSearch,
}

impl Overlay {
    /// True for a drawn panel.
    pub fn is_open(self) -> bool {
        self != Overlay::None
    }
}

impl Root {
    /// Close only the open context menu (R-181).
    pub(super) fn close_menu(&mut self) {
        self.state.menu_open = false;
        self.state.menu_cursor = 0;
        self.menu_anchor = None;
        self.menu_hover = None;
        self.menu_first = 0;
        self.overlay = self.derive_overlay();
    }

    /// Clear every overlay flag before a new panel or menu opens (R-181).
    ///
    /// One overlay holds the keyboard at a time, so a command that opens a
    /// panel starts from no other open panel.
    pub(super) fn clear_overlays(&mut self) {
        self.state.palette_open = false;
        self.state.tasks_open = false;
        self.state.undo_history_open = false;
        self.state.properties_open = false;
        self.state.favorite_files_open = false;
        self.state.checksums.clear();
        self.state.menu_open = false;
        self.state.menu_cursor = 0;
        self.menu_anchor = None;
        self.menu_hover = None;
        self.menu_first = 0;
        self.overlay = self.derive_overlay();
    }

    /// The open overlay, read from the state flags (D-59).
    pub(super) fn derive_overlay(&self) -> Overlay {
        if self.recursive_search_open() {
            return Overlay::RecursiveSearch;
        }
        if self.search_dialog_open() {
            return Overlay::CurrentSearch;
        }
        if self.input.is_some() {
            return Overlay::Input;
        }
        if self.state.menu_open {
            return Overlay::Menu;
        }
        if self.state.palette_open {
            return Overlay::Palette;
        }
        if self.state.tasks_open {
            return Overlay::Tasks;
        }
        if self.state.undo_history_open {
            return Overlay::History;
        }
        if self.state.properties_open {
            return Overlay::Properties;
        }
        if self.state.favorite_files_open {
            return Overlay::FavoriteFiles;
        }
        if !self.state.checksums.is_empty() {
            return Overlay::Checksum;
        }
        if !self.dispatcher.pending.is_empty() && self.hint.is_open() {
            return Overlay::Hints;
        }
        Overlay::None
    }
}

impl Root {
    /// Rebuild the four overlay models from the state (docs/overlays/design.md,
    /// R-129).
    ///
    /// The call also reports a finished paste task, so a cut register clears
    /// and one notice tells the user (R-110, R-136).
    pub fn refresh_overlays(&mut self) {
        self.palette.set_query(
            &self.state.palette_query,
            &self.dispatcher.registry,
            &self.palette_context,
        );
        self.palette.cursor = self
            .state
            .palette_cursor
            .min(self.palette.rows.len().saturating_sub(1));
        self.palette.follow();
        self.state.palette_cursor = self.palette.cursor;
        self.favorite_files =
            FavoriteFilesPanel::new(&self.state.sidebar, self.state.favorite_files_cursor);
        self.state.favorite_files_cursor = self.favorite_files.cursor;
        let views = self.tasks.snapshot();
        self.state.sync_task_results(&self.tasks);
        if self.state.finish_paste(&views) {
            self.notify_info("the paste task ends, so the register clears");
        }
        for notice in self.tasks.take_notices() {
            self.notifier.push(notice);
        }
        self.task_panel = TaskPanel::new(views.clone(), self.state.task_cursor, self.theme.clone());
        self.history = HistoryPanel::new(&self.state.undo, self.history.cursor);
        self.properties = PropertiesPanel::new(&self.state);
        let failure = checksum_failure(&views);
        self.checksum = ChecksumPanel::new(&self.state, failure.as_deref());
        if !self.dispatcher.pending.is_empty() {
            self.hint.refresh(
                &self.dispatcher.bindings,
                &self.dispatcher.registry,
                self.state.tabs.len(),
            );
        }
        if self.state.menu_open && self.menu_anchor.is_none() {
            // A keyboard open with no pointer anchor falls back to the
            // focused region (R-181, D-174).
            self.menu_target = self.keyboard_menu_target();
            self.menu_anchor = Some(self.keyboard_menu_anchor());
            self.menu_hover = None;
        }
        if self.state.menu_open {
            let panel = self.menu_panel();
            self.state.menu_cursor = panel.cursor;
            self.menu_first = panel.first;
        }
        self.prompt_retry_row();
        self.overlay = self.derive_overlay();
        self.sync_prewarm_change(Instant::now());
    }

    /// The open overlay as one absolute element (R-82, D-62).
    pub fn overlay_element(&self) -> Option<Div> {
        self.overlay_element_of(None)
    }

    /// The open overlay with the window context, so a confirm row holds
    /// clickable buttons (R-70).
    pub(super) fn overlay_element_for(&self, cx: &mut Context<Self>) -> Option<Div> {
        self.overlay_element_of(Some(cx))
    }
}

impl Root {
    /// Draw the open overlay into one absolute element (R-82, D-62).
    fn overlay_element_of(&self, cx: Option<&mut Context<Self>>) -> Option<Div> {
        match self.overlay {
            Overlay::None => None,
            Overlay::Hints => Some(self.hint_element(cx)),
            Overlay::Palette => Some(self.palette_element(cx)),
            Overlay::FavoriteFiles => Some(self.favorite_files_overlay_element(cx)),
            Overlay::Tasks => Some(self.task_element(cx)),
            Overlay::History => Some(self.history_element(cx)),
            Overlay::Properties => Some(self.properties_element(cx)),
            Overlay::Checksum => Some(self.checksum_element(cx)),
            Overlay::Menu => Some(self.menu_element(cx)),
            Overlay::Input => Some(self.input_overlay_element(cx)),
            Overlay::CurrentSearch => Some(self.current_search_element(cx)),
            Overlay::RecursiveSearch => Some(self.recursive_search_element(cx)),
        }
    }

    /// Draw the open input row as a centered element (R-70).
    fn input_overlay_element(&self, cx: Option<&mut Context<Self>>) -> Div {
        let confirm = self.input.as_ref().is_some_and(|spec| spec.confirm);
        match (confirm, cx) {
            (true, Some(cx)) => self.confirm_element(cx),
            (false, Some(cx)) => self.text_element(cx),
            _ => self.input_element(),
        }
    }
}

impl Root {
    /// The panel surface: the pane colour, the border, the radius, and the
    /// shadow (D-62).
    pub(super) fn panel(&self) -> Div {
        div()
            .flex()
            .flex_col()
            .gap(px(2.0))
            .px(px(8.0))
            .py(px(6.0))
            .bg(self.colour("region", "pane_bg"))
            .border(px(self.theme.border.width))
            .border_color(self.colour("region", "border"))
            .rounded(colour::radius(&self.theme, "panel"))
            .shadow(colour::shadow(&self.theme))
            .text_size(px(12.0))
            .text_color(self.colour("row", "name"))
    }

    /// The hint panel near the bottom of the pane column (R-67).
    fn hint_element(&self, cx: Option<&mut Context<Self>>) -> Div {
        let accent = self.colour("palette", "accent");
        let text = self.colour("row", "name");
        let mut column = self.panel();
        let quiet = self.colour("row", "meta");
        for row in &self.hint.rows {
            // A command that cannot run now draws dim (R-95).
            let key_colour = if row.disabled { quiet } else { accent };
            let title_colour = if row.disabled { quiet } else { text };
            column = column.child(
                div()
                    .flex()
                    .flex_row()
                    .gap(px(10.0))
                    .child(
                        div()
                            .w(px(60.0))
                            .text_color(key_colour)
                            .child(row.key.clone()),
                    )
                    .text_color(title_colour)
                    .child(row.title.clone()),
            );
        }
        // The layer draws in the middle of the window, over the two regions
        // and the status row. Design section 18 records the middle position
        // that the user asked for.
        overlay_layer(column, 0.5, cx)
    }

    /// The palette at the top of the pane column (R-42).
    fn palette_element(&self, mut cx: Option<&mut Context<Self>>) -> Div {
        let accent = self.colour("palette", "accent");
        let cursor = self.colour("row", "cursor_bg");
        let mut column = self.panel();
        column = column.child(
            div()
                .text_color(accent)
                .child(self.state.palette_query.clone()),
        );
        // The header states the row count and the keys (R-131).
        column = column.child(
            div()
                .flex()
                .flex_row()
                .gap(px(8.0))
                .text_color(self.colour("row", "meta"))
                .child(format!("{} commands", self.palette.rows.len()))
                .child(format!(
                    "rows {}-{} of {}",
                    self.palette.first + 1,
                    (self.palette.first + self.palette.window().len()).min(self.palette.rows.len()),
                    self.palette.rows.len()
                )),
        );
        for (index, row) in self.palette.window().iter().enumerate() {
            // The group name tells the reader what the app can do (R-131).
            let meta = self.colour("row", "meta");
            let absolute = self.palette.first + index;
            let mut line = div()
                .flex()
                .flex_row()
                .gap(px(8.0))
                .px(px(6.0))
                .child(div().child(row.title.clone()))
                .child(div().text_color(meta).child(row.group.label()));
            if absolute == self.palette.cursor {
                line = line.bg(cursor);
            }
            if let Some(context) = cx.as_mut() {
                let context: &mut Context<Self> = context;
                column = column.child(
                    line.id(("palette-row", absolute))
                        .on_click(context.listener(move |root, _: &ClickEvent, window, cx| {
                            root.click_palette_row(absolute);
                            if root.needs_rebuild() {
                                root.rebuild_views(window, cx);
                            }
                            cx.notify();
                        }))
                        .test_support(),
                );
            } else {
                column = column.child(line);
            }
        }
        // A full-window container centers the panel, and the panel keeps the
        // 55% width (R-89, D-70). The container stays absolute, so the overlay
        // holds no layout space (R-82).
        overlay_layer(column, 0.55, cx)
    }

    /// The full favorite-file list in the middle of the window (R-164, R-165).
    fn favorite_files_overlay_element(&self, cx: Option<&mut Context<Self>>) -> Div {
        match cx {
            Some(cx) => self.favorite_files_element(cx),
            None => self.favorite_files_view(None),
        }
    }

    /// The full favorite-file list with click listeners (R-164, R-165).
    fn favorite_files_element(&self, cx: &mut Context<Self>) -> Div {
        self.favorite_files_view(Some(cx))
    }

    /// Draw the favorite-file rows with or without the window context
    /// (R-165).
    fn favorite_files_view(&self, mut cx: Option<&mut Context<Self>>) -> Div {
        let meta = self.colour("row", "meta");
        let cursor = self.colour("row", "cursor_bg");
        let total = self.favorite_files.rows.len();
        let mut column = self.panel();
        let mut header = div()
            .flex()
            .flex_row()
            .gap(px(8.0))
            .text_color(meta)
            .child(self.favorite_files.count_line());
        if total > 0 {
            header = header.child(format!(
                "rows {}-{} of {total}",
                self.favorite_files.first + 1,
                (self.favorite_files.first + self.favorite_files.window().len()).min(total)
            ));
        }
        column = column.child(header);
        if total == 0 {
            column = column.child(div().px(px(6.0)).text_color(meta).child(EMPTY_ROW));
        } else {
            for (offset, row) in self.favorite_files.window().iter().enumerate() {
                let index = self.favorite_files.first + offset;
                let mut line = div()
                    .flex()
                    .flex_row()
                    .gap(px(8.0))
                    .px(px(6.0))
                    .child(div().child(row.name.clone()))
                    .child(div().text_color(meta).child(row.parent.clone()));
                if index == self.favorite_files.cursor {
                    line = line.bg(cursor);
                }
                if let Some(context) = cx.as_mut() {
                    let context: &mut Context<Self> = context;
                    column = column.child(
                        line.id(("favorite-file-row", index))
                            .on_click(context.listener(move |root, _: &ClickEvent, window, cx| {
                                root.open_favorite_file(index);
                                if root.needs_rebuild() {
                                    root.rebuild_views(window, cx);
                                }
                                cx.notify();
                            }))
                            .test_support(),
                    );
                } else {
                    column = column.child(line);
                }
            }
        }
        overlay_layer(column, 0.55, cx)
    }

    /// The anchored context menu in its ten-row window (R-181, R-192).
    fn menu_element(&self, mut cx: Option<&mut Context<Self>>) -> Div {
        let cursor = self.colour("row", "cursor_bg");
        let hover = self.colour("row", "hover_bg");
        let meta = self.colour("row", "meta");
        let border = self.colour("region", "border");
        let panel_state = self.menu_panel();
        let mut column = self.panel().min_w(px(220.0));
        debug_assert!(panel_state.window().len() <= MENU_WINDOW_ROWS);
        for (offset, entry) in panel_state.window().iter().enumerate() {
            let absolute = panel_state.first + offset;
            match entry {
                MenuEntry::Separator => {
                    column = column.child(
                        div()
                            .h(px(self.theme.border.width))
                            .mx(px(4.0))
                            .my(px(2.0))
                            .bg(border)
                            .id(("menu-separator", absolute))
                            .test_support(),
                    );
                }
                MenuEntry::Row(row) => {
                    let mut line = div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px(16.0))
                        .px(px(6.0))
                        .py(px(2.0))
                        .child(div().child(row.title.clone()));
                    if let Some(shortcut) = &row.shortcut {
                        line = line.child(div().text_color(meta).child(shortcut.clone()));
                    }
                    if absolute == panel_state.cursor {
                        line = line.bg(cursor);
                    } else if self.menu_hover == Some(absolute) {
                        line = line.bg(hover);
                    }
                    if let Some(context) = cx.as_mut() {
                        let context: &mut Context<Self> = context;
                        column = column.child(
                            line.id(("menu-row", absolute))
                                .on_click(context.listener(
                                    move |root, _: &ClickEvent, window, cx| {
                                        root.click_menu_row(absolute);
                                        if root.needs_rebuild() {
                                            root.rebuild_views(window, cx);
                                        }
                                        cx.notify();
                                    },
                                ))
                                .on_hover(context.listener(
                                    move |root, hovered: &bool, _window, cx| {
                                        root.hover_menu_row(absolute, *hovered);
                                        cx.notify();
                                    },
                                ))
                                .test_support(),
                        );
                    } else {
                        column = column.child(line);
                    }
                }
            }
        }
        let anchor = self.menu_anchor.unwrap_or((0.0, 0.0));
        let anchored_menu = anchored()
            .position(point(px(anchor.0), px(anchor.1)))
            .snap_to_window_with_margin(px(crate::menu::MENU_WINDOW_MARGIN))
            .child(
                stop_pointer(column)
                    .id(("menu-panel", 0usize))
                    .test_support(),
            );
        let layer = div()
            .absolute()
            .top(px(0.0))
            .left(px(0.0))
            .w_full()
            .h_full()
            .child(deferred(anchored_menu));
        overlay_backdrop(layer, cx)
    }
}

impl Root {
    /// The centered yes/no confirm row with two buttons and the `y`/`n` keys
    /// (R-70, R-115).
    fn confirm_element(&self, cx: &mut Context<Self>) -> Div {
        let Some(spec) = &self.input else {
            return div();
        };
        let text = self.colour("row", "name");
        let yes = self.input_button(
            InputButton {
                label: YES_LABEL,
                id: "confirm-yes",
                key: "y",
                accent: true,
            },
            cx,
        );
        let no = self.input_button(
            InputButton {
                label: NO_LABEL,
                id: "confirm-no",
                key: "n",
                accent: false,
            },
            cx,
        );
        let panel = self
            .panel()
            .child(div().text_color(text).child(spec.prompt.clone()))
            .child(div().flex().flex_row().gap(px(12.0)).child(yes).child(no));
        overlay_layer(panel, 0.45, Some(cx))
    }

    /// The centered text input row with OK and Cancel buttons (R-70).
    fn text_element(&self, cx: &mut Context<Self>) -> Div {
        let Some(spec) = &self.input else {
            return div();
        };
        let accent = self.colour("palette", "accent");
        let ok = self.input_button(
            InputButton {
                label: OK_LABEL,
                id: "input-ok",
                key: "Enter",
                accent: true,
            },
            cx,
        );
        let cancel = self.input_button(
            InputButton {
                label: NO_LABEL,
                id: "input-cancel",
                key: "Esc",
                accent: false,
            },
            cx,
        );
        let panel = self
            .panel()
            .child(div().text_color(accent).child(spec.prompt.clone()))
            .child(self.input_field())
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap(px(12.0))
                    .child(ok)
                    .child(cancel),
            );
        overlay_layer(panel, 0.45, Some(cx))
    }

    /// Build one clickable input button (R-70).
    fn input_button(
        &self,
        button: InputButton,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let accent = self.colour("palette", "accent");
        let cursor = self.colour("row", "cursor_bg");
        let text = self.colour("row", "name");
        let colour = if button.accent { accent } else { text };
        div()
            .px(px(12.0))
            .py(px(4.0))
            .bg(cursor)
            .text_color(colour)
            .child(button.label)
            .id(button.id)
            .on_click(cx.listener(move |root, _: &ClickEvent, window, cx| {
                root.input_button_key(button.key, window, cx);
            }))
    }

    /// Run one input button key and apply the rebuild (R-70).
    fn input_button_key(&mut self, key: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        let now = Instant::now();
        self.note_search_activity(now);
        self.input_key(key);
        self.sync_prewarm_change(now);
        if self.needs_rebuild() {
            self.rebuild_views(window, cx);
        }
        cx.notify();
    }

    /// The bordered text field with a visible caret (R-70).
    ///
    /// The text splits at the caret, so the user sees where a key lands.
    fn input_field(&self) -> Div {
        let text = self.colour("row", "name");
        let accent = self.colour("palette", "accent");
        let background = self.colour("region", "sidebar_bg");
        let chars: Vec<char> = self.input_text.chars().collect();
        let cursor = self.input_cursor.min(chars.len());
        let before: String = chars[..cursor].iter().collect();
        let after: String = chars[cursor..].iter().collect();
        div()
            .flex()
            .flex_row()
            .items_center()
            .w_full()
            .min_h(px(22.0))
            .px(px(8.0))
            .py(px(4.0))
            .bg(background)
            .border(px(self.theme.border.width))
            .border_color(accent)
            .text_color(text)
            .child(div().child(before))
            .child(div().w(px(2.0)).h(px(16.0)).bg(accent))
            .child(div().child(after))
    }

    /// The input row without the window context (R-70).
    fn input_element(&self) -> Div {
        let Some(spec) = &self.input else {
            return div();
        };
        let accent = self.colour("palette", "accent");
        let mut panel = self
            .panel()
            .child(div().text_color(accent).child(spec.prompt.clone()));
        if !spec.confirm {
            panel = panel.child(self.input_field());
        }
        // Every input row draws in the center of the window (R-70).
        overlay_layer(panel, 0.45, None)
    }
}

impl Root {
    /// The task list on the right (R-30).
    fn task_element(&self, mut cx: Option<&mut Context<Self>>) -> Div {
        let body = self
            .panel()
            .child(self.task_panel_element(cx.as_deref_mut()));
        let panel = stop_pointer(
            div()
                .absolute()
                .right(px(8.0))
                .top(px(24.0))
                .w(relative(0.30))
                .child(body),
        );
        let layer = div()
            .absolute()
            .top(px(0.0))
            .left(px(0.0))
            .w_full()
            .h_full()
            .child(panel);
        overlay_backdrop(layer, cx)
    }

    /// The task rows with pointer handlers for row select and cancel
    /// (R-30, R-179).
    fn task_panel_element(&self, mut cx: Option<&mut Context<Self>>) -> Div {
        let text_colour = self.colour("row", "name");
        let cursor_colour = self.colour("row", "cursor_bg");
        let cancel_colour = self.colour("row", "meta");
        let error_colour = self.colour("palette", "rejected");
        let mut column = div().flex().flex_col().gap(px(4.0)).px(px(8.0)).py(px(6.0));
        for (index, row) in self.task_panel.rows().into_iter().enumerate() {
            let mut line = div()
                .flex()
                .flex_row()
                .gap(px(8.0))
                .text_size(px(12.0))
                .text_color(if row.failed {
                    error_colour
                } else {
                    text_colour
                })
                .child(row.text);
            if index == self.task_panel.cursor {
                line = line.bg(cursor_colour);
            }
            if row.cancel {
                if let Some(context) = cx.as_mut() {
                    let context: &mut Context<Self> = context;
                    line = line.child(
                        div()
                            .text_size(px(11.0))
                            .text_color(cancel_colour)
                            .child(accessibility::CANCEL_ACTION)
                            .id(("task-cancel", index))
                            .on_click(context.listener(move |root, _: &ClickEvent, window, cx| {
                                cx.stop_propagation();
                                root.click_task_cancel(index);
                                if root.needs_rebuild() {
                                    root.rebuild_views(window, cx);
                                }
                                cx.notify();
                            }))
                            .test_support(),
                    );
                } else {
                    line = line.child(
                        div()
                            .text_size(px(11.0))
                            .text_color(cancel_colour)
                            .child(accessibility::CANCEL_ACTION),
                    );
                }
            }
            if let Some(context) = cx.as_mut() {
                let context: &mut Context<Self> = context;
                column = column.child(
                    line.id(("task-row", index))
                        .on_click(context.listener(move |root, _: &ClickEvent, window, cx| {
                            root.select_task_row(index);
                            if root.needs_rebuild() {
                                root.rebuild_views(window, cx);
                            }
                            cx.notify();
                        }))
                        .test_support(),
                );
            } else {
                column = column.child(line);
            }
        }
        column
    }

    /// The undo history in the middle of the window (R-129, A-24).
    ///
    /// The container stays absolute, so the panel holds no layout space
    /// (R-82). An empty journal draws its one empty row. The row text comes
    /// from the journal, so the view holds no drawn literal (N-8, D-28).
    fn history_element(&self, mut cx: Option<&mut Context<Self>>) -> Div {
        let cursor = self.colour("row", "cursor_bg");
        let mut column = self.panel();
        for (index, line) in self.history.lines().iter().enumerate() {
            let mut row = div().px(px(6.0)).child(line.text.clone());
            if index == self.history.cursor {
                row = row.bg(cursor);
            }
            if let Some(context) = cx.as_mut() {
                let context: &mut Context<Self> = context;
                column = column.child(
                    row.id(("history-row", index))
                        .on_click(context.listener(move |root, _: &ClickEvent, window, cx| {
                            root.click_history_row(index);
                            if root.needs_rebuild() {
                                root.rebuild_views(window, cx);
                            }
                            cx.notify();
                        }))
                        .test_support(),
                );
            } else {
                column = column.child(row);
            }
        }
        overlay_layer(column, 0.55, cx)
    }

    /// The properties panel in the middle of the window (R-114).
    ///
    /// The container stays absolute, so the panel holds no layout space
    /// (R-82). The row text comes from the model.
    fn properties_element(&self, cx: Option<&mut Context<Self>>) -> Div {
        let mut column = self.panel();
        for row in &self.properties.rows {
            column = column.child(div().px(px(6.0)).child(row.line()));
        }
        if let Some(rest) = self.properties.rest_line() {
            column = column.child(div().px(px(6.0)).child(rest));
        }
        overlay_layer(column, 0.55, cx)
    }

    /// The checksum panel in the middle of the window (R-117).
    ///
    /// The container stays absolute, so the panel holds no layout space
    /// (R-82). The row text comes from the model.
    fn checksum_element(&self, cx: Option<&mut Context<Self>>) -> Div {
        let mut column = self.panel();
        for line in self.checksum.lines() {
            column = column.child(div().px(px(6.0)).child(line));
        }
        overlay_layer(column, 0.55, cx)
    }
}

impl Root {
    /// Draw the current-directory search dialog as one top-center line
    /// (R-201, R-214, D-194).
    fn current_search_element(&self, mut cx: Option<&mut Context<Self>>) -> Div {
        let accent = self.colour("palette", "accent");
        let text = self.colour("row", "name");
        let background = self.colour("region", "sidebar_bg");
        let query = self
            .search
            .as_ref()
            .map(|ui| ui.query.clone())
            .unwrap_or_default();
        let field = div()
            .flex()
            .flex_row()
            .items_center()
            .flex_1()
            .min_h(px(22.0))
            .px(px(8.0))
            .py(px(4.0))
            .bg(background)
            .border(px(self.theme.border.width))
            .border_color(accent)
            .text_color(text)
            .child(div().child(query))
            .child(div().w(px(2.0)).h(px(16.0)).bg(accent))
            .id("search-field")
            .role(Role::TextInput)
            .aria_label(accessibility::SEARCH_FIELD)
            .test_support();
        let ok = self.search_button(
            accessibility::SEARCH_OK,
            "search-ok",
            SearchHover::Ok,
            cx.as_deref_mut(),
        );
        let select_all = self.search_button(
            accessibility::SEARCH_SELECT_ALL,
            "search-select-all",
            SearchHover::SelectAll,
            cx.as_deref_mut(),
        );
        let line = self
            .panel()
            .flex_row()
            .items_center()
            .gap(px(8.0))
            .w(relative(0.55))
            .bg(self.colour("palette", "bg").opacity(0.92))
            .child(field)
            .child(ok)
            .child(select_all);
        let panel = stop_pointer(line).id("search-panel").test_support();
        let layer = div()
            .absolute()
            .top(px(0.0))
            .left(px(0.0))
            .w_full()
            .h_full()
            .flex()
            .justify_center()
            .items_start()
            .pt(px(8.0))
            .child(panel);
        overlay_backdrop(layer, cx)
    }

    /// Draw the recursive search modal as one large centered panel
    /// (R-208, R-214, R-215).
    ///
    /// The field sits above the twelve-row result window. Each row takes a
    /// left click to select and a double click to open.
    fn recursive_search_element(&self, mut cx: Option<&mut Context<Self>>) -> Div {
        let accent = self.colour("palette", "accent");
        let text = self.colour("row", "name");
        let meta = self.colour("row", "meta");
        let background = self.colour("region", "sidebar_bg");
        let query = self
            .search
            .as_ref()
            .map(|ui| ui.query.clone())
            .unwrap_or_default();
        let highlight = self
            .search
            .as_ref()
            .filter(|ui| ui.mode == SearchMode::Recursive && !ui.query.is_empty())
            .map(|ui| compile_query(&ui.query));
        let field = div()
            .flex()
            .flex_row()
            .items_center()
            .w_full()
            .min_h(px(22.0))
            .px(px(8.0))
            .py(px(4.0))
            .bg(background)
            .border(px(self.theme.border.width))
            .border_color(accent)
            .text_color(text)
            .child(div().child(query))
            .child(div().w(px(2.0)).h(px(16.0)).bg(accent))
            .id("recursive-field")
            .role(Role::TextInput)
            .aria_label(accessibility::RECURSIVE_SEARCH_FIELD)
            .test_support();
        let mut column = self.panel().child(field);
        if let Some(recursive) = self.search.as_ref().and_then(|ui| ui.recursive.as_ref()) {
            let cursor = recursive.list.cursor;
            let first = recursive.list.first;
            for (offset, row) in recursive
                .list
                .visible(crate::search::RECURSIVE_WINDOW)
                .iter()
                .enumerate()
            {
                let absolute = first + offset;
                let name = match highlight.as_ref() {
                    Some(query) => {
                        let segments = crate::pane::name_segments(&row.name, query);
                        if segments.iter().any(|(_, matched)| *matched) {
                            let mut name = div().flex().flex_row();
                            for (part, matched) in segments {
                                let span = if matched {
                                    div().text_color(accent).child(part)
                                } else {
                                    div().child(part)
                                };
                                name = name.child(span);
                            }
                            name
                        } else {
                            div().child(row.name.clone())
                        }
                    }
                    None => div().child(row.name.clone()),
                };
                let mut line = div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .px(px(6.0))
                    .py(px(2.0))
                    .child(name)
                    .child(div().text_color(meta).child(row.dir.clone()))
                    .id(("recursive-row", absolute))
                    .role(Role::ListItem)
                    .aria_label(accessibility::recursive_row_label(
                        &row.name,
                        &row.dir,
                        absolute == cursor,
                    ))
                    .test_support();
                if let Some(fill) = self.search_row_background(absolute) {
                    line = line.bg(fill);
                }
                if let Some(context) = cx.as_mut() {
                    let context: &mut Context<Self> = context;
                    line = line
                        .on_click(
                            context.listener(move |root, event: &ClickEvent, window, cx| {
                                if event.click_count() >= 2 {
                                    root.open_recursive_row(absolute);
                                } else {
                                    root.select_recursive_row(absolute);
                                }
                                if root.needs_rebuild() {
                                    root.rebuild_views(window, cx);
                                }
                                cx.notify();
                            }),
                        )
                        .on_hover(context.listener(move |root, hovered: &bool, _window, cx| {
                            root.hover_recursive_row(absolute, *hovered);
                            cx.notify();
                        }));
                }
                column = column.child(line);
            }
        }
        if let Some(context) = cx.as_mut() {
            let context: &mut Context<Self> = context;
            column = column.on_scroll(context.listener(
                move |root, event: &ScrollEvent, _window, cx| {
                    cx.stop_propagation();
                    root.scroll_recursive_wheel(event.delta);
                    cx.notify();
                },
            ));
        }
        let panel = stop_pointer(column.w(relative(0.72)))
            .id("recursive-panel")
            .test_support();
        let layer = div()
            .absolute()
            .top(px(0.0))
            .left(px(0.0))
            .w_full()
            .h_full()
            .flex()
            .items_center()
            .justify_center()
            .child(panel);
        overlay_backdrop(layer, cx)
    }

    /// Build one current-search button with its hover tint and action
    /// (R-205, R-207, R-214).
    fn search_button(
        &self,
        label: &'static str,
        id: &'static str,
        control: SearchHover,
        cx: Option<&mut Context<Self>>,
    ) -> impl IntoElement + use<> {
        let colour = if control == SearchHover::Ok {
            self.colour("palette", "accent")
        } else {
            self.colour("row", "name")
        };
        let mut button = div()
            .px(px(12.0))
            .py(px(4.0))
            .text_color(colour)
            .child(label)
            .id(id)
            .role(Role::Button)
            .aria_label(label);
        if let Some(background) = self.search_button_background(control) {
            button = button.bg(background);
        }
        if let Some(context) = cx {
            let context: &mut Context<Self> = context;
            button = button
                .on_click(context.listener(move |root, _: &ClickEvent, window, cx| {
                    cx.stop_propagation();
                    root.click_search_button(control);
                    if root.needs_rebuild() {
                        root.rebuild_views(window, cx);
                    }
                    cx.notify();
                }))
                .on_hover(context.listener(move |root, hovered: &bool, _window, cx| {
                    root.hover_search_control(control, *hovered);
                    cx.notify();
                }));
        }
        button.test_support()
    }

    /// The background of one current-search button: its hover tint, or none
    /// (R-214).
    pub(super) fn search_button_background(&self, control: SearchHover) -> Option<Rgba> {
        let hovered = self
            .search
            .as_ref()
            .is_some_and(|ui| ui.hover == Some(control));
        hovered.then(|| self.colour("row", "hover_bg"))
    }

    /// The background of one recursive result row: its cursor tint, its
    /// hover tint, or none (R-214, R-215).
    pub(super) fn search_row_background(&self, index: usize) -> Option<Rgba> {
        let ui = self.search.as_ref()?;
        let recursive = ui.recursive.as_ref()?;
        if recursive.list.cursor == index {
            Some(self.colour("row", "cursor_bg"))
        } else if ui.hover == Some(SearchHover::Row(index)) {
            Some(self.colour("row", "hover_bg"))
        } else {
            None
        }
    }

    /// Set the search control under the pointer (R-214).
    pub(super) fn hover_search_control(&mut self, control: SearchHover, hovered: bool) {
        let Some(ui) = self.search.as_mut() else {
            return;
        };
        if hovered {
            ui.hover = Some(control);
        } else if ui.hover == Some(control) {
            ui.hover = None;
        }
    }

    /// Run one search dialog button through its action (R-205, R-207).
    fn click_search_button(&mut self, control: SearchHover) {
        let now = Instant::now();
        self.note_search_activity(now);
        match control {
            SearchHover::Ok => {
                self.confirm_current();
            }
            SearchHover::SelectAll => {
                self.select_all_current();
            }
            SearchHover::Row(_) => {}
        }
        self.sync_prewarm_change(now);
    }
}

/// Center one panel in an absolute full-window layer (R-82, D-62).
///
/// With a window context, a backdrop left press closes the top overlay
/// (R-179, D-170). A panel press stops so the panel stays open.
pub(super) fn overlay_layer(panel: Div, share: f32, cx: Option<&mut Context<Root>>) -> Div {
    let panel = stop_pointer(panel.w(relative(share)));
    let layer = div()
        .absolute()
        .top(px(0.0))
        .left(px(0.0))
        .w_full()
        .h_full()
        .flex()
        .items_center()
        .justify_center()
        .child(panel);
    overlay_backdrop(layer, cx)
}

/// Stop a left press from reaching the overlay backdrop (R-179).
fn stop_pointer(panel: Div) -> Div {
    panel.on_mouse_down(MouseButton::Left, |_, _, cx| {
        cx.stop_propagation();
    })
}

/// Close the top overlay on a backdrop left press (R-179, D-170).
///
/// The press stops at the layer, so a click outside a dialog never reaches a
/// row behind it.
fn overlay_backdrop(layer: Div, cx: Option<&mut Context<Root>>) -> Div {
    match cx {
        Some(cx) => layer.on_mouse_down(
            MouseButton::Left,
            cx.listener(|root, _: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                root.close_top_overlay();
                if root.needs_rebuild() {
                    root.rebuild_views(window, cx);
                }
                cx.notify();
            }),
        ),
        None => layer,
    }
}

/// The failure message of the last checksum task (R-117).
///
/// A checksum task that fails keeps its message. A row with no digest shows
/// this message.
fn checksum_failure(views: &[TaskView]) -> Option<String> {
    views
        .iter()
        .rev()
        .find(|view| view.kind == PlanKind::Checksum)
        .and_then(|view| match &view.state {
            TaskState::Failed(message) => Some(message.clone()),
            _ => None,
        })
}
