//! Command tests.

use super::*;

#[test]
fn a_close_on_the_last_tab_is_rejected() {
    let (dir, storage) = local_tree();
    let mut run = local_run(dir.path(), storage);
    assert_eq!(
        run.run(&TabClose),
        Outcome::rejected("the last tab stays open")
    );
    assert_eq!(run.state.tabs.len(), 1);
}

#[test]
fn a_new_tab_reads_the_directory_of_the_active_tab() {
    let (dir, storage) = local_tree();
    touch_row(&*storage, &dir.path().join("a"));
    let mut run = local_run(dir.path(), storage);
    assert_eq!(run.run(&TabNew), Outcome::Handled);
    let tab = run.state.active_tab().expect("the new tab");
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
    let mut run = TestRun::new(state());
    run.state.tabs[0].title = "Work".to_string();
    assert_eq!(
        run.run(&TabRename),
        Outcome::NeedsInput(InputSpec::with_initial("Tab name", "Work"))
    );
}

#[test]
fn a_tab_new_adds_one_tab() {
    let mut run = TestRun::new(state());
    let at = run.state.tabs[0]
        .focused()
        .expect("the first pane")
        .at
        .clone();
    assert_eq!(run.run(&TabNew), Outcome::Handled);
    assert_eq!(run.state.tabs.len(), 2);
    assert_eq!(run.state.active, 1);
    assert_eq!(run.state.tabs[1].id, TabId(2));
    let tab = run.state.active_tab().expect("the new tab");
    assert_eq!(tab.len(), 1);
    assert_eq!(tab.focused().expect("the pane").at, at);
}

#[test]
fn a_tab_rename_runs_with_the_answered_name() {
    let mut run = TestRun::new(state());
    let title = run.state.tabs[0].title.clone();
    assert_eq!(
        run.with_answer(&TabRename, "Tab name", "work"),
        Outcome::Handled
    );
    assert_eq!(run.state.tabs[0].title, "work");
    assert_ne!(run.state.tabs[0].title, title);
}
