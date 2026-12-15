//! Command tests.

use super::*;

#[test]
fn a_toggle_marks_the_cursor_row_and_moves_the_cursor_down() {
    let (dir, storage) = local_tree();
    let sub = dir.path().join("sub");
    storage
        .create_dir(&Location::new_local(&sub))
        .expect("make the test directory");
    storage
        .write(&Location::new_local(dir.path().join("a.txt")), b"")
        .expect("write the test row");
    let mut state = local_state(dir.path(), &storage);
    let tasks = TaskEngine::new(1, Arc::clone(&storage));
    put_cursor_on(&mut state, "a.txt");
    assert_eq!(
        run_command(&SelectToggle, &mut state, &storage, &tasks),
        Outcome::Handled
    );
    assert_eq!(state.marks.len(), 1);
    assert!(
        state
            .marks
            .contains(&Location::new_local(dir.path().join("a.txt")))
    );
    assert_eq!(cursor_of(&state), 1, "the cursor moved one row down");

    assert_eq!(
        run_command(&SelectToggle, &mut state, &storage, &tasks),
        Outcome::Handled
    );
    assert_eq!(state.marks.len(), 2);
    assert!(state.marks.contains(&Location::new_local(&sub)));
    assert_eq!(
        run_command(&PaneEnter, &mut state, &storage, &tasks),
        Outcome::Handled
    );
    assert!(state.marks.contains(&Location::new_local(&sub)));
}

#[test]
fn the_mark_commands_mark_the_matching_rows() {
    let (dir, storage) = local_tree();
    for name in ["a.txt", "b.rs", "c.rs"] {
        storage
            .write(&Location::new_local(dir.path().join(name)), b"")
            .expect("write the test row");
    }
    let mut state = local_state(dir.path(), &storage);
    let tasks = TaskEngine::new(1, Arc::clone(&storage));

    assert_eq!(
        run_command(&SelectAll, &mut state, &storage, &tasks),
        Outcome::Handled
    );
    assert_eq!(state.marks.len(), 3);
    assert_eq!(
        run_command(&SelectNone, &mut state, &storage, &tasks),
        Outcome::Handled
    );
    assert!(state.marks.is_empty());
    assert_eq!(
        run_command(&SelectInvert, &mut state, &storage, &tasks),
        Outcome::Handled
    );
    assert_eq!(state.marks.len(), 3);
    assert_eq!(
        run_command(&SelectNone, &mut state, &storage, &tasks),
        Outcome::Handled
    );

    put_cursor_on(&mut state, "b.rs");
    assert_eq!(
        run_command(&SelectSameExt, &mut state, &storage, &tasks),
        Outcome::Handled
    );
    assert_eq!(
        state.marks.sorted(),
        vec![
            Location::new_local(dir.path().join("b.rs")),
            Location::new_local(dir.path().join("c.rs")),
        ]
    );
    state.marks.clear();

    assert_eq!(
        run_answered(&SelectGlob, &mut state, &tasks, "Select pattern", "*.txt"),
        Outcome::Handled
    );
    assert_eq!(
        state.marks.sorted(),
        vec![Location::new_local(dir.path().join("a.txt"))]
    );
}

#[test]
fn the_visual_command_marks_the_rows_of_the_range() {
    let (dir, storage) = local_tree();
    for name in ["a", "b", "c"] {
        storage
            .write(&Location::new_local(dir.path().join(name)), b"")
            .expect("write the test row");
    }
    let mut state = local_state(dir.path(), &storage);
    let tasks = TaskEngine::new(1, Arc::clone(&storage));
    assert_eq!(
        run_command(&SelectVisual, &mut state, &storage, &tasks),
        Outcome::Handled
    );
    assert_eq!(state.visual_start, Some(0));
    assert!(state.marks.is_empty());
    assert_eq!(
        run_command(&CursorBottom, &mut state, &storage, &tasks),
        Outcome::Handled
    );
    assert_eq!(
        run_command(&SelectVisual, &mut state, &storage, &tasks),
        Outcome::Handled
    );
    assert_eq!(state.visual_start, None);
    assert_eq!(state.marks.len(), 3);
    assert_eq!(
        run_command(&SelectVisual, &mut state, &storage, &tasks),
        Outcome::Handled
    );
    assert_eq!(
        run_command(&InputCancel, &mut state, &storage, &tasks),
        Outcome::Handled
    );
    assert_eq!(state.visual_start, None);
    assert_eq!(state.marks.len(), 3);
    assert_eq!(
        run_command(&SelectClear, &mut state, &storage, &tasks),
        Outcome::Handled
    );
    assert!(state.marks.is_empty());
}
