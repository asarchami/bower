//! The context menu build (R-40, R-143, design section 9).
//!
//! The menu reads the same registry as the palette. It keeps the commands of
//! one group, and it drops each command that cannot run in the current place.
//! The module holds plain data and pure functions, so a test reads it with no
//! window.

use bower_core::command::PaletteContext;
use bower_core::{Group, Registry};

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
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// The state that the context menu filters on (R-40).
pub struct MenuContext {
    /// The command group of the menu.
    pub group: Group,
    /// True when the cursor holds a selection.
    pub has_selection: bool,
    /// True when the tab holds a second pane.
    pub has_second_pane: bool,
    /// The count of the open tabs.
    pub tabs: usize,
    /// True when the cursor holds a favorite place.
    pub is_favorite: bool,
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
/// A paste command needs a second pane. A tab command needs two tabs. A
/// favorite row command needs a favorite under the cursor. A selection command
/// needs a selection. Each other command always runs.
pub fn can_run(id: &str, context: &MenuContext) -> bool {
    if TWO_TAB_COMMANDS.contains(&id) {
        return tab_ready(id, context.tabs);
    }
    match id {
        "paste:copy" | "paste:move" => context.has_second_pane,
        "sidebar:favorite-remove"
        | "sidebar:favorite-rename"
        | "sidebar:favorite-move-up"
        | "sidebar:favorite-move-down" => context.is_favorite,
        "select:visual" | "select:clear" => context.has_selection,
        _ => true,
    }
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
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use bower_core::{
        Command, CommandId, file_commands, full_registry, sidebar_commands, tab_commands,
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
            has_second_pane: true,
            tabs: 3,
            is_favorite: true,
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
    fn a_sidebar_menu_without_a_favorite_drops_the_four_favorite_row_commands() {
        let registry = full_registry();
        let without = MenuContext {
            is_favorite: false,
            ..context(Group::File)
        };
        let without_rows = rows(&registry, &without, &PaletteContext::local());
        let with_rows = rows(&registry, &context(Group::File), &PaletteContext::local());
        assert_eq!(with_rows.len(), without_rows.len() + 4);
        let without_ids = ids(&without_rows);
        let with_ids = ids(&with_rows);
        for id in [
            "sidebar:favorite-remove",
            "sidebar:favorite-rename",
            "sidebar:favorite-move-up",
            "sidebar:favorite-move-down",
        ] {
            assert!(!without_ids.contains(&id), "{id} stays in the menu");
            assert!(with_ids.contains(&id), "{id} leaves the menu");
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
            vec!["sidebar:favorite-add", "file:favorite-add"]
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
}
