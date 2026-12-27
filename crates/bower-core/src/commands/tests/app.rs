//! Command tests.

use super::*;

use crate::commands::app_cmds::{FALLBACK_TERMINALS, resolve_terminal};

#[test]
fn the_app_commands_hold_their_ids_and_groups() {
    let commands = app_commands();
    let rows = [
        ("app:shell", "Shell command", &[][..]),
        ("app:terminal", "Terminal", &[][..]),
        ("app:palette", "Command palette", &[":"][..]),
        (
            "input:context-menu",
            "Context menu",
            &[",,", "Ctrl+Shift+M"][..],
        ),
        ("app:close", "Close pane or tab", &["q"][..]),
        ("app:quit", "Quit", &["Q"][..]),
    ];
    assert_eq!(commands.len(), rows.len());
    for (command, (id, title, keys)) in commands.iter().zip(rows) {
        assert_eq!(command.id().as_str(), id);
        assert_eq!(command.title(), title);
        assert_eq!(command.group(), Group::App);
        assert_eq!(command.default_keys(), keys);
    }
}

#[test]
fn the_context_menu_command_opens_the_menu_at_the_first_row() {
    let mut run = TestRun::new(state());
    run.state.menu_open = false;
    run.state.menu_cursor = 5;
    assert_eq!(run.run(&InputContextMenu), Outcome::Handled);
    assert!(run.state.menu_open);
    assert_eq!(run.state.menu_cursor, 0);
}

#[test]
fn the_palette_command_toggles_the_flag_and_clears_the_query() {
    let mut run = TestRun::new(state());
    run.state.palette_query = "tab".to_string();
    run.state.palette_cursor = 3;
    assert_eq!(run.run(&AppPalette), Outcome::Handled);
    assert!(run.state.palette_open);
    assert!(run.state.palette_query.is_empty());
    assert_eq!(run.state.palette_cursor, 0);
    assert_eq!(run.run(&AppPalette), Outcome::Handled);
    assert!(!run.state.palette_open);
}

#[test]
fn the_palette_command_closes_the_task_list() {
    let mut run = TestRun::new(state());
    run.state.tasks_open = true;
    assert_eq!(run.run(&AppPalette), Outcome::Handled);
    assert!(run.state.palette_open);
    assert!(!run.state.tasks_open);
    assert_eq!(run.run(&AppPalette), Outcome::Handled);
    assert!(!run.state.palette_open);
    assert!(!run.state.tasks_open);
}

#[test]
fn a_shell_command_asks_for_the_command_text() {
    let mut run = TestRun::new(state()).templates("$SHELL -l", "");
    assert_eq!(
        run.run(&AppShell),
        Outcome::NeedsInput(InputSpec::with_initial("Shell command", "$SHELL -l"))
    );
}

#[test]
fn a_shell_command_runs_the_answered_text() {
    let mut run = TestRun::new(state()).templates("$SHELL -l", "");
    assert_eq!(
        run.with_answer(&AppShell, "Shell command", "ls -l | head"),
        Outcome::Handled
    );
    let spec = run
        .state
        .open_request
        .take()
        .expect("the frame starts the child");
    assert_eq!(spec.program, "sh");
    assert_eq!(
        spec.args,
        vec!["-c".to_string(), "ls -l | head".to_string()]
    );
}

#[test]
fn the_ask_helper_answers_its_prompt_and_asks_without_one() {
    let mut run = TestRun::new(state()).templates("$SHELL -l", "");
    let answer = Answer::new("Tab name", "work");
    assert_eq!(
        run.with_context(Some(&answer), |cx| cx.ask("Tab name", ""))
            .as_deref(),
        Ok("work")
    );
    assert_eq!(
        run.with_context(Some(&answer), |cx| cx.ask("Filter pattern", "")),
        Err(Outcome::NeedsInput(InputSpec::with_initial(
            "Filter pattern",
            ""
        )))
    );
}

#[test]
fn an_empty_shell_template_is_rejected() {
    let mut run = TestRun::new(state());
    assert_eq!(
        run.run(&AppShell),
        Outcome::rejected("the config holds no command")
    );
}

#[test]
fn a_terminal_starts_the_child_and_returns() {
    let mut run = TestRun::new(state()).templates("", "true");
    assert_eq!(run.run(&AppTerminal), Outcome::Handled);
}

#[test]
fn resolve_terminal_uses_an_explicit_template() {
    assert_eq!(
        resolve_terminal("kitty --single-instance", Some("foot"), |_| false),
        Some("kitty --single-instance".to_string())
    );
    assert_eq!(
        resolve_terminal("  foot  ", Some("kitty"), |_| true),
        Some("foot".to_string())
    );
}

#[test]
fn resolve_terminal_treats_auto_as_automatic() {
    assert_eq!(
        resolve_terminal("auto", Some("wezterm"), |_| false),
        Some("wezterm".to_string())
    );
    assert_eq!(
        resolve_terminal(" AUTO ", None, |name| name == "kitty"),
        Some("kitty".to_string())
    );
}

#[test]
fn resolve_terminal_uses_the_env_value_with_arguments() {
    assert_eq!(
        resolve_terminal("", Some("kitty --single-instance"), |_| false),
        Some("kitty --single-instance".to_string())
    );
    assert_eq!(
        resolve_terminal("", Some("  "), |name| name == "wezterm"),
        Some("wezterm".to_string())
    );
}

#[test]
fn resolve_terminal_prefers_the_fallback_order() {
    assert_eq!(
        FALLBACK_TERMINALS,
        &["ghostty", "kitty", "alacritty", "wezterm", "foot"][..]
    );
    assert_eq!(
        resolve_terminal("", None, |_| true),
        Some("ghostty".to_string())
    );
    assert_eq!(
        resolve_terminal("", None, |name| name != "ghostty"),
        Some("kitty".to_string())
    );
    assert_eq!(
        resolve_terminal("", None, |name| !matches!(name, "ghostty" | "kitty")),
        Some("alacritty".to_string())
    );
    assert_eq!(
        resolve_terminal("", None, |name| matches!(name, "wezterm" | "foot")),
        Some("wezterm".to_string())
    );
    assert_eq!(
        resolve_terminal("", None, |name| name == "foot"),
        Some("foot".to_string())
    );
}

#[test]
fn resolve_terminal_returns_none_when_no_terminal_exists() {
    assert_eq!(resolve_terminal("", None, |_| false), None);
    assert_eq!(resolve_terminal("auto", Some("   "), |_| false), None);
}

#[test]
fn a_shell_spec_holds_the_pane_directory() {
    let dir = Location::new_local("/tmp");
    let spec = shell_spec("ls", &dir);
    assert_eq!(spec.program, "sh");
    assert_eq!(spec.args, vec!["-c".to_string(), "ls".to_string()]);
    assert_eq!(spec.cwd, dir.path);
}
