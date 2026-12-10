//! State and commands. No gpui view code and no `std::fs` (design section 2).

pub mod chord;
pub mod command;
pub mod commands;
pub mod focus;
pub mod history;
pub mod layout;
pub mod plan;
pub mod registry;
pub mod state;
pub mod task;

pub use chord::{Chord, ChordError, Mods, Sequence, Trie, expand_leader, parse_sequence};
pub use command::{CmdCtx, Command, CommandId, Group, InputSpec, Outcome};
pub use commands::{
    FileCopy, FileDelete, FileMove, FileTrash, PasteCopy, PasteMove, TaskCancel, TaskList,
    TogglePreview, file_commands, preview_commands, task_commands,
};
pub use focus::FocusId;
pub use history::DirHistory;
pub use layout::{Axis, Crossing, Node, Pane, Tab};
pub use plan::{ConflictPolicy, Plan, PlanItem, PlanKind, PlanRequest, build_plan, keep_both_name};
pub use registry::Registry;
pub use state::{AppState, MarkSet, Place, PlaceKind, PreviewState, SidebarState};
pub use task::{Priority, TaskEngine, TaskId, TaskState, TaskView};
