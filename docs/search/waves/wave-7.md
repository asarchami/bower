# search: wave 7

Depends on: W6
Delivers: Recursive modal view, keyboard entry, rows, wheel scroll, and pointer parity.
Shared interfaces: `RecursiveSearch` actions from W6 and `Overlay::RecursiveSearch` in design.

- [x] W7-T9 Draw the recursive modal and connect keys and pointer
  - Files: crates/bower-ui/src/root/{overlay.rs,keys.rs}, crates/bower-ui/src/accessibility.rs, crates/bower-ui/src/root/tests/search.rs
  - Test: `cargo test -p bower-ui search && cargo test --workspace`
  - Commit: `feat(ui): add the recursive search modal`
  - Why: R-208, R-211, R-212, R-213, R-214, R-215, N-42, N-44, C-40, D-200, D-207, D-209
  - Context: Read `overlay.rs`, `keys.rs`, `RecursiveSearch` from W6, and `Mouse support` in design.
  - Steps:
    1. Add `Overlay::RecursiveSearch` and derive it while the modal is open.
    2. Draw a large centered panel with a focused field and a 12-row result window.
    3. Show file name and parent path. Add cursor and hover styling with stable ids and labels.
    4. Route modal keys before preview close and `overlay_key`. Consume every key.
    5. Route row left click to select and double click to open like `Enter`.
    6. Route wheel scroll to the list window. Stop panel pointer events.
    7. Stop backdrop propagation and route its close to cancel and close.
    8. Add live pointer tests for row select, double click, hover, wheel, and backdrop.
    9. Add a live key test while a worker and an open read run. The app keeps drawing.
    10. Run the full workspace test suite.
  - Done when: Both test commands pass and pointer rows call the same actions as keys.
  - Watch: Do not add a right-click menu. Do not let a backdrop click reach the pane.

## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| W7-T9 | Used stable ids `recursive-panel`, `recursive-field`, and `("recursive-row", absolute_index)` with labels `Recursive search` and `name, parent path[, current]`. | The live pointer and screen-reader tests need stable handles. |
| W7-T9 | Gave the cursor row `cursor_bg` priority over the row `hover_bg` tint. | The selection must stay visible while the pointer moves across rows. |
| W7-T9 | Left M-1 to M-4 open as manual checks. | They need a live window, which the headless test environment does not provide. |
