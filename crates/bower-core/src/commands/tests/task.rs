//! Command tests.

use super::*;

#[test]
fn the_task_commands_hold_their_ids_and_groups() {
    let commands = task_commands();
    assert_eq!(commands.len(), 2);
    assert_eq!(commands[0].id().as_str(), "task:list");
    assert_eq!(commands[0].title(), "Task list");
    assert_eq!(commands[0].group(), Group::App);
    assert_eq!(commands[1].id().as_str(), "task:cancel");
    assert_eq!(commands[1].title(), "Cancel a task");
    assert_eq!(commands[1].group(), Group::App);
    assert!(!commands[1].default_keys().is_empty());
}

#[test]
fn the_task_list_flips_the_open_flag_twice() {
    let storage: Arc<dyn Storage> = Arc::new(Local);
    let tasks = TaskEngine::new(1, Arc::clone(&storage));
    let mut state = state();
    assert!(!state.tasks_open);
    for open in [true, false] {
        let notify = Notifier::new();
        let preview_rules = preview::PreviewRules::default();
        let mut cx = CmdCtx {
            state: &mut state,
            storage: &storage,
            notify: &notify,
            tasks: &tasks,
            target: FocusId::Sidebar,
            shell_template: "",
            terminal_template: "",
            opener_rules: &[],
            preview: &preview_rules,
            answer: None,
        };
        assert_eq!(TaskList.run(&mut cx), Outcome::Handled);
        assert_eq!(state.tasks_open, open);
    }
}

#[test]
fn a_cancel_on_an_empty_engine_is_rejected() {
    let storage: Arc<dyn Storage> = Arc::new(Local);
    let tasks = TaskEngine::new(1, Arc::clone(&storage));
    let mut state = state();
    let notify = Notifier::new();
    let preview_rules = preview::PreviewRules::default();
    let mut cx = CmdCtx {
        state: &mut state,
        storage: &storage,
        notify: &notify,
        tasks: &tasks,
        target: FocusId::Sidebar,
        shell_template: "",
        terminal_template: "",
        opener_rules: &[],
        preview: &preview_rules,
        answer: None,
    };
    assert_eq!(
        TaskCancel.run(&mut cx),
        Outcome::rejected("the task list holds no task at the cursor")
    );
}

#[test]
fn a_cancel_on_a_running_task_cancels_it() {
    let dir = tempfile::tempdir().expect("the test directory");
    let gate = Arc::new(GateStorage::new());
    let storage: Arc<dyn Storage> = gate.clone();
    storage
        .write(
            &Location::new_local(dir.path().join("source.bin")),
            &vec![7u8; MIB as usize],
        )
        .expect("write the test source");
    let tasks = TaskEngine::new(1, Arc::clone(&storage));
    // A first copy holds the only worker, so the target task waits.
    let blocker = tasks.submit(
        one_copy(dir.path(), "source.bin", "blocker.bin"),
        Priority::User,
    );
    gate.wait_entered();
    let id = tasks.submit(
        one_copy(dir.path(), "source.bin", "target.bin"),
        Priority::User,
    );
    assert!(blocker < id);
    let mut state = state();
    state.task_cursor = 1;
    {
        let notify = Notifier::new();
        let preview_rules = preview::PreviewRules::default();
        let mut cx = CmdCtx {
            state: &mut state,
            storage: &storage,
            notify: &notify,
            tasks: &tasks,
            target: FocusId::Sidebar,
            shell_template: "",
            terminal_template: "",
            opener_rules: &[],
            preview: &preview_rules,
            answer: None,
        };
        assert_eq!(TaskCancel.run(&mut cx), Outcome::Handled);
    }
    gate.release();
    let view = tasks.wait(id, TIMEOUT).expect("the target task ends");
    assert_eq!(view.state, TaskState::Cancelled);
}

#[test]
fn the_task_list_command_closes_the_palette() {
    let mut state = state();
    state.palette_open = true;
    state.palette_query = "tab".to_string();
    state.palette_cursor = 2;
    assert_eq!(
        run_app_command(&TaskList, &mut state, "", ""),
        Outcome::Handled
    );
    assert!(state.tasks_open);
    assert!(!state.palette_open);
    assert!(state.palette_query.is_empty());
    assert_eq!(state.palette_cursor, 0);
    assert_eq!(
        run_app_command(&TaskList, &mut state, "", ""),
        Outcome::Handled
    );
    assert!(!state.tasks_open);
    assert!(!state.palette_open);
}
