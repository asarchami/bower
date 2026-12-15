//! Task list and task cancel commands.

use crate::task::TaskState;
use crate::{CmdCtx, Command, CommandId, Group, Outcome};

/// Show or hide the task list panel (R-30).
///
/// Opening the list closes the palette, because one overlay holds the keyboard
/// at a time (R-88). Closing the list leaves the palette alone, so `Esc` closes
/// only the list.
///
/// The default chord `?` lives in `keymap.toml` and in design section 9.1.
#[derive(Clone, Copy, Debug, Default)]
pub struct TaskList;

impl Command for TaskList {
    fn id(&self) -> CommandId {
        CommandId("task:list")
    }

    fn title(&self) -> &'static str {
        "Task list"
    }

    fn group(&self) -> Group {
        Group::App
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &["?"]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        cx.state.tasks_open = !cx.state.tasks_open;
        if cx.state.tasks_open {
            cx.state.palette_open = false;
            cx.state.palette_query.clear();
            cx.state.palette_cursor = 0;
        }
        Outcome::Handled
    }
}

/// Cancel the task under the task cursor (R-30).
///
/// The default chord `d` lives in `keymap.toml` and in design section 9.1.
#[derive(Clone, Copy, Debug, Default)]
pub struct TaskCancel;

impl Command for TaskCancel {
    fn id(&self) -> CommandId {
        CommandId("task:cancel")
    }

    fn title(&self) -> &'static str {
        "Cancel a task"
    }

    fn group(&self) -> Group {
        Group::App
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &["d"]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        let views = cx.tasks.snapshot();
        let Some(view) = views.get(cx.state.task_cursor) else {
            return Outcome::rejected("the task list holds no task at the cursor");
        };
        if view.state != TaskState::Running {
            return Outcome::rejected("the task is not running");
        }
        cx.tasks.cancel(view.id);
        Outcome::Handled
    }
}
