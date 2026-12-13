# overlays: wave 15

Depends on: W14
Delivers: a split tab draws two panes, `pane:swap` swaps them, and `Ctrl+w p`
opens a pane layer under the main which-key menu.
Shared interfaces: [design.md](../design.md) D-72 and D-73, `Tab::swap_panes`,
and `KEYMAP_TEXT`.

- [x] W15-T1 Draw the second pane of a split tab | files: crates/bower-ui/src/root.rs | test: `cargo test -p bower-ui` | commit: `fix(ui): draw the second pane of a split tab`
  - Why: R-11, D-9
  - Context: `rebuild_list` and `main_column` at `crates/bower-ui/src/root.rs`. `Tab::root` holds at most one split.
  - Steps:
    1. Add `second: Option<(PaneId, Entity<ListState<PaneDelegate>>)>` to `Root`.
    2. Build the second list in `rebuild_list`, and draw both in `main_column` at the axis and ratio.
    3. Give each pane a flex column at the split share.
    4. Add `the_split_chord_gives_a_second_pane` and `a_split_plan_reads_the_axis_and_the_ratio`.
  - Done when: the split chord gives two panes and the plan holds the axis.
  - Watch: a list with no flex parent draws an empty column.

- [x] W15-T2 Add the pane swap command | files: crates/bower-core/src/layout.rs, crates/bower-core/src/commands.rs, crates/bower-core/src/lib.rs, crates/bower-core/src/catalog.rs, docs/initial/design.md | test: `cargo test -p bower-core` | commit: `feat(core): add the pane swap command`
  - Why: R-93, D-73, C-14
  - Context: `Tab` and `Node` at `crates/bower-core/src/layout.rs`. `nav_commands()` at `crates/bower-core/src/lib.rs:62`.
  - Steps:
    1. Add `Tab::swap_panes`.
    2. Add `PaneSwap` with the chord `Ctrl+w z`, and register it.
    3. Add the catalog row and the section 9.1 row.
    4. Add the two swap tests.
  - Done when: a split swaps its leaves, and a one-pane swap reads `the tab holds one pane`.
  - Watch: `Ctrl+w x` belongs to `tab:swap` (A-6).

- [x] W15-T3 Add the `p` pane layer | files: crates/bower-config/src/defaults.rs, crates/bower-config/src/keymap.rs | test: `cargo test -p bower-config` | commit: `feat(config): add the p pane layer`
  - Why: R-92, D-72, C-12
  - Context: `KEYMAP_TEXT` at `crates/bower-config/src/defaults.rs:60`.
  - Steps:
    1. Set `default_keys` on `pane:close`, `view:split-h`, `view:split-v`, and `pane:swap` to `Ctrl+w p q`, `Ctrl+w p s`, `Ctrl+w p v`, and `Ctrl+w p x`.
    2. Add the `Pane` group title for the `p` row in `crates/bower-ui/src/hints.rs`.
    3. Add `the_shipped_keymap_binds_the_four_pane_keys` and `a_prefix_child_names_its_group`.
  - Done when: the keymap builds with no duplicate chord, and the `p` node holds four ids.
  - Watch: `p` needs four children, or the hint panel never opens.

## Evidence

| Task | Proof | State |
| --- | --- | --- |
| W15-T1 | `the_split_chord_gives_a_second_pane`, `a_split_plan_reads_the_axis_and_the_ratio`. M-2 closed on a live run: `p v` draws two panes, and each holds the same rows. | closed |
| W15-T2 | `a_pane_swap_reverses_the_two_leaves`, `a_pane_swap_on_one_pane_is_rejected`, `a_swap_reverses_the_draw_order`. M-3 closed on a live run. | closed |
| W15-T3 | `the_shipped_keymap_binds_the_four_pane_keys`, `a_prefix_child_names_its_group`. A live run draws `p Pane` and then the four rows. | closed |
