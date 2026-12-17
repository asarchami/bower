//! The task list panel: one row for each task (design section 3.5, R-30).
//!
//! A row shows the kind, the byte count, and the state. A running task shows
//! the word `cancel`, so the panel names the action of `task:cancel`.
//!
//! The panel in `root/overlay.rs` applies the tasks chrome and the 16/12
//! padding. This view applies the resolved row colours, font, and gaps.

use bower_config::Theme;
use bower_core::{TaskId, TaskState, TaskView};
use bower_shared::format::size_label;

use crate::accessibility;
// An explicit list, because the prelude glob also brings gpui's `test` name.
use crate::gpui_prelude::{
    Context, Div, FontWeight, IntoElement, ParentElement, Render, Rgba, Styled, Window, div, px,
};
use crate::surface::{self, ResolvedSurface};

/// The colour of one task row (R-30).
fn row_colour(style: &ResolvedSurface, failed: bool) -> Rgba {
    if failed { style.rejected } else { style.fg }
}

/// The colour of the cancel action text (R-30).
fn cancel_colour(style: &ResolvedSurface) -> Rgba {
    style.muted_fg
}

/// The byte count of one task against its total (R-30).
///
/// A task without a total shows `?` in place of the total.
pub fn byte_row(view: &TaskView) -> String {
    let done = size_label(view.done);
    match view.total {
        Some(total) => format!("{done} / {}", size_label(total)),
        None => format!("{done} / ?"),
    }
}

/// The state of one task, in lower case, for a row.
pub fn state_label(view: &TaskView) -> &str {
    match &view.state {
        TaskState::Running => "running",
        TaskState::Done => "done",
        TaskState::Cancelled => "cancelled",
        TaskState::Failed(message) => message,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
/// One drawn row of the task panel.
pub struct TaskRow {
    /// The id of the task.
    pub id: TaskId,
    /// The text of the row.
    pub text: String,
    /// True when the task is running and accepts a cancel.
    pub cancel: bool,
    /// True when the task failed.
    pub failed: bool,
}

/// The task list panel (R-30).
pub struct TaskPanel {
    /// The task views that the panel draws.
    pub views: Vec<TaskView>,
    /// The row under the cursor.
    pub cursor: usize,
    /// The theme of the window.
    pub theme: Theme,
}

impl TaskPanel {
    /// Build the task panel from one view list, cursor, and theme.
    pub fn new(views: Vec<TaskView>, cursor: usize, theme: Theme) -> Self {
        Self {
            views,
            cursor,
            theme,
        }
    }

    /// The rows of the panel, in id order.
    pub fn rows(&self) -> Vec<TaskRow> {
        let mut views: Vec<&TaskView> = self.views.iter().collect();
        views.sort_by_key(|view| view.id);
        views
            .into_iter()
            .map(|view| TaskRow {
                id: view.id,
                text: format!(
                    "{} {} {}",
                    view.kind.label(),
                    byte_row(view),
                    state_label(view)
                ),
                cancel: view.state == TaskState::Running,
                failed: matches!(view.state, TaskState::Failed(_)),
            })
            .collect()
    }

    /// The id of each row that carries a cancel action.
    pub fn cancel_ids(&self) -> Vec<TaskId> {
        self.rows()
            .into_iter()
            .filter(|row| row.cancel)
            .map(|row| row.id)
            .collect()
    }

    /// The column of the panel.
    pub fn element(&self) -> Div {
        let style = surface::resolve(&self.theme, "tasks");
        self.element_with_style(&style)
    }

    /// The column of the panel from one resolved style (N-53).
    pub fn element_with_style(&self, style: &ResolvedSurface) -> Div {
        let mut column = div()
            .flex()
            .flex_col()
            .gap(style.shape.gap)
            .text_size(px(style.font.size))
            .text_color(style.fg);
        if let Some(family) = &style.font.family {
            column = column.font_family(family.clone());
        }
        if let Some(weight) = style.font.weight {
            column = column.font_weight(FontWeight(weight));
        }
        for (index, row) in self.rows().into_iter().enumerate() {
            let mut line = div()
                .flex()
                .flex_row()
                .gap(style.shape.control_gap)
                .text_color(row_colour(style, row.failed))
                .child(row.text);
            if index == self.cursor {
                line = line.bg(style.active_bg);
            }
            if row.cancel {
                line = line.child(
                    div()
                        .text_size(px(style.heading.size))
                        .text_color(cancel_colour(style))
                        .child(accessibility::CANCEL_ACTION),
                );
            }
            column = column.child(line);
        }
        column
    }
}

impl Render for TaskPanel {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        self.element()
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::colour::hex;
    use crate::gpui_prelude::{Styled, px};
    use bower_core::PlanKind;

    const MIB: u64 = 1024 * 1024;

    fn view(id: TaskId, state: TaskState, done: u64, total: Option<u64>) -> TaskView {
        TaskView {
            id,
            kind: PlanKind::Copy,
            done,
            total,
            state,
        }
    }

    fn panel(views: Vec<TaskView>) -> TaskPanel {
        TaskPanel::new(views, 0, Theme::default())
    }

    #[test]
    fn a_running_view_shows_a_byte_count_and_a_cancel_row() {
        let panel = panel(vec![view(1, TaskState::Running, 3 * MIB, Some(5 * MIB))]);
        let rows = panel.rows();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].text, "copy 3.0 MiB / 5.0 MiB running");
        assert!(rows[0].cancel);
        assert_eq!(panel.cancel_ids(), vec![1]);
    }

    #[test]
    fn a_done_view_shows_no_cancel_row() {
        let panel = panel(vec![view(2, TaskState::Done, MIB, Some(MIB))]);
        let rows = panel.rows();
        assert_eq!(rows[0].text, "copy 1.0 MiB / 1.0 MiB done");
        assert!(!rows[0].cancel);
        assert!(panel.cancel_ids().is_empty());
    }

    #[test]
    fn a_view_without_a_total_shows_a_question_mark() {
        let view = view(3, TaskState::Running, 1_572_864, None);
        assert_eq!(byte_row(&view), "1.5 MiB / ?");
    }

    #[test]
    fn a_failed_view_shows_the_failure_text() {
        let failed = view(4, TaskState::Failed("denied".to_string()), 0, None);
        assert_eq!(state_label(&failed), "denied");
        let rows = panel(vec![failed]).rows();
        assert_eq!(rows[0].text, "copy 0 B / ? denied");
        assert!(rows[0].failed, "a failed task names its error colour");
        assert!(!rows[0].cancel);
    }

    #[test]
    fn a_done_view_is_not_failed() {
        let rows = panel(vec![view(5, TaskState::Done, MIB, Some(MIB))]).rows();
        assert!(!rows[0].failed);
    }

    #[test]
    fn the_task_panel_draws_the_default_tasks_style() {
        let theme = Theme::default();
        let panel = TaskPanel::new(
            vec![view(1, TaskState::Running, 3 * MIB, Some(5 * MIB))],
            0,
            theme,
        );
        let style = surface::resolve(&panel.theme, "tasks");
        let mut element = panel.element();
        let drawn = element.style();
        assert_eq!(drawn.gap.width, Some(px(4.0).into()));
        assert_eq!(drawn.text.font_size, Some(px(12.0).into()));
        assert_eq!(drawn.text.color, Some(style.fg.into()));
        assert_eq!(drawn.text.font_family, None);
        assert_eq!(drawn.text.font_weight, None);
        assert_eq!(
            drawn.padding.left, None,
            "the panel supplies the 16/12 padding once"
        );
        assert_eq!(
            drawn.padding.top, None,
            "the panel supplies the 16/12 padding once"
        );
        assert_eq!(row_colour(&style, false), style.fg);
        assert_eq!(row_colour(&style, true), style.rejected);
        assert_eq!(cancel_colour(&style), style.muted_fg);
        assert_eq!(style.heading.size, 11.0);
        assert_eq!(style.shape.control_gap, px(8.0));
    }

    #[test]
    fn a_tasks_surface_override_reaches_the_rows_and_column() {
        let theme = Theme::from_text(
            Path::new("/tmp/theme-tasks.toml"),
            "[surface.tasks]\n\
             fg = \"#112233\"\n\
             rejected = \"#445566\"\n\
             muted_fg = \"#778899\"\n\
             active_bg = \"#aabbcc\"\n\
             font.family = \"monospace\"\n\
             font.size = 14.0\n\
             font.weight = 500.0\n\
             heading.size = 9.0\n\
             shape.padding_x = 20.0\n\
             shape.padding_y = 10.0\n\
             shape.gap = 7.0\n\
             shape.control_gap = 11.0\n",
        )
        .unwrap_or_else(|error| panic!("the tasks theme parses: {error}"));
        let panel = TaskPanel::new(
            vec![view(1, TaskState::Running, 3 * MIB, Some(5 * MIB))],
            0,
            theme,
        );
        let style = surface::resolve(&panel.theme, "tasks");
        let mut element = panel.element();
        let drawn = element.style();
        assert_eq!(drawn.gap.width, Some(px(7.0).into()));
        assert_eq!(drawn.text.font_size, Some(px(14.0).into()));
        assert_eq!(drawn.text.font_family, Some("monospace".into()));
        assert_eq!(drawn.text.font_weight, Some(FontWeight(500.0)));
        assert_eq!(drawn.text.color, Some(hex("#112233").into()));
        assert_eq!(row_colour(&style, false), hex("#112233"));
        assert_eq!(row_colour(&style, true), hex("#445566"));
        assert_eq!(cancel_colour(&style), hex("#778899"));
        assert_eq!(style.active_bg, hex("#aabbcc"));
        assert_eq!(style.heading.size, 9.0);
        assert_eq!(style.shape.control_gap, px(11.0));
        assert_eq!(style.shape.padding_x, px(20.0));
        assert_eq!(
            drawn.padding.left, None,
            "the panel applies the configured padding once"
        );
    }

    #[test]
    fn the_task_panel_can_draw_from_one_passed_style() {
        let panel = TaskPanel::new(
            vec![view(1, TaskState::Running, 3 * MIB, Some(5 * MIB))],
            0,
            Theme::default(),
        );
        let theme = Theme::from_text(
            Path::new("/tmp/theme-tasks-passed.toml"),
            "[surface.tasks]\n\
             fg = \"#123456\"\n\
             font.size = 17.0\n",
        )
        .unwrap_or_else(|error| panic!("the passed tasks theme parses: {error}"));
        let style = surface::resolve(&theme, "tasks");
        let mut element = panel.element_with_style(&style);
        let drawn = element.style();
        assert_eq!(drawn.text.color, Some(hex("#123456").into()));
        assert_eq!(drawn.text.font_size, Some(px(17.0).into()));
    }
}
