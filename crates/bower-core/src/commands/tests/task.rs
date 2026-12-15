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
    let mut run = TestRun::new(state());
    assert!(!run.state.tasks_open);
    for open in [true, false] {
        assert_eq!(run.run(&TaskList), Outcome::Handled);
        assert_eq!(run.state.tasks_open, open);
    }
}

#[test]
fn a_cancel_on_an_empty_engine_is_rejected() {
    let mut run = TestRun::new(state());
    assert_eq!(
        run.run(&TaskCancel),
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
    let mut run = TestRun::with_storage(state(), storage);
    run.state.task_cursor = 1;
    // A first copy holds the only worker, so the target task waits.
    let blocker = run.tasks.submit(
        one_copy(dir.path(), "source.bin", "blocker.bin"),
        Priority::User,
    );
    gate.wait_entered();
    let id = run.tasks.submit(
        one_copy(dir.path(), "source.bin", "target.bin"),
        Priority::User,
    );
    assert!(blocker < id);
    assert_eq!(run.run(&TaskCancel), Outcome::Handled);
    gate.release();
    let view = run.tasks.wait(id, TIMEOUT).expect("the target task ends");
    assert_eq!(view.state, TaskState::Cancelled);
}

#[test]
fn the_task_list_command_closes_the_palette() {
    let mut run = TestRun::new(state());
    run.state.palette_open = true;
    run.state.palette_query = "tab".to_string();
    run.state.palette_cursor = 2;
    assert_eq!(run.run(&TaskList), Outcome::Handled);
    assert!(run.state.tasks_open);
    assert!(!run.state.palette_open);
    assert!(run.state.palette_query.is_empty());
    assert_eq!(run.state.palette_cursor, 0);
    assert_eq!(run.run(&TaskList), Outcome::Handled);
    assert!(!run.state.tasks_open);
    assert!(!run.state.palette_open);
}
