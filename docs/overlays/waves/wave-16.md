# overlays: wave 16

Depends on: W15
Delivers: `Ctrl+w t` opens the tabs group, and `Q` closes every other tab.
Shared interfaces: [design.md](../design.md) D-76 and D-77, and
`Tab::close_others`.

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

## Evidence

| Task | Proof | State |
| --- | --- | --- |
| W16-T1 | `a_close_others_keeps_the_active_tab`, `the_tab_commands_hold_their_ids_and_groups`, `the_shipped_keymap_binds_the_tab_group` | closed |
| W16-T2 | `a_prefix_child_names_its_group` reads `Tabs`. A live run draws `n`, `q`, and `Q` rows. | closed |

M-4 is done: the live run shows the rows. M-5 stays open, because the key injector cannot
send Shift.
