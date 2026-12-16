# mouse: wave 11

Depends on: W10
Delivers: Plain click clears all marks when the clicked pane row is unmarked.
Shared interfaces: `Root::set_mark_anchor`.

- [x] W11-T1 Clear marks on a plain unmarked row click | files: crates/bower-ui/src/root/list.rs, crates/bower-ui/src/root/tests/lists.rs | test: `cargo test -p bower-ui lists` | commit: `feat(ui): clear marks on a plain row click`
  - Why: R-200, D-194
  - Context: Read `set_mark_anchor` in `crates/bower-ui/src/root/list.rs` and list tests.
  - Steps:
    1. On a plain click for an unmarked row, clear every mark and set the anchor to the clicked row.
    2. Return a change so the view rebuilds and draws no old mark.
    3. Keep marks when a plain click lands on a marked row.
    4. Add tests for clearing a multi-mark set on an unmarked row and keeping marks on a marked row.
  - Done when: The list tests pass and the visible marks clear after one plain click.

## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| W11-T1 | A plain click on a marked row keeps the mark set | R-200 names an unmarked row, and Ctrl click still toggles marked rows |
