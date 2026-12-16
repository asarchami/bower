# mouse: wave 10

Depends on: W9
Delivers: Shift-click range marks and Ctrl-click mark toggle for pane rows.
Shared interfaces: `PaneRowClick`, `row_click_action`, `Root::mark_anchor`.

- [x] W10-T1 Add Shift range and Ctrl toggles | files: crates/bower-ui/src/{pane.rs,root/mod.rs,root/list.rs,root/keys.rs,root/tests/lists.rs} | test: `cargo test -p bower-ui lists` | commit: `feat(ui): add shift range and ctrl toggles`
  - Why: R-198, R-199, D-193
  - Context: Read `crates/bower-ui/src/pane.rs` row click action and `root/list.rs` pane row clicks.
  - Steps:
    1. Add a `Shift` range action to `PaneRowClick` and `row_click_action`.
    2. Add `mark_anchor: Option<Location>` to `Root`. Set it on a plain click or first mark.
    3. On Shift click, mark every row from the anchor to the clicked row, inclusive. Move the cursor and focus. Keep the anchor unchanged.
    4. On Ctrl click, toggle the clicked row and keep other marks. Move the anchor to the first remaining mark when the anchor row unmarks.
    5. Clear the anchor when Esc clears marks. Add tests for plain click plus Shift click, first Ctrl click plus Shift click, repeated Shift click, Ctrl unmark and mark, and directories in range.
  - Done when: The list tests pass and Ctrl and Shift clicks each run one action.

## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| W10-T1 | Plain click or first mark sets the range anchor, and Shift clicks keep it | Repeated Shift clicks extend from the first selected row |
| W10-T1 | Removing the anchor row moves the anchor to the first remaining mark | The next Shift click starts from a selected row |
