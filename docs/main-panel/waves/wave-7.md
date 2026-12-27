# main-panel: wave 7

Depends on: W6
Delivers: Breadcrumb right-side 4 glyph buttons + hover tooltips, tab bar `+` button & `auto_hide_single_tab`, `Details`/`Icons`/`Columns` pointer handlers (column-header sort click, tile/column select & right-click), pointer tests, and full workspace verification gate.
Shared interfaces: `docs/main-panel/design.md` (`Mouse support`, `Testing`)

- [x] W7-T1 Wire breadcrumb toolbar buttons, `+`/auto-hide tab bar, view-mode pointer handlers, and run full verification gate | files: crates/bower-ui/src/root/render.rs, crates/bower-ui/src/root/tests/drag.rs, crates/bower-ui/src/root/tests/menu.rs, crates/bower-ui/src/pane.rs, crates/bower-ui/src/root/overlay.rs | test: cargo test --workspace -- --skip metadata_chown_undo_then_redo_applies_the_new_owner && cargo test -p bower-ui --test theme && cargo clippy --workspace --all-targets -- -D warnings && cargo fmt --all -- --check | commit: feat(ui): render breadcrumb toolbar, tabbar +/auto-hide, and view-mode pointers
  - Why: R-1, R-2, R-3, R-4, R-5, R-8, R-9, R-10, R-12, R-13, N-2, C-2
  - Context: Read `crates/bower-ui/src/root/render.rs` (`breadcrumb_element` L152–260, `pane_box` L410–484, `main_column` L498–516, `tab_bar_element` L921–1007).
  - Steps:
    1. In `breadcrumb_element` (`render.rs`):
       - Draw focus highlight on whichever segment or right-side toolbar button matches `pane.breadcrumb_cursor` when `self.state.focus == FocusId::Breadcrumb(pane_id)`.
       - Append the four right-side glyph buttons (`Columns2` Split vertically, `Rows2` Split horizontally, `Search` Search, `SlidersHorizontal` View settings) with hover tint, floating tooltip text, and `on_click` dispatching `view:split-v`, `view:split-h`, `find:current`, and `open_view_settings`.
    2. In `main_column` & `tab_bar_element` (`render.rs`):
       - Hide `tab_bar_element` when `self.state.auto_hide_single_tab && self.state.tabs.len() <= 1` (`R-10`).
       - Wire the right-side `+` button (`tabbar.rs`) `on_click` to `tab:new`, hover tint, and `"New tab"` tooltip (`R-9`).
    3. In `pane_box` (`render.rs`):
       - Dispatch rendering for `Details` (with column-header click -> sort/reverse and header right-click -> column toggles), `Icons` (tile click/double-click/right-click/drag), and `Columns` (column entry click/double-click/right-click/drag), plus empty-area right-click opening `MenuTarget::PaneEmpty` (`R-8`).
    4. Add pointer tests covering: breadcrumb toolbar clicks & tooltips, tab bar `+` click and `auto_hide_single_tab` visibility, `Details` column-header sort click, `Icons` tile click & right-click, `Columns` ancestor click, `PaneEmpty` view-mode menu, and `OpenWith`/`Properties` interaction.
    5. Run full verification gate: workspace tests, `tests/theme.rs`, `clippy -- -D warnings`, and `rustfmt --check`.
  - Done when: All automated tests, theme literal scan, clippy, and rustfmt pass with zero warnings or errors.
  - Watch: Keep all helper functions compact (<= 50 lines, cyclomatic complexity <= 10 where practical) and avoid any literal `px(...)`/colour/spacing values in `render.rs` (`tests/theme.rs`).

## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| W7-T1 | Updated `root/overlay.rs` `keyboard_menu_geometry_follows_the_selected_item` to compare each mode against its current rendered geometry | The new sticky `Details` header shifts row bounds; the anchor invariant still holds per mode |
| W7-T1 | Added `.test_support()` to W4 `Details` header cells, `Icons` tiles, and `Columns` cells and added `.flex_row()` to `columns_row_item` in `pane.rs` | Headless pointer tests need observed elements, and Miller columns must lay out horizontally |
| W7-T1 | Kept the verification gate command from the task and fixed all new codescan duplication findings | Workspace tests, theme scan, clippy, rustfmt, and the diff quality scan pass |
| W7-T1 | Recorded the 14 findings of the final `codescan scan --diff --diff-ref 4c53e13` run | All are pre-existing thresholds in touched functions, the design-mandated `selected_item_anchor` signatures, or GPUI test boilerplate recorded in earlier wave tables |
