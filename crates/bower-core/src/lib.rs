//! State and commands. No gpui view code and no `std::fs` (design section 2).

// `Outcome::Conflict` keeps the full `ConflictPrompt` contract (R-6, A-8).
#![allow(clippy::result_large_err)]

pub mod catalog;
pub mod chord;
pub mod command;
pub mod commands;
pub mod drag;
pub mod editor_rename;
pub mod focus;
pub mod frecency;
pub mod history;
pub mod i18n;
pub mod io;
pub mod keymap;
pub mod layout;
pub mod notifier;
pub mod opener;
pub mod picker;
pub mod plan;
pub mod preview;
pub mod process;
pub mod register;
pub mod registry;
pub mod search;
pub mod sidebar;
pub mod ssh;
pub mod state;
pub mod tabs;
pub mod task;
pub mod undo;

pub use bower_fs::SortOptions;
pub use catalog::{CommandRow, full_registry, rows};
pub use chord::{Chord, ChordError, Mods, Sequence, Trie, expand_leader, parse_sequence};
pub use command::{Answer, CmdCtx, Command, CommandId, Group, InputSpec, Outcome};
pub use commands::{
    AppPalette, AppShell, AppTerminal, CursorBottom, CursorDown, CursorPageDown, CursorPageUp,
    CursorTop, CursorUp, CycleLinemode, FavoriteAdd, FavoriteFileAdd, FavoriteMoveDown,
    FavoriteMoveUp, FavoriteRemove, FavoriteRename, FileTrash, FindCurrent, FindRecursive,
    FocusDown, FocusLeft, FocusNext, FocusRight, FocusUp, InputCancel, PaneClose, PaneEnter,
    PaneHistoryBack, PaneHistoryForward, PaneParent, PasteCopy, PasteMove, SelectClear,
    SelectToggle, SelectVisual, SortExt, SortMtime, SortName, SortReverse, SortSize, SplitH,
    SplitV, TabClose, TabNew, TabNext, TabPrev, TabRename, TabSelect, TabSwap, TaskCancel,
    TaskList, ToggleHidden, ViewFilter, ViewModeColumns, ViewModeDetails, ViewModeIcons,
    ViewToggleAutoHideTabs, ViewToggleColumn, app_commands, apply_filter, file_commands,
    search_commands, shell_spec, sidebar_commands, tab_commands, task_commands, view_commands,
};
pub use drag::{
    DragAction, DragCancel, DragOrigin, DragSession, DropZone, START_PX, plan_of, zone_for,
};
pub use editor_rename::{editor_launch_spec, plan_editor_rename};
pub use focus::FocusId;
pub use frecency::{FrecencyRow, FrecencyStore};
pub use history::DirHistory;
pub use i18n::Bundle;
pub use io::{InlineSubmit, IoJob, IoReply, IoSubmit};
pub use keymap::{Bindings, KeymapError, Section, build as build_keymap};
pub use layout::{Axis, ColumnSlice, Crossing, Node, Pane, PaneDefaults, Tab, sort_key_from};
pub use notifier::{Notice, NoticeKind, Notifier};
pub use opener::{OpenAction, resolve};
pub use picker::{
    Choice, ChoiceKind, Filter, FilterKind, FilterPattern, MAX_LIST_ITEMS, MAX_PATH_BYTES,
    MAX_TEXT_BYTES, PickerMode, PickerOutcome, PickerRequest, filter_matches, initial_choice_value,
    mime_matches, unique_file_name, valid_file_name,
};
pub use plan::{
    ConflictChoice, ConflictPolicy, ConflictPrompt, Plan, PlanItem, PlanKind, PlanRequest,
    build_plan, keep_both_name,
};
pub use preview::{PreviewOpen, PreviewRules, preview_spec};
pub use process::{ProcessSpec, SpawnMode, run_feed, run_read, spawn, spec_of};
pub use register::{
    Clipboard, ClipboardFiles, Register, WaylandClipboard, gnome_copied_files, item_list,
    parse_gnome_copied_files, parse_uri_list, system_paste, uri_list, uri_list_crlf, wl_copy,
    wl_paste,
};
pub use registry::Registry;
pub use search::{
    NameQuery, SearchState, WILDCARD_POINTS, WildcardToken, compile_query, filter_rows,
    match_indices, match_name, score, search_entries,
};
pub use sidebar::{
    FixedFolders, add_favorite, add_favorite_file, apply_order, favorite_file_places,
    favorite_file_rows, favorite_places, favorite_rows, filter_device_mounts, fixed_places,
    mount_places, move_favorite, move_favorite_file, move_in_section, persist_snapshot,
    place_order_key, remove_favorite, remove_favorite_file, rename_favorite, rename_favorite_file,
    section_of, set_favorite_files, sync_favorite_files, toggle_section, visible_indices,
};
pub use ssh::{SshSessionEntry, SshState, allocate_session, bind, bind_in_tab, rebind};
pub use state::{
    AppState, MarkSet, Place, PlaceKind, RuntimeConfig, SIDEBAR_FILE_ROWS, SidebarSection,
    SidebarState,
};
pub use tabs::{activate, close, duplicate, next, prev, rename, swap};
pub use task::{Priority, TaskEngine, TaskId, TaskState, TaskView};
pub use undo::{
    HISTORY_ROWS, HistoryRow, ModeChange, OwnerChange, TimesChange, UndoAction, UndoState,
    UndoStep, location_of, redo_last, undo_last,
};

/// The navigation commands that wave 9 ships (design section 9.1).
///
/// A command holds the same chords as its catalog row, so a real command keeps
/// the default keys when it replaces the stub (D-38).
pub fn nav_commands() -> Vec<Box<dyn Command>> {
    vec![
        Box::new(commands::PaneEnter),
        Box::new(commands::PaneParent),
        Box::new(commands::PaneClose),
        Box::new(commands::PaneHistoryBack),
        Box::new(commands::PaneHistoryForward),
        Box::new(commands::CursorDown),
        Box::new(commands::CursorUp),
        Box::new(commands::CursorTop),
        Box::new(commands::CursorBottom),
        Box::new(commands::CursorPageDown),
        Box::new(commands::CursorPageUp),
        Box::new(commands::FocusNext),
        Box::new(commands::FocusLeft),
        Box::new(commands::FocusRight),
        Box::new(commands::FocusUp),
        Box::new(commands::FocusDown),
        Box::new(commands::SplitV),
        Box::new(commands::SplitH),
        Box::new(commands::PaneSwap),
        Box::new(commands::SelectToggle),
        Box::new(commands::SelectVisual),
        Box::new(commands::SelectClear),
        Box::new(commands::InputCancel),
    ]
}
