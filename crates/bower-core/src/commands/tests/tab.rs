//! Command tests.

use super::*;

#[test]
fn a_close_on_the_last_tab_is_rejected() {
    let (dir, storage) = local_tree();
    let mut state = local_state(dir.path(), &storage);
    let tasks = TaskEngine::new(1, Arc::clone(&storage));
    assert_eq!(
        run_command(&TabClose, &mut state, &storage, &tasks),
        Outcome::rejected("the last tab stays open")
    );
    assert_eq!(state.tabs.len(), 1);
}

#[test]
fn a_new_tab_reads_the_directory_of_the_active_tab() {
    let (dir, storage) = local_tree();
    storage
        .write(&Location::new_local(dir.path().join("a")), b"")
        .expect("write the test row");
    let mut state = local_state(dir.path(), &storage);
    let tasks = TaskEngine::new(1, Arc::clone(&storage));
    assert_eq!(
        run_command(&TabNew, &mut state, &storage, &tasks),
        Outcome::Handled
    );
    let tab = state.active_tab().expect("the new tab");
    assert_eq!(tab.id, TabId(2));
    assert_eq!(
        tab.focused().expect("the pane").at,
        Location::new_local(dir.path())
    );
    assert_eq!(tab.focused().expect("the pane").listing.entries.len(), 1);
}

#[test]
fn the_tab_commands_hold_their_ids_and_groups() {
    let commands = tab_commands();
    let rows = [
        ("tab:new", "New tab"),
        ("tab:close", "Close tab"),
        ("tab:close-others", "Close other tabs"),
        ("tab:rename", "Rename tab"),
        ("tab:swap", "Swap tabs"),
        ("tab:next", "Next tab"),
        ("tab:prev", "Previous tab"),
        ("tab:select", "Select a tab"),
    ];
    assert_eq!(commands.len(), rows.len());
    for (command, (id, title)) in commands.iter().zip(rows) {
        assert_eq!(command.id().as_str(), id);
        assert_eq!(command.title(), title);
        assert_eq!(command.group(), Group::Tab);
        assert!(!command.default_keys().is_empty());
    }
}

#[test]
fn a_tab_rename_asks_for_the_name() {
    let storage: Arc<dyn Storage> = Arc::new(Local);
    let tasks = TaskEngine::new(1, Arc::clone(&storage));
    let mut state = state();
    state.tabs[0].title = "Work".to_string();
    let notify = Notifier::new();
    let preview_rules = preview::PreviewRules::default();
    let mut cx = CmdCtx {
        state: &mut state,
        storage: &storage,
        notify: &notify,
        tasks: &tasks,
        target: FocusId::Pane(PaneId(1)),
        shell_template: "",
        terminal_template: "",
        opener_rules: &[],
        preview: &preview_rules,
        answer: None,
    };
    assert_eq!(
        TabRename.run(&mut cx),
        Outcome::NeedsInput(InputSpec::with_initial("Tab name", "Work"))
    );
}

#[test]
fn a_tab_new_adds_one_tab() {
    let storage: Arc<dyn Storage> = Arc::new(Local);
    let tasks = TaskEngine::new(1, Arc::clone(&storage));
    let mut state = state();
    let at = state.tabs[0].focused().expect("the first pane").at.clone();
    let notify = Notifier::new();
    let preview_rules = preview::PreviewRules::default();
    let mut cx = CmdCtx {
        state: &mut state,
        storage: &storage,
        notify: &notify,
        tasks: &tasks,
        target: FocusId::Pane(PaneId(1)),
        shell_template: "",
        terminal_template: "",
        opener_rules: &[],
        preview: &preview_rules,
        answer: None,
    };
    assert_eq!(TabNew.run(&mut cx), Outcome::Handled);
    assert_eq!(state.tabs.len(), 2);
    assert_eq!(state.active, 1);
    assert_eq!(state.tabs[1].id, TabId(2));
    let tab = state.active_tab().expect("the new tab");
    assert_eq!(tab.len(), 1);
    assert_eq!(tab.focused().expect("the pane").at, at);
}

#[test]
fn a_tab_rename_runs_with_the_answered_name() {
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    let tasks = TaskEngine::new(1, Arc::clone(&storage));
    let mut state = state();
    let title = state.tabs[0].title.clone();
    assert_eq!(
        run_answered(&TabRename, &mut state, &tasks, "Tab name", "work"),
        Outcome::Handled
    );
    assert_eq!(state.tabs[0].title, "work");
    assert_ne!(state.tabs[0].title, title);
}
