//! Palette, context menu, quit, shell, and terminal commands.

use bower_shared::Location;

use crate::process::{self, ProcessSpec};
use crate::{CmdCtx, Command, CommandId, Group, Outcome};

use super::common::*;

#[derive(Clone, Copy, Debug, Default)]
/// Open or close the command palette (R-42, R-70).
///
/// The palette reads its query and its cursor from the state, so a test walks
/// it with no window. Opening the palette clears the query and the cursor, and
/// closes the task list, because one overlay holds the keyboard at a time
/// (R-88).
pub struct AppPalette;

impl Command for AppPalette {
    command_meta!("app:palette", "Command palette", Group::App, &[":"]);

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

#[derive(Clone, Copy, Debug, Default)]
/// Open the context menu at its first row (R-40, R-143).
///
/// The default chords `,,` and `Ctrl+Shift+M` live in `keymap.toml` and in
/// design section 9.1. The context menu reads the state flags and the focused
/// pane on each draw.
pub struct InputContextMenu;

impl Command for InputContextMenu {
    command_meta!(
        "input:context-menu",
        "Context menu",
        Group::App,
        &[",,", "Ctrl+Shift+M"]
    );

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        cx.state.menu_open = true;
        cx.state.menu_cursor = 0;
        Outcome::Handled
    }
}

#[derive(Clone, Copy, Debug, Default)]
/// Close the focused pane, then the active tab, then the app.
pub struct AppClose;

impl Command for AppClose {
    command_meta!("app:close", "Close pane or tab", Group::App, &["q"]);

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        let split = cx.state.active_tab().is_some_and(|tab| tab.len() > 1);
        if split {
            return super::nav_cmds::PaneClose.run(cx);
        }
        if cx.state.tabs.len() > 1 {
            return super::tab_cmds::TabClose.run(cx);
        }
        cx.state.quit_requested = true;
        Outcome::Handled
    }
}

#[derive(Clone, Copy, Debug, Default)]
/// Quit the app (R-42).
///
/// The command sets a flag. The window closes on the next frame.
pub struct AppQuit;

impl Command for AppQuit {
    command_meta!("app:quit", "Quit", Group::App, &["Q"]);

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        cx.state.quit_requested = true;
        Outcome::Handled
    }
}

#[derive(Clone, Copy, Debug, Default)]
/// Ask for a shell command and run it in the pane directory (R-37).
///
/// The command text arrives from the palette input row (R-70). The view calls
/// `shell_spec` with the typed text after the row accepts it. The call takes
/// the template from the `[shell]` section of `config.toml`.
pub struct AppShell;

impl Command for AppShell {
    command_meta!("app:shell", "Shell command", Group::App, &[]);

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

/// The terminals that `app:terminal` tries when the configuration and
/// `$TERMINAL` are empty (R-8).
pub(crate) const FALLBACK_TERMINALS: &[&str] =
    &["ghostty", "kitty", "alacritty", "wezterm", "foot"];

/// Resolve the terminal command from the template, `$TERMINAL`, and `PATH`.
///
/// A template other than `"auto"` selects the terminal command directly, so
/// an existing `command = "foot"` keeps its meaning. An empty template or
/// `"auto"` tries `terminal_env` first and then `FALLBACK_TERMINALS` through
/// `on_path` (R-8, A-3).
pub(crate) fn resolve_terminal(
    template: &str,
    terminal_env: Option<&str>,
    on_path: impl Fn(&str) -> bool,
) -> Option<String> {
    let template = template.trim();
    if !template.is_empty() && !template.eq_ignore_ascii_case("auto") {
        return Some(template.to_string());
    }
    if let Some(terminal) = terminal_env
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        return Some(terminal.to_string());
    }
    FALLBACK_TERMINALS
        .iter()
        .copied()
        .find(|name| on_path(name))
        .map(str::to_string)
}

#[derive(Clone, Copy, Debug, Default)]
/// Start the user terminal in the pane directory (R-37, D-16).
///
/// The call takes the template from the `[terminal]` section of `config.toml`.
/// An empty value or `"auto"` resolves `$TERMINAL` and then a known Wayland
/// terminal on `PATH` (R-8). It starts the child and waits for nothing (design
/// section 21).
pub struct AppTerminal;

impl Command for AppTerminal {
    command_meta!("app:terminal", "Terminal", Group::App, &[]);

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        if root_mode_pane(cx.state) {
            return Outcome::rejected("root mode refuses a terminal");
        }
        let Some(command) = resolve_terminal(
            cx.terminal_template,
            std::env::var("TERMINAL").ok().as_deref(),
            bower_fs::program_on_path,
        ) else {
            return Outcome::rejected("no terminal found; set [terminal].command or $TERMINAL");
        };
        let Some(dir) = target_dir(cx.state, false) else {
            return Outcome::rejected("the tab holds no focused pane");
        };
        match process::spawn(&process::spec_of(&command, &working_dir(&dir))) {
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
