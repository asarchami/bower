//! Palette, context menu, quit, shell, and terminal commands.

use bower_shared::Location;

use crate::process::{self, ProcessSpec};
use crate::{CmdCtx, Command, CommandId, Group, Outcome};

use super::common::*;

/// Open or close the command palette (R-42, R-70).
///
/// The palette reads its query and its cursor from the state, so a test walks
/// it with no window. Opening the palette clears the query and the cursor, and
/// closes the task list, because one overlay holds the keyboard at a time
/// (R-88).
#[derive(Clone, Copy, Debug, Default)]
pub struct AppPalette;

impl Command for AppPalette {
    fn id(&self) -> CommandId {
        CommandId("app:palette")
    }

    fn title(&self) -> &'static str {
        "Command palette"
    }

    fn group(&self) -> Group {
        Group::App
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &[":"]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        cx.state.palette_open = !cx.state.palette_open;
        if cx.state.palette_open {
            cx.state.palette_query.clear();
            cx.state.palette_cursor = 0;
            cx.state.tasks_open = false;
        }
        Outcome::Handled
    }
}

/// Open the context menu at its first row (R-40, R-143).
///
/// The default chord `Ctrl+Shift+M` lives in `keymap.toml` and in design
/// section 9.1. The context menu reads the state flags and the focused pane on
/// each draw.
#[derive(Clone, Copy, Debug, Default)]
pub struct InputContextMenu;

impl Command for InputContextMenu {
    fn id(&self) -> CommandId {
        CommandId("input:context-menu")
    }

    fn title(&self) -> &'static str {
        "Context menu"
    }

    fn group(&self) -> Group {
        Group::App
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &["Ctrl+Shift+M"]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        cx.state.menu_open = true;
        cx.state.menu_cursor = 0;
        Outcome::Handled
    }
}

/// Quit the app (R-42).
///
/// The command sets a flag. The window closes on the next frame.
#[derive(Clone, Copy, Debug, Default)]
pub struct AppQuit;

impl Command for AppQuit {
    fn id(&self) -> CommandId {
        CommandId("app:quit")
    }

    fn title(&self) -> &'static str {
        "Quit"
    }

    fn group(&self) -> Group {
        Group::App
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &["q"]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        cx.state.quit_requested = true;
        Outcome::Handled
    }
}

/// Ask for a shell command and run it in the pane directory (R-37).
///
/// The command text arrives from the palette input row (R-70). The view calls
/// `shell_spec` with the typed text after the row accepts it. The call takes
/// the template from the `[shell]` section of `config.toml`.
#[derive(Clone, Copy, Debug, Default)]
pub struct AppShell;

impl Command for AppShell {
    fn id(&self) -> CommandId {
        CommandId("app:shell")
    }

    fn title(&self) -> &'static str {
        "Shell command"
    }

    fn group(&self) -> Group {
        Group::App
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &[]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        if root_mode_pane(cx.state) {
            return Outcome::rejected("root mode refuses a shell");
        }
        if cx.shell_template.is_empty() {
            return Outcome::rejected("the config holds no command");
        }
        let command = match cx.ask("Shell command", cx.shell_template) {
            Ok(command) => command,
            Err(need) => return need,
        };
        if command.trim().is_empty() {
            return Outcome::rejected("the command is empty");
        }
        let Some(dir) = target_dir(cx.state, false) else {
            return Outcome::rejected("the tab holds no focused pane");
        };
        cx.state.open_request = Some(process::spec_of(&command, &working_dir(&dir)));
        Outcome::Handled
    }
}

/// Start the user terminal in the pane directory (R-37, D-16).
///
/// The call takes the template from the `[terminal]` section of `config.toml`.
/// It starts the child and waits for nothing (design section 21).
#[derive(Clone, Copy, Debug, Default)]
pub struct AppTerminal;

impl Command for AppTerminal {
    fn id(&self) -> CommandId {
        CommandId("app:terminal")
    }

    fn title(&self) -> &'static str {
        "Terminal"
    }

    fn group(&self) -> Group {
        Group::App
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &[]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        if root_mode_pane(cx.state) {
            return Outcome::rejected("root mode refuses a terminal");
        }
        if cx.terminal_template.is_empty() {
            return Outcome::rejected("the config holds no command");
        }
        let Some(dir) = target_dir(cx.state, false) else {
            return Outcome::rejected("the tab holds no focused pane");
        };
        match process::spawn(&process::spec_of(cx.terminal_template, &working_dir(&dir))) {
            Ok(()) => Outcome::Handled,
            Err(error) => Outcome::rejected(error.to_string()),
        }
    }
}

/// Describe the shell child of one typed command (R-37, R-70).
///
/// The view calls this function with the typed text and the pane directory.
pub fn shell_spec(template: &str, dir: &Location) -> ProcessSpec {
    process::spec_of(template, dir)
}
