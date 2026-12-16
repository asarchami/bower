# mouse: wave 2

Depends on: W1
Delivers: Sidebar and tab clicks, right-click menu anchors, root menu state, and tab hover.
Shared interfaces: `design.md` Data and interfaces; `menu::MenuTarget`, `menu::target_of_place`.

- [x] W2-T1 Wire sidebar and tab pointer actions and root menu state | files: crates/bower-ui/src/root/mod.rs, crates/bower-ui/src/root/list.rs, crates/bower-ui/src/root/render.rs, crates/bower-ui/src/root/keys.rs, crates/bower-ui/src/tabbar.rs, crates/bower-ui/src/sidebar.rs, crates/bower-ui/src/menu.rs, crates/bower-ui/src/root/tests | test: `cargo test -p bower-ui lists` and `cargo test -p bower-ui tabbar` and `cargo test -p bower-ui root` | commit: `feat(ui): add sidebar and tab pointer actions`
  - Why: R-173, R-174, R-178, R-183, N-34, D-168, D-175
  - Context: Read `design.md` Approach steps 1, 4, 8, and 9. Read `root/list.rs::click_sidebar`, `root/render.rs::sidebar_element`, and `tabbar.rs::TabBar::element`.
  - Steps:
    1. Add `menu_target: MenuTarget`, `menu_anchor: Option<(f32, f32)>`, `menu_hover: Option<usize>`, and `menu_first: usize` to `Root` with defaults. Add `open_menu(target, (x, y))` that sets `menu_open`, `menu_cursor = 0`, `menu_first = 0`, clears `menu_hover`, and stores the target and anchor.
    2. Change `Root::click_sidebar` to open the place on the first left click after setting focus and cursor (R-173). Keep the row selected.
    3. Add a right-button handler on each sidebar row in `sidebar_element`. It sets focus and cursor, does not open, and calls `open_menu(menu::target_of_place(...), event.position)`. Add `menu::target_of_place(&SidebarState, index) -> MenuTarget` in `menu.rs` if W1 lacks it.
    4. Add `TabBar::element_with` with handlers for chip left click, middle click, chip right click, and empty bar right click. Add hover tint to each chip from the theme. Root calls `tab:select` for left click, `tab:close` for middle click, selects the chip then opens `MenuTarget::TabChip(index)` for right click, and opens `MenuTarget::TabBar` on empty bar right click.
    5. Add tests for sidebar single-click open, right-click no open with menu target and anchor, tab left/middle/right/empty clicks, and tab hover styling if the view exposes it.
  - Done when: Sidebar and tab pointer tests pass and no action runs twice.
