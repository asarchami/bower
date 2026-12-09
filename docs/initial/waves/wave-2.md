# Wave 2 — pane, layout, focus

The window, one pane, and the three regions. Edges: W1.

- [x] W2-T1 Add sort and glob filter to `bower-fs` on `Arc<[Entry]>` (design 5, 22) | test: `cargo test -p bower-fs` sorts by name, size, mtime, and ext, and filters a glob | commit: `feat(fs): add the sort keys and the glob filter`
- [x] W2-T2 Add the layout tree: `Node`, split, close, and the ratio clamp to two panes (design 3.4) | test: a second split returns `Rejected` and a close gives the space back | commit: `feat(core): add the layout tree`
- [x] W2-T3 Add `FocusId` and the region walk: sidebar, pane one, pane two, preview (design 3.4, D-32) | test: the walk visits four regions and wraps to the sidebar | commit: `feat(core): add the focus ring`
- [x] W2-T4 Add `DirHistory` with a 64 entry cap and the two stacks (design 5, R-10) | test: back then forward restores the first location and a cap drop works | commit: `feat(core): add the directory history`
- [x] W2-T5 Add the window shell: three regions, the theme tokens, and one frame budget (design 1, 5) | test: `gpui-testing-library` mounts the shell and reads three region labels | commit: `feat(ui): add the window shell`
- [x] W2-T6 Add the pane view: `List` with a stable `ListDelegate`, the icon, the name, and the four `linemode` columns (N-2, R-35) | test: a 100 000 row delegate builds 40 rows for one frame | commit: `feat(ui): add the virtual pane list`
- [x] W2-T7 Add `bower-ui/src/gpui_prelude.rs` and move every gpui call behind it (DR-1) | test: `rg 'use gpui' bower-ui/src` finds the prelude file only | commit: `refactor(ui): funnel the gpui calls`
- [x] W2-T8 Add hot reload: `notify` with a 200 ms debounce, validate, then swap the `ArcSwap` value (design 10) | test: a bad `theme.toml` keeps the old value and reports the line | commit: `feat(config): add hot reload`

## Notes

- W2-T6. `ListDelegate` needs `items_count`, `render_item`, and
  `set_selected_index`. `type Item` is `ListItem`, which implements the
  `Selectable` trait of `gpui-base`. The view is `pane.rs`.
- The T6 test covers the row window math and the row text. The kit performs the
  virtualization itself, so the test does not count built elements in a live
  frame. A manual frame count stays in W9.
- The row holds `visible_rows(scroll, height, ROW_HEIGHT, len)`. A 880 px
  viewport gives 41 rows for a 100 000 row directory (N-2).
- T2 and T3 share `state.rs`, and T5 and T7 share `lib.rs`. Each pair went in
  one commit for that reason.
- The two index files lost their task lines at the T4 and T8 flips. Commit
  `0053aee` restores them, and `tasks.md` section 9 holds the rule.

## Wave close

- Gate: `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D
  warnings`, and `cargo test --workspace` all pass. Result: pass, 87 tests.
- D-35 check: `gpui-kit` 0.12.0 still fails on stable. The pin stays.
- The pane view is not yet mounted in the shell. W3-T5 places it.

