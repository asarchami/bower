# search: wave 4

Depends on: W3
Delivers: Current search dialog drawing, hover, buttons, and backdrop close.
Shared interfaces: `SearchUi`, `SearchHover`, and `Overlay::CurrentSearch` in design.

- [x] W4-T6 Draw the current search dialog and its pointer path
  - Files: crates/bower-ui/src/root/{overlay.rs,keys.rs}, crates/bower-ui/src/accessibility.rs, crates/bower-ui/src/root/tests/search.rs
  - Test: `cargo test -p bower-ui search`
  - Commit: `feat(ui): draw the current search dialog`
  - Why: R-201, R-202, R-214, N-42, C-40, D-194
  - Context: Read `overlay.rs`, `close_top_overlay` in `keys.rs`, `Root::search` from W3, and `Mouse support` in design.
  - Steps:
    1. Add `Overlay::CurrentSearch` and derive it while current search is open.
    2. Draw one top-center translucent line with `palette.bg` near alpha `0.92`.
    3. Draw the query field, `OK`, and `Select all` with stable ids and screen-reader labels.
    4. Add hover colour and state for both buttons.
    5. Stop panel pointer events. Stop backdrop propagation before close.
    6. Route backdrop close to `close_search` and keep pane path, cursor, and marks.
    7. Add state and live pointer tests for buttons, hover, panel click, and backdrop click.
  - Done when: `cargo test -p bower-ui search` passes and the dialog pointer path matches its key path.
  - Watch: Panel clicks must not close. Backdrop clicks must not reach the pane behind it.

## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| W4-T6 | The resting search buttons have no fill and use `row.hover_bg` on hover. | This matches the existing menu-row and tab-chip hover style. |
| W4-T6 | `overlay_backdrop` stops pointer propagation for every overlay before it closes. | A backdrop click must never reach a row behind the overlay. |
