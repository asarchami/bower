//! The context menu build (R-40, R-143, design section 9).
//!
//! The menu reads the same registry as the palette. It keeps the commands of
//! one group, and it drops each command that cannot run in the current place.
//! The module holds plain data and pure functions, so a test reads it with no
//! window.

use bower_core::command::PaletteContext;
use bower_core::{Bindings, CommandId, Group, PlaceKind, Registry, SidebarState};
use bower_shared::Kind;

/// The number of entries in one context-menu window (R-192, D-182).
pub const MENU_WINDOW_ROWS: usize = 10;

/// The window margin of the anchored context menu (R-181, D-174).
pub const MENU_WINDOW_MARGIN: f32 = 8.0;

/// The clamped top-left origin of one menu inside the window (R-181).
///
/// The eight pixel margin applies on each side. A menu that fills the window
/// clamps to the top-left margin.
pub fn clamp_menu_origin(
    anchor: (f32, f32),
    menu_size: (f32, f32),
    window_size: (f32, f32),
) -> (f32, f32) {
    let max_x = (window_size.0 - menu_size.0 - MENU_WINDOW_MARGIN).max(MENU_WINDOW_MARGIN);
    let max_y = (window_size.1 - menu_size.1 - MENU_WINDOW_MARGIN).max(MENU_WINDOW_MARGIN);
    (
        anchor.0.clamp(MENU_WINDOW_MARGIN, max_x),
        anchor.1.clamp(MENU_WINDOW_MARGIN, max_y),
    )
}

#[derive(Clone, Debug, PartialEq, Eq)]
/// One row of the context menu. The id is a command id of the registry.
///
/// A row carries no disabled flag. A command that cannot run in the context
/// gives no row, so each listed row is a live command (R-40).
pub struct MenuRow {
    /// The command id of the registry.
    pub id: &'static str,
    /// The command title of the row.
    pub title: String,
    /// The command group of the row.
    pub group: Group,
    /// The live key hint of the command (R-181).
    pub shortcut: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// The surface that owns one context menu (R-182).
pub enum MenuTarget {
    /// One file row in a pane.
    PaneFile,
    /// One folder row in a pane.
    PaneFolder,
    /// One archive row in a pane.
    PaneArchive,
    /// One executable row in a pane.
    PaneExecutable,
    /// The empty area of a pane.
    PaneEmpty,
    /// One fixed place row in the sidebar.
    SidebarFixed,
    /// One mount row in the sidebar.
    SidebarDevice,
    /// One saved server row in the sidebar (R-4, R-14).
    SidebarServer,
    /// One folder favorite row in the sidebar.
    SidebarFolder,
    /// One file favorite row in the sidebar.
    SidebarFile,
    /// The more row in the sidebar.
    SidebarMore,
    /// One tab chip at this index.
    TabChip(usize),
    /// The empty area of the tab bar.
    TabBar,
}

#[derive(Clone, Debug, PartialEq, Eq)]
/// One entry of one context menu (R-192).
pub enum MenuEntry {
    /// A live command row.
    Row(MenuRow),
    /// One divider between two sections.
    Separator,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// One named section of a target table (D-173).
pub struct MenuSection {
    /// The section title.
    pub title: &'static str,
    /// The command ids of the section, in table order.
    pub ids: &'static [&'static str],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// The state that the context menu filters on (R-40, D-183).
pub struct MenuContext {
    /// The command group of the old group-based menu.
    pub group: Group,
    /// True when the cursor holds a selection.
    pub has_selection: bool,
    /// True when the user marks more than one pane entry (R-196, D-190).
    pub multi_selection: bool,
    /// True when the tab holds a second pane.
    pub has_second_pane: bool,
    /// The count of the open tabs.
    pub tabs: usize,
    /// True when the cursor holds a favorite place.
    pub is_favorite: bool,
    /// The kind of the cursor entry.
    pub cursor_kind: Kind,
    /// True when the cursor entry is an archive.
    pub is_archive: bool,
    /// True when the cursor entry is executable.
    pub is_executable: bool,
    /// True when the sidebar row is the Trash place.
    pub is_trash_place: bool,
    /// True when the sidebar row is a mount place.
    pub is_mount_place: bool,
    /// True when the focused SSH pane shows the lost state (R-15).
    pub remote_lost: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
/// One context menu with its cursor and its first drawn entry (R-192).
pub struct MenuPanel {
    /// The entries of the menu, with separators counted as rows.
    pub rows: Vec<MenuEntry>,
    /// The absolute index of the cursor entry.
    pub cursor: usize,
    /// The absolute index of the first entry in the window.
    pub first: usize,
}

impl MenuPanel {
    /// Build a panel with the cursor on the first row.
    pub fn new(rows: Vec<MenuEntry>) -> Self {
        let mut panel = Self {
            rows,
            cursor: 0,
            first: 0,
        };
        if let Some(index) = panel.find_after(0) {
            panel.cursor = index;
        }
        panel.follow();
        panel
    }

    /// The entries that the ten-row window shows (R-192).
    pub fn window(&self) -> &[MenuEntry] {
        let start = self.first.min(self.rows.len());
        let end = (start + MENU_WINDOW_ROWS).min(self.rows.len());
        &self.rows[start..end]
    }

    /// Move `first` so the cursor stays inside the ten-row window (R-192).
    pub fn follow(&mut self) {
        if self.rows.is_empty() {
            self.cursor = 0;
            self.first = 0;
            return;
        }
        if self.cursor >= self.rows.len() {
            self.cursor = self.rows.len() - 1;
        }
        if self.cursor < self.first {
            self.first = self.cursor;
        }
        if self.cursor >= self.first + MENU_WINDOW_ROWS {
            self.first = self.cursor + 1 - MENU_WINDOW_ROWS;
        }
        let last_first = self.rows.len().saturating_sub(MENU_WINDOW_ROWS);
        self.first = self.first.min(last_first);
    }

    /// Move the cursor down and skip each separator (R-192).
    pub fn down(&mut self) {
        if let Some(index) = self.find_after(self.cursor.saturating_add(1)) {
            self.cursor = index;
        }
        self.follow();
    }

    /// Move the cursor up and skip each separator (R-192).
    pub fn up(&mut self) {
        if let Some(index) = self.find_before(self.cursor) {
            self.cursor = index;
        }
        self.follow();
    }

    /// Point the cursor at the row with the absolute index `row` (R-183).
    ///
    /// A separator skips to the next row in the travel direction.
    pub fn hover(&mut self, row: usize) {
        if self.rows.is_empty() {
            return;
        }
        let index = row.min(self.rows.len() - 1);
        if self.is_row(index) {
            self.cursor = index;
        } else {
            let next = if index >= self.cursor {
                self.find_after(index).or_else(|| self.find_before(index))
            } else {
                self.find_before(index).or_else(|| self.find_after(index))
            };
            if let Some(next) = next {
                self.cursor = next;
            }
        }
        self.follow();
    }

    /// The command row under the cursor.
    pub fn selected(&self) -> Option<&MenuRow> {
        match self.rows.get(self.cursor) {
            Some(MenuEntry::Row(row)) => Some(row),
            _ => None,
        }
    }

    fn is_row(&self, index: usize) -> bool {
        matches!(self.rows.get(index), Some(MenuEntry::Row(_)))
    }

    fn find_after(&self, from: usize) -> Option<usize> {
        (from..self.rows.len()).find(|&index| self.is_row(index))
    }

    fn find_before(&self, from: usize) -> Option<usize> {
        (0..from.min(self.rows.len()))
            .rev()
            .find(|&index| self.is_row(index))
    }
}

/// The tab commands that need at least two tabs open (R-40, R-95).
const TWO_TAB_COMMANDS: &[&str] = &[
    "tab:close",
    "tab:close-others",
    "tab:next",
    "tab:prev",
    "tab:select",
    "tab:swap",
];

/// Whether one tab command can run with `tabs` tabs open (R-40, R-95).
///
/// The context menu and the which-key layer share the rule, so a disabled row
/// reads the same in both.
pub fn tab_ready(id: &str, tabs: usize) -> bool {
    !TWO_TAB_COMMANDS.contains(&id) || tabs >= 2
}

/// Whether one command can run in the context (R-40).
///
/// A paste, close, or swap command needs a second pane. A split needs one pane.
/// A tab command needs two tabs. A remove or rename command needs a favorite
/// under the cursor. A selection command needs a selection. Each other command
/// runs.
pub fn can_run(id: &str, context: &MenuContext) -> bool {
    if TWO_TAB_COMMANDS.contains(&id) {
        return tab_ready(id, context.tabs);
    }
    match id {
        "ssh:reconnect" => context.remote_lost,
        "paste:copy" | "paste:move" | "pane:close" | "pane:swap" => context.has_second_pane,
        "view:split-v" | "view:split-h" => !context.has_second_pane,
        "sidebar:favorite-remove" | "sidebar:favorite-rename" => context.is_favorite,
        "select:visual" | "select:clear" => context.has_selection,
        _ => true,
    }
}

/// The context-menu target of one sidebar row (R-174, R-182).
///
/// A missing index gives the fixed-place target, so the caller still has a
/// menu target.
pub fn target_of_place(sidebar: &SidebarState, index: usize) -> MenuTarget {
    match sidebar.places.get(index).map(|place| place.kind) {
        Some(PlaceKind::Device) => MenuTarget::SidebarDevice,
        Some(PlaceKind::Server) => MenuTarget::SidebarServer,
        Some(PlaceKind::Favorite) => MenuTarget::SidebarFolder,
        Some(PlaceKind::FavoriteFile) => MenuTarget::SidebarFile,
        Some(PlaceKind::FavoriteFilesMore) => MenuTarget::SidebarMore,
        Some(PlaceKind::Fixed) | None => MenuTarget::SidebarFixed,
    }
}

/// The ordered sections of the target table (R-182, D-173).
///
/// The section titles and ids follow the design table. The filter drops a
/// missing id or an unavailable row later.
pub fn ids_for_target(target: MenuTarget) -> Vec<MenuSection> {
    match target {
        MenuTarget::PaneFile => vec![
            MenuSection {
                title: "Open",
                ids: &[
                    "pane:enter",
                    "file:open-with",
                    "preview:open",
                    "ssh:reconnect",
                ],
            },
            MenuSection {
                title: "Edit",
                ids: &[
                    "file:yank",
                    "file:cut",
                    "file:duplicate",
                    "file:rename",
                    "file:trash",
                    "file:delete",
                    "file:compress",
                ],
            },
            MenuSection {
                title: "Info",
                ids: &[
                    "file:copy-path",
                    "file:copy-name",
                    "file:properties",
                    "file:checksum",
                ],
            },
            MenuSection {
                title: "Metadata",
                ids: &["file:chmod", "file:chown", "file:touch"],
            },
            MenuSection {
                title: "Select",
                ids: &["select:toggle", "select:clear"],
            },
            MenuSection {
                title: "View",
                ids: &["find:current", "find:recursive"],
            },
            MenuSection {
                title: "Sort",
                ids: &[
                    "view:sort-name",
                    "view:sort-size",
                    "view:sort-mtime",
                    "view:sort-ext",
                    "view:sort-reverse",
                    "view:toggle-dirs-first",
                    "view:toggle-natural-sort",
                    "view:toggle-case-insensitive",
                ],
            },
        ],
        MenuTarget::PaneFolder => vec![
            MenuSection {
                title: "Open",
                ids: &["pane:enter", "ssh:reconnect"],
            },
            MenuSection {
                title: "Edit",
                ids: &[
                    "file:yank",
                    "file:cut",
                    "file:duplicate",
                    "file:rename",
                    "file:trash",
                    "file:delete",
                    "file:compress",
                ],
            },
            MenuSection {
                title: "Info",
                ids: &[
                    "file:copy-path",
                    "file:copy-name",
                    "file:properties",
                    "file:folder-size",
                ],
            },
            MenuSection {
                title: "Metadata",
                ids: &["file:chmod", "file:chown", "file:touch"],
            },
            MenuSection {
                title: "Select",
                ids: &["select:toggle", "select:clear"],
            },
            MenuSection {
                title: "View",
                ids: &["find:current", "find:recursive"],
            },
            MenuSection {
                title: "Sort",
                ids: &[
                    "view:sort-name",
                    "view:sort-size",
                    "view:sort-mtime",
                    "view:sort-ext",
                    "view:sort-reverse",
                    "view:toggle-dirs-first",
                    "view:toggle-natural-sort",
                    "view:toggle-case-insensitive",
                ],
            },
        ],
        MenuTarget::PaneArchive => vec![
            MenuSection {
                title: "Open",
                ids: &[
                    "pane:enter",
                    "file:open-with",
                    "preview:open",
                    "archive:browse",
                    "ssh:reconnect",
                ],
            },
            MenuSection {
                title: "Edit",
                ids: &[
                    "file:yank",
                    "file:cut",
                    "file:duplicate",
                    "file:rename",
                    "file:trash",
                    "file:delete",
                    "file:extract",
                    "file:compress",
                ],
            },
            MenuSection {
                title: "Info",
                ids: &[
                    "file:copy-path",
                    "file:copy-name",
                    "file:properties",
                    "file:checksum",
                ],
            },
            MenuSection {
                title: "Metadata",
                ids: &["file:chmod", "file:chown", "file:touch"],
            },
            MenuSection {
                title: "Select",
                ids: &["select:toggle", "select:clear"],
            },
            MenuSection {
                title: "View",
                ids: &["find:current", "find:recursive"],
            },
            MenuSection {
                title: "Sort",
                ids: &[
                    "view:sort-name",
                    "view:sort-size",
                    "view:sort-mtime",
                    "view:sort-ext",
                    "view:sort-reverse",
                    "view:toggle-dirs-first",
                    "view:toggle-natural-sort",
                    "view:toggle-case-insensitive",
                ],
            },
        ],
        MenuTarget::PaneExecutable => vec![
            MenuSection {
                title: "Open",
                ids: &[
                    "pane:enter",
                    "file:open-with",
                    "preview:open",
                    "file:execute",
                    "ssh:reconnect",
                ],
            },
            MenuSection {
                title: "Edit",
                ids: &[
                    "file:yank",
                    "file:cut",
                    "file:duplicate",
                    "file:rename",
                    "file:trash",
                    "file:delete",
                    "file:compress",
                ],
            },
            MenuSection {
                title: "Info",
                ids: &[
                    "file:copy-path",
                    "file:copy-name",
                    "file:properties",
                    "file:checksum",
                ],
            },
            MenuSection {
                title: "Metadata",
                ids: &["file:chmod", "file:chown", "file:touch"],
            },
            MenuSection {
                title: "Select",
                ids: &["select:toggle", "select:clear"],
            },
            MenuSection {
                title: "View",
                ids: &["find:current", "find:recursive"],
            },
            MenuSection {
                title: "Sort",
                ids: &[
                    "view:sort-name",
                    "view:sort-size",
                    "view:sort-mtime",
                    "view:sort-ext",
                    "view:sort-reverse",
                    "view:toggle-dirs-first",
                    "view:toggle-natural-sort",
                    "view:toggle-case-insensitive",
                ],
            },
        ],
        MenuTarget::PaneEmpty => vec![
            MenuSection {
                title: "Create",
                ids: &[
                    "file:create-dir",
                    "file:create-file",
                    "file:create-symlink",
                    "file:create-hardlink",
                    "file:paste",
                ],
            },
            MenuSection {
                title: "View",
                ids: &[
                    "view:toggle-hidden",
                    "view:cycle-linemode",
                    "view:filter",
                    "find:current",
                    "find:recursive",
                ],
            },
            MenuSection {
                title: "Sort",
                ids: &[
                    "view:sort-name",
                    "view:sort-size",
                    "view:sort-mtime",
                    "view:sort-ext",
                    "view:sort-reverse",
                    "view:toggle-dirs-first",
                    "view:toggle-natural-sort",
                    "view:toggle-case-insensitive",
                ],
            },
            MenuSection {
                title: "View Mode",
                ids: &["view:mode-icons", "view:mode-details", "view:mode-columns"],
            },
            MenuSection {
                title: "Pane",
                ids: &[
                    "view:split-v",
                    "view:split-h",
                    "pane:swap",
                    "pane:close",
                    "ssh:reconnect",
                    "app:terminal",
                    "app:shell",
                ],
            },
            MenuSection {
                title: "History",
                ids: &["file:undo", "file:redo", "undo:history"],
            },
        ],
        MenuTarget::SidebarFixed => vec![
            MenuSection {
                title: "Open",
                ids: &["sidebar:goto", "sidebar:open-in-new-tab"],
            },
            MenuSection {
                title: "Device",
                ids: &["device:mount", "device:unmount", "device:eject"],
            },
            MenuSection {
                title: "Reorder",
                ids: &["sidebar:favorite-move-up", "sidebar:favorite-move-down"],
            },
            MenuSection {
                title: "Trash",
                ids: &["trash:empty"],
            },
        ],
        MenuTarget::SidebarDevice => vec![
            MenuSection {
                title: "Open",
                ids: &["sidebar:goto", "sidebar:open-in-new-tab"],
            },
            MenuSection {
                title: "Device",
                ids: &["device:unmount", "device:eject"],
            },
            MenuSection {
                title: "Reorder",
                ids: &["sidebar:favorite-move-up", "sidebar:favorite-move-down"],
            },
        ],
        MenuTarget::SidebarServer => vec![
            MenuSection {
                title: "Remote servers",
                ids: &[
                    "sidebar:goto",
                    "sidebar:open-in-new-tab",
                    "ssh:reconnect",
                    "ssh:remove",
                    "ssh:add",
                ],
            },
            MenuSection {
                title: "Reorder",
                ids: &["sidebar:favorite-move-up", "sidebar:favorite-move-down"],
            },
        ],
        MenuTarget::SidebarFolder | MenuTarget::SidebarFile => vec![
            MenuSection {
                title: "Open",
                ids: &["sidebar:goto", "sidebar:open-in-new-tab"],
            },
            MenuSection {
                title: "Manage",
                ids: &[
                    "sidebar:favorite-rename",
                    "sidebar:favorite-move-up",
                    "sidebar:favorite-move-down",
                    "sidebar:favorite-remove",
                ],
            },
        ],
        MenuTarget::SidebarMore => vec![MenuSection {
            title: "Open",
            ids: &["sidebar:goto"],
        }],
        MenuTarget::TabChip(_) => vec![MenuSection {
            title: "Tab",
            ids: &[
                "tab:new",
                "tab:rename",
                "tab:close",
                "tab:close-others",
                "tab:swap",
            ],
        }],
        MenuTarget::TabBar => vec![MenuSection {
            title: "Tab",
            ids: &["tab:new"],
        }],
    }
}

/// Whether one menu target keeps the id.
///
/// A saved server menu always offers Reconnect (R-4, R-14).
fn target_can_run(target: MenuTarget, id: &str, context: &MenuContext) -> bool {
    if target == MenuTarget::SidebarServer && id == "ssh:reconnect" {
        return true;
    }
    can_run(id, context)
}

/// Whether the target state keeps the id (R-182, D-183, D-184, R-196).
fn context_allows_row(target: MenuTarget, id: &str, context: &MenuContext) -> bool {
    if context.multi_selection
        && matches!(
            target,
            MenuTarget::PaneFile
                | MenuTarget::PaneFolder
                | MenuTarget::PaneArchive
                | MenuTarget::PaneExecutable
        )
        && matches!(id, "pane:enter" | "file:open-with" | "preview:open")
    {
        return false;
    }
    if matches!(target, MenuTarget::SidebarFixed) {
        if context.is_mount_place {
            return matches!(
                id,
                "sidebar:goto"
                    | "sidebar:open-in-new-tab"
                    | "sidebar:favorite-move-up"
                    | "sidebar:favorite-move-down"
                    | "device:mount"
                    | "device:unmount"
                    | "device:eject"
            );
        }
        if id.starts_with("device:") {
            return false;
        }
        if id == "trash:empty" {
            return context.is_trash_place;
        }
    }
    true
}

/// The entries of the context menu for one target (R-181, R-182, R-192).
///
/// Each id drops when the registry lacks it or a filter rejects it. A
/// separator sits between two non-empty sections, and no empty section stays.
pub fn rows_for_target(
    registry: &Registry,
    target: MenuTarget,
    context: &MenuContext,
    place: &PaletteContext,
) -> Vec<MenuEntry> {
    // A saved server row is always a remote place. Its menu keeps the SSH
    // commands while a local pane holds the focus (R-4, R-14).
    let place = if target == MenuTarget::SidebarServer {
        PaletteContext::ssh()
    } else {
        *place
    };
    let mut entries = Vec::new();
    for section in ids_for_target(target) {
        let mut rows = Vec::new();
        for &id in section.ids {
            if !context_allows_row(target, id, context) {
                continue;
            }
            if !target_can_run(target, id, context) {
                continue;
            }
            let Some(command) = registry.get(CommandId(id)) else {
                continue;
            };
            if !command.available(&place) {
                continue;
            }
            let title = match (target, id) {
                (MenuTarget::SidebarServer, "sidebar:goto") => "Connect".to_string(),
                (MenuTarget::SidebarServer, "ssh:remove") => "Remove".to_string(),
                _ => command.title().to_string(),
            };
            rows.push(MenuEntry::Row(MenuRow {
                id: command.id().as_str(),
                title,
                group: command.group(),
                shortcut: None,
            }));
        }
        if rows.is_empty() {
            continue;
        }
        if !entries.is_empty() {
            entries.push(MenuEntry::Separator);
        }
        entries.extend(rows);
    }
    entries
}

/// Fill each row shortcut from the live key bindings (R-181, A-70).
///
/// A separator stays a separator. A command without a live chord keeps no
/// shortcut, so the row draws no hint.
pub fn with_shortcuts(mut entries: Vec<MenuEntry>, bindings: &Bindings) -> Vec<MenuEntry> {
    for entry in &mut entries {
        if let MenuEntry::Row(row) = entry {
            row.shortcut = bindings.shortcut_for(CommandId(row.id));
        }
    }
    entries
}

/// The rows of the context menu for the place `place` (R-40, R-143).
///
/// A row holds one command of the context group, in registry order. A command
/// that cannot run in `place` gives no row. The menu reads `Command::available`,
/// so the menu and the palette keep one rule (D-130). An archive hides a row
/// that the place rejects. A command that is not in the registry gives no row,
/// so a missing command never panics.
pub fn rows(registry: &Registry, context: &MenuContext, place: &PaletteContext) -> Vec<MenuRow> {
    registry
        .group(context.group)
        .into_iter()
        .filter(|command| can_run(command.id().as_str(), context))
        .filter(|command| command.available(place))
        .map(|command| MenuRow {
            id: command.id().as_str(),
            title: command.title().to_string(),
            group: command.group(),
            shortcut: None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use bower_core::{
        CmdCtx, Command, CommandId, Outcome, file_commands, full_registry, sidebar_commands,
        tab_commands,
    };

    /// One registry that holds the given commands, in the given order.
    fn registry(commands: Vec<Box<dyn Command>>) -> Registry {
        let mut registry = Registry::new();
        for command in commands {
            registry.add(command).expect("one command for each id");
        }
        registry
    }

    /// A context where each filter passes.
    fn context(group: Group) -> MenuContext {
        MenuContext {
            group,
            has_selection: true,
            multi_selection: false,
            has_second_pane: true,
            tabs: 3,
            is_favorite: true,
            cursor_kind: Kind::File,
            is_archive: false,
            is_executable: false,
            is_trash_place: false,
            is_mount_place: false,
            remote_lost: false,
        }
    }

    fn ids(rows: &[MenuRow]) -> Vec<&'static str> {
        rows.iter().map(|row| row.id).collect()
    }

    /// The file menu row ids, with or without the two paste rows.
    fn file_menu_ids(with_paste: bool) -> Vec<&'static str> {
        let mut row_ids = vec![
            "file:yank",
            "file:cut",
            "file:paste",
            "clipboard:clear",
            "file:duplicate",
            "file:trash",
            "file:rename",
        ];
        if with_paste {
            row_ids.extend(["paste:copy", "paste:move"]);
        }
        row_ids.extend(["file:undo", "file:redo", "undo:history"]);
        row_ids.extend(["file:extract", "file:compress"]);
        row_ids
    }

    #[test]
    fn a_file_menu_with_a_selection_and_a_second_pane_holds_the_file_and_paste_rows() {
        let registry = registry(file_commands());
        let rows = rows(&registry, &context(Group::File), &PaletteContext::local());
        assert_eq!(ids(&rows), file_menu_ids(true));
        for row in &rows {
            let command = registry
                .get(CommandId(row.id))
                .expect("a command of the registry");
            assert_eq!(row.title, command.title());
            assert_eq!(row.group, Group::File);
        }
    }

    #[test]
    fn a_file_menu_without_a_second_pane_drops_the_paste_rows() {
        let registry = registry(file_commands());
        let context = MenuContext {
            has_second_pane: false,
            ..context(Group::File)
        };
        let rows = rows(&registry, &context, &PaletteContext::local());
        assert_eq!(ids(&rows), file_menu_ids(false));
    }

    #[test]
    fn a_tab_menu_with_one_tab_drops_six_rows_and_keeps_new_and_rename() {
        let registry = registry(tab_commands());
        let one_tab = MenuContext {
            tabs: 1,
            ..context(Group::Tab)
        };
        assert_eq!(
            ids(&rows(&registry, &one_tab, &PaletteContext::local())),
            vec!["tab:new", "tab:rename"]
        );
        assert_eq!(
            rows(&registry, &context(Group::Tab), &PaletteContext::local()).len(),
            8
        );
    }

    #[test]
    fn a_sidebar_menu_without_a_favorite_drops_remove_and_rename_rows() {
        let registry = full_registry();
        let without = MenuContext {
            is_favorite: false,
            ..context(Group::File)
        };
        let without_rows = rows(&registry, &without, &PaletteContext::local());
        let with_rows = rows(&registry, &context(Group::File), &PaletteContext::local());
        assert_eq!(with_rows.len(), without_rows.len() + 2);
        let without_ids = ids(&without_rows);
        let with_ids = ids(&with_rows);
        for id in ["sidebar:favorite-remove", "sidebar:favorite-rename"] {
            assert!(!without_ids.contains(&id), "{id} stays in the menu");
            assert!(with_ids.contains(&id), "{id} leaves the menu");
        }
        for id in ["sidebar:favorite-move-up", "sidebar:favorite-move-down"] {
            assert!(
                without_ids.contains(&id),
                "{id} stays on a non-favorite row"
            );
            assert!(with_ids.contains(&id), "{id} stays on a favorite row");
        }
        assert!(without_ids.contains(&"sidebar:favorite-add"));
        assert!(without_ids.contains(&"file:yank"));
    }

    #[test]
    fn a_sidebar_keeps_the_favorite_row_commands_of_its_own_group() {
        let registry = registry(sidebar_commands());
        let context = MenuContext {
            is_favorite: false,
            ..context(Group::File)
        };
        assert_eq!(
            ids(&rows(&registry, &context, &PaletteContext::local())),
            vec![
                "sidebar:favorite-add",
                "file:favorite-add",
                "sidebar:favorite-move-up",
                "sidebar:favorite-move-down",
            ]
        );
    }

    #[test]
    fn a_navigate_menu_keeps_cursor_down() {
        let registry = full_registry();
        let rows = rows(
            &registry,
            &context(Group::Navigate),
            &PaletteContext::local(),
        );
        assert!(ids(&rows).contains(&"cursor:down"));
    }

    /// The select menu row ids, with or without the two selection rows.
    fn select_menu_ids(with_selection: bool) -> Vec<&'static str> {
        let mut row_ids = vec![
            "select:all",
            "select:none",
            "select:invert",
            "select:glob",
            "select:same-ext",
            "select:toggle",
        ];
        if with_selection {
            row_ids.extend(["select:visual", "select:clear"]);
        }
        row_ids
    }

    #[test]
    fn a_select_menu_with_no_selection_drops_the_two_select_rows() {
        let registry = full_registry();
        let without = MenuContext {
            has_selection: false,
            ..context(Group::Select)
        };
        assert_eq!(
            ids(&rows(&registry, &without, &PaletteContext::local())),
            select_menu_ids(false)
        );
        assert_eq!(
            ids(&rows(
                &registry,
                &context(Group::Select),
                &PaletteContext::local()
            )),
            select_menu_ids(true)
        );
    }

    #[test]
    fn the_rows_follow_the_registry_order_and_hold_no_repeated_id() {
        let mut commands = file_commands();
        commands.reverse();
        let registry = registry(commands);
        let rows = rows(&registry, &context(Group::File), &PaletteContext::local());
        let row_ids = ids(&rows);
        assert_eq!(
            row_ids,
            vec![
                "file:compress",
                "file:extract",
                "undo:history",
                "file:redo",
                "file:undo",
                "paste:move",
                "paste:copy",
                "file:rename",
                "file:trash",
                "file:duplicate",
                "clipboard:clear",
                "file:paste",
                "file:cut",
                "file:yank",
            ]
        );
        let mut unique = row_ids.clone();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), row_ids.len());
    }

    #[test]
    fn a_menu_row_is_a_live_command_and_the_menu_holds_no_disabled_row() {
        let registry = full_registry();
        for group in [Group::Navigate, Group::Select, Group::File, Group::Tab] {
            let context = MenuContext {
                has_selection: false,
                has_second_pane: false,
                tabs: 1,
                is_favorite: false,
                ..context(group)
            };
            let place = PaletteContext::local();
            let rows = rows(&registry, &context, &place);
            let matching = registry
                .iter()
                .filter(|command| {
                    command.group() == group
                        && can_run(command.id().as_str(), &context)
                        && command.available(&place)
                })
                .count();
            assert_eq!(rows.len(), matching);
            for row in &rows {
                let command = registry
                    .get(CommandId(row.id))
                    .expect("a command of the registry");
                assert!(can_run(row.id, &context), "{} cannot run", row.id);
                assert!(command.available(&place), "{} cannot run here", row.id);
                assert_eq!(row.title, command.title());
            }
        }
    }

    /// One ready command for the target tests.
    struct TableCommand {
        row: bower_core::CommandRow,
    }

    impl Command for TableCommand {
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

        fn run(&self, _cx: &mut CmdCtx) -> Outcome {
            Outcome::Handled
        }
    }

    /// A registry where every catalog row is ready and accepts an archive.
    fn ready_registry() -> Registry {
        let mut registry = Registry::new();
        for row in bower_core::rows() {
            registry
                .add(Box::new(TableCommand { row: *row }))
                .expect("one row for each id");
        }
        registry
    }

    /// A context where every target filter passes.
    fn target_context() -> MenuContext {
        MenuContext {
            group: Group::File,
            has_selection: true,
            multi_selection: false,
            has_second_pane: true,
            tabs: 3,
            is_favorite: true,
            cursor_kind: Kind::File,
            is_archive: false,
            is_executable: false,
            is_trash_place: false,
            is_mount_place: false,
            remote_lost: false,
        }
    }

    fn entry_ids(entries: &[MenuEntry]) -> Vec<&'static str> {
        entries
            .iter()
            .map(|entry| match entry {
                MenuEntry::Row(row) => row.id,
                MenuEntry::Separator => "|",
            })
            .collect()
    }

    /// The flat ids of the given sections, with one separator between them.
    fn expected(sections: &[&[&'static str]]) -> Vec<&'static str> {
        let mut entries = Vec::new();
        for section in sections {
            if section.is_empty() {
                continue;
            }
            if !entries.is_empty() {
                entries.push("|");
            }
            entries.extend(section.iter().copied());
        }
        entries
    }

    fn menu_row(id: &'static str) -> MenuEntry {
        MenuEntry::Row(MenuRow {
            id,
            title: id.to_string(),
            group: Group::File,
            shortcut: None,
        })
    }

    /// The row with `id` in `entries`.
    fn find_row<'a>(entries: &'a [MenuEntry], id: &str) -> &'a MenuRow {
        entries
            .iter()
            .find_map(|entry| match entry {
                MenuEntry::Row(row) if row.id == id => Some(row),
                _ => None,
            })
            .unwrap_or_else(|| panic!("the menu holds {id}"))
    }

    #[test]
    fn every_target_uses_the_table_section_titles() {
        let cases = [
            (
                MenuTarget::PaneFile,
                vec!["Open", "Edit", "Info", "Metadata", "Select", "View", "Sort"],
            ),
            (
                MenuTarget::PaneFolder,
                vec!["Open", "Edit", "Info", "Metadata", "Select", "View", "Sort"],
            ),
            (
                MenuTarget::PaneArchive,
                vec!["Open", "Edit", "Info", "Metadata", "Select", "View", "Sort"],
            ),
            (
                MenuTarget::PaneExecutable,
                vec!["Open", "Edit", "Info", "Metadata", "Select", "View", "Sort"],
            ),
            (
                MenuTarget::PaneEmpty,
                vec!["Create", "View", "Sort", "View Mode", "Pane", "History"],
            ),
            (
                MenuTarget::SidebarFixed,
                vec!["Open", "Device", "Reorder", "Trash"],
            ),
            (MenuTarget::SidebarDevice, vec!["Open", "Device", "Reorder"]),
            (MenuTarget::SidebarServer, vec!["Remote servers", "Reorder"]),
            (MenuTarget::SidebarFolder, vec!["Open", "Manage"]),
            (MenuTarget::SidebarFile, vec!["Open", "Manage"]),
            (MenuTarget::SidebarMore, vec!["Open"]),
            (MenuTarget::TabChip(0), vec!["Tab"]),
            (MenuTarget::TabBar, vec!["Tab"]),
        ];
        for (target, want) in cases {
            let got: Vec<&str> = ids_for_target(target)
                .into_iter()
                .map(|section| section.title)
                .collect();
            assert_eq!(got, want, "{target:?}");
        }
    }

    #[test]
    fn every_target_builds_the_expected_entries() {
        let registry = ready_registry();
        let context = target_context();
        let place = PaletteContext::local();
        let file_open: &[&'static str] = &["pane:enter", "file:open-with", "preview:open"];
        let file_edit: &[&'static str] = &[
            "file:yank",
            "file:cut",
            "file:duplicate",
            "file:rename",
            "file:trash",
            "file:delete",
            "file:compress",
        ];
        let file_info: &[&'static str] = &[
            "file:copy-path",
            "file:copy-name",
            "file:properties",
            "file:checksum",
        ];
        let metadata: &[&'static str] = &["file:chmod", "file:chown", "file:touch"];
        let select: &[&'static str] = &["select:toggle", "select:clear"];
        let find: &[&'static str] = &["find:current", "find:recursive"];
        let folder_open: &[&'static str] = &["pane:enter"];
        let folder_info: &[&'static str] = &[
            "file:copy-path",
            "file:copy-name",
            "file:properties",
            "file:folder-size",
        ];
        let archive_open: &[&'static str] = &[
            "pane:enter",
            "file:open-with",
            "preview:open",
            "archive:browse",
        ];
        let archive_edit: &[&'static str] = &[
            "file:yank",
            "file:cut",
            "file:duplicate",
            "file:rename",
            "file:trash",
            "file:delete",
            "file:extract",
            "file:compress",
        ];
        let executable_open: &[&'static str] = &[
            "pane:enter",
            "file:open-with",
            "preview:open",
            "file:execute",
        ];
        let create: &[&'static str] = &[
            "file:create-dir",
            "file:create-file",
            "file:create-symlink",
            "file:create-hardlink",
            "file:paste",
        ];
        let view: &[&'static str] = &[
            "view:toggle-hidden",
            "view:cycle-linemode",
            "view:filter",
            "find:current",
            "find:recursive",
        ];
        let sort: &[&'static str] = &[
            "view:sort-name",
            "view:sort-size",
            "view:sort-mtime",
            "view:sort-ext",
            "view:sort-reverse",
            "view:toggle-dirs-first",
            "view:toggle-natural-sort",
            "view:toggle-case-insensitive",
        ];
        let view_mode: &[&'static str] =
            &["view:mode-icons", "view:mode-details", "view:mode-columns"];
        let pane_two: &[&'static str] = &["pane:swap", "pane:close", "app:terminal", "app:shell"];
        let history: &[&'static str] = &["file:undo", "file:redo", "undo:history"];
        let sidebar_open: &[&'static str] = &["sidebar:goto", "sidebar:open-in-new-tab"];
        let device: &[&'static str] = &["device:unmount", "device:eject"];
        let reorder: &[&'static str] = &["sidebar:favorite-move-up", "sidebar:favorite-move-down"];
        let server_rows: &[&'static str] = &[
            "sidebar:goto",
            "sidebar:open-in-new-tab",
            "ssh:reconnect",
            "ssh:remove",
            "ssh:add",
        ];
        let manage: &[&'static str] = &[
            "sidebar:favorite-rename",
            "sidebar:favorite-move-up",
            "sidebar:favorite-move-down",
            "sidebar:favorite-remove",
        ];
        let tab_chip: &[&'static str] = &[
            "tab:new",
            "tab:rename",
            "tab:close",
            "tab:close-others",
            "tab:swap",
        ];
        let tab_bar: &[&'static str] = &["tab:new"];
        let cases: Vec<(MenuTarget, Vec<&'static str>)> = vec![
            (
                MenuTarget::PaneFile,
                expected(&[
                    file_open, file_edit, file_info, metadata, select, find, sort,
                ]),
            ),
            (
                MenuTarget::PaneFolder,
                expected(&[
                    folder_open,
                    file_edit,
                    folder_info,
                    metadata,
                    select,
                    find,
                    sort,
                ]),
            ),
            (
                MenuTarget::PaneArchive,
                expected(&[
                    archive_open,
                    archive_edit,
                    file_info,
                    metadata,
                    select,
                    find,
                    sort,
                ]),
            ),
            (
                MenuTarget::PaneExecutable,
                expected(&[
                    executable_open,
                    file_edit,
                    file_info,
                    metadata,
                    select,
                    find,
                    sort,
                ]),
            ),
            (
                MenuTarget::PaneEmpty,
                expected(&[create, view, sort, view_mode, pane_two, history]),
            ),
            (MenuTarget::SidebarFixed, expected(&[sidebar_open, reorder])),
            (
                MenuTarget::SidebarDevice,
                expected(&[sidebar_open, device, reorder]),
            ),
            (MenuTarget::SidebarServer, expected(&[server_rows, reorder])),
            (MenuTarget::SidebarFolder, expected(&[sidebar_open, manage])),
            (MenuTarget::SidebarFile, expected(&[sidebar_open, manage])),
            (MenuTarget::SidebarMore, expected(&[&["sidebar:goto"]])),
            (MenuTarget::TabChip(2), expected(&[tab_chip])),
            (MenuTarget::TabBar, expected(&[tab_bar])),
        ];
        for (target, want) in cases {
            let entries = rows_for_target(&registry, target, &context, &place);
            assert_eq!(entry_ids(&entries), want, "{target:?}");
            for entry in &entries {
                if let MenuEntry::Row(row) = entry {
                    assert_eq!(row.shortcut, None, "{}", row.id);
                }
            }
        }
    }

    #[test]
    fn pane_empty_menu_offers_the_three_view_mode_rows() {
        let sections = ids_for_target(MenuTarget::PaneEmpty);
        let view_mode = sections
            .iter()
            .find(|section| section.title == "View Mode")
            .expect("PaneEmpty holds a View Mode section");
        assert_eq!(
            view_mode.ids,
            &["view:mode-icons", "view:mode-details", "view:mode-columns"][..]
        );
        let entries = rows_for_target(
            &ready_registry(),
            MenuTarget::PaneEmpty,
            &target_context(),
            &PaletteContext::local(),
        );
        let ids = entry_ids(&entries);
        for id in ["view:mode-icons", "view:mode-details", "view:mode-columns"] {
            assert!(ids.contains(&id), "PaneEmpty shows {id}");
        }
        assert_eq!(find_row(&entries, "view:mode-icons").title, "Icons view");
        assert_eq!(
            find_row(&entries, "view:mode-details").title,
            "Details view"
        );
        assert_eq!(
            find_row(&entries, "view:mode-columns").title,
            "Columns view"
        );
    }

    #[test]
    fn pane_empty_view_mode_rows_take_the_menu_cursor() {
        let entries = rows_for_target(
            &ready_registry(),
            MenuTarget::PaneEmpty,
            &target_context(),
            &PaletteContext::local(),
        );
        let index = entries
            .iter()
            .position(|entry| matches!(entry, MenuEntry::Row(row) if row.id == "view:mode-details"))
            .expect("PaneEmpty shows the Details view row");
        let mut panel = MenuPanel::new(entries);
        panel.hover(index);
        assert_eq!(
            panel.selected().map(|row| row.id),
            Some("view:mode-details")
        );
    }

    #[test]
    fn every_pane_target_shows_the_find_rows_in_a_view_section() {
        let registry = full_registry();
        let place = PaletteContext::local();
        let context = target_context();
        for target in [
            MenuTarget::PaneFile,
            MenuTarget::PaneFolder,
            MenuTarget::PaneArchive,
            MenuTarget::PaneExecutable,
            MenuTarget::PaneEmpty,
        ] {
            let sections = ids_for_target(target);
            let view = sections
                .iter()
                .find(|section| section.title == "View")
                .unwrap_or_else(|| panic!("{target:?} holds a View section"));
            assert!(view.ids.contains(&"find:current"), "{target:?}");
            assert!(view.ids.contains(&"find:recursive"), "{target:?}");
            let entries = rows_for_target(&registry, target, &context, &place);
            let ids = entry_ids(&entries);
            assert!(ids.contains(&"find:current"), "{target:?}");
            assert!(ids.contains(&"find:recursive"), "{target:?}");
        }
    }

    #[test]
    fn an_archive_place_hides_recursive_find_and_keeps_current_find() {
        let registry = full_registry();
        let place = PaletteContext::archive();
        let context = target_context();
        for target in [
            MenuTarget::PaneFile,
            MenuTarget::PaneFolder,
            MenuTarget::PaneArchive,
            MenuTarget::PaneExecutable,
            MenuTarget::PaneEmpty,
        ] {
            let entries = rows_for_target(&registry, target, &context, &place);
            let ids = entry_ids(&entries);
            assert!(ids.contains(&"find:current"), "{target:?}");
            assert!(!ids.contains(&"find:recursive"), "{target:?}");
        }
    }

    #[test]
    fn a_trash_fixed_row_adds_empty_trash_and_a_mount_row_adds_device_rows() {
        let registry = ready_registry();
        let place = PaletteContext::local();
        let trash = MenuContext {
            is_trash_place: true,
            ..target_context()
        };
        assert_eq!(
            entry_ids(&rows_for_target(
                &registry,
                MenuTarget::SidebarFixed,
                &trash,
                &place
            )),
            vec![
                "sidebar:goto",
                "sidebar:open-in-new-tab",
                "|",
                "sidebar:favorite-move-up",
                "sidebar:favorite-move-down",
                "|",
                "trash:empty"
            ]
        );
        let mount = MenuContext {
            is_trash_place: true,
            is_mount_place: true,
            ..target_context()
        };
        assert_eq!(
            entry_ids(&rows_for_target(
                &registry,
                MenuTarget::SidebarFixed,
                &mount,
                &place
            )),
            vec![
                "sidebar:goto",
                "sidebar:open-in-new-tab",
                "|",
                "device:mount",
                "device:unmount",
                "device:eject",
                "|",
                "sidebar:favorite-move-up",
                "sidebar:favorite-move-down"
            ]
        );
        let home = target_context();
        let home_ids = entry_ids(&rows_for_target(
            &registry,
            MenuTarget::SidebarFixed,
            &home,
            &place,
        ));
        assert_eq!(
            home_ids,
            vec![
                "sidebar:goto",
                "sidebar:open-in-new-tab",
                "|",
                "sidebar:favorite-move-up",
                "sidebar:favorite-move-down"
            ]
        );
        assert!(!home_ids.iter().any(|id| id.starts_with("device:")));
    }

    #[test]
    fn an_archive_place_hides_write_rows_and_drops_empty_sections() {
        let registry = full_registry();
        let context = target_context();
        let place = PaletteContext::archive();
        let entries = rows_for_target(&registry, MenuTarget::PaneFile, &context, &place);
        assert_eq!(
            entry_ids(&entries),
            vec![
                "pane:enter",
                "preview:open",
                "|",
                "file:yank",
                "|",
                "file:copy-path",
                "file:copy-name",
                "file:properties",
                "file:checksum",
                "|",
                "select:toggle",
                "select:clear",
                "|",
                "find:current",
                "|",
                "view:sort-name",
                "view:sort-size",
                "view:sort-mtime",
                "view:sort-ext",
                "view:sort-reverse",
                "view:toggle-dirs-first",
                "view:toggle-natural-sort",
                "view:toggle-case-insensitive",
            ]
        );
        for hidden in [
            "file:open-with",
            "file:cut",
            "file:duplicate",
            "file:rename",
            "file:trash",
            "file:chmod",
            "file:chown",
            "file:touch",
        ] {
            assert!(!entry_ids(&entries).contains(&hidden), "{hidden}");
        }
    }

    #[test]
    fn a_missing_id_drops_and_leaves_no_empty_section() {
        let registry = registry(file_commands());
        let entries = rows_for_target(
            &registry,
            MenuTarget::PaneFile,
            &target_context(),
            &PaletteContext::local(),
        );
        assert_eq!(
            entry_ids(&entries),
            vec![
                "file:yank",
                "file:cut",
                "file:duplicate",
                "file:rename",
                "file:trash",
                "file:compress",
            ]
        );
        assert!(
            !entries
                .iter()
                .any(|entry| matches!(entry, MenuEntry::Separator))
        );
    }

    #[test]
    fn the_menu_titles_show_open_copy_and_decompress() {
        let registry = full_registry();
        let place = PaletteContext::local();
        let file = rows_for_target(&registry, MenuTarget::PaneFile, &target_context(), &place);
        assert_eq!(find_row(&file, "pane:enter").title, "Open");
        assert_eq!(find_row(&file, "file:yank").title, "Copy");
        let archive = rows_for_target(
            &registry,
            MenuTarget::PaneArchive,
            &target_context(),
            &place,
        );
        assert_eq!(find_row(&archive, "file:extract").title, "Decompress");
        assert_eq!(find_row(&archive, "file:compress").title, "Compress");
    }

    #[test]
    fn a_folder_menu_shows_open_without_preview_or_open_with() {
        let entries = rows_for_target(
            &full_registry(),
            MenuTarget::PaneFolder,
            &target_context(),
            &PaletteContext::local(),
        );
        let ids = entry_ids(&entries);
        assert_eq!(&ids[..2], ["pane:enter", "|"]);
        assert!(!ids.contains(&"preview:open"));
        assert!(!ids.contains(&"file:open-with"));
    }

    #[test]
    fn file_archive_and_executable_menus_order_open_with_before_preview() {
        let registry = full_registry();
        let place = PaletteContext::local();
        let cases: [(MenuTarget, Vec<&'static str>); 3] = [
            (
                MenuTarget::PaneFile,
                vec!["pane:enter", "file:open-with", "preview:open"],
            ),
            (
                MenuTarget::PaneArchive,
                vec![
                    "pane:enter",
                    "file:open-with",
                    "preview:open",
                    "archive:browse",
                ],
            ),
            (
                MenuTarget::PaneExecutable,
                vec![
                    "pane:enter",
                    "file:open-with",
                    "preview:open",
                    "file:execute",
                ],
            ),
        ];
        for (target, open) in cases {
            let entries = rows_for_target(&registry, target, &target_context(), &place);
            let ids = entry_ids(&entries);
            let got: Vec<&str> = ids.iter().take(open.len()).copied().collect();
            assert_eq!(got, open, "{target:?}");
            assert_eq!(ids[open.len()], "|", "{target:?} closes the Open section");
        }
    }

    #[test]
    fn file_folder_archive_and_executable_menus_include_compress() {
        let registry = full_registry();
        let place = PaletteContext::local();
        for target in [
            MenuTarget::PaneFile,
            MenuTarget::PaneFolder,
            MenuTarget::PaneArchive,
            MenuTarget::PaneExecutable,
        ] {
            let entries = rows_for_target(&registry, target, &target_context(), &place);
            assert_eq!(find_row(&entries, "file:compress").title, "Compress");
        }
    }

    #[test]
    fn only_the_archive_menu_includes_decompress() {
        let registry = full_registry();
        let place = PaletteContext::local();
        let archive = rows_for_target(
            &registry,
            MenuTarget::PaneArchive,
            &target_context(),
            &place,
        );
        assert_eq!(find_row(&archive, "file:extract").title, "Decompress");
        for target in [
            MenuTarget::PaneFile,
            MenuTarget::PaneFolder,
            MenuTarget::PaneExecutable,
        ] {
            let entries = rows_for_target(&registry, target, &target_context(), &place);
            assert!(
                !entry_ids(&entries).contains(&"file:extract"),
                "{target:?} hides file:extract"
            );
        }
    }

    #[test]
    fn multi_selection_hides_the_three_open_rows_and_keeps_compress() {
        let registry = full_registry();
        let place = PaletteContext::local();
        let context = MenuContext {
            multi_selection: true,
            ..target_context()
        };
        for target in [
            MenuTarget::PaneFile,
            MenuTarget::PaneFolder,
            MenuTarget::PaneArchive,
            MenuTarget::PaneExecutable,
        ] {
            let entries = rows_for_target(&registry, target, &context, &place);
            let ids = entry_ids(&entries);
            for hidden in ["pane:enter", "file:open-with", "preview:open"] {
                assert!(!ids.contains(&hidden), "{target:?} hides {hidden}");
            }
            assert!(
                ids.contains(&"file:compress"),
                "{target:?} keeps file:compress"
            );
        }
        let archive = rows_for_target(&registry, MenuTarget::PaneArchive, &context, &place);
        let archive_ids = entry_ids(&archive);
        assert!(archive_ids.contains(&"archive:browse"));
        assert!(archive_ids.contains(&"file:extract"));
        let executable = rows_for_target(&registry, MenuTarget::PaneExecutable, &context, &place);
        assert!(entry_ids(&executable).contains(&"file:execute"));
    }

    #[test]
    fn the_pane_menu_swaps_split_rows_for_close_and_swap_rows() {
        let registry = ready_registry();
        let place = PaletteContext::local();
        let one = MenuContext {
            has_second_pane: false,
            ..target_context()
        };
        let two = MenuContext {
            has_second_pane: true,
            ..target_context()
        };
        let one_ids = entry_ids(&rows_for_target(
            &registry,
            MenuTarget::PaneEmpty,
            &one,
            &place,
        ));
        let two_ids = entry_ids(&rows_for_target(
            &registry,
            MenuTarget::PaneEmpty,
            &two,
            &place,
        ));
        assert!(one_ids.contains(&"view:split-v"));
        assert!(one_ids.contains(&"view:split-h"));
        assert!(!one_ids.contains(&"pane:swap"));
        assert!(!one_ids.contains(&"pane:close"));
        assert!(two_ids.contains(&"pane:swap"));
        assert!(two_ids.contains(&"pane:close"));
        assert!(!two_ids.contains(&"view:split-v"));
        assert!(!two_ids.contains(&"view:split-h"));
        for id in ["pane:close", "pane:swap"] {
            assert!(can_run(id, &two));
            assert!(!can_run(id, &one));
        }
        for id in ["view:split-v", "view:split-h"] {
            assert!(can_run(id, &one));
            assert!(!can_run(id, &two));
        }
    }

    #[test]
    fn a_panel_follows_the_cursor_at_both_ends() {
        const IDS: [&str; 15] = [
            "r0", "r1", "r2", "r3", "r4", "r5", "r6", "r7", "r8", "r9", "r10", "r11", "r12", "r13",
            "r14",
        ];
        let rows: Vec<MenuEntry> = IDS.iter().map(|&id| menu_row(id)).collect();
        let mut panel = MenuPanel::new(rows);
        assert_eq!(panel.cursor, 0);
        assert_eq!(panel.first, 0);
        assert_eq!(panel.window().len(), MENU_WINDOW_ROWS);
        assert_eq!(panel.selected().map(|row| row.id), Some("r0"));
        panel.cursor = 10;
        panel.follow();
        assert_eq!(panel.first, 1);
        assert!(
            panel
                .window()
                .iter()
                .any(|entry| matches!(entry, MenuEntry::Row(row) if row.id == "r10"))
        );
        panel.cursor = 14;
        panel.follow();
        assert_eq!(panel.first, 5);
        assert_eq!(panel.window().len(), MENU_WINDOW_ROWS);
        assert!(
            panel
                .window()
                .iter()
                .any(|entry| matches!(entry, MenuEntry::Row(row) if row.id == "r14"))
        );
        panel.cursor = 0;
        panel.follow();
        assert_eq!(panel.first, 0);
        assert_eq!(panel.selected().map(|row| row.id), Some("r0"));
    }

    #[test]
    fn a_sidebar_place_maps_to_its_menu_target() {
        use bower_core::Place;
        use bower_shared::{IconId, Location};

        let place = |kind| Place {
            name: "row".to_string(),
            icon: IconId::new("dir"),
            at: Location::new_local("/tmp/row"),
            kind,
        };
        let sidebar = SidebarState {
            places: vec![
                place(PlaceKind::Fixed),
                place(PlaceKind::Device),
                place(PlaceKind::Server),
                place(PlaceKind::Favorite),
                place(PlaceKind::FavoriteFile),
                place(PlaceKind::FavoriteFilesMore),
            ],
            cursor: 0,
            collapsed: false,
            favorite_files: Vec::new(),
            ..SidebarState::default()
        };
        assert_eq!(target_of_place(&sidebar, 0), MenuTarget::SidebarFixed);
        assert_eq!(target_of_place(&sidebar, 1), MenuTarget::SidebarDevice);
        assert_eq!(target_of_place(&sidebar, 2), MenuTarget::SidebarServer);
        assert_eq!(target_of_place(&sidebar, 3), MenuTarget::SidebarFolder);
        assert_eq!(target_of_place(&sidebar, 4), MenuTarget::SidebarFile);
        assert_eq!(target_of_place(&sidebar, 5), MenuTarget::SidebarMore);
        assert_eq!(target_of_place(&sidebar, 9), MenuTarget::SidebarFixed);
    }

    #[test]
    fn a_device_row_menu_offers_open_in_new_tab_unmount_eject_and_reorder() {
        let entries = rows_for_target(
            &ready_registry(),
            MenuTarget::SidebarDevice,
            &target_context(),
            &PaletteContext::local(),
        );
        assert_eq!(
            entry_ids(&entries),
            vec![
                "sidebar:goto",
                "sidebar:open-in-new-tab",
                "|",
                "device:unmount",
                "device:eject",
                "|",
                "sidebar:favorite-move-up",
                "sidebar:favorite-move-down"
            ]
        );
    }

    #[test]
    fn every_sidebar_place_target_offers_open_in_new_tab() {
        let registry = ready_registry();
        let context = target_context();
        let place = PaletteContext::local();
        for target in [
            MenuTarget::SidebarFixed,
            MenuTarget::SidebarDevice,
            MenuTarget::SidebarServer,
            MenuTarget::SidebarFolder,
            MenuTarget::SidebarFile,
        ] {
            let entries = rows_for_target(&registry, target, &context, &place);
            assert!(
                entry_ids(&entries).contains(&"sidebar:open-in-new-tab"),
                "{target:?} offers open in new tab"
            );
        }
        let more = rows_for_target(&registry, MenuTarget::SidebarMore, &context, &place);
        assert!(!entry_ids(&more).contains(&"sidebar:open-in-new-tab"));
    }

    #[test]
    fn built_in_sidebar_rows_hide_remove_and_rename() {
        let registry = ready_registry();
        let context = target_context();
        let place = PaletteContext::local();
        for target in [
            MenuTarget::SidebarFixed,
            MenuTarget::SidebarDevice,
            MenuTarget::SidebarServer,
        ] {
            let entries = rows_for_target(&registry, target, &context, &place);
            let ids = entry_ids(&entries);
            for hidden in ["sidebar:favorite-remove", "sidebar:favorite-rename"] {
                assert!(!ids.contains(&hidden), "{target:?} hides {hidden}");
            }
        }
        for target in [MenuTarget::SidebarFolder, MenuTarget::SidebarFile] {
            let entries = rows_for_target(&registry, target, &context, &place);
            let ids = entry_ids(&entries);
            for shown in ["sidebar:favorite-remove", "sidebar:favorite-rename"] {
                assert!(ids.contains(&shown), "{target:?} shows {shown}");
            }
        }
    }

    #[test]
    fn every_sidebar_section_target_offers_reorder_rows() {
        let registry = ready_registry();
        let context = target_context();
        let place = PaletteContext::local();
        for target in [
            MenuTarget::SidebarFixed,
            MenuTarget::SidebarDevice,
            MenuTarget::SidebarServer,
            MenuTarget::SidebarFolder,
            MenuTarget::SidebarFile,
        ] {
            let entries = rows_for_target(&registry, target, &context, &place);
            let ids = entry_ids(&entries);
            for shown in ["sidebar:favorite-move-up", "sidebar:favorite-move-down"] {
                assert!(ids.contains(&shown), "{target:?} shows {shown}");
            }
        }
    }

    #[test]
    fn reorder_rows_run_without_a_favorite() {
        let context = MenuContext {
            is_favorite: false,
            ..target_context()
        };
        assert!(can_run("sidebar:favorite-move-up", &context));
        assert!(can_run("sidebar:favorite-move-down", &context));
        assert!(!can_run("sidebar:favorite-remove", &context));
        assert!(!can_run("sidebar:favorite-rename", &context));
    }

    #[test]
    fn each_row_takes_its_live_shortcut_and_keeps_the_separators() {
        let registry = ready_registry();
        let keymap = bower_config::Keymap::from_text(
            std::path::Path::new("keymap.toml"),
            bower_config::defaults::KEYMAP_TEXT,
        )
        .unwrap();
        let bindings = bower_core::build_keymap(&keymap, &registry, "\\").unwrap();
        let entries = rows_for_target(
            &registry,
            MenuTarget::PaneFile,
            &target_context(),
            &PaletteContext::local(),
        );
        let separators = entries
            .iter()
            .filter(|entry| matches!(entry, MenuEntry::Separator))
            .count();
        let entries = with_shortcuts(entries, &bindings);
        assert_eq!(
            entries
                .iter()
                .filter(|entry| matches!(entry, MenuEntry::Separator))
                .count(),
            separators
        );
        let mut hinted = 0;
        for entry in &entries {
            let MenuEntry::Row(row) = entry else {
                continue;
            };
            assert_eq!(row.shortcut, bindings.shortcut_for(CommandId(row.id)));
            if row.shortcut.is_some() {
                hinted += 1;
            }
        }
        assert!(hinted > 0, "the live bindings give shortcut text");
        let properties = entries
            .iter()
            .find_map(|entry| match entry {
                MenuEntry::Row(row) if row.id == "file:properties" => row.shortcut.clone(),
                _ => None,
            })
            .expect("the properties row has a live chord");
        assert_eq!(properties, "C-i");
    }

    #[test]
    fn separators_count_as_rows_and_skip_for_moves_and_hover() {
        let rows = vec![
            menu_row("r0"),
            menu_row("r1"),
            MenuEntry::Separator,
            menu_row("r2"),
            MenuEntry::Separator,
            menu_row("r3"),
            menu_row("r4"),
            menu_row("r5"),
            menu_row("r6"),
            menu_row("r7"),
            menu_row("r8"),
            menu_row("r9"),
        ];
        let mut panel = MenuPanel::new(rows);
        assert_eq!(panel.cursor, 0);
        assert_eq!(panel.window().len(), MENU_WINDOW_ROWS);
        assert_eq!(
            panel
                .window()
                .iter()
                .filter(|entry| matches!(entry, MenuEntry::Separator))
                .count(),
            2
        );
        panel.down();
        assert_eq!(panel.cursor, 1);
        panel.down();
        assert_eq!(panel.cursor, 3);
        assert_eq!(panel.selected().map(|row| row.id), Some("r2"));
        panel.up();
        assert_eq!(panel.cursor, 1);
        panel.hover(2);
        assert_eq!(panel.cursor, 3);
        panel.hover(4);
        assert_eq!(panel.cursor, 5);
        panel.hover(6);
        assert_eq!(panel.cursor, 6);
        panel.hover(4);
        assert_eq!(panel.cursor, 3);
        panel.hover(11);
        assert_eq!(panel.cursor, 11);
        assert_eq!(panel.first, 2);
        assert_eq!(panel.selected().map(|row| row.id), Some("r9"));
    }

    #[test]
    fn ssh_pointer_server_menu_offers_connect_reconnect_remove_and_add() {
        let registry = full_registry();
        let entries = rows_for_target(
            &registry,
            MenuTarget::SidebarServer,
            &target_context(),
            &PaletteContext::local(),
        );
        assert_eq!(
            entry_ids(&entries),
            vec![
                "sidebar:goto",
                "sidebar:open-in-new-tab",
                "ssh:reconnect",
                "ssh:remove",
                "ssh:add",
                "|",
                "sidebar:favorite-move-up",
                "sidebar:favorite-move-down"
            ]
        );
        let titles: Vec<&str> = entries
            .iter()
            .filter_map(|entry| match entry {
                MenuEntry::Row(row) => Some(row.title.as_str()),
                MenuEntry::Separator => None,
            })
            .collect();
        assert_eq!(
            titles,
            vec![
                "Connect",
                "Open in new tab",
                "Reconnect",
                "Remove",
                "Add SSH server",
                "Move up",
                "Move down"
            ]
        );
    }

    #[test]
    fn ssh_pointer_remote_pane_menu_keeps_only_allowed_rows() {
        let registry = full_registry();
        let context = MenuContext {
            remote_lost: true,
            ..target_context()
        };
        let entries = rows_for_target(
            &registry,
            MenuTarget::PaneFile,
            &context,
            &PaletteContext::ssh(),
        );
        let ids = entry_ids(&entries);
        for allowed in [
            "pane:enter",
            "ssh:reconnect",
            "file:delete",
            "file:rename",
            "find:current",
        ] {
            assert!(ids.contains(&allowed), "{allowed} stays in the remote menu");
        }
        for hidden in [
            "file:trash",
            "file:compress",
            "file:extract",
            "file:open-with",
            "preview:open",
            "archive:browse",
            "find:recursive",
            "app:terminal",
            "app:shell",
            "pane:elevate",
            "device:mount",
        ] {
            assert!(!ids.contains(&hidden), "{hidden} leaves the remote menu");
        }
    }

    #[test]
    fn ssh_pointer_ready_remote_pane_hides_reconnect_and_local_menus_stay_the_same() {
        let registry = full_registry();
        let ready = rows_for_target(
            &registry,
            MenuTarget::PaneFile,
            &target_context(),
            &PaletteContext::ssh(),
        );
        assert!(!entry_ids(&ready).contains(&"ssh:reconnect"));
        let local = rows_for_target(
            &registry,
            MenuTarget::PaneFile,
            &target_context(),
            &PaletteContext::local(),
        );
        let local_ids = entry_ids(&local);
        assert!(local_ids.contains(&"file:trash"));
        assert!(!local_ids.contains(&"file:delete"));
        assert!(!local_ids.contains(&"ssh:reconnect"));
        let archive = rows_for_target(
            &registry,
            MenuTarget::PaneFile,
            &target_context(),
            &PaletteContext::archive(),
        );
        let archive_ids = entry_ids(&archive);
        assert!(archive_ids.contains(&"file:yank"));
        assert!(!archive_ids.contains(&"file:trash"));
        assert!(!archive_ids.contains(&"file:delete"));
        assert!(!archive_ids.contains(&"ssh:reconnect"));
    }
}
