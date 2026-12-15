//! The overlay state, overlay elements, and the centered overlay layer.

use bower_core::{PlanKind, TaskState, TaskView};

use crate::favorite_files::{EMPTY_ROW, FavoriteFilesPanel};
use crate::gpui_prelude::{
    ClickEvent, Context, Div, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, Window, div, px, relative,
};
use crate::properties::{ChecksumPanel, PropertiesPanel};
use crate::tasks::TaskPanel;
use crate::undo::HistoryPanel;

use super::Root;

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
}

impl Overlay {
    /// True for a drawn panel.
    pub fn is_open(self) -> bool {
        self != Overlay::None
    }
}

impl Root {
    /// The open overlay, read from the state flags (D-59).
    pub(super) fn derive_overlay(&self) -> Overlay {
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
        if !self.state.checksums.is_empty() {
            return Overlay::Checksum;
        }
        if self.state.favorite_files_open {
            return Overlay::FavoriteFiles;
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
        self.prompt_retry_row();
        self.overlay = self.derive_overlay();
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
            Overlay::Hints => Some(self.hint_element()),
            Overlay::Palette => Some(self.palette_element()),
            Overlay::FavoriteFiles => Some(self.favorite_files_overlay_element(cx)),
            Overlay::Tasks => Some(self.task_element()),
            Overlay::History => Some(self.history_element()),
            Overlay::Properties => Some(self.properties_element()),
            Overlay::Checksum => Some(self.checksum_element()),
            Overlay::Menu => Some(self.menu_element()),
            Overlay::Input => Some(self.input_overlay_element(cx)),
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
    /// The panel surface: the pane colour and the border (D-62).
    pub(super) fn panel(&self) -> Div {
        div()
            .flex()
            .flex_col()
            .gap(px(2.0))
            .px(px(8.0))
            .py(px(6.0))
            .bg(self.colour("region", "pane_bg"))
            .border_1()
            .border_color(self.colour("region", "border"))
            .text_size(px(12.0))
            .text_color(self.colour("row", "name"))
    }

    /// The hint panel near the bottom of the pane column (R-67).
    fn hint_element(&self) -> Div {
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
        overlay_layer(column, 0.5)
    }

    /// The palette at the top of the pane column (R-42).
    fn palette_element(&self) -> Div {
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
            let mut line = div()
                .flex()
                .flex_row()
                .gap(px(8.0))
                .px(px(6.0))
                .child(div().child(row.title.clone()))
                .child(div().text_color(meta).child(row.group.label()));
            if self.palette.first + index == self.palette.cursor {
                line = line.bg(cursor);
            }
            column = column.child(line);
        }
        // A full-window container centers the panel, and the panel keeps the
        // 55% width (R-89, D-70). The container stays absolute, so the overlay
        // holds no layout space (R-82).
        overlay_layer(column, 0.55)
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
                    column = column.child(line.id(("favorite-file-row", index)).on_click(
                        context.listener(move |root, _: &ClickEvent, window, cx| {
                            root.open_favorite_file(index);
                            if root.needs_rebuild() {
                                root.rebuild_views(window, cx);
                            }
                            cx.notify();
                        }),
                    ));
                } else {
                    column = column.child(line);
                }
            }
        }
        overlay_layer(column, 0.55)
    }

    /// The context menu in the middle of the window (R-40, R-143).
    fn menu_element(&self) -> Div {
        let cursor = self.colour("row", "cursor_bg");
        let mut column = self.panel();
        for (index, row) in self.menu_rows().iter().enumerate() {
            let mut line = div().px(px(6.0)).child(row.title.clone());
            if index == self.state.menu_cursor {
                line = line.bg(cursor);
            }
            column = column.child(line);
        }
        overlay_layer(column, 0.55)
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
        overlay_layer(panel, 0.45)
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
        overlay_layer(panel, 0.45)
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
        self.input_key(key);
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
            .border_1()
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
        overlay_layer(panel, 0.45)
    }
}

impl Root {
    /// The task list on the right (R-30).
    fn task_element(&self) -> Div {
        div()
            .absolute()
            .right(px(8.0))
            .top(px(24.0))
            .w(relative(0.30))
            .child(self.panel().child(self.task_panel.element()))
    }

    /// The undo history in the middle of the window (R-129, A-24).
    ///
    /// The container stays absolute, so the panel holds no layout space
    /// (R-82). An empty journal draws its one empty row. The row text comes
    /// from the journal, so the view holds no drawn literal (N-8, D-28).
    fn history_element(&self) -> Div {
        let cursor = self.colour("row", "cursor_bg");
        let mut column = self.panel();
        for (index, line) in self.history.lines().iter().enumerate() {
            let mut row = div().px(px(6.0)).child(line.text.clone());
            if index == self.history.cursor {
                row = row.bg(cursor);
            }
            column = column.child(row);
        }
        overlay_layer(column, 0.55)
    }

    /// The properties panel in the middle of the window (R-114).
    ///
    /// The container stays absolute, so the panel holds no layout space
    /// (R-82). The row text comes from the model.
    fn properties_element(&self) -> Div {
        let mut column = self.panel();
        for row in &self.properties.rows {
            column = column.child(div().px(px(6.0)).child(row.line()));
        }
        if let Some(rest) = self.properties.rest_line() {
            column = column.child(div().px(px(6.0)).child(rest));
        }
        overlay_layer(column, 0.55)
    }

    /// The checksum panel in the middle of the window (R-117).
    ///
    /// The container stays absolute, so the panel holds no layout space
    /// (R-82). The row text comes from the model.
    fn checksum_element(&self) -> Div {
        let mut column = self.panel();
        for line in self.checksum.lines() {
            column = column.child(div().px(px(6.0)).child(line));
        }
        overlay_layer(column, 0.55)
    }
}

/// Center one panel in an absolute full-window layer (R-82, D-62).
pub(super) fn overlay_layer(panel: Div, share: f32) -> Div {
    div()
        .absolute()
        .top(px(0.0))
        .left(px(0.0))
        .w_full()
        .h_full()
        .flex()
        .items_center()
        .justify_center()
        .child(panel.w(relative(share)))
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
