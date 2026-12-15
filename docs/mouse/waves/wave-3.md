# mouse: wave 3

Depends on: W2
Delivers: Pane click, double-click, Ctrl-click, right-click targets, and wheel cursor movement.
Shared interfaces: `design.md` Approach steps 2, 3, 11, and step 1's pane menu targets.

- [ ] W3-T1 Add pane pointer actions | files: crates/bower-ui/src/pane.rs, crates/bower-ui/src/root/mod.rs, crates/bower-ui/src/root/list.rs, crates/bower-ui/src/root/render.rs, crates/bower-ui/src/root/tests | test: `cargo test -p bower-ui pane` and `cargo test -p bower-ui lists` | commit: `feat(ui): add pane pointer actions`
  - Why: R-175, R-176, R-177, R-185, AG-30, D-169
  - Context: Read `design.md` Approach steps 2, 3, and 11. Read `pane.rs::PaneDelegate::render_item`, `root/list.rs::sync_list_selection`, and `root/render.rs::pane_box`.
  - Steps:
    1. Add a `PanePointerSink` callback or `WeakEntity<Root>` to `PaneDelegate` and pass it from `Root::pane_list`. Attach row `on_click` and `on_mouse_down(MouseButton::Right)` handlers. Do not call `pane:enter` for click count 1, and call it once for click count 2.
    2. Keep kit selectable single-click selection and `sync_list_selection` for cursor sync. Add a guard so the row hook does not duplicate the single selection. Clear the kit right-clicked index after opening a menu.
    3. Handle a `Ctrl` left click by setting cursor, focus, and toggling the mark of that row through the mark set. A `Ctrl` press that moves past `START_PX` leaves the click path for W4 (R-185).
    4. Right click on an unmarked row sets cursor and focus and opens `MenuTarget::PaneFile`, `PaneFolder`, `PaneArchive`, or `PaneExecutable` by entry kind. A marked row keeps marks and still opens the row menu. Right click on empty pane background opens `MenuTarget::PaneEmpty` without moving the cursor.
    5. Wrap each pane box with an `on_scroll_wheel` handler. Convert line delta to one row per line and pixel delta by theme row height, clamp the cursor, and scroll the list to the new cursor row. Stop propagation after handling.
    6. Add tests for single select, double click enter, Ctrl toggle, right-click targets for file, folder, archive, executable, marked row, empty pane, and wheel up/down clamping. Include a test that one click runs one action.
  - Done when: Pane pointer tests pass, the cursor stays in view on wheel, and a single click never enters.
