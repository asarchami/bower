# mouse: wave 4

Depends on: W3
Delivers: Internal drag start, spring-load directory navigation, modifier actions, duplicate drop, cancel restore, and target highlight.
Shared interfaces: `design.md` Approach steps 11 to 14, `drag_ui`, `dropzone::ZoneAnswer.duplicate`.

- [x] W4-T1 Wire drag navigation, modifiers, drop, and cancel | files: crates/bower-ui/src/root/drag.rs (new), crates/bower-ui/src/root/mod.rs, crates/bower-ui/src/root/list.rs, crates/bower-ui/src/root/keys.rs, crates/bower-ui/src/root/render.rs, crates/bower-ui/src/pane.rs, crates/bower-ui/src/root/tests | test: `cargo test -p bower-ui drag` and `cargo test -p bower-ui root` | commit: `feat(ui): wire drag navigation and duplicate drop`
  - Why: R-186 to R-191, N-34, N-35, N-38, AG-31, AG-32, D-177 to D-181, D-185, D-186
  - Context: Read `design.md` Approach steps 11 to 14 and Edge cases. Read `drag_ui.rs`, `dropzone.rs`, `root/list.rs`, and `root/keys.rs`.
  - Steps:
    1. Add `Root::drag: Option<DragUi>` and helper methods in `root/drag.rs`. Start a pending drag on pane row left press. Marked rows take the full mark set, unmarked rows take the row, and a Ctrl press waits for the threshold before it becomes a drag (R-185, R-186).
    2. Attach full-window pointer move, pointer up, and key handlers. On move, update pointer and modifiers and compute the target with `dropzone.rs`. On `Esc` while a drag is active, cancel the drag, clear highlight, and restore the original pane directory through storage (R-187, AG-31). `Esc` with no drag keeps its current key path.
    3. On a directory row or sidebar folder place hover, store the target and start time. A frame tick like the hint timer checks `SPRING_LOAD_DELAY`; after 600 ms it reads the directory through storage, moves the pane, keeps the original press directory, and keeps the drag active (R-187, N-38). A move off the row clears the timer. Repeated hover opens deeper directories with the same original.
    4. Compute the action on each move and drop: Ctrl forces Copy, Shift without Ctrl gives Move, plain gives Copy. On drop, use `plan_for` for normal targets. For Ctrl on the press directory, build a Copy plan with `ConflictPolicy::KeepBoth` through `build_plan` and submit through the current task path (R-188, R-189, AG-32). Drop on pane body, sidebar place, and tab chip targets. Reject file favorite and more rows. Activate a tab chip target before its drop.
    5. A release in a spring-loaded directory keeps that pane there and drops into it. Suppress the row click after a drag started. Paint accepted, rejected, and duplicate target highlight from the theme. Add tests for start threshold, marked set, spring open after 600 ms, move-off reset, nested open, Esc restore, release stay, Shift move, Ctrl copy, Ctrl duplicate on source, no Ctrl source reject, sidebar and tab chip drops, and highlight states.
  - Done when: The drag tests pass and no drag path leaves the UI blocked or drops on Esc.
