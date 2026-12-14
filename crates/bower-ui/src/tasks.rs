//! The task list panel: one row for each task (design section 3.5, R-30).
//!
//! A row shows the kind, the byte count, and the state. A running task shows
//! the word `cancel`, so the panel names the action of `task:cancel`.

use bower_config::Theme;
use bower_core::{PlanKind, TaskId, TaskState, TaskView};
use bower_shared::format::size_label;

use crate::accessibility;
use crate::colour::token;
// An explicit list, because the prelude glob also brings gpui's `test` name.
use crate::gpui_prelude::{
    Context, Div, IntoElement, ParentElement, Render, Styled, Window, div, px,
};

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

/// The short name of one plan kind, for a row.
fn kind_label(kind: PlanKind) -> &'static str {
    match kind {
        PlanKind::Copy => "copy",
        PlanKind::Move => "move",
        PlanKind::Trash => "trash",
        PlanKind::Delete => "delete",
        PlanKind::Extract => "extract",
        PlanKind::Compress => "compress",
        PlanKind::Checksum => "checksum",
        PlanKind::FolderSize => "folder size",
        PlanKind::RestoreTrash => "restore trash",
        PlanKind::EmptyTrash => "empty trash",
    }
}

/// One drawn row of the task panel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskRow {
    pub id: TaskId,
    pub text: String,
    pub cancel: bool,
    pub failed: bool,
}

/// The task list panel (R-30).
pub struct TaskPanel {
    pub views: Vec<TaskView>,
    pub cursor: usize,
    pub theme: Theme,
}

impl TaskPanel {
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
                    kind_label(view.kind),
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
        let text_colour = token(&self.theme, "row", "name");
        let cursor_colour = token(&self.theme, "row", "cursor_bg");
        let cancel_colour = token(&self.theme, "row", "meta");
        let error_colour = token(&self.theme, "palette", "rejected");
        let mut column = div().flex().flex_col().gap(px(4.0)).px(px(8.0)).py(px(6.0));
        for (index, row) in self.rows().into_iter().enumerate() {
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
            if index == self.cursor {
                line = line.bg(cursor_colour);
            }
            if row.cancel {
                line = line.child(
                    div()
                        .text_size(px(11.0))
                        .text_color(cancel_colour)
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
    use super::*;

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
}
