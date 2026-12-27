// The registry test reads the design table, so the test needs the file
// system. The ban covers the crate source, not this test (design section 2).
#![allow(clippy::disallowed_methods)]

use std::path::PathBuf;

use bower_core::catalog::{full_registry, rows};
use bower_core::{
    AppState, CmdCtx, Command, CommandId, Notifier, Outcome, Pane, PreviewRules, Tab, TaskEngine,
    commands,
};
use bower_shared::{Listing, Location, PaneId, TabId};
use std::sync::Arc;

/// The text of the design file.
fn design() -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../docs/initial/design.md");
    std::fs::read_to_string(&path).expect("the design file")
}

/// The ids that left the registry after the initial table.
///
/// docs/file-manager/design.md holds the removal. A later wave adds its own
/// id here when its command leaves the registry.
const REMOVED_IDS: &[&str] = &[
    "preview:toggle",
    "file:copy",
    "file:move",
    "app:command-line",
    "file:copy-uri",
];

/// The ids that joined the registry after the initial table.
///
/// docs/file-manager/design.md holds the addition. `preview:open` comes from
/// section "Route the open and preview keys" (R-97, D-80). A later wave adds
/// its own ids here.
const ADDED_IDS: &[&str] = &[
    "preview:open",
    "file:yank",
    "file:cut",
    "file:paste",
    "clipboard:clear",
    "file:duplicate",
    "file:undo",
    "file:redo",
    "undo:history",
    "archive:browse",
    "select:all",
    "select:none",
    "select:invert",
    "select:glob",
    "select:same-ext",
    "file:chmod",
    "file:chown",
    "file:touch",
    "file:properties",
    "file:checksum",
    "file:folder-size",
    "file:copy-path",
    "file:copy-name",
    "pane:follow-link",
    "file:execute",
    "device:mount",
    "device:unmount",
    "device:eject",
    "pane:elevate",
    "pane:drop-elevation",
    "trash:browse",
    "trash:restore",
    "trash:empty",
    "file:favorite-add",
    "ssh:add",
    "ssh:reconnect",
    "ssh:remove",
    "pane:goto",
    "nav:frecency",
    "view:toggle-dirs-first",
    "view:toggle-natural-sort",
    "view:toggle-case-insensitive",
    "view:mode-icons",
    "view:mode-details",
    "view:mode-columns",
    "view:toggle-column",
    "view:toggle-auto-hide-tabs",
    "file:bulk-rename",
    "file:editor-rename",
    "find:content",
    "sidebar:open-in-new-tab",
    "sidebar:toggle-section",
];

/// The ids of the table in design section 9.1, in table order.
///
/// The filter on `| \`` skips the header row and the separator row.
fn table_ids() -> Vec<String> {
    let text = design();
    let mut inside = false;
    let mut ids = Vec::new();
    for line in text.lines() {
        if line.starts_with("### 9.1") {
            inside = true;
            continue;
        }
        if !inside {
            continue;
        }
        if line.starts_with('#') {
            break;
        }
        if !line.starts_with("| `") {
            continue;
        }
        let cell = line
            .split('|')
            .nth(1)
            .expect("the table row holds a first cell");
        ids.push(cell.trim().trim_matches('`').to_string());
    }
    ids.retain(|id| !REMOVED_IDS.contains(&id.as_str()));
    ids
}

/// The real commands of `commands.rs`.
fn real_commands() -> Vec<Box<dyn Command>> {
    let mut commands = commands::task_commands();
    commands.extend(commands::file_commands());
    commands.extend(commands::select_commands());
    commands.extend(commands::tab_commands());
    commands.extend(commands::sidebar_commands());
    commands.extend(commands::search_commands());
    commands.extend(commands::ssh_commands());
    commands
}

#[test]
fn the_registry_holds_one_command_for_each_row() {
    let registry = full_registry();
    let mut expected: Vec<&str> = rows().iter().map(|row| row.id).collect();
    expected.sort_unstable();
    assert_eq!(registry.ids(), expected);
}

#[test]
fn the_rows_match_the_design_table() {
    let mut table = table_ids();
    assert!(!table.is_empty(), "the test reads no table row");
    table.extend(ADDED_IDS.iter().map(|id| id.to_string()));
    table.sort();
    let mut listed: Vec<String> = rows().iter().map(|row| row.id.to_string()).collect();
    listed.sort();
    assert_eq!(table, listed);
}

#[test]
fn a_real_command_answers_the_chords_of_its_row() {
    for command in real_commands() {
        let id = command.id().as_str();
        let row = rows()
            .iter()
            .find(|row| row.id == id)
            .unwrap_or_else(|| panic!("the table holds no row for {id}"));
        assert_eq!(row.chords, command.default_keys(), "{id}");
    }
}

/// A state with one empty pane, for a command run.
fn state() -> AppState {
    let at = Location::new_local("/tmp");
    AppState::new(Tab::new(
        TabId(1),
        Pane::new(PaneId(1), Listing::empty(at, 0)),
    ))
}

#[test]
fn a_wired_command_runs_in_place_of_its_stub() {
    // The catalog fills a row with a stub, and the chain order must let a real
    // command win (W9-T26). A view command proves the chain.
    let storage: Arc<dyn bower_fs::Storage> = Arc::new(bower_fs::Local::new());
    let tasks = TaskEngine::new(1, Arc::clone(&storage));
    let notify = Notifier::new();
    let io = bower_core::io::InlineSubmit::new();
    let registry = full_registry();
    let mut app = state();
    for id in [
        "view:toggle-hidden",
        "view:sort-size",
        "app:shell",
        "find:current",
        "find:recursive",
    ] {
        let command = registry
            .get(CommandId(id))
            .unwrap_or_else(|| panic!("the registry holds {id}"));
        let mut cx = CmdCtx {
            state: &mut app,
            storage: &storage,
            tasks: &tasks,
            notify: &notify,
            target: bower_core::FocusId::Pane(PaneId(1)),
            shell_template: "",
            terminal_template: "",
            opener_rules: &[],
            preview: &PreviewRules::default(),
            favorite_prompt_dir: false,
            favorite_prompt_file: false,
            answer: None,
            io: &io,
        };
        let outcome = command.run(&mut cx);
        assert!(
            !matches!(&outcome, Outcome::Rejected(reason) if reason.contains("lands in a later wave")),
            "{id} still runs the stub: {outcome:?}"
        );
    }
}

#[test]
fn the_find_commands_are_ready_in_the_full_registry() {
    let registry = full_registry();
    let rows = rows();
    let local = bower_core::command::PaletteContext::local();
    let archive = bower_core::command::PaletteContext::archive();
    let storage: Arc<dyn bower_fs::Storage> = Arc::new(bower_fs::Local::new());
    let tasks = TaskEngine::new(1, Arc::clone(&storage));
    let notify = Notifier::new();
    let io = bower_core::io::InlineSubmit::new();
    let mut app = state();
    for (id, keys) in [
        ("find:current", &["/", "<leader>f"][..]),
        ("find:recursive", &["<leader>/"][..]),
    ] {
        let command = registry
            .get(CommandId(id))
            .unwrap_or_else(|| panic!("the registry holds {id}"));
        assert!(command.is_ready(), "{id}");
        assert!(command.in_palette(), "{id}");
        assert_eq!(command.group(), bower_core::Group::Navigate, "{id}");
        assert_eq!(command.default_keys(), keys, "{id}");
        let row = rows
            .iter()
            .find(|row| row.id == id)
            .unwrap_or_else(|| panic!("the table holds the row {id}"));
        assert_eq!(row.chords, keys, "{id}");
        assert!(command.available(&local), "{id}");
        let mut cx = CmdCtx {
            state: &mut app,
            storage: &storage,
            tasks: &tasks,
            notify: &notify,
            target: bower_core::FocusId::Pane(PaneId(1)),
            shell_template: "",
            terminal_template: "",
            opener_rules: &[],
            preview: &PreviewRules::default(),
            favorite_prompt_dir: false,
            favorite_prompt_file: false,
            answer: None,
            io: &io,
        };
        assert_eq!(command.run(&mut cx), Outcome::Handled, "{id}");
    }
    let current = registry
        .get(CommandId("find:current"))
        .expect("the registry holds find:current");
    let recursive = registry
        .get(CommandId("find:recursive"))
        .expect("the registry holds find:recursive");
    assert!(
        current.available(&archive),
        "find:current runs in an archive"
    );
    assert!(
        !recursive.available(&archive),
        "find:recursive hides in an archive"
    );
    assert!(!recursive.archive_ok());
}

#[test]
fn drag_cancel_is_registered_and_ready_in_the_full_registry() {
    let registry = full_registry();
    let command = registry
        .get(CommandId("drag:cancel"))
        .expect("the registry holds drag:cancel");
    assert!(command.is_ready());
    assert_eq!(command.title(), "Cancel the drag");
    assert_eq!(command.group(), bower_core::Group::File);
    assert_eq!(command.default_keys(), &["Esc"][..]);
}

#[test]
fn root_handled_commands_are_ready_in_the_palette_and_local_only_when_required() {
    let registry = full_registry();
    let local = bower_core::command::PaletteContext::local();
    let ssh = bower_core::command::PaletteContext::ssh();
    for id in [
        "pane:goto",
        "nav:frecency",
        "file:bulk-rename",
        "file:editor-rename",
        "find:content",
    ] {
        let command = registry
            .get(CommandId(id))
            .unwrap_or_else(|| panic!("the registry holds {id}"));
        assert!(command.is_ready(), "{id}");
        assert!(command.in_palette(), "{id}");
        assert!(command.available(&local), "{id}");
    }
    for id in ["file:bulk-rename", "file:editor-rename", "find:content"] {
        let command = registry
            .get(CommandId(id))
            .unwrap_or_else(|| panic!("the registry holds {id}"));
        assert!(!command.available(&ssh), "{id} hides on SSH");
    }
}
