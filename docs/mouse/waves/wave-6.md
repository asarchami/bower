# mouse: wave 6

Depends on: W5
Delivers: Pointer-anchored, windowed context menu with target filtering, live shortcut hints, clickable rows, hover tint, and keyboard fallback.
Shared interfaces: `design.md` Context menus by location, `MenuPanel`, `MenuTarget`, `MenuContext`, `Bindings::shortcut_for`.

- [x] W6-T1 Render and wire the anchored context menu | files: crates/bower-ui/src/root/overlay.rs, crates/bower-ui/src/root/mod.rs, crates/bower-ui/src/root/keys.rs, crates/bower-ui/src/root/render.rs, crates/bower-ui/src/root/list.rs, crates/bower-ui/src/menu.rs, crates/bower-ui/src/root/tests | test: `cargo test -p bower-ui menu` and `cargo test -p bower-ui overlays` | commit: `feat(ui): add anchored context menu`
  - Why: R-181, R-182, R-183, R-192, N-36, N-39, D-172 to D-175, D-182 to D-184
  - Context: Read `design.md` sections "Context menus by location", "Data and interfaces", and "Decisions". Read `menu.rs`, `root/overlay.rs::menu_element`, `root/keys.rs::menu_key`, and `root/mod.rs::menu_context`.
  - Steps:
    1. Build `MenuContext` for the current target from the sidebar row, cursor kind, archive flag, executable flag, Trash and mount flags, marks, second pane, and tab count. Keep `rows_for_target` as the only row source.
    2. Fill each `MenuRow.shortcut` from `Bindings::shortcut_for(CommandId(row.id))` when a live chord exists. Keep separators as `MenuEntry::Separator`.
    3. Add `menu::target_of_place` fallback for sidebar targets and a keyboard fallback target from focus: Sidebar -> sidebar target, Pane -> PaneFile/PaneFolder/PaneEmpty from cursor, Tab -> active tab chip. Keyboard open uses a position near the focused region; pointer open uses the stored anchor.
    4. Draw the menu with `deferred`/`anchored` at the anchor with an 8 px window margin. Render `MenuPanel.window()` with at most ten rows, section separators, titles, and shortcut meta text. Bind row clicks to run the command and close the menu. Mouse hover writes `state.menu_cursor` and follows the window.
    5. Keep Up, Down, j, k, Enter, and Esc. Esc closes the menu and restores focus. Outside click closes it. A row that asks for input closes the menu before the input row opens. A command that opens a panel clears the other overlay flags through one helper.
    6. Add tests for all target row sets, separator placement, shortcut text, anchor clamp top/left/right/bottom, keyboard open fallback, pointer hover row and window follow, row click run and close, outside click, Esc, input command transition, archive hiding, Trash and mount rows, and one overlay at a time.
  - Done when: The menu tests pass and the drawn menu uses the target table with no unavailable row.

## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| W6-T1 | Keyboard open covers Sidebar and Pane targets only; tab chip menus open by right click | `FocusId` has no Tab variant, so the app has no keyboard tab region to map |
