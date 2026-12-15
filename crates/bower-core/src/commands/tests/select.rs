//! Command tests.

use super::*;

#[test]
fn a_toggle_marks_the_cursor_row_and_moves_the_cursor_down() {
    let (dir, storage) = local_tree();
    let sub = sub_dir(&*storage, dir.path(), "sub");
    touch_row(&*storage, &dir.path().join("a.txt"));
    let mut run = cursor_run(dir.path(), storage, "a.txt");
    assert_eq!(run.run(&SelectToggle), Outcome::Handled);
    assert_eq!(run.state.marks.len(), 1);
    assert!(
        run.state
            .marks
            .contains(&Location::new_local(dir.path().join("a.txt")))
    );
    assert_eq!(cursor_of(&run.state), 1, "the cursor moved one row down");

    assert_eq!(run.run(&SelectToggle), Outcome::Handled);
    assert_eq!(run.state.marks.len(), 2);
    assert!(run.state.marks.contains(&Location::new_local(&sub)));
    assert_eq!(run.run(&PaneEnter), Outcome::Handled);
    assert!(run.state.marks.contains(&Location::new_local(&sub)));
}

#[test]
fn the_mark_commands_mark_the_matching_rows() {
    let (dir, storage) = local_tree();
    for name in ["a.txt", "b.rs", "c.rs"] {
        touch_row(&*storage, &dir.path().join(name));
    }
    let mut run = local_run(dir.path(), storage);

    assert_eq!(run.run(&SelectAll), Outcome::Handled);
    assert_eq!(run.state.marks.len(), 3);
    assert_eq!(run.run(&SelectNone), Outcome::Handled);
    assert!(run.state.marks.is_empty());
    assert_eq!(run.run(&SelectInvert), Outcome::Handled);
    assert_eq!(run.state.marks.len(), 3);
    assert_eq!(run.run(&SelectNone), Outcome::Handled);

    put_cursor_on(&mut run.state, "b.rs");
    assert_eq!(run.run(&SelectSameExt), Outcome::Handled);
    assert_eq!(
        run.state.marks.sorted(),
        vec![
            Location::new_local(dir.path().join("b.rs")),
            Location::new_local(dir.path().join("c.rs")),
        ]
    );
    run.state.marks.clear();

    assert_eq!(
        run.with_answer(&SelectGlob, "Select pattern", "*.txt"),
        Outcome::Handled
    );
    assert_eq!(
        run.state.marks.sorted(),
        vec![Location::new_local(dir.path().join("a.txt"))]
    );
}

#[test]
fn the_visual_command_marks_the_rows_of_the_range() {
    let (dir, storage) = local_tree();
    for name in ["a", "b", "c"] {
        touch_row(&*storage, &dir.path().join(name));
    }
    let mut run = local_run(dir.path(), storage);
    assert_eq!(run.run(&SelectVisual), Outcome::Handled);
    assert_eq!(run.state.visual_start, Some(0));
    assert!(run.state.marks.is_empty());
    assert_eq!(run.run(&CursorBottom), Outcome::Handled);
    assert_eq!(run.run(&SelectVisual), Outcome::Handled);
    assert_eq!(run.state.visual_start, None);
    assert_eq!(run.state.marks.len(), 3);
    assert_eq!(run.run(&SelectVisual), Outcome::Handled);
    assert_eq!(run.run(&InputCancel), Outcome::Handled);
    assert_eq!(run.state.visual_start, None);
    assert_eq!(run.state.marks.len(), 3);
    assert_eq!(run.run(&SelectClear), Outcome::Handled);
    assert!(run.state.marks.is_empty());
}
