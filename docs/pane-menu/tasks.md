# pane-menu: tasks

**Progress:** 2/2

T1 adds the swap command, and T2 adds the layer to the shipped keymap.

- [x] T1 Add `pane:swap` and its catalog row | files: crates/bower-core/src/layout.rs, crates/bower-core/src/commands.rs, crates/bower-core/src/lib.rs, crates/bower-core/src/catalog.rs, docs/initial/design.md | test: `cargo test -p bower-core` | commit: `feat(core): add the pane swap command`
  - Why: R-93, D-73, C-15
  - Context: `Tab` and `Node` at `crates/bower-core/src/layout.rs`. `SplitH` at `crates/bower-core/src/commands.rs:2411`. `nav_commands()` at `crates/bower-core/src/lib.rs:62`. The table test reads `docs/initial/design.md` section 9.1.
  - Steps:
    1. Add `Tab::swap_panes`, which swaps the two child boxes of the split and answers false for one pane.
    2. Add `PaneSwap`, with the id `pane:swap`, the title `Swap panes`, the group `View`, and the chord `Ctrl+w z`.
    3. Add it to `nav_commands()`, and raise the count in `the_navigation_list_answers_the_ids_and_chords_of_the_table` to 23.
    4. Add the catalog row and the section 9.1 row.
  - Done when: `a_pane_swap_reverses_the_two_leaves` passes, and a one-pane swap reads `the tab holds one pane`.
  - Watch: `Ctrl+w x` already belongs to `tab:swap`. The keymap rejects a duplicate chord (A-6).

- [x] T2 Add the `p` pane layer | files: crates/bower-config/src/defaults.rs, crates/bower-config/src/keymap.rs | test: `cargo test -p bower-config` | commit: `feat(config): add the p pane layer`
  - Why: R-92, D-72, C-14
  - Context: `KEYMAP_TEXT` at `crates/bower-config/src/defaults.rs:60`. The `[mgr]` rows end at `C-w t`. The test module at `crates/bower-config/src/keymap.rs`.
  - Steps:
    1. Add `"C-w z" = "pane:swap"` and the four `p` rows: `p q`, `p s`, `p v`, `p x`.
    2. Add `the_default_text_holds_the_pane_layer`, which reads the `mgr` section and the four chords.
  - Done when: the keymap builds with no duplicate chord, and the four rows resolve.
  - Watch: `p` must hold four children, or the hint panel never opens for it.

## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| T1 | Changed the default chord to `Ctrl+w z` and added one row to `docs/initial/design.md`. | `Ctrl+w x` holds `tab:swap`, and the table test rejects a command with no row (C-15). The row edit is the shared catalog, not a feature narrative. |
| T1 | Added the swap to `nav_commands`, so the palette lists it under View. | The palette hides Navigate and Select, and View rows draw (R-91). The palette count rose from 42 to 43. |
