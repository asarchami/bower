# main-panel: wave 8

Depends on: W7
Delivers: Fixes from `feature-verify` — syncs `tab.focus` on `Ctrl+h`/`Ctrl+l` wrap, fixes `Icons` tile click/cursor/scroll sync, adds `Columns` horizontal auto-scroll and `Enter`-to-open-file, fixes `,,` anchor when tab bar is auto-hidden, and anchors the `View settings` popover near its breadcrumb button.
Shared interfaces: `docs/main-panel/design.md` (`Approach`, `Mouse support`)

- [x] W8-T1 Sync `tab.focus` when `step_region` wraps onto a pane | files: crates/bower-core/src/commands/nav_cmds.rs, crates/bower-core/src/commands/tests/nav.rs | test: cargo test -p bower-core nav | commit: fix(core): sync tab.focus when Ctrl+h/Ctrl+l wraps onto a pane
  - Why: R-11
  - Context: Read `crates/bower-core/src/commands/nav_cmds.rs` (`step_region`, lines 649–684). When wrapping from `Sidebar` (`Ctrl+h`) or `Breadcrumb(Pane(1))` (`Ctrl+l`) onto `FocusId::Pane(id)`, `cx.state.focus` updates but `tab.focus` stays on the previous pane, desyncing `tab.focused()`.
  - Steps:
    1. In `step_region` (`nav_cmds.rs`), whenever the new focus target is `FocusId::Pane(id)`, update `tab.focus = id` on the active tab.
    2. Add a unit test in `crates/bower-core/src/commands/tests/nav.rs` proving that wrapping with `Ctrl+h` from `Sidebar` in a 2-pane split tab sets both `state.focus == FocusId::Pane(right_id)` and `active_tab.focus == right_id`.
  - Done when: `cargo test -p bower-core nav` passes.

- [x] W8-T2 Fix `Icons` tile click/scroll sync, `Columns` horizontal scroll & `Enter` on file, hidden-tabbar `,,` anchor, and `View settings` popover anchor | files: crates/bower-ui/src/pane.rs, crates/bower-ui/src/root/list.rs, crates/bower-ui/src/root/keys.rs, crates/bower-ui/src/root/frecency.rs, crates/bower-ui/src/root/render.rs, crates/bower-ui/src/root/tests/drag.rs, crates/bower-ui/src/root/tests/menu.rs, crates/bower-fs/src/local.rs, crates/bower-fs/src/sort.rs, crates/bower-fs/src/lib.rs | test: cargo test -p bower-ui && cargo test -p bower-ui --test theme && cargo clippy --workspace --all-targets -- -D warnings && cargo fmt --all -- --check | commit: fix(ui): fix Icons click/scroll, Columns Enter/scroll, and menu/popover anchors
  - Why: R-1, R-2, R-4, R-5, C-2
  - Context: Read `crates/bower-ui/src/pane.rs` (`selection_row` L144, `row_click_handler` L883–894, `columns_strip_element` L2122–2136), `crates/bower-ui/src/root/list.rs` (`pane_row_click` L297, `sync_list_selection` L698–731, `rebuild_list` L876–897, `open_column_entry` L1167–1184), `crates/bower-ui/src/root/keys.rs` (`columns_view_key` L571–589, `pane_content_bounds` L914–920), `crates/bower-ui/src/root/frecency.rs` (`activate_breadcrumb_item` L855), `crates/bower-ui/src/root/render.rs` (`attach_pane_box_scroll` L1772, breadcrumb View settings click L451), and `crates/bower-ui/src/root/tests/drag.rs` (`icons_tiles_click_double_click_and_right_click` L1975–2007).
  - Steps:
    1. **`Icons` selection & scroll (`R-2`)**:
       - In `pane.rs` (`row_click_handler`), call `cx.stop_propagation()` on `Icons` tile clicks and ensure `pane_row_click` (`list.rs`) updates `pane.cursor = index` directly (instead of letting the enclosing GPUI `ListItem` grid-row index overwrite `pane.cursor`).
       - Wire `selection_row(view_mode, cursor, cols)` (`pane.rs:144`) in `rebuild_list` (`list.rs`) and `attach_pane_box_scroll` (`render.rs`) for `set_selected_index` and `scroll_to_item`, and guard `sync_list_selection` (`list.rs`) so it never clobbers `pane.cursor` with a grid row index when `view_mode == ViewMode::Icons`.
       - Strengthen `icons_tiles_click_double_click_and_right_click` (`drag.rs`) to click a non-zero tile on row >= 1 (e.g. index 5 when `cols == 3`) and assert `pane.cursor == 5`.
    2. **`Columns` horizontal auto-scroll & `Enter` on file (`R-4`)**:
       - Attach a `ScrollHandle` to `columns_strip_element` (`pane.rs`) and scroll the active column into view whenever `columns_trail` changes.
       - In `columns_view_key` (`keys.rs`) / `open_column_entry` (`list.rs`), when `Enter` (or `l`/`Right`) activates a non-directory entry in the active column, dispatch `pane:enter` so files open normally.
       - Add tests proving `Enter` on a file in `Columns` view opens it via `pane:enter` and deep columns scroll the active column into view.
    3. **Hidden tab bar `,,` anchor (`R-5`)**:
       - In `pane_content_bounds` (`keys.rs:914–920`), add `tabbar_height` to `body_top` only when `self.tab_bar_visible()` is `true`. Add a test verifying `keyboard_menu_anchor` shifts up by `tabbar_height` when `auto_hide_single_tab = true` hides the tab bar.
    4. **`View settings` popover anchor (`R-1`)**:
       - Compute the popover anchor near the breadcrumb's right-side `View settings` button (using pane right edge & breadcrumb bottom, clamped inside window bounds) instead of hardcoded `(0.0, 0.0)` in `frecency.rs:855` / `render.rs:451`. Add a test asserting the anchor is non-zero and near the pane's top-right header.
  - Done when: `cargo test -p bower-ui && cargo test -p bower-ui --test theme && cargo clippy --workspace --all-targets -- -D warnings && cargo fmt --all -- --check` all pass.
  - Watch: Do not introduce any literal `px(...)`, colour, or spacing values outside `surface.rs` (`tests/theme.rs`).

## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| W8-T1 | Tested the wrap from `Sidebar` in both directions with the tab focus set to the other pane | Proves `state.focus` and `tab.focus` stay in sync on wrapped `Ctrl+h` and `Ctrl+l` |
| W8-T2 | Added `activate_column_entry` for keyboard `Enter`/`l`/`Right` while `open_column_entry` keeps pointer single-click selection | Files open on keyboard activation without changing single-click selection in the active column |
| W8-T2 | Wrapped `Icons` tiles and Miller cells in explicit flex-row containers and added zero-min-width constants | The GPUI `ListItem` inner wrapper stacks children vertically and long Columns content expanded the pane |
| W8-T2 | Fixed the minor nits too: sort keys for Permissions/Owner/Group/Type and resolved local owner/group names in Details | Header clicks sort all columns and owner/group cells show account names when available |
| W8-T2 | Recorded zero new codescan findings after cleanup | `pane_list` stays within the length threshold and the new helpers stay within parameter limits |
