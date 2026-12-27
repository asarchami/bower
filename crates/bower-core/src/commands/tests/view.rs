//! Command tests.

use super::*;

#[test]
fn a_filter_runs_with_the_answered_pattern() {
    let mut run = TestRun::new(state());
    assert_eq!(
        run.with_answer(&ViewFilter, "Filter pattern", "*.txt"),
        Outcome::Handled
    );
    let pane = run.state.focused_pane().expect("the test focuses a pane");
    let tab = run.state.active_tab().expect("the tab is there");
    assert!(
        tab.panes
            .get(&pane)
            .is_some_and(|pane| pane.filter.is_some())
    );
}

#[test]
fn the_view_list_holds_sixteen_commands() {
    let commands = view_commands();
    let rows = [
        ("view:sort-name", "Sort by name"),
        ("view:sort-size", "Sort by size"),
        ("view:sort-mtime", "Sort by time"),
        ("view:sort-ext", "Sort by extension"),
        ("view:sort-reverse", "Reverse the order"),
        ("view:filter", "Filter"),
        ("view:toggle-hidden", "Hidden files"),
        ("view:cycle-linemode", "Row columns"),
        ("view:toggle-dirs-first", "Directories first"),
        ("view:toggle-natural-sort", "Natural sort"),
        ("view:toggle-case-insensitive", "Case-insensitive sort"),
        ("view:mode-icons", "Icons view"),
        ("view:mode-details", "Details view"),
        ("view:mode-columns", "Columns view"),
        ("view:toggle-column", "Toggle column"),
        ("view:toggle-auto-hide-tabs", "Auto-hide single tab"),
    ];
    assert_eq!(commands.len(), rows.len());
    for (command, (id, title)) in commands.iter().zip(rows) {
        assert_eq!(command.id().as_str(), id);
        assert_eq!(command.title(), title);
        assert_eq!(command.group(), Group::View);
        let chords: &[&str] = if id == "view:toggle-hidden" {
            &[".", ", h"]
        } else {
            &[]
        };
        assert_eq!(command.default_keys(), chords, "{id}");
    }
}

#[test]
fn the_five_focus_and_hidden_rows_hold_the_shipped_chords() {
    let cases: [(&str, &dyn Command, &[&str]); 5] = [
        ("focus:left", &FocusLeft, &["Ctrl+w h", "Ctrl+h"]),
        ("focus:right", &FocusRight, &["Ctrl+w l", "Ctrl+l"]),
        ("focus:up", &FocusUp, &["Ctrl+w k", "Ctrl+k"]),
        ("focus:down", &FocusDown, &["Ctrl+w j", "Ctrl+j"]),
        ("view:toggle-hidden", &ToggleHidden, &[".", ", h"]),
    ];
    let rows = crate::rows();
    for (id, command, chords) in cases {
        assert_eq!(command.default_keys(), chords, "{id}");
        let row = rows
            .iter()
            .find(|row| row.id == id)
            .unwrap_or_else(|| panic!("the table holds no row for {id}"));
        assert_eq!(row.chords, chords, "{id}");
    }
}

#[test]
fn each_sort_command_sets_the_pane_key() {
    let cases: [(&dyn Command, SortKey); 4] = [
        (&SortName, SortKey::Name),
        (&SortSize, SortKey::Size),
        (&SortMtime, SortKey::Mtime),
        (&SortExt, SortKey::Ext),
    ];
    for (command, key) in cases {
        let mut run = TestRun::new(view_state());
        assert_eq!(run.run(command), Outcome::Handled);
        assert_eq!(pane_of(&run.state).sort, key);
        assert_eq!(rows_of(&run.state).len(), 2);
    }
}

#[test]
fn the_reverse_command_flips_the_pane_order() {
    let mut run = TestRun::new(view_state());
    assert_eq!(run.run(&SortReverse), Outcome::Handled);
    assert!(pane_of(&run.state).reverse);
    assert_eq!(rows_of(&run.state), ["b.rs", "a.txt"]);
    assert_eq!(run.run(&SortReverse), Outcome::Handled);
    assert!(!pane_of(&run.state).reverse);
    assert_eq!(rows_of(&run.state), ["a.txt", "b.rs"]);
}

#[test]
fn a_sort_survives_a_tab_switch() {
    let mut run = TestRun::new(view_state());
    let second = Tab::new(
        TabId(2),
        Pane::new(PaneId(2), Listing::empty(Location::new_local("/var"), 0)),
    );
    run.state.tabs.push(second);
    assert_eq!(run.run(&SortSize), Outcome::Handled);
    assert!(tabs::activate(&mut run.state, 1));
    assert!(tabs::activate(&mut run.state, 0));
    let pane = run.state.tabs[0]
        .panes
        .get(&PaneId(1))
        .expect("the first pane");
    assert_eq!(pane.sort, SortKey::Size);
    assert_eq!(pane.at.path, std::path::Path::new("/tmp"));
}

#[test]
fn the_hidden_command_flips_the_pane_and_gives_every_row_back() {
    let mut run = TestRun::new(view_state());
    assert_eq!(run.run(&ToggleHidden), Outcome::Handled);
    assert!(pane_of(&run.state).show_hidden);
    assert_eq!(rows_of(&run.state), [".hidden", "a.txt", "b.rs"]);
    assert_eq!(run.run(&ToggleHidden), Outcome::Handled);
    assert!(!pane_of(&run.state).show_hidden);
    assert_eq!(rows_of(&run.state), ["a.txt", "b.rs"]);
}

#[test]
fn the_hidden_command_is_a_silent_no_op_when_the_sidebar_holds_focus() {
    let mut run = TestRun::new(view_state());
    run.state.focus = crate::FocusId::Sidebar;
    assert_eq!(run.run(&ToggleHidden), Outcome::Handled);
    assert!(!pane_of(&run.state).show_hidden);
}

#[test]
fn the_sort_toggles_flip_the_pane_sort_options() {
    use crate::commands::view_cmds::{ToggleCaseInsensitive, ToggleDirsFirst, ToggleNaturalSort};

    assert_eq!(ToggleDirsFirst.id().as_str(), "view:toggle-dirs-first");
    assert_eq!(ToggleDirsFirst.title(), "Directories first");
    assert_eq!(ToggleDirsFirst.group(), Group::View);
    assert_eq!(ToggleDirsFirst.default_keys(), &[] as &[&str]);
    assert_eq!(ToggleNaturalSort.id().as_str(), "view:toggle-natural-sort");
    assert_eq!(ToggleNaturalSort.title(), "Natural sort");
    assert_eq!(ToggleNaturalSort.group(), Group::View);
    assert_eq!(ToggleNaturalSort.default_keys(), &[] as &[&str]);
    assert_eq!(
        ToggleCaseInsensitive.id().as_str(),
        "view:toggle-case-insensitive"
    );
    assert_eq!(ToggleCaseInsensitive.title(), "Case-insensitive sort");
    assert_eq!(ToggleCaseInsensitive.group(), Group::View);
    assert_eq!(ToggleCaseInsensitive.default_keys(), &[] as &[&str]);

    let mut run = TestRun::new(view_state());
    assert!(!pane_of(&run.state).sort_options.dirs_first);
    assert_eq!(run.run(&ToggleDirsFirst), Outcome::Handled);
    assert!(pane_of(&run.state).sort_options.dirs_first);
    assert_eq!(run.run(&ToggleDirsFirst), Outcome::Handled);
    assert!(!pane_of(&run.state).sort_options.dirs_first);

    assert!(!pane_of(&run.state).sort_options.natural);
    assert_eq!(run.run(&ToggleNaturalSort), Outcome::Handled);
    assert!(pane_of(&run.state).sort_options.natural);
    assert_eq!(run.run(&ToggleNaturalSort), Outcome::Handled);
    assert!(!pane_of(&run.state).sort_options.natural);

    assert!(!pane_of(&run.state).sort_options.case_insensitive);
    assert_eq!(run.run(&ToggleCaseInsensitive), Outcome::Handled);
    assert!(pane_of(&run.state).sort_options.case_insensitive);
    assert_eq!(run.run(&ToggleCaseInsensitive), Outcome::Handled);
    assert!(!pane_of(&run.state).sort_options.case_insensitive);
}

#[test]
fn the_linemode_command_walks_five_values() {
    let mut run = TestRun::new(view_state());
    let mut seen = vec![run.state.linemode];
    for _ in 0..5 {
        assert_eq!(run.run(&CycleLinemode), Outcome::Handled);
        seen.push(run.state.linemode);
    }
    assert_eq!(
        seen,
        [
            LineMode::Name,
            LineMode::Permissions,
            LineMode::Size,
            LineMode::Time,
            LineMode::All,
            LineMode::Name,
        ]
    );
}

#[test]
fn the_filter_command_asks_for_a_pattern() {
    let mut run = TestRun::new(view_state());
    assert_eq!(
        run.run(&ViewFilter),
        Outcome::NeedsInput(InputSpec::with_initial("Filter pattern", ""))
    );
    // The boot rows drop the hidden entry, because `show_hidden` is off
    // until the dot key (R-35).
    assert_eq!(rows_of(&run.state), ["a.txt", "b.rs"]);
}

#[test]
fn a_filter_keeps_the_matching_rows() {
    let mut state = view_state();
    apply_filter(&mut state, "*.txt").expect("the pattern parses");
    assert_eq!(
        pane_of(&state).filter.as_ref().map(Glob::pattern),
        Some("*.txt")
    );
    assert_eq!(rows_of(&state), ["a.txt"]);
}

#[test]
fn an_empty_pattern_gives_the_rows_back() {
    let mut state = view_state();
    apply_filter(&mut state, "*.txt").expect("the pattern parses");
    apply_filter(&mut state, "").expect("the empty pattern clears the filter");
    assert!(pane_of(&state).filter.is_none());
    assert_eq!(rows_of(&state), ["a.txt", "b.rs"]);
}

#[test]
fn a_bad_pattern_gives_an_error_and_keeps_the_rows() {
    let mut state = view_state();
    let error = apply_filter(&mut state, "[").expect_err("the class has no end");
    assert_eq!(error.kind, ErrorKind::Parse);
    assert!(pane_of(&state).filter.is_none());
    assert_eq!(rows_of(&state), ["a.txt", "b.rs"]);
}

#[test]
fn the_view_mode_commands_switch_one_pane_only() {
    use bower_config::ViewMode;

    let mut tab = view_state().active_tab().expect("the tab").clone();
    let second = tab.split(Axis::Horizontal, 0.5).expect("one split");
    let mut state = AppState::new(tab);
    state.focus = FocusId::Pane(PaneId(1));

    let mode_of = |state: &AppState, id: PaneId| {
        state
            .active_tab()
            .and_then(|tab| tab.panes.get(&id))
            .map(|pane| pane.view_mode)
    };
    let mut run = TestRun::new(state);
    assert_eq!(run.run(&ViewModeIcons), Outcome::Handled);
    assert_eq!(mode_of(&run.state, PaneId(1)), Some(ViewMode::Icons));
    assert_eq!(mode_of(&run.state, second), Some(ViewMode::Details));

    run.state.focus = FocusId::Pane(second);
    assert_eq!(run.run(&ViewModeColumns), Outcome::Handled);
    assert_eq!(mode_of(&run.state, second), Some(ViewMode::Columns));
    assert_eq!(mode_of(&run.state, PaneId(1)), Some(ViewMode::Icons));

    run.state.focus = FocusId::Pane(PaneId(1));
    assert_eq!(run.run(&ViewModeDetails), Outcome::Handled);
    assert_eq!(pane_of(&run.state).view_mode, ViewMode::Details);
}

#[test]
fn the_toggle_column_command_flips_the_chosen_details_column() {
    use crate::commands::view_cmds::ViewToggleColumn;
    use bower_config::DetailsColumn;

    let mut run = TestRun::new(view_state());
    assert_eq!(
        pane_of(&run.state).details_columns,
        vec![DetailsColumn::Size, DetailsColumn::Modified]
    );

    assert_eq!(
        run.run(&ViewToggleColumn::new(DetailsColumn::Permissions)),
        Outcome::Handled
    );
    assert_eq!(
        pane_of(&run.state).details_columns,
        vec![
            DetailsColumn::Size,
            DetailsColumn::Modified,
            DetailsColumn::Permissions
        ]
    );

    assert_eq!(run.run(&ViewToggleColumn::default()), Outcome::Handled);
    assert_eq!(
        pane_of(&run.state).details_columns,
        vec![DetailsColumn::Modified, DetailsColumn::Permissions]
    );

    assert_eq!(
        run.run(&ViewToggleColumn::new(DetailsColumn::Permissions)),
        Outcome::Handled
    );
    assert_eq!(
        pane_of(&run.state).details_columns,
        vec![DetailsColumn::Modified]
    );
}

#[test]
fn a_view_mode_command_works_from_breadcrumb_focus() {
    use bower_config::ViewMode;

    let mut run = TestRun::new(view_state());
    run.state.focus = FocusId::Breadcrumb(PaneId(1));
    assert_eq!(run.run(&ViewModeIcons), Outcome::Handled);
    assert_eq!(pane_of(&run.state).view_mode, ViewMode::Icons);
}

#[test]
fn the_toggle_auto_hide_tabs_command_flips_the_app_flag() {
    use crate::commands::ViewToggleAutoHideTabs;

    let mut run = TestRun::new(view_state());
    assert!(!run.state.auto_hide_single_tab);
    assert_eq!(run.run(&ViewToggleAutoHideTabs), Outcome::Handled);
    assert!(run.state.auto_hide_single_tab);
    assert_eq!(run.run(&ViewToggleAutoHideTabs), Outcome::Handled);
    assert!(!run.state.auto_hide_single_tab);
}
