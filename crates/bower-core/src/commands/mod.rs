//! The first commands of the registry (design section 9.1, D-29).

use crate::Command;
use crate::preview::PreviewOpen;

mod app_cmds;
mod common;
mod create_cmds;
mod favorite_cmds;
mod file_cmds;
mod metadata_cmds;
mod nav_cmds;
mod operation_cmds;
mod search_cmds;
mod select_cmds;
mod sidebar_cmds;
mod ssh_cmds;
mod tab_cmds;
mod task_cmds;
mod undo_cmds;
mod view_cmds;

#[cfg(test)]
mod test_support;
#[cfg(test)]
mod tests;

pub use app_cmds::{AppPalette, AppQuit, AppShell, AppTerminal, InputContextMenu, shell_spec};
pub(crate) use common::{in_archive, root_mode_pane, user_can_read};
pub use create_cmds::{
    CreateKind, FileCreateDir, FileCreateFile, FileCreateHardlink, FileCreateSymlink, FileOpenWith,
    apply_create, opener_action,
};
pub use favorite_cmds::{
    FavoriteAdd, FavoriteFileAdd, FavoriteMoveDown, FavoriteMoveUp, FavoriteRemove, FavoriteRename,
};
pub use file_cmds::{
    ClipboardClear, FileCompress, FileCut, FileDuplicate, FileExtract, FilePaste, FileRename,
    FileTrash, FileYank, PasteCopy, PasteMove, TrashBrowse, TrashEmpty, TrashRestore,
};
#[cfg(test)]
pub(crate) use file_cmds::{fill_register, paste, trash_files_dir, trash_files_dir_of};
pub use metadata_cmds::{
    FileChmod, FileChown, FileTouch, parse_mode, parse_owner_spec, parse_touch_time,
};
#[cfg(test)]
pub(crate) use metadata_cmds::{MODE_FORMS, OWNER_FORMS};
#[allow(unused_imports)]
pub(crate) use nav_cmds::extract_target;
pub use nav_cmds::{
    CursorBottom, CursorDown, CursorPageDown, CursorPageUp, CursorTop, CursorUp, FocusDown,
    FocusLeft, FocusNext, FocusRight, FocusUp, PaneClose, PaneDropElevation, PaneElevate,
    PaneEnter, PaneHistoryBack, PaneHistoryForward, PaneParent, PaneSwap, SplitH, SplitV,
};
pub(crate) use nav_cmds::{cursor_entry, move_pane};
pub use operation_cmds::{
    DeviceEject, DeviceMount, DeviceUnmount, FileChecksum, FileCopyName, FileCopyPath, FileExecute,
    FileFolderSize, FileProperties, PaneFollowLink,
};
#[cfg(test)]
pub(crate) use operation_cmds::{copy_names, copy_paths};
pub use search_cmds::{FindCurrent, FindRecursive};
pub use select_cmds::{
    InputCancel, SelectAll, SelectClear, SelectGlob, SelectInvert, SelectNone, SelectSameExt,
    SelectToggle, SelectVisual,
};
pub use sidebar_cmds::{
    SidebarCursorDown, SidebarCursorUp, SidebarGoto, SidebarOpenInNewTab, SidebarToggleSection,
};
pub use ssh_cmds::{FileDelete, SshAdd, SshReconnect, SshRemove};
pub use tab_cmds::{
    TabClose, TabCloseOthers, TabNew, TabNext, TabPrev, TabRename, TabSelect, TabSwap,
};
pub use task_cmds::{TaskCancel, TaskList};
#[cfg(test)]
pub(crate) use undo_cmds::undo_step_with_elevated;
pub use undo_cmds::{FileRedo, FileUndo, UndoHistory, history_walk_ids};
pub use view_cmds::{
    CycleLinemode, SortExt, SortMtime, SortName, SortReverse, SortSize, ToggleCaseInsensitive,
    ToggleDirsFirst, ToggleHidden, ToggleNaturalSort, ViewFilter, ViewModeColumns, ViewModeDetails,
    ViewModeIcons, ViewToggleAutoHideTabs, ViewToggleColumn, apply_filter,
};

/// The app commands that wave 8 ships (design section 9.1).
///
/// The list stays apart from the other lists, so each earlier list keeps its
/// size. The catalog keeps the chords of these two ids (D-29).
pub fn app_commands() -> Vec<Box<dyn Command>> {
    vec![
        Box::new(AppShell),
        Box::new(AppTerminal),
        Box::new(AppPalette),
        Box::new(InputContextMenu),
        Box::new(AppQuit),
    ]
}

/// The file commands that wave 4 ships (design section 9.1).
///
/// The full registry table of design section 9.1 joins here in W6.
pub fn file_commands() -> Vec<Box<dyn Command>> {
    vec![
        Box::new(FileYank),
        Box::new(FileCut),
        Box::new(FilePaste),
        Box::new(ClipboardClear),
        Box::new(FileDuplicate),
        Box::new(FileTrash),
        Box::new(FileRename),
        Box::new(PasteCopy),
        Box::new(PasteMove),
        Box::new(FileUndo),
        Box::new(FileRedo),
        Box::new(UndoHistory),
        Box::new(FileExtract),
        Box::new(FileCompress),
    ]
}

/// The select commands that wave 4 ships (R-118).
///
/// The three commands of the initial table stay in `nav_commands`. This list
/// holds the new mark commands, so the wave 4 list keeps its size.
pub fn select_commands() -> Vec<Box<dyn Command>> {
    vec![
        Box::new(SelectAll),
        Box::new(SelectNone),
        Box::new(SelectInvert),
        Box::new(SelectGlob),
        Box::new(SelectSameExt),
    ]
}

/// The create and opener commands that wave 8 ships (design section 9.1).
///
/// The list stays apart from `file_commands`, so the wave 4 list keeps its
/// size. The catalog keeps the chords of these five ids (D-29).
pub fn create_commands() -> Vec<Box<dyn Command>> {
    vec![
        Box::new(FileCreateDir),
        Box::new(FileCreateFile),
        Box::new(FileCreateSymlink),
        Box::new(FileCreateHardlink),
        Box::new(FileOpenWith),
    ]
}

/// The commands that wave 4 ships.
///
/// The full registry table of design section 9.1 joins here in W6.
pub fn task_commands() -> Vec<Box<dyn Command>> {
    vec![Box::new(TaskList), Box::new(TaskCancel)]
}

/// The tab commands that wave 5 ships (design section 9.1).
///
/// The full registry table of design section 9.1 joins here in W6.
pub fn tab_commands() -> Vec<Box<dyn Command>> {
    vec![
        Box::new(TabNew),
        Box::new(TabClose),
        Box::new(TabCloseOthers),
        Box::new(TabRename),
        Box::new(TabSwap),
        Box::new(TabNext),
        Box::new(TabPrev),
        Box::new(TabSelect),
    ]
}

/// The sidebar and favorite commands that wave 5 ships (design section 9.1).
///
/// The list stays apart from `tab_commands`, so each earlier list keeps its
/// size.
pub fn sidebar_commands() -> Vec<Box<dyn Command>> {
    vec![
        Box::new(FavoriteAdd),
        Box::new(FavoriteFileAdd),
        Box::new(FavoriteRemove),
        Box::new(FavoriteRename),
        Box::new(FavoriteMoveUp),
        Box::new(FavoriteMoveDown),
        Box::new(SidebarCursorDown),
        Box::new(SidebarCursorUp),
        Box::new(SidebarGoto),
        Box::new(SidebarOpenInNewTab),
        Box::new(SidebarToggleSection),
    ]
}

/// The view commands that wave 8 ships (design section 9.1).
///
/// The catalog holds the chords of these eight ids (D-29), so `default_keys`
/// stays empty here.
pub fn view_commands() -> Vec<Box<dyn Command>> {
    vec![
        Box::new(SortName),
        Box::new(SortSize),
        Box::new(SortMtime),
        Box::new(SortExt),
        Box::new(SortReverse),
        Box::new(ViewFilter),
        Box::new(ToggleHidden),
        Box::new(CycleLinemode),
        Box::new(ToggleDirsFirst),
        Box::new(ToggleNaturalSort),
        Box::new(ToggleCaseInsensitive),
        Box::new(ViewModeIcons),
        Box::new(ViewModeDetails),
        Box::new(ViewModeColumns),
        Box::new(ViewToggleColumn::default()),
        Box::new(ViewToggleAutoHideTabs),
    ]
}

/// The preview command that wave 3 ships (design section 9.1, D-80).
///
/// The catalog holds the `l` and `Right` chords, so `default_keys` names the
/// same pair here.
pub fn preview_commands() -> Vec<Box<dyn Command>> {
    vec![Box::new(PreviewOpen)]
}

/// The root-mode commands of wave 7 (R-103, R-104).
pub fn root_commands() -> Vec<Box<dyn Command>> {
    vec![Box::new(PaneElevate), Box::new(PaneDropElevation)]
}

/// The trash commands that wave 4 ships (R-115, R-130).
///
/// The list stays apart from `file_commands`, so the wave 4 list keeps its
/// size.
pub fn trash_commands() -> Vec<Box<dyn Command>> {
    vec![
        Box::new(TrashBrowse),
        Box::new(TrashRestore),
        Box::new(TrashEmpty),
    ]
}

/// The search commands that wave 2 ships (R-216, D-198).
///
/// The catalog holds the chords of both ids (D-29). Root intercepts both ids
/// before dispatch, so each run answers `Outcome::Handled`.
pub fn search_commands() -> Vec<Box<dyn Command>> {
    vec![Box::new(FindCurrent), Box::new(FindRecursive)]
}

/// The SSH, reconnect, and permanent delete commands (R-1, R-10, R-15).
///
/// The list stays apart from `file_commands`, so each earlier list keeps its
/// size. The catalog holds the empty chord row of each id.
pub fn ssh_commands() -> Vec<Box<dyn Command>> {
    vec![
        Box::new(SshAdd),
        Box::new(SshRemove),
        Box::new(SshReconnect),
        Box::new(FileDelete),
    ]
}

/// The metadata and operation commands that wave 6 ships (R-113 to R-127).
///
/// The list stays apart from `file_commands`, so each earlier list keeps its
/// size. The catalog holds the chords of these ids (D-29).
pub fn metadata_commands() -> Vec<Box<dyn Command>> {
    vec![
        Box::new(FileChmod),
        Box::new(FileChown),
        Box::new(FileTouch),
        Box::new(FileProperties),
        Box::new(FileChecksum),
        Box::new(FileFolderSize),
        Box::new(FileCopyPath),
        Box::new(FileCopyName),
        Box::new(PaneFollowLink),
        Box::new(FileExecute),
        Box::new(DeviceMount),
        Box::new(DeviceUnmount),
        Box::new(DeviceEject),
    ]
}
