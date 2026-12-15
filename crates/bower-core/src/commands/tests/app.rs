//! Command tests.

use super::*;

#[test]
fn the_app_commands_hold_their_ids_and_groups() {
    let commands = app_commands();
    let rows = [
        ("app:shell", "Shell command", &[][..]),
        ("app:terminal", "Terminal", &[][..]),
        ("app:palette", "Command palette", &[":"][..]),
        ("input:context-menu", "Context menu", &["Ctrl+Shift+M"][..]),
        ("app:quit", "Quit", &["q"][..]),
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
    let mut state = state();
    state.menu_open = false;
    state.menu_cursor = 5;
    assert_eq!(
        run_app_command(&InputContextMenu, &mut state, "", ""),
        Outcome::Handled
    );
    assert!(state.menu_open);
    assert_eq!(state.menu_cursor, 0);
}

#[test]
fn the_palette_command_toggles_the_flag_and_clears_the_query() {
    let mut state = state();
    state.palette_query = "tab".to_string();
    state.palette_cursor = 3;
    assert_eq!(
        run_app_command(&AppPalette, &mut state, "", ""),
        Outcome::Handled
    );
    assert!(state.palette_open);
    assert!(state.palette_query.is_empty());
    assert_eq!(state.palette_cursor, 0);
    assert_eq!(
        run_app_command(&AppPalette, &mut state, "", ""),
        Outcome::Handled
    );
    assert!(!state.palette_open);
}

#[test]
fn the_palette_command_closes_the_task_list() {
    let mut state = state();
    state.tasks_open = true;
    assert_eq!(
        run_app_command(&AppPalette, &mut state, "", ""),
        Outcome::Handled
    );
    assert!(state.palette_open);
    assert!(!state.tasks_open);
    assert_eq!(
        run_app_command(&AppPalette, &mut state, "", ""),
        Outcome::Handled
    );
    assert!(!state.palette_open);
    assert!(!state.tasks_open);
}

#[test]
fn a_shell_command_asks_for_the_command_text() {
    let mut state = state();
    assert_eq!(
        run_app_command(&AppShell, &mut state, "$SHELL -l", ""),
        Outcome::NeedsInput(InputSpec::with_initial("Shell command", "$SHELL -l"))
    );
}

#[test]
fn a_shell_command_runs_the_answered_text() {
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    let tasks = TaskEngine::new(1, Arc::clone(&storage));
    let mut state = state();
    assert_eq!(
        run_answered(
            &AppShell,
            &mut state,
            &tasks,
            "Shell command",
            "ls -l | head"
        ),
        Outcome::Handled
    );
    let spec = state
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
    let mut state = state();
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    let tasks = TaskEngine::new(1, Arc::clone(&storage));
    let notify = Notifier::new();
    let answer = Answer::new("Tab name", "work");
    let preview_rules = preview::PreviewRules::default();
    let cx = CmdCtx {
        state: &mut state,
        storage: &storage,
        notify: &notify,
        tasks: &tasks,
        target: FocusId::Pane(PaneId(1)),
        shell_template: "$SHELL -l",
        terminal_template: "",
        opener_rules: &[],
        preview: &preview_rules,
        answer: Some(&answer),
    };
    assert_eq!(cx.ask("Tab name", "").as_deref(), Ok("work"));
    assert_eq!(
        cx.ask("Filter pattern", ""),
        Err(Outcome::NeedsInput(InputSpec::with_initial(
            "Filter pattern",
            ""
        )))
    );
}

#[test]
fn an_empty_template_is_rejected() {
    let mut state = state();
    assert_eq!(
        run_app_command(&AppShell, &mut state, "", ""),
        Outcome::rejected("the config holds no command")
    );
    assert_eq!(
        run_app_command(&AppTerminal, &mut state, "", ""),
        Outcome::rejected("the config holds no command")
    );
}

#[test]
fn a_terminal_starts_the_child_and_returns() {
    let mut state = state();
    assert_eq!(
        run_app_command(&AppTerminal, &mut state, "", "true"),
        Outcome::Handled
    );
}

#[test]
fn a_shell_spec_holds_the_pane_directory() {
    let dir = Location::new_local("/tmp");
    let spec = shell_spec("ls", &dir);
    assert_eq!(spec.program, "sh");
    assert_eq!(spec.args, vec!["-c".to_string(), "ls".to_string()]);
    assert_eq!(spec.cwd, dir.path);
}
