//! The command table of design section 9.1 (D-29).
//!
//! The table is the source of truth. A test reads `docs/initial/design.md`
//! and this module, so a stray id or a missing row fails the test.

use crate::commands;
use crate::preview;
use crate::{CmdCtx, Command, CommandId, Group, Outcome, Registry};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// One row of the table in design section 9.1.
pub struct CommandRow {
    pub id: &'static str,
    pub title: &'static str,
    pub group: Group,
    /// The keymap section that holds the default chords.
    pub section: &'static str,
    pub chords: &'static [&'static str],
    /// The requirement id. A dash means an app rule (design section 9.1).
    pub requirement: &'static str,
}

/// One table row, for the table below.
const fn row(
    id: &'static str,
    title: &'static str,
    group: Group,
    section: &'static str,
    chords: &'static [&'static str],
    requirement: &'static str,
) -> CommandRow {
    CommandRow {
        id,
        title,
        group,
        section,
        chords,
        requirement,
    }
}

/// Every row of design section 9.1, in table order.
pub fn rows() -> &'static [CommandRow] {
    ROWS
}

const ROWS: &[CommandRow] = &[
    row(
        "pane:enter",
        "Open",
        Group::Navigate,
        "mgr",
        &["Enter"],
        "R-4, R-98",
    ),
    row(
        "pane:parent",
        "Parent",
        Group::Navigate,
        "mgr",
        &["h"],
        "R-4",
    ),
    row(
        "pane:goto",
        "Go to path",
        Group::Navigate,
        "mgr",
        &[],
        "R-1",
    ),
    row(
        "pane:close",
        "Close pane",
        Group::View,
        "mgr",
        &["Ctrl+w p q"],
        "R-16",
    ),
    row(
        "pane:history-back",
        "Back",
        Group::Navigate,
        "mgr",
        &["H"],
        "R-10",
    ),
    row(
        "pane:history-forward",
        "Forward",
        Group::Navigate,
        "mgr",
        &["L"],
        "R-10",
    ),
    row(
        "nav:frecency",
        "Recent folders",
        Group::Navigate,
        "mgr",
        &[],
        "R-2",
    ),
    row(
        "cursor:down",
        "Down",
        Group::Navigate,
        "mgr",
        &["j", "Down"],
        "R-3",
    ),
    row(
        "cursor:up",
        "Up",
        Group::Navigate,
        "mgr",
        &["k", "Up"],
        "R-3",
    ),
    row("cursor:top", "Top", Group::Navigate, "mgr", &["gg"], "R-3"),
    row(
        "cursor:bottom",
        "Bottom",
        Group::Navigate,
        "mgr",
        &["G"],
        "R-3",
    ),
    row(
        "cursor:page-down",
        "Page down",
        Group::Navigate,
        "mgr",
        &["Ctrl+d", "PageDown"],
        "R-3",
    ),
    row(
        "cursor:page-up",
        "Page up",
        Group::Navigate,
        "mgr",
        &["Ctrl+u", "PageUp"],
        "R-3",
    ),
    row(
        "focus:next",
        "Next region",
        Group::View,
        "mgr",
        &["Ctrl+w f"],
        "R-13, D-32",
    ),
    row(
        "focus:left",
        "Focus left",
        Group::View,
        "mgr",
        &["Ctrl+w h", "Ctrl+h"],
        "R-13",
    ),
    row(
        "focus:down",
        "Focus down",
        Group::View,
        "mgr",
        &["Ctrl+w j", "Ctrl+j"],
        "R-13",
    ),
    row(
        "focus:up",
        "Focus up",
        Group::View,
        "mgr",
        &["Ctrl+w k", "Ctrl+k"],
        "R-13",
    ),
    row(
        "focus:right",
        "Focus right",
        Group::View,
        "mgr",
        &["Ctrl+w l", "Ctrl+l"],
        "R-13",
    ),
    row(
        "view:split-v",
        "Split vertical",
        Group::View,
        "mgr",
        &["Ctrl+w p v"],
        "R-11",
    ),
    row(
        "pane:swap",
        "Swap panes",
        Group::View,
        "mgr",
        &["Ctrl+w p x"],
        "R-11",
    ),
    row(
        "view:split-h",
        "Split horizontal",
        Group::View,
        "mgr",
        &["Ctrl+w p s"],
        "R-11",
    ),
    row(
        "view:sort-name",
        "Sort by name",
        Group::View,
        "mgr",
        &[", n"],
        "R-32",
    ),
    row(
        "view:sort-size",
        "Sort by size",
        Group::View,
        "mgr",
        &[", s"],
        "R-32",
    ),
    row(
        "view:sort-mtime",
        "Sort by time",
        Group::View,
        "mgr",
        &[", m"],
        "R-32",
    ),
    row(
        "view:sort-ext",
        "Sort by extension",
        Group::View,
        "mgr",
        &[", e"],
        "R-32",
    ),
    row(
        "view:sort-reverse",
        "Reverse the order",
        Group::View,
        "mgr",
        &[", r"],
        "R-32",
    ),
    row(
        "view:toggle-dirs-first",
        "Directories first",
        Group::View,
        "mgr",
        &[],
        "R-3",
    ),
    row(
        "view:toggle-natural-sort",
        "Natural sort",
        Group::View,
        "mgr",
        &[],
        "R-3",
    ),
    row(
        "view:toggle-case-insensitive",
        "Case-insensitive sort",
        Group::View,
        "mgr",
        &[],
        "R-3",
    ),
    row(
        "view:mode-icons",
        "Icons view",
        Group::View,
        "mgr",
        &[],
        "R-2",
    ),
    row(
        "view:mode-details",
        "Details view",
        Group::View,
        "mgr",
        &[],
        "R-2",
    ),
    row(
        "view:mode-columns",
        "Columns view",
        Group::View,
        "mgr",
        &[],
        "R-2",
    ),
    row(
        "view:toggle-column",
        "Toggle column",
        Group::View,
        "mgr",
        &[],
        "R-3",
    ),
    row(
        "view:toggle-auto-hide-tabs",
        "Auto-hide single tab",
        Group::View,
        "mgr",
        &[],
        "R-10",
    ),
    row("view:filter", "Filter", Group::View, "mgr", &["f"], "R-33"),
    row(
        "view:toggle-hidden",
        "Hidden files",
        Group::View,
        "mgr",
        &[".", ", h"],
        "R-35",
    ),
    row(
        "view:cycle-linemode",
        "Row columns",
        Group::View,
        "mgr",
        &[", c"],
        "R-35",
    ),
    row(
        "sidebar:toggle",
        "Toggle sidebar",
        Group::View,
        "mgr",
        &["Ctrl+b"],
        "R-9",
    ),
    row(
        "preview:open",
        "Preview",
        Group::View,
        "mgr",
        &["l", "Right"],
        "R-97, D-80",
    ),
    row(
        "pane:follow-link",
        "Follow link",
        Group::View,
        "mgr",
        &[",l"],
        "R-120",
    ),
    row(
        "pane:elevate",
        "Elevate the pane",
        Group::View,
        "mgr",
        &["Ctrl+w r"],
        "R-103, R-104",
    ),
    row(
        "pane:drop-elevation",
        "Drop root mode",
        Group::View,
        "mgr",
        &["Ctrl+w R"],
        "R-103",
    ),
    row(
        "sidebar:cursor-down",
        "Next place",
        Group::Navigate,
        "sidebar",
        &["j"],
        "R-6, R-7",
    ),
    row(
        "sidebar:cursor-up",
        "Previous place",
        Group::Navigate,
        "sidebar",
        &["k"],
        "R-6, R-7",
    ),
    row(
        "sidebar:goto",
        "Open the place",
        Group::Navigate,
        "sidebar",
        &["l", "Enter"],
        "R-8",
    ),
    row(
        "sidebar:open-in-new-tab",
        "Open in new tab",
        Group::Navigate,
        "sidebar",
        &["t", "Ctrl+Enter"],
        "R-11",
    ),
    row(
        "sidebar:toggle-section",
        "Toggle section",
        Group::Navigate,
        "sidebar",
        &["z"],
        "R-15",
    ),
    row(
        "sidebar:favorite-add",
        "Add current directory to Favorites",
        Group::File,
        "mgr",
        &["Ctrl+w a"],
        "R-7",
    ),
    row(
        "file:favorite-add",
        "Add to Favorites",
        Group::File,
        "mgr",
        &["Ctrl+w A"],
        "R-161",
    ),
    row(
        "sidebar:favorite-remove",
        "Remove a favorite",
        Group::File,
        "sidebar",
        &["d", "Delete"],
        "R-7",
    ),
    row(
        "sidebar:favorite-rename",
        "Rename a favorite",
        Group::File,
        "sidebar",
        &["r"],
        "R-7",
    ),
    row(
        "sidebar:favorite-move-up",
        "Move up",
        Group::File,
        "sidebar",
        &["K"],
        "R-7",
    ),
    row(
        "sidebar:favorite-move-down",
        "Move down",
        Group::File,
        "sidebar",
        &["J"],
        "R-7",
    ),
    row(
        "select:toggle",
        "Toggle a mark",
        Group::Select,
        "mgr",
        &["Space"],
        "R-25",
    ),
    row(
        "select:visual",
        "Range select",
        Group::Select,
        "mgr",
        &["v"],
        "R-26",
    ),
    row(
        "select:clear",
        "Clear the marks",
        Group::Select,
        "mgr",
        &["Ctrl+Shift+Space"],
        "R-26",
    ),
    row(
        "select:all",
        "Mark every row",
        Group::Select,
        "mgr",
        &["Ctrl+a"],
        "R-118",
    ),
    row(
        "select:none",
        "Drop every mark",
        Group::Select,
        "mgr",
        &["Ctrl+n"],
        "R-118",
    ),
    row(
        "select:invert",
        "Invert the marks",
        Group::Select,
        "mgr",
        &[",v"],
        "R-118",
    ),
    row(
        "select:glob",
        "Mark a glob",
        Group::Select,
        "mgr",
        &[",g"],
        "R-118",
    ),
    row(
        "select:same-ext",
        "Mark the same suffix",
        Group::Select,
        "mgr",
        &[",x"],
        "R-118",
    ),
    row(
        "paste:copy",
        "Copy to the other pane",
        Group::File,
        "mgr",
        &["yc"],
        "R-14",
    ),
    row(
        "paste:move",
        "Move to the other pane",
        Group::File,
        "mgr",
        &["ym"],
        "R-14",
    ),
    row(
        "file:yank",
        "Copy",
        Group::File,
        "mgr",
        &["y"],
        "R-109, D-83",
    ),
    row("file:cut", "Cut", Group::File, "mgr", &["x"], "R-109"),
    row(
        "file:paste",
        "Paste",
        Group::File,
        "mgr",
        &["p"],
        "R-110, R-136",
    ),
    row(
        "clipboard:clear",
        "Clear the clipboard",
        Group::File,
        "mgr",
        &[",k"],
        "R-109",
    ),
    row(
        "file:duplicate",
        "Duplicate",
        Group::File,
        "mgr",
        &[",d"],
        "R-112",
    ),
    row(
        "file:chmod",
        "Change mode",
        Group::File,
        "mgr",
        &[",p"],
        "R-113, D-92",
    ),
    row(
        "file:chown",
        "Change owner",
        Group::File,
        "mgr",
        &[",o"],
        "R-113, D-92",
    ),
    row("file:touch", "Touch", Group::File, "mgr", &[",t"], "R-113"),
    row(
        "file:properties",
        "Properties",
        Group::File,
        "mgr",
        &["Ctrl+i"],
        "R-114",
    ),
    row(
        "file:checksum",
        "Checksum",
        Group::File,
        "mgr",
        &[",C"],
        "R-117",
    ),
    row(
        "file:folder-size",
        "Folder size",
        Group::File,
        "mgr",
        &[",z"],
        "R-126",
    ),
    row(
        "file:copy-path",
        "Copy path",
        Group::File,
        "mgr",
        &["Ctrl+Shift+C"],
        "R-119",
    ),
    row(
        "file:copy-name",
        "Copy name",
        Group::File,
        "mgr",
        &[",N"],
        "R-119",
    ),
    row(
        "file:execute",
        "Execute",
        Group::File,
        "mgr",
        &[",R"],
        "R-127",
    ),
    row(
        "device:mount",
        "Mount",
        Group::File,
        "mgr",
        &[",M"],
        "R-116",
    ),
    row(
        "device:unmount",
        "Unmount",
        Group::File,
        "mgr",
        &[",U"],
        "R-116",
    ),
    row(
        "device:eject",
        "Eject",
        Group::File,
        "mgr",
        &[",X"],
        "R-116",
    ),
    row(
        "file:trash",
        "Move to trash",
        Group::File,
        "mgr",
        &["d", "D"],
        "R-130",
    ),
    row(
        "file:delete",
        "Delete permanently",
        Group::File,
        "mgr",
        &[],
        "R-10, D-5",
    ),
    row(
        "ssh:add",
        "Add SSH server",
        Group::File,
        "mgr",
        &[],
        "R-1, R-4, R-14",
    ),
    row(
        "ssh:reconnect",
        "Reconnect",
        Group::File,
        "mgr",
        &[],
        "R-15",
    ),
    row(
        "ssh:remove",
        "Remove saved server",
        Group::File,
        "mgr",
        &[],
        "R-4, R-14",
    ),
    row(
        "trash:browse",
        "Browse the trash",
        Group::File,
        "mgr",
        &[",T"],
        "R-115",
    ),
    row(
        "trash:restore",
        "Restore from trash",
        Group::File,
        "mgr",
        &[",u"],
        "R-115",
    ),
    row(
        "trash:empty",
        "Empty the trash",
        Group::File,
        "mgr",
        &[",E"],
        "R-115",
    ),
    row("file:undo", "Undo", Group::File, "mgr", &["u"], "R-128"),
    row(
        "file:redo",
        "Redo",
        Group::File,
        "mgr",
        &["Ctrl+Shift+Z"],
        "R-128",
    ),
    row(
        "undo:history",
        "Undo history",
        Group::File,
        "mgr",
        &[",H"],
        "R-129",
    ),
    row(
        "archive:browse",
        "Browse the archive",
        Group::File,
        "mgr",
        &[",b"],
        "R-121",
    ),
    row("file:rename", "Rename", Group::File, "mgr", &["r"], "R-29"),
    row(
        "file:bulk-rename",
        "Bulk rename",
        Group::File,
        "mgr",
        &[],
        "R-7",
    ),
    row(
        "file:editor-rename",
        "Rename in editor",
        Group::File,
        "mgr",
        &[],
        "R-7",
    ),
    row(
        "file:create-dir",
        "New directory",
        Group::File,
        "mgr",
        &["md"],
        "R-28",
    ),
    row(
        "file:create-file",
        "New file",
        Group::File,
        "mgr",
        &["mf"],
        "R-28",
    ),
    row(
        "file:create-symlink",
        "New symlink",
        Group::File,
        "mgr",
        &["ms"],
        "R-28",
    ),
    row(
        "file:create-hardlink",
        "New hard link",
        Group::File,
        "mgr",
        &["mh"],
        "R-28",
    ),
    row(
        "file:open-with",
        "Open with",
        Group::File,
        "mgr",
        &["<leader>o"],
        "R-36",
    ),
    row(
        "file:extract",
        "Decompress",
        Group::File,
        "mgr",
        &["Ctrl+e"],
        "R-38",
    ),
    row(
        "file:compress",
        "Compress",
        Group::File,
        "mgr",
        &["Ctrl+Shift+e"],
        "R-38",
    ),
    row(
        "file:keymap-reset",
        "Reset one binding",
        Group::App,
        "keymap",
        &["r"],
        "R-48",
    ),
    row(
        "file:keymap-reset-all",
        "Reset the keymap",
        Group::App,
        "keymap",
        &["R"],
        "R-48, D-31",
    ),
    row(
        "find:current",
        "Find here",
        Group::Navigate,
        "mgr",
        &["/", "<leader>f"],
        "R-73",
    ),
    row(
        "find:recursive",
        "Find below",
        Group::Navigate,
        "mgr",
        &["<leader>/"],
        "R-34",
    ),
    row(
        "find:content",
        "Find content",
        Group::Navigate,
        "mgr",
        &[],
        "R-10",
    ),
    row("task:list", "Task list", Group::App, "mgr", &["?"], "R-30"),
    row(
        "task:cancel",
        "Cancel a task",
        Group::App,
        "task",
        &["d"],
        "R-30",
    ),
    row(
        "tab:new",
        "New tab",
        Group::Tab,
        "mgr",
        &["t", "Ctrl+w t n"],
        "R-43",
    ),
    row(
        "tab:close",
        "Close tab",
        Group::Tab,
        "tab",
        &["q", "Ctrl+w t q"],
        "R-43",
    ),
    row(
        "tab:close-others",
        "Close other tabs",
        Group::Tab,
        "mgr",
        &["Ctrl+w t Q"],
        "R-94",
    ),
    row(
        "tab:rename",
        "Rename tab",
        Group::Tab,
        "tab",
        &["r", "Ctrl+w t r"],
        "R-43",
    ),
    row(
        "tab:swap",
        "Swap tabs",
        Group::Tab,
        "tab",
        &["x", "Ctrl+w x"],
        "R-43",
    ),
    row(
        "tab:next",
        "Next tab",
        Group::Tab,
        "tab",
        &["]", "Ctrl+Shift+L"],
        "R-43",
    ),
    row(
        "tab:prev",
        "Previous tab",
        Group::Tab,
        "tab",
        &["[", "Ctrl+Shift+H"],
        "R-43",
    ),
    row(
        "tab:select",
        "Select a tab",
        Group::Tab,
        "tab",
        &[
            "1", "2", "3", "4", "5", "6", "7", "8", "9", "Ctrl+1", "Ctrl+2", "Ctrl+3", "Ctrl+4",
            "Ctrl+5", "Ctrl+6", "Ctrl+7", "Ctrl+8", "Ctrl+9",
        ],
        "R-43, R-56",
    ),
    row(
        "drag:cancel",
        "Cancel the drag",
        Group::File,
        "drag",
        &["Esc"],
        "R-65",
    ),
    row(
        "input:cancel",
        "Cancel the input",
        Group::App,
        "input",
        &["Esc"],
        "R-69",
    ),
    row(
        "input:context-menu",
        "Context menu",
        Group::App,
        "mgr",
        &[",,", "Ctrl+Shift+M"],
        "R-40",
    ),
    row(
        "app:palette",
        "Command palette",
        Group::App,
        "mgr",
        &[":"],
        "R-42",
    ),
    row(
        "app:shell",
        "Shell command",
        Group::App,
        "mgr",
        &["!"],
        "R-37",
    ),
    row(
        "app:terminal",
        "Terminal",
        Group::App,
        "mgr",
        &["Ctrl+w t"],
        "R-37",
    ),
    row(
        "app:keymap-editor",
        "Keymap editor",
        Group::App,
        "mgr",
        &["<leader>e"],
        "R-47",
    ),
    row(
        "app:open-config",
        "Open the config file",
        Group::App,
        "keymap",
        &["o"],
        "R-48",
    ),
    row("app:quit", "Quit", Group::App, "mgr", &["q"], "-"),
];

/// One command of a row that a later wave implements.
#[derive(Clone, Copy, Debug)]
struct CatalogCommand {
    row: CommandRow,
}

impl Command for CatalogCommand {
    fn id(&self) -> CommandId {
        CommandId(self.row.id)
    }

    fn title(&self) -> &'static str {
        self.row.title
    }

    fn group(&self) -> Group {
        self.row.group
    }

    fn default_keys(&self) -> &'static [&'static str] {
        self.row.chords
    }

    /// The row lands in a later wave, so the palette hides it (R-90).
    fn is_ready(&self) -> bool {
        false
    }

    fn run(&self, _cx: &mut CmdCtx) -> Outcome {
        Outcome::rejected(format!("{} lands in a later wave", self.row.id))
    }
}

/// The root-handled commands that are shipped and ready in the palette.
const READY_ROOT_IDS: &[&str] = &[
    "pane:goto",
    "nav:frecency",
    "file:bulk-rename",
    "file:editor-rename",
    "find:content",
];

/// One ready command that the root handles before the normal dispatch.
#[derive(Clone, Copy, Debug)]
struct ReadyRootCommand {
    row: CommandRow,
}

impl Command for ReadyRootCommand {
    fn id(&self) -> CommandId {
        CommandId(self.row.id)
    }

    fn title(&self) -> &'static str {
        self.row.title
    }

    fn group(&self) -> Group {
        self.row.group
    }

    fn default_keys(&self) -> &'static [&'static str] {
        self.row.chords
    }

    fn in_palette(&self) -> bool {
        true
    }

    fn run(&self, _cx: &mut CmdCtx) -> Outcome {
        Outcome::Handled
    }
}

/// Build the registry of design section 9.1 (D-29).
///
/// A real command of `commands.rs` keeps its own row. A root-handled ready
/// row joins with `ReadyRootCommand`. A row without a real command gets a
/// `CatalogCommand`.
pub fn full_registry() -> Registry {
    let mut registry = Registry::new();
    let shipped = commands::task_commands()
        .into_iter()
        .chain(commands::file_commands())
        .chain(commands::select_commands())
        .chain(commands::tab_commands())
        .chain(commands::sidebar_commands())
        .chain(commands::view_commands())
        .chain(commands::preview_commands())
        .chain(preview::archive_commands())
        .chain(commands::create_commands())
        .chain(commands::metadata_commands())
        .chain(commands::trash_commands())
        .chain(commands::ssh_commands())
        .chain(commands::app_commands())
        .chain(commands::root_commands())
        .chain(commands::search_commands())
        .chain(std::iter::once(
            Box::new(crate::drag::DragCancel) as Box<dyn Command>
        ))
        .chain(crate::nav_commands());
    for command in shipped {
        let _ = registry.add(command);
    }
    for row in rows() {
        if registry.get(CommandId(row.id)).is_some() {
            continue;
        }
        // The id is new, so this add cannot fail.
        if READY_ROOT_IDS.contains(&row.id) {
            let _ = registry.add(Box::new(ReadyRootCommand { row: *row }));
        } else {
            let _ = registry.add(Box::new(CatalogCommand { row: *row }));
        }
    }
    registry
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_holds_no_duplicate_id() {
        let mut ids: Vec<&str> = rows().iter().map(|row| row.id).collect();
        let count = ids.len();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), count);
    }

    #[test]
    fn every_id_holds_a_colon() {
        for row in rows() {
            assert!(row.id.contains(':'), "{} holds no colon", row.id);
        }
    }

    #[test]
    fn the_palette_row_holds_the_colon_chord() {
        let row = rows()
            .iter()
            .find(|row| row.id == "app:palette")
            .expect("the table holds the palette row");
        assert_eq!(row.chords, &[":"]);
    }

    #[test]
    fn the_full_registry_holds_one_command_for_each_row() {
        let registry = full_registry();
        assert_eq!(registry.len(), rows().len());
        assert!(!registry.is_empty());
    }

    #[test]
    fn the_file_delete_row_holds_no_chord() {
        let row = rows()
            .iter()
            .find(|row| row.id == "file:delete")
            .expect("the table holds the permanent delete row");
        assert!(row.chords.is_empty());
        assert!(full_registry().get(CommandId("file:delete")).is_some());
    }

    #[test]
    fn the_ssh_rows_hold_no_chord() {
        for id in ["ssh:add", "ssh:reconnect"] {
            let row = rows()
                .iter()
                .find(|row| row.id == id)
                .unwrap_or_else(|| panic!("the table holds no row for {id}"));
            assert!(row.chords.is_empty(), "{id}");
            assert!(full_registry().get(CommandId(id)).is_some(), "{id}");
        }
    }

    #[test]
    fn the_trash_row_holds_the_two_delete_chords() {
        let row = rows()
            .iter()
            .find(|row| row.id == "file:trash")
            .expect("the table holds the trash row");
        assert_eq!(row.chords, &["d", "D"]);
    }
}
