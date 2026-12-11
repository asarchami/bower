//! State and commands. No gpui view code and no `std::fs` (design section 2).

pub mod catalog;
pub mod chord;
pub mod command;
pub mod commands;
pub mod drag;
pub mod focus;
pub mod history;
pub mod i18n;
pub mod keymap;
pub mod layout;
pub mod notifier;
pub mod opener;
pub mod plan;
pub mod process;
pub mod registry;
pub mod search;
pub mod sidebar;
pub mod state;
pub mod tabs;
pub mod task;

pub use catalog::{CommandRow, full_registry, rows};
pub use chord::{Chord, ChordError, Mods, Sequence, Trie, expand_leader, parse_sequence};
pub use command::{CmdCtx, Command, CommandId, Group, InputSpec, Outcome};
pub use commands::{
    AppShell, AppTerminal, CycleLinemode, FavoriteAdd, FavoriteMoveDown, FavoriteMoveUp,
    FavoriteRemove, FavoriteRename, FileCopy, FileDelete, FileMove, FileTrash, PasteCopy,
    PasteMove, SortExt, SortMtime, SortName, SortReverse, SortSize, TabClose, TabNew, TabNext,
    TabPrev, TabRename, TabSelect, TabSwap, TaskCancel, TaskList, ToggleHidden, TogglePreview,
    ViewFilter, app_commands, apply_filter, file_commands, preview_commands, shell_spec,
    sidebar_commands, tab_commands, task_commands, view_commands,
};
pub use drag::{DragAction, DragOrigin, DragSession, DropZone, START_PX, plan_of, zone_for};
pub use focus::FocusId;
pub use history::DirHistory;
pub use i18n::Bundle;
pub use keymap::{Bindings, KeymapError, Section, build as build_keymap};
pub use layout::{Axis, Crossing, Node, Pane, Tab};
pub use notifier::{Notice, NoticeKind, Notifier};
pub use opener::{OpenAction, resolve};
pub use plan::{ConflictPolicy, Plan, PlanItem, PlanKind, PlanRequest, build_plan, keep_both_name};
pub use process::{ProcessSpec, spawn, spec_of};
pub use registry::Registry;
pub use search::{SearchState, filter_rows, score, search_entries};
pub use sidebar::{
    FixedFolders, add_favorite, favorite_rows, fixed_places, mount_places, move_favorite,
    remove_favorite, rename_favorite,
};
pub use state::{AppState, MarkSet, Place, PlaceKind, PreviewState, SidebarState};
pub use tabs::{activate, close, duplicate, next, prev, rename, swap};
pub use task::{Priority, TaskEngine, TaskId, TaskState, TaskView};
