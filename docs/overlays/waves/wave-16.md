# overlays: wave 16

Depends on: W15
Delivers: `Ctrl+w t` opens the tabs group, and `Q` closes every other tab.
Shared interfaces: [design.md](../design.md) D-76 to D-78, `Tab::close_others`,
and `menu::tab_ready`.

- [x] W16-T1 Close the other tabs | files: crates/bower-core/src/tabs.rs, crates/bower-core/src/commands.rs, crates/bower-core/src/catalog.rs, docs/initial/design.md | test: `cargo test -p bower-core` | commit: `feat(core): add the tabs group and close-other-tabs`
  - Why: R-94, D-76
  - Context: `tabs::close` at `crates/bower-core/src/tabs.rs`. `TabClose` at `crates/bower-core/src/commands.rs`. The catalog rows at `catalog.rs:485`.
  - Steps:
    1. Add `Tab::close_others`, which keeps the active tab and answers the count of closed tabs.
    2. Add `TabCloseOthers` with the id `tab:close-others`, the title `Close other tabs`, and the chord `Ctrl+w t Q`.
    3. Set the chords `Ctrl+w t n` on `tab:new` and `Ctrl+w t q` on `tab:close`.
    4. Add the catalog row and the section 9.1 row.
    5. Add `a_close_others_keeps_the_active_tab`.
  - Done when: three tabs become one, and the kept tab is the active one.
  - Watch: the menu filter drops the row when the window holds one tab (`menu.rs`).

- [x] W16-T2 Draw the Tabs group | files: crates/bower-config/src/defaults.rs, crates/bower-ui/src/hints.rs, crates/bower-core/src/commands.rs | test: `cargo test -p bower-core` | commit: `feat(core): add the tabs group and close-other-tabs`
  - Why: R-94, D-77
  - Context: `GROUP_TITLES` at `crates/bower-ui/src/hints.rs`. `KEYMAP_TEXT` holds `C-w t` for `app:terminal`.
  - Steps:
    1. Add `("t", "Tabs")` to `GROUP_TITLES`, and read it in `a_prefix_child_names_its_group`.
    2. Move `app:terminal` to `<leader>t` in `KEYMAP_TEXT`.
    3. Add `the_shipped_keymap_binds_the_tab_group`.
  - Done when: `Ctrl+w` lists `t Tabs`, and `Ctrl+w t` holds three ids.
  - Watch: one chord cannot both run a command and wait for a child (D-77).

- [x] W16-T3 Guard the last tab | files: crates/bower-core/src/tabs.rs, crates/bower-core/src/commands.rs | test: `cargo test -p bower-core` | commit: `fix(core): guard the last tab and read a new tab`
  - Why: R-95, D-78
  - Context: `tabs::close` at `crates/bower-core/src/tabs.rs`. `TabClose` at `crates/bower-core/src/commands.rs`.
  - Steps:
    1. `close` answers false when the list holds one tab, and it no longer opens a home tab.
    2. `TabClose` answers `the last tab stays open`.
    3. Add `a_close_of_the_last_tab_is_rejected` and `a_close_on_the_last_tab_is_rejected`.
  - Done when: a close with one tab changes nothing.
  - Watch: `home_of` is unused after this change and leaves the file.

- [x] W16-T4 Read a new tab and dim a dead row | files: crates/bower-core/src/commands.rs, crates/bower-ui/src/menu.rs, crates/bower-ui/src/hints.rs, crates/bower-ui/src/root.rs, docs/initial/design.md | test: `cargo test --workspace` | commit: `fix(core): guard the last tab and read a new tab`
  - Why: R-95, D-78
  - Context: `TabNew::run`. `HintRow` at `crates/bower-ui/src/hints.rs`. `can_run` at `crates/bower-ui/src/menu.rs`.
  - Steps:
    1. Move the pane read into `read_pane`, and call it from `split_pane` and `TabNew`.
    2. Add `menu::tab_ready`, and use it in `can_run`.
    3. Add `HintRow.disabled`, filter it through `tab_ready`, and draw a disabled row in `row/meta`.
    4. Add `a_new_tab_reads_the_directory_of_the_active_tab` and `a_tab_row_reads_disabled_with_one_tab`.
  - Done when: the new tab holds the rows, and the two tab rows draw dim with one tab.
  - Watch: the hint panel keeps a row with one child, so the group still opens.

## Evidence

| Task | Proof | State |
| --- | --- | --- |
| W16-T1 | `a_close_others_keeps_the_active_tab`, `the_tab_commands_hold_their_ids_and_groups`, `the_shipped_keymap_binds_the_tab_group` | closed |
| W16-T2 | `a_prefix_child_names_its_group` reads `Tabs`. A live run draws `n`, `q`, and `Q` rows. | closed |
| W16-T3 | `a_close_of_the_last_tab_is_rejected`, `a_close_on_the_last_tab_is_rejected` | closed |
| W16-T4 | `a_new_tab_reads_the_directory_of_the_active_tab`, `a_tab_row_reads_disabled_with_one_tab`. M-6 and M-7 closed on a live run. | closed |

Live runs close M-4, M-6, and M-7. M-5 stays open, because the key injector cannot send Shift.
