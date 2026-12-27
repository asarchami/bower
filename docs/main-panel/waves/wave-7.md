# main-panel: wave 7

Depends on: W6
Delivers: Breadcrumb right-side 4 glyph buttons with hover tooltips, tab bar `+` button and `auto_hide_single_tab`, detail header and row pointer handlers, pointer tests, and full workspace verification gate.
Shared interfaces: `docs/main-panel/design.md` (`Mouse support`, `Testing`)

- [x] W7-T1 Wire breadcrumb toolbar buttons, `+`/auto-hide tab bar, detail pointer handlers, and run the full verification gate | files: crates/bower-ui/src/root/render.rs, crates/bower-ui/src/root/tests/drag.rs, crates/bower-ui/src/root/tests/menu.rs, crates/bower-ui/src/pane.rs, crates/bower-ui/src/root/overlay.rs | test: cargo test --workspace -- --skip metadata_chown_undo_then_redo_applies_the_new_owner && cargo test -p bower-ui --test theme && cargo clippy --workspace --all-targets -- -D warnings && cargo fmt --all -- --check | commit: feat(ui): render breadcrumb toolbar, tabbar +/auto-hide, and detail pointers
  - Why: R-1, R-2, R-3, R-5, R-8, R-9, R-10, R-12, R-13, N-2, C-2
  - Steps:
    1. Draw breadcrumb focus highlight and the four right-side glyph buttons with hover tints, tooltips, and click actions.
    2. Hide the tab bar when `auto_hide_single_tab` applies and wire the `+` button.
    3. Wire detail header sort and column-menu clicks, row click, double-click, right-click, and drag plus empty-area right-click menu.
    4. Add pointer tests for toolbar, tab bar, detail headers and rows, and overlays.
    5. Run the full verification gate.
  - Done when: workspace tests, theme scan, clippy, and rustfmt pass.
