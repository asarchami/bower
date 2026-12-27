//! The overlay state, overlay elements, and the centered overlay layer.

use std::time::{Instant, SystemTime};

use bower_config::{DetailsColumn, Theme, ThemeMode};
use bower_core::{ConflictPrompt, PlanKind, TaskState, TaskView, compile_query};
use bower_fs::SortKey;
use bower_shared::Location;
use bower_shared::format::{size_label, stamp_label};

use crate::accessibility;
use crate::favorite_files::{EMPTY_ROW, FavoriteFilesPanel};
use crate::gpui_prelude::{
    AnyElement, ClickEvent, Context, Div, FontWeight, InteractiveElement, IntoElement, MouseButton,
    MouseDownEvent, ParentElement, Pixels, Rgba, Role, ScrollEvent, Stateful,
    StatefulInteractiveElement, Styled, TestSupportExt, Window, anchored, deferred, div, point, px,
    relative,
};
use crate::layout_metrics::{LayoutMetrics, LayoutRole, RoleMetrics};
use crate::surface::{ResolvedSection, ResolvedSurface, SectionId, resolve_section};

use crate::menu::{MENU_WINDOW_ROWS, MenuEntry, MenuPanel};
use crate::properties::ChecksumPanel;
use crate::tasks::TaskPanel;
use crate::undo::HistoryPanel;

use super::SearchHover;
use super::SearchMode;
use super::bulk_rename::{BulkRenameControl, BulkRenameField};
use super::search::{SearchMenu, SearchOpenTarget};
use super::{CUSTOM_COMMAND_LABEL, Root};

/// The label of the yes button of a confirm row (R-70).
const YES_LABEL: &str = "Yes";

/// The label of the cancel button of a confirm row (R-70).
const NO_LABEL: &str = "Cancel";

/// The label of the accept button of a text input row (R-70).
const OK_LABEL: &str = "OK";

/// The label of the paste button of a text input row (R-70).
const PASTE_LABEL: &str = "Paste";

/// The input prompts without a Paste button (R-6, D-5).
const NO_PASTE_PROMPTS: [&str; 3] = ["Archive name", "Open with", "Custom command"];

/// The fixed top offset of the search bar layer.
const SEARCH_BAR_TOP: Pixels = px(8.0);

/// One clickable button of an input row (R-70).
#[derive(Clone, Copy)]
struct InputButton {
    label: &'static str,
    id: &'static str,
    key: &'static str,
    accent: bool,
}

/// One toggle action of the view-settings popover (R-2, R-3, R-13).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ViewSettingsAction {
    /// Toggle one details column.
    Column(DetailsColumn),
    /// Select one sort key.
    Sort(SortKey),
    /// Flip the sort direction.
    Reverse,
    /// Flip the directories-first sort.
    DirsFirst,
    /// Flip the hidden-file filter.
    ShowHidden,
    /// Toggle the light and dark themes (R-8, C-2).
    ToggleTheme,
}

/// One drawn row of the view-settings popover (R-2, R-3, R-13).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct ViewSettingsRow {
    /// The row label text.
    pub(super) label: &'static str,
    /// True when the pane holds this option.
    pub(super) checked: bool,
    /// The action that Enter or a left click runs.
    pub(super) action: ViewSettingsAction,
}

/// Append the six details-column rows (R-3).
fn push_details_column_rows(rows: &mut Vec<ViewSettingsRow>, pane: Option<&bower_core::Pane>) {
    for (label, column) in [
        ("Size", DetailsColumn::Size),
        ("Modified", DetailsColumn::Modified),
        ("Permissions", DetailsColumn::Permissions),
        ("Owner", DetailsColumn::Owner),
        ("Group", DetailsColumn::Group),
        ("Type", DetailsColumn::Type),
    ] {
        rows.push(ViewSettingsRow {
            label,
            checked: pane.is_some_and(|pane| pane.details_columns.contains(&column)),
            action: ViewSettingsAction::Column(column),
        });
    }
}

/// Append the four sort-key rows (R-13).
fn push_sort_rows(rows: &mut Vec<ViewSettingsRow>, pane: Option<&bower_core::Pane>) {
    for (label, key) in [
        ("Name", SortKey::Name),
        ("Size", SortKey::Size),
        ("Modified", SortKey::Mtime),
        ("Extension", SortKey::Ext),
        ("Permissions", SortKey::Permissions),
        ("Owner", SortKey::Owner),
        ("Group", SortKey::Group),
        ("Type", SortKey::Type),
    ] {
        rows.push(ViewSettingsRow {
            label,
            checked: pane.is_some_and(|pane| pane.sort == key),
            action: ViewSettingsAction::Sort(key),
        });
    }
}

/// Append the reverse, directories-first, and hidden rows (R-13).
fn push_toggle_rows(rows: &mut Vec<ViewSettingsRow>, pane: Option<&bower_core::Pane>) {
    rows.push(ViewSettingsRow {
        label: "Reverse",
        checked: pane.is_some_and(|pane| pane.reverse),
        action: ViewSettingsAction::Reverse,
    });
    rows.push(ViewSettingsRow {
        label: "Directories first",
        checked: pane.is_some_and(|pane| pane.sort_options.dirs_first),
        action: ViewSettingsAction::DirsFirst,
    });
    rows.push(ViewSettingsRow {
        label: "Show hidden",
        checked: pane.is_some_and(|pane| pane.show_hidden),
        action: ViewSettingsAction::ShowHidden,
    });
}

/// One padded flex row of a popover or menu (R-2, R-6, R-7).
fn padded_row(role: &RoleMetrics, row: Div) -> Div {
    row.flex()
        .flex_row()
        .items_center()
        .gap(role.item_gap)
        .px(role.item_padding_x)
        .py(role.item_padding_y)
}

/// One full-window absolute layer (R-82).
fn full_window_layer(child: impl IntoElement) -> Div {
    let layer = div().absolute().top(px(0.0)).left(px(0.0));
    layer.w_full().h_full().child(child)
}

/// One pointer action of a modal chooser row (R-2, R-6).
#[derive(Clone, Copy)]
enum OverlayRowAction {
    /// Activate one view-settings row.
    ViewSettings(usize),
    /// Choose one `Open with` row.
    OpenWith(usize),
}

/// Attach the click and hover handlers of one chooser row.
fn attach_overlay_row_events(
    line: Stateful<Div>,
    action: OverlayRowAction,
    cx: Option<&mut Context<Root>>,
) -> Stateful<Div> {
    let Some(context) = cx else {
        return line;
    };
    let context: &mut Context<Root> = context;
    line.on_click(context.listener(move |root, _: &ClickEvent, window, cx| {
        match action {
            OverlayRowAction::ViewSettings(index) => root.activate_view_settings_row(index),
            OverlayRowAction::OpenWith(index) => root.click_open_with_row(index),
        }
        if root.needs_rebuild() {
            root.rebuild_views(window, cx);
        }
        cx.notify();
    }))
    .on_hover(context.listener(move |root, hovered: &bool, _window, cx| {
        match action {
            OverlayRowAction::ViewSettings(index) => root.hover_view_settings_row(index, *hovered),
            OverlayRowAction::OpenWith(index) => root.hover_open_with_row(index, *hovered),
        }
        cx.notify();
    }))
}

/// One muted note row inside a popover (R-6).
fn open_with_note(style: &ResolvedSection, role: &RoleMetrics, text: &str) -> Div {
    div()
        .px(role.item_padding_x)
        .py(role.item_padding_y)
        .text_color(style.muted)
        .child(text.to_string())
}

/// One app or custom row of the `Open with` chooser (R-6).
fn open_with_line(
    style: &ResolvedSection,
    label: String,
    index: usize,
    cursor_hover: (usize, Option<usize>),
) -> Stateful<Div> {
    let role = LayoutMetrics::for_text_size(style.font.size).role(LayoutRole::Menu);
    let (cursor, hover) = cursor_hover;
    let mut line = div()
        .px(role.item_padding_x)
        .py(role.item_padding_y)
        .child(label.clone());
    if hover == Some(index) {
        line = line.bg(style.hover_bg);
    } else if index == cursor {
        line = line.bg(style.active_bg);
    }
    line.id(("open-with-row", index))
        .role(Role::ListItem)
        .aria_label(label)
}

/// The state of the open conflict-resolution modal (R-6, D-3).
pub(super) struct ConflictModalState {
    /// The structured prompt with the source and target metadata.
    pub(super) prompt: ConflictPrompt,
    /// The command that asked the conflict question.
    pub(super) origin: bower_core::CommandId,
    /// True when the chosen policy applies to every remaining conflict.
    pub(super) apply_all: bool,
    /// The conflict button under the pointer (N-3).
    pub(super) hover: Option<&'static str>,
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
    /// The recent-folder jump overlay (R-2).
    Frecency,
    /// The visual conflict-resolution modal (R-6).
    Conflict,
    /// The staged bulk rename modal (R-7).
    BulkRename,
    /// The view-settings popover of one pane (R-2, R-3, R-13).
    ViewSettings,
    /// The `Open with` desktop-app chooser (R-6).
    OpenWith,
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
        self.reset_menu_state();
        self.dispatcher.reset();
        self.overlay = self.derive_overlay();
    }

    /// Clear the stored context-menu flags and anchor (R-181).
    fn reset_menu_state(&mut self) {
        self.state.menu_open = false;
        self.state.menu_cursor = 0;
        self.menu_target = crate::menu::MenuTarget::PaneEmpty;
        self.menu_anchor = None;
        self.menu_keyboard = false;
        self.menu_width = None;
        self.menu_hover = None;
        self.menu_first = 0;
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
        self.reset_menu_state();
        self.dispatcher.reset();
        self.frecency.open = false;
        self.nav_menu = None;
        if let Some(ui) = self.search.as_mut() {
            ui.menu = None;
        }
        self.conflict = None;
        self.bulk_rename = None;
        self.pending_drop = None;
        self.view_settings = None;
        self.open_with = None;
        self.open_with_pending = false;
        self.open_with_generation = self.open_with_generation.wrapping_add(1);
        *super::preview::lock_value(&self.open_with_slot) = None;
        self.overlay = self.derive_overlay();
    }

    /// The open overlay, read from the state flags (D-59).
    pub(super) fn derive_overlay(&self) -> Overlay {
        if let Some(overlay) = self.derive_modal_overlay() {
            return overlay;
        }
        if let Some(overlay) = self.derive_panel_overlay() {
            return overlay;
        }
        self.derive_aux_overlay().unwrap_or(Overlay::None)
    }

    /// The modal overlays, in priority order (D-59).
    fn derive_modal_overlay(&self) -> Option<Overlay> {
        if self.bulk_rename.is_some() {
            return Some(Overlay::BulkRename);
        }
        if self.conflict.is_some() {
            return Some(Overlay::Conflict);
        }
        if self.search_modal_open() {
            return Some(Overlay::RecursiveSearch);
        }
        if self.search_dialog_open() {
            return Some(Overlay::CurrentSearch);
        }
        if self.input.is_some() {
            return Some(Overlay::Input);
        }
        if self.view_settings.as_ref().is_some_and(|state| state.open) {
            return Some(Overlay::ViewSettings);
        }
        if self.open_with.as_ref().is_some_and(|state| state.open) {
            return Some(Overlay::OpenWith);
        }
        None
    }

    /// The panel overlays, in priority order (D-59).
    fn derive_panel_overlay(&self) -> Option<Overlay> {
        if self.frecency.open {
            return Some(Overlay::Frecency);
        }
        if self.state.menu_open {
            return Some(Overlay::Menu);
        }
        if self.state.palette_open {
            return Some(Overlay::Palette);
        }
        if self.state.tasks_open {
            return Some(Overlay::Tasks);
        }
        if self.state.undo_history_open {
            return Some(Overlay::History);
        }
        if self.state.properties_open {
            return Some(Overlay::Properties);
        }
        if self.state.favorite_files_open {
            return Some(Overlay::FavoriteFiles);
        }
        if !self.state.checksums.is_empty() {
            return Some(Overlay::Checksum);
        }
        None
    }

    /// The hint overlay after the panels (D-59).
    fn derive_aux_overlay(&self) -> Option<Overlay> {
        if !self.dispatcher.pending.is_empty() && self.hint.is_open() {
            return Some(Overlay::Hints);
        }
        None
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
        self.ensure_property_lookup();
        self.refresh_properties_panel();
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
            let (anchor, width) = self.keyboard_menu_geometry();
            self.menu_target = self.keyboard_menu_target();
            self.menu_anchor = Some(anchor);
            self.menu_keyboard = true;
            self.menu_width = width;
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
            _ => self.overlay_element_of_more(cx),
        }
    }

    /// The remaining panel overlays (R-82, D-62).
    fn overlay_element_of_more(&self, cx: Option<&mut Context<Self>>) -> Option<Div> {
        match self.overlay {
            Overlay::Checksum => Some(self.checksum_element(cx)),
            Overlay::Menu => Some(self.menu_element(cx)),
            Overlay::Input => Some(self.input_overlay_element(cx)),
            Overlay::CurrentSearch => Some(self.current_search_element(cx)),
            Overlay::RecursiveSearch => Some(self.recursive_search_element(cx)),
            Overlay::Frecency => Some(self.frecency_overlay_element(cx)),
            Overlay::Conflict => Some(self.conflict_overlay_element(cx)),
            _ => self.overlay_element_of_modal(cx),
        }
    }

    /// The modal overlays (R-82, D-62).
    fn overlay_element_of_modal(&self, cx: Option<&mut Context<Self>>) -> Option<Div> {
        match self.overlay {
            Overlay::BulkRename => Some(self.bulk_rename_overlay_element(cx)),
            Overlay::ViewSettings => Some(self.view_settings_element(cx)),
            Overlay::OpenWith => Some(self.open_with_element(cx)),
            _ => None,
        }
    }

    /// Open the conflict-resolution modal for one structured prompt (R-6).
    pub(super) fn open_conflict_modal(
        &mut self,
        prompt: ConflictPrompt,
        origin: bower_core::CommandId,
    ) {
        self.input = None;
        self.input_origin = None;
        self.input_text.clear();
        self.input_cursor = 0;
        self.input_hover = None;
        self.bulk_rename = None;
        self.conflict = Some(ConflictModalState {
            prompt,
            origin,
            apply_all: false,
            hover: None,
        });
        self.overlay = self.derive_overlay();
        self.stale = true;
    }

    /// Draw the conflict-resolution modal with metadata cards and clickable
    /// buttons (R-6, D-3, N-3).
    fn conflict_overlay_element(&self, cx: Option<&mut Context<Self>>) -> Div {
        let Some(state) = self.conflict.as_ref() else {
            return div();
        };
        let style = resolve_section(&self.theme, SectionId::OverlayInput);
        let metrics = LayoutMetrics::for_text_size(style.font.size);
        let role = metrics.role(LayoutRole::Input);
        let accent = style.accent;
        let text = style.fg;
        let meta = style.muted;
        let prompt = &state.prompt;
        let source = conflict_card_element(
            "Source",
            &prompt.source,
            prompt.source_size,
            prompt.source_mtime,
            &style,
            "conflict-source",
        );
        let target = conflict_card_element(
            "Target",
            &prompt.target,
            prompt.target_size,
            prompt.target_mtime,
            &style,
            "conflict-target",
        );
        let remaining = if prompt.remaining == 1 {
            "1 conflict remaining".to_string()
        } else {
            format!("{} conflicts remaining", prompt.remaining)
        };
        let apply_label = if state.apply_all {
            "Apply to all [x]".to_string()
        } else {
            "Apply to all [ ]".to_string()
        };
        let mut column = panel_element(&style, &role)
            .child(
                div()
                    .text_color(accent)
                    .child("A file with this name already exists"),
            )
            .child(div().text_color(meta).child(remaining))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap(role.control_gap)
                    .child(source)
                    .child(target),
            );
        let mut cx = cx;
        if let Some(context) = cx.as_deref_mut() {
            let apply = self.conflict_button(
                apply_label,
                "Apply to all",
                "conflict-apply-all",
                "a",
                state.apply_all,
                &style,
                &role,
                context,
            );
            let replace = self.conflict_button(
                "Replace".to_string(),
                "Replace",
                "conflict-replace",
                "r",
                true,
                &style,
                &role,
                context,
            );
            let keep = self.conflict_button(
                "Keep Both".to_string(),
                "Keep Both",
                "conflict-keep-both",
                "k",
                false,
                &style,
                &role,
                context,
            );
            let skip = self.conflict_button(
                "Skip".to_string(),
                "Skip",
                "conflict-skip",
                "s",
                false,
                &style,
                &role,
                context,
            );
            let cancel = self.conflict_button(
                NO_LABEL.to_string(),
                NO_LABEL,
                "conflict-cancel",
                "Esc",
                false,
                &style,
                &role,
                context,
            );
            column = column.child(apply).child(
                div()
                    .flex()
                    .flex_row()
                    .gap(role.control_gap)
                    .child(replace)
                    .child(keep)
                    .child(skip)
                    .child(cancel),
            );
        } else {
            column = column
                .child(div().text_color(text).child(apply_label))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .gap(role.control_gap)
                        .child(
                            div()
                                .px(role.button_padding_x)
                                .py(role.button_padding_y)
                                .child("Replace"),
                        )
                        .child(
                            div()
                                .px(role.button_padding_x)
                                .py(role.button_padding_y)
                                .child("Keep Both"),
                        )
                        .child(
                            div()
                                .px(role.button_padding_x)
                                .py(role.button_padding_y)
                                .child("Skip"),
                        )
                        .child(
                            div()
                                .px(role.button_padding_x)
                                .py(role.button_padding_y)
                                .child(NO_LABEL),
                        ),
                );
        }
        overlay_layer(column, role.width_share, cx)
    }

    /// Draw the bulk rename modal with live rows, transforms, preview,
    /// collision warning, and clickable controls (R-7, N-3).
    fn bulk_rename_overlay_element(&self, cx: Option<&mut Context<Self>>) -> Div {
        let Some(state) = self.bulk_rename.as_ref() else {
            return div();
        };
        let style = resolve_section(&self.theme, SectionId::OverlayPanel);
        let metrics = LayoutMetrics::for_text_size(style.font.size);
        let role = metrics.role(LayoutRole::SearchModal);
        let button_style = resolve_section(&self.theme, SectionId::OverlayInput);
        let button_metrics = LayoutMetrics::for_text_size(button_style.font.size);
        let button_role = button_metrics.role(LayoutRole::Input);
        let field_style = resolve_section(&self.theme, SectionId::OverlayInput);
        let field_metrics = LayoutMetrics::for_text_size(field_style.font.size);
        let field_role = field_metrics.role(LayoutRole::InputField);
        let accent = style.accent;
        let meta = style.muted;
        let text = style.fg;
        let mut cx = cx;
        let separator = || div().h(style.separator.height).bg(style.separator.color);
        let mut column = panel_element(&style, &role).child(
            div()
                .flex()
                .flex_col()
                .gap(role.gap)
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_color(accent)
                                .text_size(px(style.heading_size))
                                .child("Bulk rename"),
                        )
                        .child(
                            div()
                                .text_color(meta)
                                .child(format!("{} items", state.form.rows.len())),
                        ),
                )
                .child(
                    div()
                        .text_color(meta)
                        .child("Edit names inline or apply a replace/template transform"),
                ),
        );
        column = column.child(separator());
        let mut rows = div()
            .flex()
            .flex_col()
            .gap(role.item_gap)
            .px(role.item_padding_x)
            .py(role.item_padding_y)
            .bg(field_style.bg)
            .border(field_style.border.width)
            .border_color(field_style.border.color)
            .rounded(style.radius);
        for index in state.visible_rows() {
            let row = &state.form.rows[index];
            let editing = state.edit.is_some() && state.form.cursor == index;
            let mut line = div()
                .flex()
                .flex_row()
                .items_center()
                .gap(role.item_gap)
                .px(role.item_padding_x)
                .py(role.item_padding_y)
                .rounded(style.radius)
                .child(
                    div()
                        .flex_1()
                        .truncate()
                        .text_color(meta)
                        .child(row.old.clone()),
                )
                .child(div().text_color(accent).child("→"));
            if editing {
                let text = state.edit.as_deref().unwrap_or("");
                let chars: Vec<char> = text.chars().collect();
                let cursor = state.edit_cursor.min(chars.len());
                let before: String = chars[..cursor].iter().collect();
                let after: String = chars[cursor..].iter().collect();
                let field = section_field_element(
                    div().flex().flex_row().items_center().flex_1(),
                    &field_style,
                    &field_role,
                )
                .child(div().child(before))
                .child(section_caret_element(&field_style))
                .child(div().child(after))
                .id(("bulk-rename-edit", index))
                .role(Role::TextInput)
                .aria_label("New name")
                .test_support();
                line = line.child(field);
            } else {
                line = line.child(
                    div()
                        .flex_1()
                        .truncate()
                        .text_color(text)
                        .child(row.new.clone()),
                );
            }
            if index == state.form.cursor {
                line = line.bg(style.active_bg);
            } else if state.hover == Some(BulkRenameControl::Row(index)) {
                line = line.bg(style.hover_bg);
            }
            let row_label = format!("{} -> {}", row.old, row.new);
            let mut line = line
                .id(("bulk-rename-row", index))
                .role(Role::ListItem)
                .aria_label(row_label)
                .test_support();
            if let Some(context) = cx.as_deref_mut() {
                let context: &mut Context<Self> = context;
                line = line
                    .on_click(
                        context.listener(move |root, event: &ClickEvent, window, cx| {
                            root.click_bulk_rename_row(index, event.click_count() >= 2);
                            if root.needs_rebuild() {
                                root.rebuild_views(window, cx);
                            }
                            cx.notify();
                        }),
                    )
                    .on_hover(context.listener(move |root, hovered: &bool, _window, cx| {
                        root.hover_bulk_rename_control(BulkRenameControl::Row(index), *hovered);
                        cx.notify();
                    }));
            }
            rows = rows.child(line);
        }
        column = column.child(rows).child(separator());
        let find_focused = state.field == BulkRenameField::Find;
        let find_cursor = state.field_cursor_position(find_focused);
        let find_field = self.bulk_rename_field_element(
            "Find",
            "bulk-rename-find",
            &state.find,
            find_cursor,
            find_focused,
            BulkRenameControl::Find,
            &style,
            &field_style,
            &field_role,
            cx.as_deref_mut(),
        );
        column = column.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(role.item_gap)
                .px(role.item_padding_x)
                .py(role.item_padding_y)
                .child(
                    div()
                        .text_color(if find_focused { accent } else { meta })
                        .child("Find"),
                )
                .child(find_field),
        );
        let replace_focused = state.field == BulkRenameField::Replace;
        let replace_cursor = state.field_cursor_position(replace_focused);
        let replace_field = self.bulk_rename_field_element(
            "Replace",
            "bulk-rename-replace",
            &state.replace,
            replace_cursor,
            replace_focused,
            BulkRenameControl::Replace,
            &style,
            &field_style,
            &field_role,
            cx.as_deref_mut(),
        );
        column = column.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(role.item_gap)
                .px(role.item_padding_x)
                .py(role.item_padding_y)
                .child(
                    div()
                        .text_color(if replace_focused { accent } else { meta })
                        .child("Replace"),
                )
                .child(replace_field),
        );
        let template_focused = state.field == BulkRenameField::Template;
        let template_cursor = state.field_cursor_position(template_focused);
        let template_field = self.bulk_rename_field_element(
            "Template",
            "bulk-rename-template",
            &state.template,
            template_cursor,
            template_focused,
            BulkRenameControl::Template,
            &style,
            &field_style,
            &field_role,
            cx.as_deref_mut(),
        );
        column = column.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(role.item_gap)
                .px(role.item_padding_x)
                .py(role.item_padding_y)
                .child(
                    div()
                        .text_color(if template_focused { accent } else { meta })
                        .child("Template"),
                )
                .child(template_field),
        );
        column = column.child(
            div()
                .text_color(meta)
                .px(role.item_padding_x)
                .child("Use {{n}} or {{n:03}} with {{stem}} and {{ext}} in Template".to_string()),
        );
        column = column.child(separator());
        let preview = state.form.preview();
        let mut preview_box = div()
            .flex()
            .flex_col()
            .gap(role.item_gap)
            .px(role.item_padding_x)
            .py(role.item_padding_y)
            .bg(field_style.bg)
            .border(field_style.border.width)
            .border_color(field_style.border.color)
            .rounded(style.radius)
            .child(div().text_color(meta).child("Preview"));
        if preview.is_empty() {
            preview_box = preview_box.child(div().text_color(meta).child("No changes"));
        } else {
            let total = preview.len();
            for (index, line) in preview
                .into_iter()
                .take(super::bulk_rename::BULK_RENAME_WINDOW)
                .enumerate()
            {
                preview_box = preview_box.child(
                    div()
                        .text_color(text)
                        .child(line)
                        .id(("bulk-rename-preview", index))
                        .test_support(),
                );
            }
            if total > super::bulk_rename::BULK_RENAME_WINDOW {
                preview_box = preview_box.child(div().text_color(meta).child(format!(
                    "… {} more",
                    total - super::bulk_rename::BULK_RENAME_WINDOW
                )));
            }
        }
        column = column.child(preview_box);
        if state.form.has_collisions() {
            column = column.child(
                div()
                    .text_color(style.danger)
                    .px(role.item_padding_x)
                    .py(role.item_padding_y)
                    .child("Name collision: two rows share the same target")
                    .id("bulk-rename-collision")
                    .aria_label("Name collision")
                    .test_support(),
            );
        }
        let regex_label = if state.regex {
            "Regex: on".to_string()
        } else {
            "Regex: off".to_string()
        };
        column = column.child(separator());
        if let Some(context) = cx.as_deref_mut() {
            let regex = self.bulk_rename_button(
                regex_label,
                "Regex",
                "bulk-rename-regex",
                BulkRenameControl::Regex,
                state.regex,
                &button_style,
                &button_role,
                context,
            );
            let apply = self.bulk_rename_button(
                "Apply".to_string(),
                "Apply",
                "bulk-rename-apply",
                BulkRenameControl::Apply,
                true,
                &button_style,
                &button_role,
                context,
            );
            let editor = self.bulk_rename_button(
                "Open in $EDITOR".to_string(),
                "Open in $EDITOR",
                "bulk-rename-editor",
                BulkRenameControl::Editor,
                false,
                &button_style,
                &button_role,
                context,
            );
            let cancel = self.bulk_rename_button(
                NO_LABEL.to_string(),
                NO_LABEL,
                "bulk-rename-cancel",
                BulkRenameControl::Cancel,
                false,
                &button_style,
                &button_role,
                context,
            );
            let buttons = div()
                .flex()
                .flex_row()
                .gap(role.control_gap)
                .child(apply)
                .child(editor)
                .child(cancel);
            column = column.child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(regex)
                    .child(buttons),
            );
        } else {
            column = column.child(
                div()
                    .flex()
                    .flex_row()
                    .justify_between()
                    .child(regex_label)
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .gap(role.control_gap)
                            .child("Apply")
                            .child("Open in $EDITOR")
                            .child(NO_LABEL),
                    ),
            );
        }
        if let Some(context) = cx.as_deref_mut() {
            let context: &mut Context<Self> = context;
            column = column.on_scroll(context.listener(
                move |root, event: &ScrollEvent, _window, cx| {
                    cx.stop_propagation();
                    root.scroll_bulk_rename_wheel(event.delta);
                    cx.notify();
                },
            ));
        }
        overlay_layer(column, role.width_share, cx)
    }

    /// Build one clickable transform field of the bulk rename modal (R-7).
    #[allow(clippy::too_many_arguments)]
    fn bulk_rename_field_element(
        &self,
        label: &'static str,
        id: &'static str,
        value: &str,
        cursor: usize,
        focused: bool,
        control: BulkRenameControl,
        style: &ResolvedSection,
        field_style: &ResolvedSection,
        field_role: &RoleMetrics,
        cx: Option<&mut Context<Self>>,
    ) -> impl IntoElement + use<> {
        let chars: Vec<char> = value.chars().collect();
        let cursor = cursor.min(chars.len());
        let before: String = chars[..cursor].iter().collect();
        let after: String = chars[cursor..].iter().collect();
        let hovered = self.bulk_rename.as_ref().and_then(|state| state.hover) == Some(control);
        let mut field = section_field_element(
            div().flex().flex_row().items_center().flex_1(),
            field_style,
            field_role,
        )
        .child(div().child(before));
        if focused {
            field = field.child(section_caret_element(field_style));
        }
        field = field.child(div().child(after));
        let mut field = field.id(id).role(Role::TextInput).aria_label(label);
        if hovered && !focused {
            field = field.bg(style.hover_bg);
        }
        if let Some(context) = cx {
            let context: &mut Context<Self> = context;
            field = field
                .on_click(context.listener(move |root, _: &ClickEvent, _window, cx| {
                    root.click_bulk_rename_control(control);
                    cx.notify();
                }))
                .on_hover(context.listener(move |root, hovered: &bool, _window, cx| {
                    root.hover_bulk_rename_control(control, *hovered);
                    cx.notify();
                }));
        }
        field.test_support()
    }

    /// Build one clickable conflict-modal button (R-6, N-3).
    #[allow(clippy::too_many_arguments)]
    fn conflict_button(
        &self,
        label: String,
        aria: &'static str,
        id: &'static str,
        key: &'static str,
        accent: bool,
        style: &ResolvedSection,
        role: &RoleMetrics,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let colour = if accent { style.accent } else { style.fg };
        let hovered = self.conflict.as_ref().and_then(|state| state.hover) == Some(id);
        let background = if hovered {
            style.hover_bg
        } else {
            style.active_bg
        };
        div()
            .px(role.button_padding_x)
            .py(role.button_padding_y)
            .bg(background)
            .text_color(colour)
            .child(label)
            .id(id)
            .role(Role::Button)
            .aria_label(aria)
            .on_click(cx.listener(move |root, _: &ClickEvent, window, cx| {
                root.conflict_button_key(key, window, cx);
            }))
            .on_hover(cx.listener(move |root, hovered: &bool, _window, cx| {
                root.hover_conflict_button(id, *hovered);
                cx.notify();
            }))
            .test_support()
    }

    /// Build one clickable bulk-rename modal button (R-7, N-3).
    #[allow(clippy::too_many_arguments)]
    fn bulk_rename_button(
        &self,
        label: String,
        aria: &'static str,
        id: &'static str,
        control: BulkRenameControl,
        accent: bool,
        style: &ResolvedSection,
        role: &RoleMetrics,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let colour = if accent { style.accent } else { style.fg };
        let hovered = self.bulk_rename.as_ref().and_then(|state| state.hover) == Some(control);
        let background = if hovered {
            style.hover_bg
        } else {
            style.active_bg
        };
        div()
            .px(role.button_padding_x)
            .py(role.button_padding_y)
            .bg(background)
            .text_color(colour)
            .child(label)
            .id(id)
            .role(Role::Button)
            .aria_label(aria)
            .on_click(cx.listener(move |root, _: &ClickEvent, window, cx| {
                root.click_bulk_rename_control(control);
                if root.needs_rebuild() {
                    root.rebuild_views(window, cx);
                }
                cx.notify();
            }))
            .on_hover(cx.listener(move |root, hovered: &bool, _window, cx| {
                root.hover_bulk_rename_control(control, *hovered);
                cx.notify();
            }))
            .test_support()
    }

    /// Run one conflict button key and apply the result (R-6).
    fn conflict_button_key(
        &mut self,
        key: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let now = Instant::now();
        self.note_search_activity(now);
        let _ = self.conflict_key(key);
        self.sync_prewarm_change(now);
        if self.needs_rebuild() {
            self.rebuild_views(window, cx);
        }
        cx.notify();
    }

    /// Set the conflict button under the pointer (N-3).
    pub(super) fn hover_conflict_button(&mut self, id: &'static str, hovered: bool) {
        let Some(state) = self.conflict.as_mut() else {
            return;
        };
        if hovered {
            state.hover = Some(id);
        } else if state.hover == Some(id) {
            state.hover = None;
        }
    }

    /// The recent-folder overlay with its filter field and pointer rows
    /// (R-2).
    fn frecency_overlay_element(&self, mut cx: Option<&mut Context<Self>>) -> Div {
        let style = resolve_section(&self.theme, SectionId::OverlayPanel);
        let metrics = LayoutMetrics::for_text_size(style.font.size);
        let role = metrics.role(LayoutRole::FavoriteFiles);
        let meta = style.muted;
        let cursor = style.active_bg;
        let hover = style.hover_bg;
        let field_style = resolve_section(&self.theme, SectionId::OverlayInput);
        let field_metrics = LayoutMetrics::for_text_size(field_style.font.size);
        let field_role = field_metrics.role(LayoutRole::InputField);
        let mut column = panel_element(&style, &role);
        column = column.child(
            div()
                .flex()
                .flex_row()
                .gap(role.item_gap)
                .text_color(meta)
                .child("Recent folders")
                .child(format!("{} rows", self.frecency.rows.len())),
        );
        let query_chars: Vec<char> = self.frecency.query.chars().collect();
        let query_cursor = query_chars.len();
        let before: String = query_chars[..query_cursor].iter().collect();
        let field = section_field_element(
            div().flex().flex_row().items_center().w_full(),
            &field_style,
            &field_role,
        )
        .child(div().child(before))
        .child(section_caret_element(&field_style));
        column = column.child(
            field
                .id("frecency-filter")
                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                    cx.stop_propagation();
                })
                .test_support(),
        );
        if self.frecency.rows.is_empty() {
            column = column.child(
                div()
                    .px(role.item_padding_x)
                    .py(role.item_padding_y)
                    .text_color(meta)
                    .child("No recent folders"),
            );
        } else {
            let start = self.frecency.scroll;
            let end =
                (start + super::frecency::FRECENCY_VISIBLE_ROWS).min(self.frecency.rows.len());
            for index in start..end {
                let row = &self.frecency.rows[index];
                let mut line = div()
                    .flex()
                    .flex_row()
                    .gap(role.item_gap)
                    .px(role.item_padding_x)
                    .py(role.item_padding_y)
                    .child(row.path.to_string_lossy().into_owned());
                if index == self.frecency.cursor {
                    line = line.bg(cursor);
                } else if self.frecency.hover == Some(index) {
                    line = line.bg(hover);
                }
                if let Some(context) = cx.as_mut() {
                    let context: &mut Context<Self> = context;
                    column = column.child(
                        line.id(("frecency-row", index))
                            .role(Role::ListItem)
                            .on_click(context.listener(move |root, _: &ClickEvent, window, cx| {
                                root.click_frecency_row(index);
                                if root.needs_rebuild() {
                                    root.rebuild_views(window, cx);
                                }
                                cx.notify();
                            }))
                            .on_hover(context.listener(move |root, hovered: &bool, _window, cx| {
                                root.hover_frecency_row(index, *hovered);
                                cx.notify();
                            }))
                            .on_mouse_down(
                                MouseButton::Right,
                                context.listener(
                                    move |root, event: &MouseDownEvent, _window, cx| {
                                        cx.stop_propagation();
                                        root.right_click_frecency_row(
                                            index,
                                            (event.position.x.as_f32(), event.position.y.as_f32()),
                                        );
                                        cx.notify();
                                    },
                                ),
                            )
                            .test_support(),
                    );
                } else {
                    column = column.child(line);
                }
            }
        }
        if let Some(context) = cx.as_mut() {
            let context: &mut Context<Self> = context;
            column = column.on_scroll(context.listener(
                move |root, event: &ScrollEvent, _window, cx| {
                    cx.stop_propagation();
                    if root.scroll_frecency_wheel(event.delta) {
                        cx.notify();
                    }
                },
            ));
        }
        overlay_layer(column, role.width_share, cx)
    }

    /// The small navigation context menu over the panes (R-1, R-2).
    pub(super) fn nav_menu_element_for(&self, cx: &mut Context<Self>) -> Option<Div> {
        if let Some(menu) = self.search.as_ref().and_then(|ui| ui.menu.as_ref()) {
            return Some(self.search_menu_element_for(menu, cx));
        }
        let menu = self.nav_menu.as_ref()?;
        let style = resolve_section(&self.theme, SectionId::OverlayMenu);
        let metrics = LayoutMetrics::for_text_size(style.font.size);
        let role = metrics.role(LayoutRole::Menu);
        let cursor = style.active_bg;
        let hover = style.hover_bg;
        let mut column = panel_element(&style, &role).min_w(role.min_width);
        for (index, action) in menu.actions().iter().enumerate() {
            let mut line = div()
                .px(role.item_padding_x)
                .py(role.item_padding_y)
                .child(action.label());
            if index == menu.cursor {
                line = line.bg(cursor);
            } else if menu.hover == Some(index) {
                line = line.bg(hover);
            }
            column = column.child(
                line.id(("nav-menu-row", index))
                    .on_click(cx.listener(move |root, _: &ClickEvent, window, cx| {
                        cx.stop_propagation();
                        root.click_nav_menu_row(index);
                        if root.needs_rebuild() {
                            root.rebuild_views(window, cx);
                        }
                        cx.notify();
                    }))
                    .on_hover(cx.listener(move |root, hovered: &bool, _window, cx| {
                        root.hover_nav_menu_row(index, *hovered);
                        cx.notify();
                    }))
                    .test_support(),
            );
        }
        let anchor = menu.anchor;
        let anchored_menu = anchored()
            .position(point(px(anchor.0), px(anchor.1)))
            .snap_to_window_with_margin(px(crate::menu::MENU_WINDOW_MARGIN))
            .child(stop_pointer(column).id("nav-menu-panel").test_support());
        let layer = div()
            .absolute()
            .top(px(0.0))
            .left(px(0.0))
            .w_full()
            .h_full()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|root, _: &MouseDownEvent, _window, cx| {
                    root.close_nav_menu();
                    cx.notify();
                }),
            )
            .child(deferred(anchored_menu));
        Some(layer)
    }

    /// The search result context menu layer (R-10, N-3).
    fn search_menu_element_for(&self, menu: &SearchMenu, cx: &mut Context<Self>) -> Div {
        let style = resolve_section(&self.theme, SectionId::OverlayMenu);
        let metrics = LayoutMetrics::for_text_size(style.font.size);
        let role = metrics.role(LayoutRole::Menu);
        let cursor = style.active_bg;
        let hover = style.hover_bg;
        let mut column = panel_element(&style, &role).min_w(role.min_width);
        for (index, action) in menu.actions().iter().enumerate() {
            let mut line = div()
                .px(role.item_padding_x)
                .py(role.item_padding_y)
                .child(action.label());
            if index == menu.cursor {
                line = line.bg(cursor);
            } else if menu.hover == Some(index) {
                line = line.bg(hover);
            }
            column = column.child(
                line.id(("search-menu-row", index))
                    .on_click(cx.listener(move |root, _: &ClickEvent, window, cx| {
                        cx.stop_propagation();
                        root.click_search_menu_row(index);
                        if root.needs_rebuild() {
                            root.rebuild_views(window, cx);
                        }
                        cx.notify();
                    }))
                    .on_hover(cx.listener(move |root, hovered: &bool, _window, cx| {
                        root.hover_search_menu_row(index, *hovered);
                        cx.notify();
                    }))
                    .test_support(),
            );
        }
        let anchor = menu.anchor;
        let anchored_menu = anchored()
            .position(point(px(anchor.0), px(anchor.1)))
            .snap_to_window_with_margin(px(crate::menu::MENU_WINDOW_MARGIN))
            .child(stop_pointer(column).id("search-menu-panel").test_support());
        div()
            .absolute()
            .top(px(0.0))
            .left(px(0.0))
            .w_full()
            .h_full()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|root, _: &MouseDownEvent, _window, cx| {
                    cx.stop_propagation();
                    root.close_search_menu();
                    cx.notify();
                }),
            )
            .child(deferred(anchored_menu))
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

/// Apply the resolved body font size, family, and weight to one element
/// (D-258).
pub(super) fn apply_font(element: Div, style: &ResolvedSurface) -> Div {
    let mut element = element.text_size(px(style.font.size));
    if let Some(family) = &style.font.family {
        element = element.font_family(family.clone());
    }
    if let Some(weight) = style.font.weight {
        element = element.font_weight(FontWeight(weight));
    }
    element
}

/// Apply the resolved body font of one section to an element.
fn apply_section_font(element: Div, style: &ResolvedSection) -> Div {
    let mut element = element.text_size(px(style.font.size));
    if let Some(family) = &style.font.family {
        element = element.font_family(family.clone());
    }
    if let Some(weight) = style.font.weight {
        element = element.font_weight(FontWeight(weight));
    }
    element
}

/// True when a surface override sets a border key (D-255, R-256).
///
/// A surface that draws no border with the shipped theme keeps the old look
/// until a theme sets a border value on it.
fn main_section<'a>(
    theme: &'a Theme,
    surface: &str,
) -> Option<&'a bower_config::theme::SectionStyle> {
    if ["window", "picker_window"].contains(&surface) {
        return Some(&theme.window);
    }
    if ["sidebar", "picker_places"].contains(&surface) {
        return Some(&theme.sidebar.base);
    }
    if surface == "tabbar" {
        return Some(&theme.main.tabbar);
    }
    if ["pane_header", "picker_path"].contains(&surface) {
        return Some(&theme.main.header);
    }
    if ["pane", "pane_empty", "drag", "picker_entries"].contains(&surface) {
        return Some(&theme.main.pane);
    }
    if ["status", "prompt"].contains(&surface) {
        return Some(&theme.main.status);
    }
    None
}

fn overlay_section<'a>(
    theme: &'a Theme,
    surface: &str,
) -> Option<&'a bower_config::theme::SectionStyle> {
    if surface == "menu" {
        return Some(&theme.overlay.menu);
    }
    if ["input", "input_field", "search_bar", "search_field"].contains(&surface) {
        return Some(&theme.overlay.input);
    }
    if ["notices", "picker_messages"].contains(&surface) {
        return Some(&theme.overlay.notice);
    }
    if [
        "picker_filter",
        "picker_choices",
        "picker_save",
        "picker_new_folder",
        "picker_dialog",
    ]
    .contains(&surface)
    {
        return Some(&theme.picker);
    }
    None
}

fn section_by_surface<'a>(
    theme: &'a Theme,
    surface: &str,
) -> &'a bower_config::theme::SectionStyle {
    main_section(theme, surface)
        .or_else(|| overlay_section(theme, surface))
        .unwrap_or(&theme.overlay.panel)
}

fn surface_parent<'a>(
    theme: &'a Theme,
    surface: &str,
) -> Option<&'a bower_config::theme::SectionStyle> {
    if [
        "pane_header",
        "picker_path",
        "pane",
        "pane_empty",
        "drag",
        "picker_entries",
        "tabbar",
        "status",
        "prompt",
    ]
    .contains(&surface)
    {
        return Some(&theme.main.base);
    }
    if [
        "menu",
        "input",
        "input_field",
        "search_bar",
        "search_field",
        "notices",
        "picker_messages",
    ]
    .contains(&surface)
    {
        return Some(&theme.overlay.base);
    }
    None
}

fn border_key_set(style: &bower_config::theme::SectionStyle) -> bool {
    style.border_width.is_some() || style.border_color.is_some()
}

pub(super) fn border_override_set(theme: &Theme, surface: &str) -> bool {
    border_key_set(section_by_surface(theme, surface))
        || surface_parent(theme, surface).is_some_and(border_key_set)
}

/// The border and shadow shell of a keyboard-opened context-menu card.
fn menu_card_element(style: &ResolvedSection) -> Div {
    let card = div()
        .flex()
        .flex_col()
        .bg(style.bg)
        .border(style.border.width)
        .border_color(style.border.color)
        .rounded(style.radius)
        .opacity(style.opacity)
        .shadow(style.shadow.boxes.clone())
        .text_color(style.fg);
    apply_section_font(card, style)
}

/// Build one panel from its resolved section and role (D-62, D-255).
fn panel_element(style: &ResolvedSection, role: &RoleMetrics) -> Div {
    let panel = div()
        .flex()
        .flex_col()
        .gap(role.gap)
        .px(role.padding_x)
        .py(role.padding_y)
        .bg(style.bg)
        .border(style.border.width)
        .border_color(style.border.color)
        .rounded(style.radius)
        .opacity(style.opacity)
        .shadow(style.shadow.boxes.clone())
        .text_color(style.fg);
    apply_section_font(panel, style)
}

/// Build the legacy panel of one flat surface for the shared render helpers.
fn legacy_panel_element(style: &ResolvedSurface) -> Div {
    let panel = div()
        .flex()
        .flex_col()
        .gap(style.shape.gap)
        .px(style.shape.padding_x)
        .py(style.shape.padding_y)
        .bg(style.bg)
        .border(style.border.width)
        .border_color(style.border.color)
        .rounded(style.radius)
        .opacity(style.opacity)
        .shadow(style.shadow.boxes.clone())
        .text_color(style.fg);
    apply_font(panel, style)
}

/// Style one text field from its resolved section and role (R-257, R-258).
fn section_field_element(field: Div, style: &ResolvedSection, role: &RoleMetrics) -> Div {
    let field = field
        .min_h(role.min_height)
        .px(role.padding_x)
        .py(role.padding_y)
        .bg(style.bg)
        .border(style.border.width)
        .border_color(style.border.color)
        .rounded(style.radius)
        .opacity(style.opacity)
        .shadow(style.shadow.boxes.clone())
        .text_color(style.fg);
    apply_section_font(field, style)
}

/// Style one text field from its resolved flat surface (R-257, R-258).
pub(super) fn field_element(field: Div, style: &ResolvedSurface) -> Div {
    let field = field
        .min_h(style.shape.min_height)
        .px(style.shape.padding_x)
        .py(style.shape.padding_y)
        .bg(style.bg)
        .border(style.border.width)
        .border_color(style.border.color)
        .rounded(style.radius)
        .opacity(style.opacity)
        .shadow(style.shadow.boxes.clone())
        .text_color(style.fg);
    apply_font(field, style)
}

/// The caret box of one resolved section (R-258).
fn section_caret_element(style: &ResolvedSection) -> Div {
    div()
        .w(style.caret.width)
        .h(style.caret.height)
        .bg(style.caret.color)
}

/// The caret box of one text field (R-258).
pub(super) fn caret_element(style: &ResolvedSurface) -> Div {
    div()
        .w(style.caret.width)
        .h(style.caret.height)
        .bg(style.caret.color)
}

impl Root {
    /// Build one panel from a flat surface that the caller resolved one time
    /// (D-255).
    pub(super) fn panel_with(&self, style: &ResolvedSurface) -> Div {
        legacy_panel_element(style)
    }

    /// The hint panel near the bottom of the pane column (R-67).
    fn hint_element(&self, cx: Option<&mut Context<Self>>) -> Div {
        let style = resolve_section(&self.theme, SectionId::OverlayPanel);
        let metrics = LayoutMetrics::for_text_size(style.font.size);
        let role = metrics.role(LayoutRole::Hint);
        let accent = style.accent;
        let text = style.fg;
        let quiet = style.muted;
        let mut column = panel_element(&style, &role);
        for row in &self.hint.rows {
            // A command that cannot run now draws dim (R-95).
            let key_colour = if row.disabled { quiet } else { accent };
            let title_colour = if row.disabled { quiet } else { text };
            column = column.child(
                div()
                    .flex()
                    .flex_row()
                    .gap(role.item_gap)
                    .child(
                        div()
                            .w(role.key_width)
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
        overlay_layer(column, role.width_share, cx)
    }

    /// The palette at the top of the pane column (R-42).
    fn palette_element(&self, mut cx: Option<&mut Context<Self>>) -> Div {
        let style = resolve_section(&self.theme, SectionId::OverlayPanel);
        let metrics = LayoutMetrics::for_text_size(style.font.size);
        let role = metrics.role(LayoutRole::Palette);
        let accent = style.accent;
        let cursor = style.active_bg;
        let hover = style.hover_bg;
        let meta = style.muted;
        let mut column = panel_element(&style, &role);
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
                .gap(role.item_gap)
                .text_color(meta)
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
            let absolute = self.palette.first + index;
            let mut line = div()
                .flex()
                .flex_row()
                .gap(role.item_gap)
                .px(role.item_padding_x)
                .py(role.item_padding_y)
                .child(div().child(row.title.clone()))
                .child(div().text_color(meta).child(row.group.label()));
            if absolute == self.palette.cursor {
                line = line.bg(cursor);
            } else if self.palette.hover == Some(absolute) {
                line = line.bg(hover);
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
                        .on_hover(context.listener(move |root, hovered: &bool, _window, cx| {
                            root.hover_palette_row(absolute, *hovered);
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
        overlay_layer(column, role.width_share, cx)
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
        let style = resolve_section(&self.theme, SectionId::OverlayPanel);
        let metrics = LayoutMetrics::for_text_size(style.font.size);
        let role = metrics.role(LayoutRole::FavoriteFiles);
        let meta = style.muted;
        let cursor = style.active_bg;
        let total = self.favorite_files.rows.len();
        let mut column = panel_element(&style, &role);
        let mut header = div()
            .flex()
            .flex_row()
            .gap(role.item_gap)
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
            column = column.child(
                div()
                    .px(role.item_padding_x)
                    .py(role.item_padding_y)
                    .text_color(meta)
                    .child(EMPTY_ROW),
            );
        } else {
            for (offset, row) in self.favorite_files.window().iter().enumerate() {
                let index = self.favorite_files.first + offset;
                let mut line = div()
                    .flex()
                    .flex_row()
                    .gap(role.item_gap)
                    .px(role.item_padding_x)
                    .py(role.item_padding_y)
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
        overlay_layer(column, role.width_share, cx)
    }

    /// The item header of one keyboard-opened sidebar context menu (R-181).
    fn menu_keyboard_header(&self) -> Option<(String, crate::gpui_prelude::assets::IconName)> {
        if !self.menu_keyboard {
            return None;
        }
        if !matches!(
            self.menu_target,
            crate::menu::MenuTarget::SidebarFixed
                | crate::menu::MenuTarget::SidebarDevice
                | crate::menu::MenuTarget::SidebarServer
                | crate::menu::MenuTarget::SidebarFolder
                | crate::menu::MenuTarget::SidebarFile
                | crate::menu::MenuTarget::SidebarMore
        ) {
            return None;
        }
        let place = self.state.sidebar.current()?;
        let icon = if place.kind == bower_core::PlaceKind::FavoriteFile {
            let name = place
                .at
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| place.name.clone());
            crate::icons::file_name_icon(&name)
        } else {
            crate::icons::place_icon(&place.icon)
        };
        Some((place.name.clone(), icon))
    }

    /// The card shell and header of the keyboard sidebar menu (R-10).
    fn menu_card(&self, style: &ResolvedSection, role: &RoleMetrics) -> Div {
        let Some((title, icon)) = self.menu_keyboard_header() else {
            return panel_element(style, role).min_w(role.min_width);
        };
        let width = self
            .menu_width
            .map(|width| width.max(role.min_width.as_f32()));
        let card = match width {
            Some(width) => menu_card_element(style).w(px(width)),
            None => menu_card_element(style).min_w(role.min_width),
        };
        let header = self.menu_header_row(role, &title, icon);
        let divider = div()
            .w_full()
            .h(style.separator.height)
            .bg(style.separator.color);
        card.child(header).child(divider)
    }

    /// The highlighted item header of one keyboard sidebar menu (R-10).
    fn menu_header_row(
        &self,
        role: &RoleMetrics,
        title: &str,
        icon: crate::gpui_prelude::assets::IconName,
    ) -> AnyElement {
        let sidebar = resolve_section(&self.theme, SectionId::Sidebar);
        let metrics = LayoutMetrics::for_text_size(sidebar.font.size);
        let sidebar_role = metrics.role(LayoutRole::Sidebar);
        let icon_colour = sidebar.icons.sidebar;
        div()
            .flex()
            .flex_row()
            .items_center()
            .w_full()
            .gap(sidebar_role.item_gap)
            .px(role.item_padding_x)
            .py(role.item_padding_y)
            .bg(sidebar.active_bg)
            .border_l(sidebar.border.focus_width)
            .border_color(sidebar.border.focus_color)
            .text_color(sidebar.fg)
            .child(
                div()
                    .flex_shrink_0()
                    .w(sidebar_role.icon_width)
                    .text_size(px(sidebar.icon_size))
                    .text_color(icon_colour)
                    .child(icon),
            )
            .child(div().truncate().child(title.to_string()))
            .id("menu-header")
            .test_support()
            .into_any_element()
    }

    /// The action rows of one open context menu (R-181, R-192).
    fn menu_body(
        &self,
        style: &ResolvedSection,
        role: &RoleMetrics,
        panel_state: &MenuPanel,
        mut cx: Option<&mut Context<Self>>,
    ) -> Div {
        let mut body = div().flex().flex_col().gap(role.gap);
        if self.menu_keyboard_header().is_some() {
            body = body.px(role.padding_x).py(role.padding_y);
        }
        debug_assert!(panel_state.window().len() <= MENU_WINDOW_ROWS);
        for (offset, entry) in panel_state.window().iter().enumerate() {
            let absolute = panel_state.first + offset;
            match entry {
                MenuEntry::Separator => {
                    body = body.child(self.menu_separator(style, absolute));
                }
                MenuEntry::Row(row) => {
                    body =
                        body.child(self.menu_row_element(style, row, absolute, cx.as_deref_mut()));
                }
            }
        }
        body
    }

    /// One separator row of the open context menu (R-181).
    fn menu_separator(&self, style: &ResolvedSection, absolute: usize) -> AnyElement {
        div()
            .h(style.separator.height)
            .mx(style.separator.margin_x)
            .my(style.separator.margin_y)
            .bg(style.separator.color)
            .id(("menu-separator", absolute))
            .test_support()
            .into_any_element()
    }

    /// One interactive action row of the open context menu (R-181).
    fn menu_row_element(
        &self,
        style: &ResolvedSection,
        row: &crate::menu::MenuRow,
        absolute: usize,
        cx: Option<&mut Context<Self>>,
    ) -> AnyElement {
        let role = LayoutMetrics::for_text_size(style.font.size).role(LayoutRole::Menu);
        let cursor = self.state.menu_cursor;
        let mut line = div()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(role.item_gap)
            .px(role.item_padding_x)
            .py(role.item_padding_y)
            .child(div().child(row.title.clone()));
        if let Some(shortcut) = &row.shortcut {
            line = line.child(div().text_color(style.muted).child(shortcut.clone()));
        }
        if absolute == cursor {
            line = line.bg(style.active_bg);
        } else if self.menu_hover == Some(absolute) {
            line = line.bg(style.hover_bg);
        }
        let line = line.id(("menu-row", absolute));
        let Some(context) = cx else {
            return line.test_support().into_any_element();
        };
        line.on_click(context.listener(move |root, _: &ClickEvent, window, cx| {
            root.click_menu_row(absolute);
            if root.needs_rebuild() {
                root.rebuild_views(window, cx);
            }
            cx.notify();
        }))
        .on_hover(context.listener(move |root, hovered: &bool, _window, cx| {
            root.hover_menu_row(absolute, *hovered);
            cx.notify();
        }))
        .test_support()
        .into_any_element()
    }

    /// The anchored context menu in its ten-row window (R-181, R-192).
    fn menu_element(&self, mut cx: Option<&mut Context<Self>>) -> Div {
        let style = resolve_section(&self.theme, SectionId::OverlayMenu);
        let metrics = LayoutMetrics::for_text_size(style.font.size);
        let role = metrics.role(LayoutRole::Menu);
        let panel_state = self.menu_panel();
        let column = self.menu_card(&style, &role);
        let column = column.child(self.menu_body(&style, &role, &panel_state, cx.as_deref_mut()));
        let anchor = self.menu_anchor.unwrap_or((0.0, 0.0));
        let panel = stop_pointer(column)
            .id(("menu-panel", 0usize))
            .test_support();
        anchored_popover_layer(panel, anchor, cx)
    }

    /// The centered yes/no confirm row with two buttons and the `y`/`n` keys
    /// (R-70, R-115).
    fn confirm_element(&self, cx: &mut Context<Self>) -> Div {
        let Some(spec) = &self.input else {
            return div();
        };
        let style = resolve_section(&self.theme, SectionId::OverlayInput);
        let metrics = LayoutMetrics::for_text_size(style.font.size);
        let role = metrics.role(LayoutRole::Input);
        let text = style.fg;
        let delete = self
            .input_origin
            .is_some_and(|id| id.as_str() == "file:delete")
            || self
                .input
                .as_ref()
                .is_some_and(|spec| spec.prompt.starts_with("Permanently delete"));
        let yes_label = if delete { OK_LABEL } else { YES_LABEL };
        let yes = self.input_button(
            InputButton {
                label: yes_label,
                id: "confirm-yes",
                key: "y",
                accent: true,
            },
            &style,
            &role,
            cx,
        );
        let no = self.input_button(
            InputButton {
                label: NO_LABEL,
                id: "confirm-no",
                key: "n",
                accent: false,
            },
            &style,
            &role,
            cx,
        );
        let panel = panel_element(&style, &role)
            .child(div().text_color(text).child(spec.prompt.clone()))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap(role.control_gap)
                    .child(yes)
                    .child(no),
            );
        overlay_layer(panel, role.width_share, Some(cx))
    }

    /// The centered text input row with OK and Cancel buttons (R-70).
    fn text_element(&self, cx: &mut Context<Self>) -> Div {
        let Some(spec) = &self.input else {
            return div();
        };
        let style = resolve_section(&self.theme, SectionId::OverlayInput);
        let metrics = LayoutMetrics::for_text_size(style.font.size);
        let role = metrics.role(LayoutRole::Input);
        let accent = style.accent;
        let buttons = self.text_buttons(&style, &role, &spec.prompt, cx);
        let panel = panel_element(&style, &role)
            .child(div().text_color(accent).child(spec.prompt.clone()))
            .child(self.input_field())
            .child(buttons);
        overlay_layer(panel, role.width_share, Some(cx))
    }

    /// The OK, Cancel, and optional Paste buttons of the text input row (R-70).
    fn text_buttons(
        &self,
        style: &ResolvedSection,
        role: &RoleMetrics,
        prompt: &str,
        cx: &mut Context<Self>,
    ) -> Div {
        let ok = self.input_button(
            InputButton {
                label: OK_LABEL,
                id: "input-ok",
                key: "Enter",
                accent: true,
            },
            style,
            role,
            cx,
        );
        let cancel = self.input_button(
            InputButton {
                label: NO_LABEL,
                id: "input-cancel",
                key: "Esc",
                accent: false,
            },
            style,
            role,
            cx,
        );
        let mut buttons = div()
            .flex()
            .flex_row()
            .gap(role.control_gap)
            .child(ok)
            .child(cancel);
        if !NO_PASTE_PROMPTS.contains(&prompt) {
            buttons = buttons.child(self.input_button(
                InputButton {
                    label: PASTE_LABEL,
                    id: "input-paste",
                    key: "Paste",
                    accent: false,
                },
                style,
                role,
                cx,
            ));
        }
        buttons
    }

    /// Build one clickable input button (R-70).
    fn input_button(
        &self,
        button: InputButton,
        style: &ResolvedSection,
        role: &RoleMetrics,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let colour = if button.accent {
            style.accent
        } else {
            style.fg
        };
        let hovered = self.input_hover == Some(button.id);
        let background = if hovered {
            style.hover_bg
        } else {
            style.active_bg
        };
        div()
            .px(role.button_padding_x)
            .py(role.button_padding_y)
            .bg(background)
            .text_color(colour)
            .child(button.label)
            .id(button.id)
            .role(Role::Button)
            .aria_label(button.label)
            .on_click(cx.listener(move |root, _: &ClickEvent, window, cx| {
                root.input_button_key(button.key, window, cx);
            }))
            .on_hover(cx.listener(move |root, hovered: &bool, _window, cx| {
                root.hover_input_button(button.id, *hovered);
                cx.notify();
            }))
            .test_support()
    }

    /// Set the input button under the pointer (R-70).
    pub(super) fn hover_input_button(&mut self, id: &'static str, hovered: bool) {
        if hovered {
            self.input_hover = Some(id);
        } else if self.input_hover == Some(id) {
            self.input_hover = None;
        }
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
        let style = resolve_section(&self.theme, SectionId::OverlayInput);
        let metrics = LayoutMetrics::for_text_size(style.font.size);
        let role = metrics.role(LayoutRole::InputField);
        let chars: Vec<char> = self.input_text.chars().collect();
        let cursor = self.input_cursor.min(chars.len());
        let before: String = chars[..cursor].iter().collect();
        let after: String = chars[cursor..].iter().collect();
        let field = section_field_element(
            div().flex().flex_row().items_center().w_full(),
            &style,
            &role,
        );
        field
            .child(div().child(before))
            .child(section_caret_element(&style))
            .child(div().child(after))
    }

    /// The input row without the window context (R-70).
    fn input_element(&self) -> Div {
        let Some(spec) = &self.input else {
            return div();
        };
        let style = resolve_section(&self.theme, SectionId::OverlayInput);
        let metrics = LayoutMetrics::for_text_size(style.font.size);
        let role = metrics.role(LayoutRole::Input);
        let mut panel = panel_element(&style, &role)
            .child(div().text_color(style.accent).child(spec.prompt.clone()));
        if !spec.confirm {
            panel = panel.child(self.input_field());
        }
        // Every input row draws in the center of the window (R-70).
        overlay_layer(panel, role.width_share, None)
    }
}

impl Root {
    /// The task list on the right (R-30).
    fn task_element(&self, mut cx: Option<&mut Context<Self>>) -> Div {
        let style = resolve_section(&self.theme, SectionId::OverlayPanel);
        let metrics = LayoutMetrics::for_text_size(style.font.size);
        let role = metrics.role(LayoutRole::Tasks);
        let body = panel_element(&style, &role).child(self.task_panel_element(
            &style,
            &role,
            cx.as_deref_mut(),
        ));
        let panel = stop_pointer(
            div()
                .absolute()
                .right(px(8.0))
                .top(px(24.0))
                .w(relative(role.width_share))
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
    fn task_panel_element(
        &self,
        style: &ResolvedSection,
        role: &RoleMetrics,
        mut cx: Option<&mut Context<Self>>,
    ) -> Div {
        let text_colour = style.fg;
        let cursor_colour = style.active_bg;
        let cancel_colour = style.muted;
        let error_colour = style.danger;
        let mut column = div().flex().flex_col();
        for (index, row) in self.task_panel.rows().into_iter().enumerate() {
            let mut line = div()
                .flex()
                .flex_row()
                .gap(role.control_gap)
                .text_size(px(style.font.size))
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
                            .text_size(px(style.heading_size))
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
                            .text_size(px(style.heading_size))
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
        let style = resolve_section(&self.theme, SectionId::OverlayPanel);
        let metrics = LayoutMetrics::for_text_size(style.font.size);
        let role = metrics.role(LayoutRole::History);
        let cursor = style.active_bg;
        let mut column = panel_element(&style, &role);
        for (index, line) in self.history.lines().iter().enumerate() {
            let mut row = div()
                .px(role.item_padding_x)
                .py(role.item_padding_y)
                .child(line.text.clone());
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
        overlay_layer(column, role.width_share, cx)
    }

    /// The view-settings rows for the open pane (R-2, R-3, R-13).
    pub(super) fn view_settings_rows(&self) -> Vec<ViewSettingsRow> {
        let Some(state) = self.view_settings.as_ref() else {
            return Vec::new();
        };
        let pane = self
            .state
            .active_tab()
            .and_then(|tab| tab.panes.get(&state.pane));
        let mut rows = Vec::new();
        push_details_column_rows(&mut rows, pane);
        push_sort_rows(&mut rows, pane);
        push_toggle_rows(&mut rows, pane);
        rows.push(ViewSettingsRow {
            label: "Light theme",
            checked: self.state.theme_mode == ThemeMode::Light,
            action: ViewSettingsAction::ToggleTheme,
        });
        rows
    }

    /// Run one view-settings row action (R-2, R-3, R-13).
    pub(super) fn activate_view_settings_row(&mut self, index: usize) {
        let Some(pane_id) = self.view_settings.as_ref().map(|state| state.pane) else {
            return;
        };
        let rows = self.view_settings_rows();
        let Some(row) = rows.get(index).copied() else {
            return;
        };
        if let Some(state) = self.view_settings.as_mut() {
            state.cursor = index;
        }
        match row.action {
            ViewSettingsAction::Column(column) => {
                let _ = self.toggle_details_column(pane_id, column);
            }
            ViewSettingsAction::Sort(key) => {
                let _ = self.toggle_sort_key(pane_id, key);
            }
            ViewSettingsAction::Reverse => {
                let _ = self.toggle_sort_reverse(pane_id);
            }
            ViewSettingsAction::DirsFirst => {
                let _ = self.toggle_dirs_first(pane_id);
            }
            ViewSettingsAction::ShowHidden => {
                let _ = self.toggle_show_hidden(pane_id);
            }
            ViewSettingsAction::ToggleTheme => {
                let _ = self.run_command(bower_core::CommandId("view:toggle-theme"), None);
            }
        }
        self.overlay = self.derive_overlay();
        self.stale = true;
    }

    /// Point the view-settings cursor at a hovered row.
    pub(super) fn hover_view_settings_row(&mut self, index: usize, hovered: bool) {
        let count = self.view_settings_rows().len();
        let Some(state) = self.view_settings.as_mut() else {
            return;
        };
        if hovered {
            if count > 0 {
                let index = index.min(count - 1);
                state.cursor = index;
                state.hover = Some(index);
            }
        } else if state.hover == Some(index) {
            state.hover = None;
        }
    }

    /// Draw the anchored view-settings popover (R-2, R-3, R-13).
    fn view_settings_element(&self, mut cx: Option<&mut Context<Self>>) -> Div {
        let Some((cursor, anchor, hover)) = self
            .view_settings
            .as_ref()
            .map(|state| (state.cursor, state.anchor, state.hover))
        else {
            return div();
        };
        let style = resolve_section(&self.theme, SectionId::OverlayMenu);
        let metrics = LayoutMetrics::for_text_size(style.font.size);
        let role = metrics.role(LayoutRole::Menu);
        let rows = self.view_settings_rows();
        let mut column = panel_element(&style, &role).min_w(role.min_width);
        column = column.child(div().text_color(style.accent).child("View settings"));
        for (index, row) in rows.iter().enumerate() {
            let line = self.view_settings_line(&style, row, index, (cursor, hover));
            let action = OverlayRowAction::ViewSettings(index);
            let line = attach_overlay_row_events(line, action, cx.as_deref_mut());
            column = column.child(line.test_support());
        }
        let panel = stop_pointer(column)
            .id("view-settings-panel")
            .test_support();
        anchored_popover_layer(panel, anchor, cx)
    }

    /// One view-settings row before its pointer handlers (R-2, R-3, R-13).
    fn view_settings_line(
        &self,
        style: &ResolvedSection,
        row: &ViewSettingsRow,
        index: usize,
        cursor_hover: (usize, Option<usize>),
    ) -> Stateful<Div> {
        let role = LayoutMetrics::for_text_size(style.font.size).role(LayoutRole::Menu);
        let (cursor, hover) = cursor_hover;
        let mark = if row.checked { "[x]" } else { "[ ]" };
        let mark_colour = if row.checked {
            style.accent
        } else {
            style.muted
        };
        let mut line = padded_row(&role, div())
            .child(div().text_color(mark_colour).child(mark))
            .child(div().child(row.label));
        if hover == Some(index) {
            line = line.bg(style.hover_bg);
        } else if index == cursor {
            line = line.bg(style.active_bg);
        }
        line.id(("view-settings-row", index))
            .role(Role::ListItem)
            .aria_label(row.label)
    }

    /// Draw the `Open with` desktop-app chooser (R-6).
    fn open_with_element(&self, mut cx: Option<&mut Context<Self>>) -> Div {
        let Some((target_label, mime, loading, cursor, hover, labels)) =
            self.open_with.as_ref().map(|state| {
                let target_label = state.target.file_name().map_or_else(
                    || state.target.to_string(),
                    |name| name.to_string_lossy().into_owned(),
                );
                let mut labels: Vec<String> =
                    state.apps.iter().map(|app| app.name.clone()).collect();
                labels.push(CUSTOM_COMMAND_LABEL.to_string());
                (
                    target_label,
                    state.mime.clone(),
                    state.loading,
                    state.cursor,
                    state.hover,
                    labels,
                )
            })
        else {
            return div();
        };
        let style = resolve_section(&self.theme, SectionId::OverlayMenu);
        let metrics = LayoutMetrics::for_text_size(style.font.size);
        let role = metrics.role(LayoutRole::Menu);
        let mut column = panel_element(&style, &role).min_w(role.min_width);
        column = column.child(self.open_with_header(&style, &target_label, &mime, loading));
        for (index, label) in labels.into_iter().enumerate() {
            let line = open_with_line(&style, label, index, (cursor, hover));
            let action = OverlayRowAction::OpenWith(index);
            let line = attach_overlay_row_events(line, action, cx.as_deref_mut());
            column = column.child(line.test_support());
        }
        let panel = stop_pointer(column).id("open-with-panel").test_support();
        let centered = div().flex().items_center().justify_center().child(panel);
        overlay_backdrop(full_window_layer(centered), cx)
    }

    /// The title, MIME, and loading rows of the `Open with` chooser (R-6).
    fn open_with_header(
        &self,
        style: &ResolvedSection,
        target_label: &str,
        mime: &str,
        loading: bool,
    ) -> Div {
        let role = LayoutMetrics::for_text_size(style.font.size).role(LayoutRole::Menu);
        let header = padded_row(&role, div())
            .text_color(style.accent)
            .child("Open with")
            .child(
                div()
                    .text_color(style.muted)
                    .child(target_label.to_string()),
            );
        let mut column = div().flex().flex_col().gap(role.gap).child(header);
        if !mime.is_empty() {
            column = column.child(open_with_note(style, &role, mime));
        }
        if loading {
            column = column.child(open_with_note(style, &role, "Looking for applications…"));
        }
        column
    }

    /// Point the `Open with` cursor at a hovered row (R-6).
    pub(super) fn hover_open_with_row(&mut self, index: usize, hovered: bool) {
        let Some(state) = self.open_with.as_mut() else {
            return;
        };
        if hovered {
            let last = state.item_count().saturating_sub(1);
            let index = index.min(last);
            state.cursor = index;
            state.hover = Some(index);
        } else if state.hover == Some(index) {
            state.hover = None;
        }
    }

    /// Choose one `Open with` row from a pointer click (R-6).
    pub(super) fn click_open_with_row(&mut self, index: usize) {
        let Some(state) = self.open_with.as_ref() else {
            return;
        };
        let index = index.min(state.item_count().saturating_sub(1));
        let custom = state.custom_row();
        if let Some(state) = self.open_with.as_mut() {
            state.cursor = index;
        }
        if index == custom {
            let _ = self.choose_open_with_custom();
        } else {
            let _ = self.choose_open_with_app(index);
        }
    }

    /// The structured properties dialog in the middle of the window (R-7).
    ///
    /// Copyable fields take a hover tint and copy on click. The Close button
    /// and Esc close the dialog.
    fn properties_element(&self, mut cx: Option<&mut Context<Self>>) -> Div {
        let style = resolve_section(&self.theme, SectionId::OverlayPanel);
        let metrics = LayoutMetrics::for_text_size(style.font.size);
        let role = metrics.role(LayoutRole::Properties);
        let mut column = panel_element(&style, &role);
        for (index, field) in self.properties.fields.iter().enumerate() {
            let row = self.property_field_element(&style, field, index, cx.as_deref_mut());
            column = column.child(row.test_support());
        }
        if let Some(rest) = self.properties.rest_line() {
            column = column.child(open_with_note(&style, &role, &rest));
        }
        let close = self.properties_close_element(&style, &role, cx.as_deref_mut());
        column = column.child(close.test_support());
        overlay_layer(column, role.width_share, cx)
    }

    /// One two-column properties field row before its test handle (R-7).
    fn property_field_element(
        &self,
        style: &ResolvedSection,
        field: &crate::properties::PropertyField,
        index: usize,
        cx: Option<&mut Context<Self>>,
    ) -> Stateful<Div> {
        let role = LayoutMetrics::for_text_size(style.font.size).role(LayoutRole::Properties);
        let hovered = field.copyable && self.input_hover == Some(field.label);
        let mut row = padded_row(&role, div())
            .child(
                div()
                    .w(role.label_column_width)
                    .text_color(style.muted)
                    .child(field.label),
            )
            .child(div().flex_1().child(field.value.clone()));
        if hovered {
            row = row.bg(style.hover_bg);
        }
        if !field.copyable {
            return row.id(("properties-field", index));
        }
        let label = field.label;
        let value = field.value.clone();
        let row = row
            .id(("properties-field", index))
            .role(Role::Button)
            .aria_label(label);
        let Some(context) = cx else {
            return row;
        };
        let context: &mut Context<Self> = context;
        row.on_click(context.listener(move |root, _: &ClickEvent, _window, cx| {
            let _ = root.copy_property_value(label, &value);
            cx.notify();
        }))
        .on_hover(context.listener(move |root, hovered: &bool, _window, cx| {
            root.hover_property_field(label, *hovered);
            cx.notify();
        }))
    }

    /// The Close button of the properties dialog before its test handle (R-7).
    fn properties_close_element(
        &self,
        style: &ResolvedSection,
        role: &RoleMetrics,
        cx: Option<&mut Context<Self>>,
    ) -> Stateful<Div> {
        let close_hovered = self.input_hover == Some("properties-close");
        let close = div()
            .px(role.item_padding_x)
            .py(role.item_padding_y)
            .bg(if close_hovered {
                style.hover_bg
            } else {
                style.active_bg
            })
            .text_color(style.accent)
            .child("Close")
            .id("properties-close")
            .role(Role::Button)
            .aria_label("Close");
        let Some(context) = cx else {
            return close;
        };
        let context: &mut Context<Self> = context;
        close
            .on_click(context.listener(move |root, _: &ClickEvent, _window, cx| {
                root.close_properties_panel();
                cx.notify();
            }))
            .on_hover(context.listener(move |root, hovered: &bool, _window, cx| {
                root.hover_property_field("properties-close", *hovered);
                cx.notify();
            }))
    }

    /// Set one properties control under the pointer (R-7).
    pub(super) fn hover_property_field(&mut self, id: &'static str, hovered: bool) {
        if hovered {
            self.input_hover = Some(id);
        } else if self.input_hover == Some(id) {
            self.input_hover = None;
        }
    }

    /// Close the properties dialog and clear the core flag (R-7).
    pub(super) fn close_properties_panel(&mut self) {
        self.state.properties_open = false;
        self.refresh_properties_panel();
        self.overlay = self.derive_overlay();
        self.stale = true;
    }

    /// The checksum panel in the middle of the window (R-117).
    ///
    /// The container stays absolute, so the panel holds no layout space
    /// (R-82). The row text comes from the model.
    fn checksum_element(&self, cx: Option<&mut Context<Self>>) -> Div {
        let style = resolve_section(&self.theme, SectionId::OverlayPanel);
        let metrics = LayoutMetrics::for_text_size(style.font.size);
        let role = metrics.role(LayoutRole::Checksum);
        let mut column = panel_element(&style, &role);
        for line in self.checksum.lines() {
            column = column.child(
                div()
                    .px(role.item_padding_x)
                    .py(role.item_padding_y)
                    .child(line),
            );
        }
        overlay_layer(column, role.width_share, cx)
    }
}

impl Root {
    /// Draw the current-directory search dialog as one top-center line
    /// (R-201, R-214, D-194).
    fn current_search_element(&self, mut cx: Option<&mut Context<Self>>) -> Div {
        let bar = resolve_section(&self.theme, SectionId::OverlayInput);
        let bar_metrics = LayoutMetrics::for_text_size(bar.font.size);
        let bar_role = bar_metrics.role(LayoutRole::SearchBar);
        let field_style = resolve_section(&self.theme, SectionId::OverlayInput);
        let field_metrics = LayoutMetrics::for_text_size(field_style.font.size);
        let field_role = field_metrics.role(LayoutRole::InputField);
        let query = self
            .search
            .as_ref()
            .map(|ui| ui.query.clone())
            .unwrap_or_default();
        let field = section_field_element(
            div().flex().flex_row().items_center().flex_1(),
            &field_style,
            &field_role,
        )
        .child(div().child(query))
        .child(section_caret_element(&field_style))
        .id("search-field")
        .role(Role::TextInput)
        .aria_label(accessibility::SEARCH_FIELD)
        .test_support();
        let ok = self.search_button(
            accessibility::SEARCH_OK,
            "search-ok",
            SearchHover::Ok,
            &bar,
            cx.as_deref_mut(),
        );
        let select_all = self.search_button(
            accessibility::SEARCH_SELECT_ALL,
            "search-select-all",
            SearchHover::SelectAll,
            &bar,
            cx.as_deref_mut(),
        );
        let line = panel_element(&bar, &bar_role)
            .flex_row()
            .items_center()
            .gap(bar_role.control_gap)
            .w(relative(bar_role.width_share))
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
            .pt(SEARCH_BAR_TOP)
            .child(panel);
        overlay_backdrop(layer, cx)
    }

    /// Draw the recursive or content search modal as one large centered
    /// panel (R-208, R-10, R-214, R-215, N-3).
    ///
    /// The header holds the name and content mode buttons. The field sits
    /// below it. The twelve-row result window sits above the footer open
    /// and copy actions. Each row takes a left click to select, a right
    /// click for its menu, and a double click to open.
    fn recursive_search_element(&self, mut cx: Option<&mut Context<Self>>) -> Div {
        let modal = resolve_section(&self.theme, SectionId::OverlayPanel);
        let modal_metrics = LayoutMetrics::for_text_size(modal.font.size);
        let modal_role = modal_metrics.role(LayoutRole::SearchModal);
        let field_style = resolve_section(&self.theme, SectionId::OverlayInput);
        let field_metrics = LayoutMetrics::for_text_size(field_style.font.size);
        let field_role = field_metrics.role(LayoutRole::InputField);
        let accent = modal.accent;
        let meta = modal.muted;
        let mode = self
            .search
            .as_ref()
            .map(|ui| ui.mode)
            .unwrap_or(SearchMode::Recursive);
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
        let name_mode = self.search_modal_button(
            "Name",
            "search-mode-name",
            SearchHover::Mode(SearchMode::Recursive),
            mode == SearchMode::Recursive,
            false,
            &modal,
            &modal_role,
            cx.as_deref_mut(),
        );
        let content_mode = self.search_modal_button(
            "Content",
            "search-mode-content",
            SearchHover::Mode(SearchMode::Content),
            mode == SearchMode::Content,
            false,
            &modal,
            &modal_role,
            cx.as_deref_mut(),
        );
        let header = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(modal_role.control_gap)
            .child(name_mode)
            .child(content_mode);
        let field = section_field_element(
            div().flex().flex_row().items_center().w_full(),
            &field_style,
            &field_role,
        )
        .child(div().child(query))
        .child(section_caret_element(&field_style))
        .id("recursive-field")
        .role(Role::TextInput)
        .aria_label(accessibility::RECURSIVE_SEARCH_FIELD)
        .test_support();
        let mut column = panel_element(&modal, &modal_role)
            .child(header)
            .child(field);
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
                let mut line = if let Some(text) = row.content_text() {
                    let label = accessibility::row_label(&text, false, absolute == cursor);
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(modal_role.item_gap)
                        .px(modal_role.item_padding_x)
                        .py(modal_role.item_padding_y)
                        .child(div().text_color(accent).child(text))
                        .id(("recursive-row", absolute))
                        .role(Role::ListItem)
                        .aria_label(label)
                        .test_support()
                } else {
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
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(modal_role.item_gap)
                        .px(modal_role.item_padding_x)
                        .py(modal_role.item_padding_y)
                        .child(name)
                        .child(div().text_color(meta).child(row.dir.clone()))
                        .id(("recursive-row", absolute))
                        .role(Role::ListItem)
                        .aria_label(accessibility::recursive_row_label(
                            &row.name,
                            &row.dir,
                            absolute == cursor,
                        ))
                        .test_support()
                };
                if let Some(fill) = self.search_row_background_with(absolute, &modal) {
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
                        }))
                        .on_mouse_down(
                            MouseButton::Right,
                            context.listener(move |root, event: &MouseDownEvent, _window, cx| {
                                cx.stop_propagation();
                                root.right_click_recursive_row(
                                    absolute,
                                    (event.position.x.as_f32(), event.position.y.as_f32()),
                                );
                                cx.notify();
                            }),
                        );
                }
                column = column.child(line);
            }
        }
        let open = self.search_modal_button(
            "Open",
            "search-open",
            SearchHover::Open(SearchOpenTarget::CurrentPane),
            false,
            true,
            &modal,
            &modal_role,
            cx.as_deref_mut(),
        );
        let open_tab = self.search_modal_button(
            SearchOpenTarget::NewTab.label(),
            "search-open-new-tab",
            SearchHover::Open(SearchOpenTarget::NewTab),
            false,
            true,
            &modal,
            &modal_role,
            cx.as_deref_mut(),
        );
        let open_split = self.search_modal_button(
            SearchOpenTarget::SplitPane.label(),
            "search-open-split",
            SearchHover::Open(SearchOpenTarget::SplitPane),
            false,
            true,
            &modal,
            &modal_role,
            cx.as_deref_mut(),
        );
        let copy_path = self.search_modal_button(
            "Copy path",
            "search-copy-path",
            SearchHover::CopyPath,
            false,
            true,
            &modal,
            &modal_role,
            cx.as_deref_mut(),
        );
        let footer = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(modal_role.control_gap)
            .child(open)
            .child(open_tab)
            .child(open_split)
            .child(copy_path);
        column = column.child(footer);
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
        let panel = stop_pointer(column.w(relative(modal_role.width_share)))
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

    /// Build one clickable header or footer button of the search modal
    /// (R-10, N-3).
    #[allow(clippy::too_many_arguments)]
    fn search_modal_button(
        &self,
        label: &'static str,
        id: &'static str,
        hover: SearchHover,
        active: bool,
        filled: bool,
        style: &ResolvedSection,
        role: &RoleMetrics,
        cx: Option<&mut Context<Self>>,
    ) -> impl IntoElement + use<> {
        let hovered = self
            .search
            .as_ref()
            .is_some_and(|ui| ui.hover == Some(hover));
        let colour = if active { style.accent } else { style.fg };
        let mut button = div()
            .px(role.button_padding_x)
            .py(role.button_padding_y)
            .text_color(colour)
            .child(label)
            .id(id)
            .role(Role::Button)
            .aria_label(label);
        if hovered {
            button = button.bg(style.hover_bg);
        } else if filled || active {
            button = button.bg(style.active_bg);
        }
        if let Some(context) = cx {
            let context: &mut Context<Self> = context;
            button = button
                .on_click(context.listener(move |root, _: &ClickEvent, window, cx| {
                    cx.stop_propagation();
                    root.click_search_modal_action(hover);
                    if root.needs_rebuild() {
                        root.rebuild_views(window, cx);
                    }
                    cx.notify();
                }))
                .on_hover(context.listener(move |root, hovered: &bool, _window, cx| {
                    root.hover_search_control(hover, *hovered);
                    cx.notify();
                }));
        }
        button.test_support()
    }

    /// Build one current-search button with its hover tint and action
    /// (R-205, R-207, R-214).
    fn search_button(
        &self,
        label: &'static str,
        id: &'static str,
        control: SearchHover,
        style: &ResolvedSection,
        cx: Option<&mut Context<Self>>,
    ) -> impl IntoElement + use<> {
        let role = LayoutMetrics::for_text_size(style.font.size).role(LayoutRole::SearchBar);
        let colour = if control == SearchHover::Ok {
            style.accent
        } else {
            style.fg
        };
        let mut button = div()
            .px(role.button_padding_x)
            .py(role.button_padding_y)
            .text_color(colour)
            .child(label)
            .id(id)
            .role(Role::Button)
            .aria_label(label);
        if let Some(background) = self.search_button_background_with(control, style) {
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

    /// The hover tint of one current-search button from its resolved surface
    /// (R-214).
    fn search_button_background_with(
        &self,
        control: SearchHover,
        style: &ResolvedSection,
    ) -> Option<Rgba> {
        let hovered = self
            .search
            .as_ref()
            .is_some_and(|ui| ui.hover == Some(control));
        hovered.then_some(style.hover_bg)
    }

    /// The background of one current-search button: its hover tint, or none
    /// (R-214).
    #[cfg(test)]
    pub(super) fn search_button_background(&self, control: SearchHover) -> Option<Rgba> {
        let style = resolve_section(&self.theme, SectionId::OverlayInput);
        self.search_button_background_with(control, &style)
    }

    /// The fill of one recursive result row from its resolved section
    /// (R-214, R-215).
    fn search_row_background_with(&self, index: usize, style: &ResolvedSection) -> Option<Rgba> {
        let ui = self.search.as_ref()?;
        let recursive = ui.recursive.as_ref()?;
        if recursive.list.cursor == index {
            Some(style.active_bg)
        } else if ui.hover == Some(SearchHover::Row(index)) {
            Some(style.hover_bg)
        } else {
            None
        }
    }

    /// The background of one recursive result row: its cursor tint, its
    /// hover tint, or none (R-214, R-215).
    #[cfg(test)]
    pub(super) fn search_row_background(&self, index: usize) -> Option<Rgba> {
        let style = resolve_section(&self.theme, SectionId::OverlayPanel);
        self.search_row_background_with(index, &style)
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
            SearchHover::Row(_)
            | SearchHover::Open(_)
            | SearchHover::CopyPath
            | SearchHover::Mode(_) => {}
        }
        self.sync_prewarm_change(now);
    }
}

/// The display text of one conflict size.
fn conflict_size_text(size: Option<u64>) -> String {
    size.map(size_label)
        .unwrap_or_else(|| "unknown".to_string())
}

/// Build one source or target metadata card of the conflict modal (R-6).
fn conflict_card_element(
    title: &'static str,
    at: &Location,
    size: Option<u64>,
    modified: Option<SystemTime>,
    style: &ResolvedSection,
    id: &'static str,
) -> impl IntoElement + use<> {
    let role = LayoutMetrics::for_text_size(style.font.size).role(LayoutRole::Input);
    let name = at
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| at.to_string());
    let size_text = conflict_size_text(size);
    let time_text = stamp_label(modified);
    let label = format!("{title} {name} size {size_text} modified {time_text}");
    div()
        .flex()
        .flex_col()
        .gap(role.item_gap)
        .px(role.item_padding_x)
        .py(role.item_padding_y)
        .bg(style.active_bg)
        .child(div().text_color(style.muted).child(title))
        .child(div().text_color(style.fg).child(name))
        .child(
            div()
                .text_color(style.muted)
                .child(format!("size {size_text}")),
        )
        .child(
            div()
                .text_color(style.muted)
                .child(format!("modified {time_text}")),
        )
        .id(id)
        .aria_label(label)
        .test_support()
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

/// Place one popover card at a window anchor with the menu margin.
fn anchored_popover_layer(
    panel: impl IntoElement,
    anchor: (f32, f32),
    cx: Option<&mut Context<Root>>,
) -> Div {
    let anchored_menu = anchored()
        .position(point(px(anchor.0), px(anchor.1)))
        .snap_to_window_with_margin(px(crate::menu::MENU_WINDOW_MARGIN))
        .child(panel);
    overlay_backdrop(full_window_layer(deferred(anchored_menu)), cx)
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

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::colour::{hex, token};
    use crate::gpui_prelude::Styled;

    const OVERLAY_SURFACES: &[(&str, SectionId, LayoutRole)] = &[
        ("hint", SectionId::OverlayPanel, LayoutRole::Hint),
        ("tasks", SectionId::OverlayPanel, LayoutRole::Tasks),
        ("palette", SectionId::OverlayPanel, LayoutRole::Palette),
        ("history", SectionId::OverlayPanel, LayoutRole::History),
        (
            "favorite_files",
            SectionId::OverlayPanel,
            LayoutRole::FavoriteFiles,
        ),
        ("checksum", SectionId::OverlayPanel, LayoutRole::Checksum),
        ("menu", SectionId::OverlayMenu, LayoutRole::Menu),
        ("input", SectionId::OverlayInput, LayoutRole::Input),
        ("search_bar", SectionId::OverlayInput, LayoutRole::SearchBar),
        (
            "search_modal",
            SectionId::OverlayPanel,
            LayoutRole::SearchModal,
        ),
        (
            "properties",
            SectionId::OverlayPanel,
            LayoutRole::Properties,
        ),
        ("notices", SectionId::OverlayNotice, LayoutRole::Notices),
    ];

    fn theme_with(text: &str) -> Theme {
        Theme::from_text(Path::new("/tmp/theme-overlay.toml"), text).expect("the theme text parses")
    }

    fn assert_default_panel_matches(
        theme: &Theme,
        name: &str,
        section: SectionId,
        role: LayoutRole,
    ) {
        let expected = resolve_section(theme, section);
        let metrics = LayoutMetrics::for_text_size(expected.font.size);
        let role = metrics.role(role);
        let mut panel = panel_element(&expected, &role);
        let drawn = panel.style();
        assert_eq!(drawn.background, Some(expected.bg.into()), "{name} bg");
        assert_eq!(drawn.text.color, Some(expected.fg.into()), "{name} fg");
        assert_eq!(
            drawn.text.font_size,
            Some(px(expected.font.size).into()),
            "{name} font size"
        );
        assert_eq!(
            drawn.padding.left,
            Some(role.padding_x.into()),
            "{name} padding x"
        );
        assert_eq!(
            drawn.padding.top,
            Some(role.padding_y.into()),
            "{name} padding y"
        );
        assert_eq!(drawn.gap.width, Some(role.gap.into()), "{name} gap");
        assert_eq!(
            drawn.border_widths.left,
            Some(expected.border.width.into()),
            "{name} border width"
        );
        assert_eq!(
            drawn.border_color,
            Some(expected.border.color.into()),
            "{name} border color"
        );
        assert_eq!(
            drawn.corner_radii.top_left,
            Some(expected.radius.into()),
            "{name} radius"
        );
        assert_eq!(drawn.opacity, Some(expected.opacity), "{name} opacity");
        let boxes = drawn.box_shadow.clone().unwrap_or_default();
        assert_eq!(boxes, expected.shadow.boxes, "{name} shadow");
    }

    #[test]
    fn the_default_panel_keeps_the_current_look_for_every_overlay_surface() {
        let theme = Theme::default();
        for &(name, section, role) in OVERLAY_SURFACES {
            assert_default_panel_matches(&theme, name, section, role);
        }
        let metrics = LayoutMetrics::for_text_size(13.0);
        let default = resolve_section(&theme, SectionId::OverlayPanel);
        assert_eq!(default.bg, token(&theme, "region", "pane_bg"));
        assert_eq!(default.fg, token(&theme, "row", "name"));
        let palette = metrics.role(LayoutRole::Palette);
        assert_eq!(palette.gap, px(2.0));
        assert_eq!(palette.padding_x, px(8.0));
        assert_eq!(palette.padding_y, px(6.0));
        assert_eq!(default.font.size, 13.0);
        assert_eq!(default.radius, crate::colour::radius(&theme, "panel"));
        let notices = metrics.role(LayoutRole::Notices);
        assert_eq!(notices.padding_x, px(16.0));
        assert_eq!(notices.padding_y, px(12.0));
        let tasks = metrics.role(LayoutRole::Tasks);
        assert_eq!(tasks.padding_x, px(16.0));
        assert_eq!(tasks.padding_y, px(12.0));
    }

    #[test]
    fn an_overlay_panel_override_reaches_the_panel_sections() {
        let theme = theme_with(
            "[overlay.panel]\n\
             bg = \"#101112\"\n\
             fg = \"#202122\"\n\
             accent = \"#303132\"\n\
             font_family = \"Iosevka\"\n\
             font_size = 14.0\n\
             font_weight = 500.0\n\
             radius = 5.0\n",
        );
        let panel_style = resolve_section(&theme, SectionId::OverlayPanel);
        let metrics = LayoutMetrics::for_text_size(panel_style.font.size);
        let palette_role = metrics.role(LayoutRole::Palette);
        let mut palette_panel = panel_element(&panel_style, &palette_role);
        let drawn = palette_panel.style();
        assert_eq!(drawn.background, Some(hex("#101112").into()));
        assert_eq!(drawn.text.color, Some(hex("#202122").into()));
        assert_eq!(drawn.text.font_family, Some("Iosevka".into()));
        assert_eq!(drawn.text.font_weight, Some(FontWeight(500.0)));
        assert_eq!(drawn.text.font_size, Some(px(14.0).into()));
        assert_eq!(drawn.corner_radii.top_left, Some(px(5.0).into()));
        assert_eq!(drawn.padding.left, Some(px(8.0).into()));
        assert_eq!(drawn.padding.top, Some(px(6.0).into()));
        assert_eq!(drawn.gap.width, Some(px(2.0).into()));

        let hint = resolve_section(&theme, SectionId::OverlayPanel);
        assert_eq!(hint.bg, hex("#101112"));
        assert_eq!(hint.fg, hex("#202122"));
        let hint_role = metrics.role(LayoutRole::Hint);
        assert_eq!(hint_role.gap, px(2.0));
        assert_eq!(hint.radius, px(5.0));
        let mut hint_panel = panel_element(&hint, &hint_role);
        assert_eq!(hint_panel.style().background, Some(hint.bg.into()));
        let tasks = resolve_section(&theme, SectionId::OverlayPanel);
        assert_eq!(tasks.bg, hex("#101112"));
        assert_eq!(tasks.font.size, 14.0);
        let window = resolve_section(&theme, SectionId::Window);
        assert_eq!(window.bg, token(&theme, "region", "pane_bg"));
        assert_eq!(window.font.size, 13.0);
    }

    #[test]
    fn the_global_shadow_reaches_every_overlay_panel_and_an_explicit_shadow_draws() {
        let global = theme_with(
            "[metrics.shadow]\ncolor = \"#11223380\"\noffset_x = 2.0\noffset_y = 4.0\nblur = 8.0\nspread = 1.0\n",
        );
        for &(name, section, role) in OVERLAY_SURFACES {
            let style = resolve_section(&global, section);
            let metrics = LayoutMetrics::for_text_size(style.font.size);
            let role = metrics.role(role);
            let mut panel = panel_element(&style, &role);
            assert_eq!(
                panel.style().box_shadow.as_ref().map_or(0, Vec::len),
                1,
                "{name} draws shadow"
            );
        }
        let explicit = theme_with(
            "[window]\n\
             shadow = { color = \"#11223380\", offset_y = 2.0, blur = 4.0 }\n\
             \n[main.pane]\n\
             shadow = { color = \"#11223380\", offset_y = 2.0, blur = 4.0 }\n",
        );
        let window_style = resolve_section(&explicit, SectionId::Window);
        let window_metrics = LayoutMetrics::for_text_size(window_style.font.size);
        let mut window = panel_element(&window_style, &window_metrics.role(LayoutRole::Window));
        assert_eq!(window.style().box_shadow.as_ref().map_or(0, Vec::len), 1);
        let pane_style = resolve_section(&explicit, SectionId::MainPane);
        let pane_metrics = LayoutMetrics::for_text_size(pane_style.font.size);
        let mut empty = panel_element(&pane_style, &pane_metrics.role(LayoutRole::PaneEmpty));
        assert_eq!(empty.style().box_shadow.as_ref().map_or(0, Vec::len), 1);
        let hint = resolve_section(&explicit, SectionId::OverlayPanel);
        assert!(hint.shadow.boxes.is_empty());
    }

    #[test]
    fn a_border_override_is_detected_only_when_a_border_key_is_set() {
        assert!(!border_override_set(&Theme::default(), "pane_header"));
        let padding_only = theme_with("[main.header]\nfont_size = 15.0\n");
        assert!(!border_override_set(&padding_only, "pane_header"));
        let width = theme_with("[main.header]\nborder_width = 2.0\n");
        assert!(border_override_set(&width, "pane_header"));
        let colour = theme_with("[main.header]\nborder_color = \"#303132\"\n");
        assert!(border_override_set(&colour, "pane_header"));
        assert!(!border_override_set(&colour, "pane_empty"));
    }
}

#[cfg(test)]
mod w6_tests {
    use std::sync::{Arc, Mutex};

    use bower_core::Tab;
    use bower_fs::Local;
    use bower_fs::Storage;
    use bower_fs::desktop_apps::DesktopApp;
    use bower_shared::{Location, PaneId};

    use crate::gpui_prelude::test::TestWindowExt;
    use crate::gpui_prelude::{
        AnyWindowHandle, App, AppContext, Bounds, Entity, Pixels, TestAppContext, WindowBounds,
        WindowOptions,
    };
    use crate::root::{test_root_over, wait_until};

    use super::*;

    struct RecordingClipboard {
        copied: Mutex<Option<String>>,
    }

    impl bower_core::Clipboard for RecordingClipboard {
        fn copy(&self, text: &str) -> bower_shared::Result<Option<()>> {
            *self.copied.lock().expect("the clipboard lock") = Some(text.to_string());
            Ok(Some(()))
        }

        fn paste(&self) -> bower_shared::Result<Option<String>> {
            Ok(self.copied.lock().expect("the clipboard lock").clone())
        }
    }

    fn live_window(root: Root, cx: &mut TestAppContext) -> (AnyWindowHandle, Entity<Root>) {
        cx.update(|cx| {
            gpui_kit::init(cx);
            let bounds = Bounds::maximized(None, cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                ..Default::default()
            };
            gpui_kit::open_window(options, cx, |_, cx| cx.new(|_| root))
                .expect("the test window opens")
        })
    }

    fn temp_root(dir: &tempfile::TempDir) -> Root {
        let storage = Local::new();
        let base = Location::new_local(dir.path());
        storage.write(&base.join("note.txt"), b"hello").unwrap();
        test_root_over(&storage, &base)
    }

    fn focused_pane_mut(root: &mut Root) -> &mut bower_core::Pane {
        root.state
            .active_tab_mut()
            .and_then(Tab::focused_mut)
            .expect("the focused pane")
    }

    fn focused_pane(root: &Root) -> &bower_core::Pane {
        root.state
            .active_tab()
            .and_then(Tab::focused)
            .expect("the focused pane")
    }

    fn open_with_root(dir: &tempfile::TempDir, apps: Vec<DesktopApp>) -> Root {
        let mut root = temp_root(dir);
        let file = Location::new_local(dir.path().join("note.txt"));
        root.open_with = Some(super::super::OpenWithState {
            open: true,
            target: file,
            mime: "text/plain".to_string(),
            apps,
            cursor: 0,
            loading: false,
            hover: None,
        });
        root.overlay = Overlay::OpenWith;
        root
    }

    #[test]
    fn view_settings_popover_toggles_pane_options_with_keys() {
        let dir = tempfile::tempdir().expect("the test directory");
        let mut root = temp_root(&dir);
        assert!(root.open_view_settings(PaneId(1), (12.0, 34.0)));
        assert_eq!(root.overlay, Overlay::ViewSettings);
        assert!(root.overlay_element().is_some());
        let rows = root.view_settings_rows();
        assert_eq!(rows.len(), 18);
        assert_eq!(rows[0].label, "Size");
        assert_eq!(rows[16].label, "Show hidden");
        assert_eq!(rows[17].label, "Light theme");
        assert!(!rows[17].checked);

        assert!(root.on_key("j", false, false, false));
        assert_eq!(
            root.view_settings.as_ref().map(|state| state.cursor),
            Some(1)
        );
        assert!(root.on_key("k", false, false, false));
        assert!(root.on_key("j", false, false, false));
        assert!(root.on_key("j", false, false, false));
        assert!(root.on_key("Enter", false, false, false));
        let pane = focused_pane(&root);
        assert!(pane.details_columns.contains(&DetailsColumn::Permissions));
        assert_eq!(root.overlay, Overlay::ViewSettings);

        for _ in 0..40 {
            assert!(root.on_key("j", false, false, false));
        }
        assert_eq!(
            root.view_settings.as_ref().map(|state| state.cursor),
            Some(rows.len() - 1)
        );
        assert!(root.on_key("Enter", false, false, false));
        assert_eq!(root.state.theme_mode, bower_config::ThemeMode::Light);
        assert_eq!(root.theme.mode, bower_config::ThemeMode::Light);
        assert!(root.view_settings_rows()[rows.len() - 1].checked);
        assert!(root.on_key("k", false, false, false));
        assert!(root.on_key("Enter", false, false, false));
        let pane = focused_pane(&root);
        assert!(pane.show_hidden);
        assert!(root.on_key("Esc", false, false, false));
        assert_eq!(root.overlay, Overlay::None);
        assert!(root.view_settings.is_none());
    }

    fn properties_clipboard_root(dir: &tempfile::TempDir) -> (Root, Arc<RecordingClipboard>) {
        let mut root = temp_root(dir);
        root.state.properties = vec![Location::new_local(dir.path().join("note.txt"))];
        root.state.properties_open = true;
        root.refresh_overlays();
        let clipboard = Arc::new(RecordingClipboard {
            copied: Mutex::new(None),
        });
        root.clipboard = clipboard.clone();
        (root, clipboard)
    }

    #[test]
    fn view_settings_keyboard_reaches_permissions_owner_group_and_type_sort() {
        let dir = tempfile::tempdir().expect("the test directory");
        let mut root = temp_root(&dir);
        assert!(root.open_view_settings(PaneId(1), (12.0, 34.0)));
        let rows = root.view_settings_rows();
        let owner = rows
            .iter()
            .position(|row| row.action == ViewSettingsAction::Sort(SortKey::Owner))
            .expect("the Owner sort row");
        for _ in 0..owner {
            assert!(root.on_key("j", false, false, false));
        }
        assert!(root.on_key("Enter", false, false, false));
        assert_eq!(focused_pane(&root).sort, SortKey::Owner);
        assert_eq!(root.overlay, Overlay::ViewSettings);
    }

    #[test]
    fn properties_keyboard_selects_and_copies_a_field() {
        let dir = tempfile::tempdir().expect("the test directory");
        let (mut root, clipboard) = properties_clipboard_root(&dir);
        let name = root
            .properties
            .fields
            .iter()
            .find(|field| field.label == "Name")
            .map(|field| field.value.clone())
            .expect("the Name field");
        assert!(root.on_key("j", false, false, false));
        assert_eq!(root.input_hover, Some("Name"));
        assert!(root.on_key("y", false, false, false));
        assert_eq!(
            clipboard.copied.lock().expect("the clipboard lock").clone(),
            Some(name)
        );
        assert!(root.on_key("j", false, false, false));
        assert_eq!(root.input_hover, Some("Type"));
        assert!(root.on_key("k", false, false, false));
        assert_eq!(root.input_hover, Some("Name"));
        assert!(root.on_key("Esc", false, false, false));
        assert!(!root.state.properties_open);
    }

    #[gpui_kit::test]
    fn view_settings_popover_takes_pointer_click_and_hover(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().expect("the test directory");
        let mut root = temp_root(&dir);
        assert!(root.open_view_settings(PaneId(1), (20.0, 30.0)));
        let (window, view) = live_window(root, cx);
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.render_frame(cx);
            assert!(window.try_find("view-settings-panel").is_some());
            window.hover(("view-settings-row", 2usize), cx);
            view.read_with(cx, |root, _| {
                assert_eq!(
                    root.view_settings.as_ref().map(|state| state.cursor),
                    Some(2)
                );
            });
            window.click(("view-settings-row", 2usize), cx);
            view.read_with(cx, |root, _| {
                let pane = focused_pane(root);
                assert!(pane.details_columns.contains(&DetailsColumn::Permissions));
                assert_eq!(root.overlay, Overlay::ViewSettings);
            });
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn view_settings_light_theme_row_hovers_and_clicks(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().expect("the test directory");
        let mut root = temp_root(&dir);
        assert!(root.open_view_settings(PaneId(1), (20.0, 30.0)));
        let light_row = root.view_settings_rows().len() - 1;
        let (window, view) = live_window(root, cx);
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.render_frame(cx);
            assert!(window.try_find("view-settings-panel").is_some());
            window.hover(("view-settings-row", light_row), cx);
            view.read_with(cx, |root, _| {
                let state = root.view_settings.as_ref().expect("the open popover");
                assert_eq!(state.cursor, light_row);
                assert_eq!(state.hover, Some(light_row));
            });
            window.click(("view-settings-row", light_row), cx);
            view.read_with(cx, |root, _| {
                assert_eq!(root.theme.mode, bower_config::ThemeMode::Light);
                assert_eq!(root.state.theme_mode, bower_config::ThemeMode::Light);
                assert!(root.view_settings_rows()[light_row].checked);
            });
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn open_with_chooser_lists_apps_and_custom_row_has_no_paste(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().expect("the test directory");
        let root = temp_root(&dir);
        let file = Location::new_local(dir.path().join("note.txt"));
        let expected = DesktopApp {
            id: "test-editor.desktop".to_string(),
            name: "Test Editor".to_string(),
            exec: "true %f".to_string(),
        };
        let mut root = root;
        root.open_with_lookup = Arc::new(move |_| vec![expected.clone()]);
        assert!(root.open_open_with(file.clone()));
        assert!(wait_until(|| {
            root.poll_open_with();
            root.open_with.as_ref().is_some_and(|state| !state.loading)
        }));
        assert_eq!(root.overlay, Overlay::OpenWith);
        assert!(root.overlay_element().is_some());
        assert_eq!(
            root.open_with.as_ref().map(|state| state.apps.len()),
            Some(1)
        );
        assert!(root.on_key("j", false, false, false));
        assert_eq!(root.open_with.as_ref().map(|state| state.cursor), Some(1));
        assert!(root.on_key("k", false, false, false));
        assert!(root.on_key("j", false, false, false));
        assert!(root.on_key("Enter", false, false, false));
        assert!(root.open_with.is_none());
        assert_eq!(root.overlay, Overlay::Input);
        let spec = root.input.as_ref().expect("the custom command row");
        assert_eq!(spec.prompt, "Custom command");
        assert_eq!(
            root.input_origin.map(|id| id.as_str()),
            Some("file:open-with-custom")
        );

        let (window, _view) = live_window(root, cx);
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.render_frame(cx);
            assert!(window.try_find("input-ok").is_some());
            assert!(window.try_find("input-paste").is_none());
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn open_with_chooser_pointer_selects_custom_row(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().expect("the test directory");
        let apps = vec![DesktopApp {
            id: "test-editor.desktop".to_string(),
            name: "Test Editor".to_string(),
            exec: "true %f".to_string(),
        }];
        let root = open_with_root(&dir, apps);
        let (window, view) = live_window(root, cx);
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.render_frame(cx);
            assert!(window.try_find("open-with-panel").is_some());
            window.hover(("open-with-row", 1usize), cx);
            view.read_with(cx, |root, _| {
                assert_eq!(root.open_with.as_ref().map(|state| state.cursor), Some(1));
            });
            window.click(("open-with-row", 1usize), cx);
            view.read_with(cx, |root, _| {
                assert!(root.open_with.is_none());
                assert_eq!(root.overlay, Overlay::Input);
                assert_eq!(
                    root.input.as_ref().map(|spec| spec.prompt.as_str()),
                    Some("Custom command")
                );
            });
        })
        .unwrap();
    }

    #[test]
    fn open_with_chooser_esc_closes_without_an_input_row() {
        let dir = tempfile::tempdir().expect("the test directory");
        let mut root = open_with_root(&dir, Vec::new());
        assert!(root.on_key("Esc", false, false, false));
        assert!(root.open_with.is_none());
        assert_eq!(root.overlay, Overlay::None);
    }

    fn assert_details_menu_anchor(root: &Root, _app: &App, row: Bounds<Pixels>) {
        let left = row.left().as_f32();
        let bottom = row.bottom().as_f32();
        let anchor = root.keyboard_menu_anchor();
        assert!(
            (anchor.0 - left).abs() < 1.0,
            "anchor {anchor:?} expected x {left}"
        );
        assert!(
            (anchor.1 - bottom).abs() < 1.0,
            "anchor {anchor:?} expected y {bottom}"
        );
    }

    #[gpui_kit::test]
    fn keyboard_menu_geometry_follows_the_selected_item(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().expect("the test directory");
        let storage = Local::new();
        let base = Location::new_local(dir.path());
        for name in ["a.txt", "b.txt", "c.txt"] {
            storage.write(&base.join(name), b"").unwrap();
        }
        let mut root = test_root_over(&storage, &base);
        assert_eq!(root.keyboard_menu_anchor(), (260.0, 112.0));
        focused_pane_mut(&mut root).cursor = 1;
        let (window, view) = live_window(root, cx);
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.render_frame(cx);
            let row = window.find(("row", 1usize)).bounds();
            let viewport = window.viewport_size();
            view.read_with(cx, |root, app| {
                let anchor = root.keyboard_menu_anchor();
                assert!((anchor.0 - row.left().as_f32()).abs() < 1.0);
                assert!(anchor.1 >= row.bottom().as_f32());
                assert!(anchor.0 <= viewport.width.as_f32());
                assert!(anchor.1 <= viewport.height.as_f32());
                assert_details_menu_anchor(root, app, row);
            });
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn properties_dialog_copies_fields_and_closes_with_button(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().expect("the test directory");
        let (root, clipboard) = properties_clipboard_root(&dir);
        let expected = root
            .properties
            .fields
            .iter()
            .find(|field| field.label == "Location")
            .map(|field| field.value.clone())
            .expect("the Location field");
        let (window, view) = live_window(root, cx);
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.render_frame(cx);
            view.read_with(cx, |root, _| {
                assert_eq!(root.overlay, Overlay::Properties);
                assert_eq!(
                    root.properties.fields.first().map(|field| field.label),
                    Some("Name")
                );
                assert!(root.properties.fields.len() >= 3);
            });
            assert!(window.try_find(("properties-field", 2usize)).is_some());
            window.hover(("properties-field", 2usize), cx);
            view.read_with(cx, |root, _| {
                assert_eq!(root.input_hover, Some("Location"));
            });
            window.click(("properties-field", 2usize), cx);
            assert_eq!(
                clipboard.copied.lock().expect("the clipboard lock").clone(),
                Some(expected)
            );
            window.click("properties-close", cx);
            view.read_with(cx, |root, _| {
                assert!(!root.state.properties_open);
                assert_eq!(root.overlay, Overlay::None);
            });
        })
        .unwrap();
    }
}
