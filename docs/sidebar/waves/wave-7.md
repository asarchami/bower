# sidebar: wave 7

Depends on: W6
Delivers: Interactive left-drag sidebar reordering, `Places` heading drop-to-favorite, middle-click new tab, heading collapse click, hover eject button click, floating full-name hover tooltip overlay, pointer tests, and full workspace verification gate.
Shared interfaces: `docs/sidebar/design.md` (`Approach` step 4, `Mouse support`, `Testing`)

- [x] W7-T1 Wire sidebar drag-to-reorder, pointer handlers, hover tooltip overlay, and run full verification gate | files: crates/bower-ui/src/root/drag.rs, crates/bower-ui/src/root/render.rs | test: cargo test --workspace && cargo test -p bower-ui --test theme && cargo clippy --workspace --all-targets | commit: feat(ui): add sidebar drag-reorder, pointer handlers, and hover tooltip
  - Why: R-1, R-7, R-9, R-11, R-13, R-15, N-2, AG-2, C-2
  - Context: Read `crates/bower-ui/src/root/drag.rs` (`DragTarget`, `drag_sidebar_row`, `drag_sidebar_heading`, `drag_release`, `drop_favorites`, `START_PX`), `crates/bower-ui/src/root/render.rs` (`sidebar_element` lines 670–765), `crates/bower-ui/src/sidebar.rs` (W4-T1 hooks), and `docs/sidebar/design.md` (`Mouse support`).
  - Steps:
    1. In `drag.rs`:
       - Add `SidebarReorderDrag { section: SidebarSection, from_index: usize, start_at: (f32, f32), active: bool, target_index: Option<usize> }` on `Root`.
       - Start armed reorder drag on left mouse down on a sidebar row; activate once pointer moves > `START_PX` (`4.0`); update `target_index` (and `self.sidebar.reorder_target`) only when hovering a row in the same `SidebarSection`; on mouse up, if `active` and `target_index` differs from `from_index`, call `self.reorder_sidebar(from_index, to_index)`; on `Esc` or mouse up outside section, cancel cleanly.
       - Update `DragTarget::SidebarFavorites` (or rename to `SidebarPlacesHeading`) so dropping a folder from a pane onto the `Places` heading adds it to `Places` via `drop_favorites` (`A-4`).
    2. In `render.rs` (`sidebar_element` and root render):
       - Attach `on_mouse_down(MouseButton::Left)` for armed reorder drag (skipping `on_click` navigation when a reorder drag completed), `on_mouse_down(MouseButton::Middle)` calling `root.middle_click_sidebar(index)`, and `on_mouse_move`/`on_mouse_up` for reorder drag completion.
       - Attach `on_click` on section headings calling `root.toggle_sidebar_section(section)`.
       - Attach `on_click` on the `Devices` hover eject button calling `cx.stop_propagation()` and `root.eject_sidebar_device(index, event.modifiers.shift)`.
       - Update row `on_hover` / `on_mouse_move` to populate `root.sidebar.hover_tooltip` when a row name is truncated and clear it on leave or during drag; render `self.sidebar.tooltip_element(window_size)` as a floating overlay in root render.
    3. Add pointer unit tests for reorder drag (< 4px stays click, > 4px within section reorders and persists, cross-section drag is no-op), `Places` heading drop-to-favorite, middle-click new tab, heading click collapse, and eject button click.
    4. Run full verification gate: `cargo test --workspace && cargo test -p bower-ui --test theme && cargo clippy --workspace --all-targets`.
  - Done when: All workspace tests, theme literal scan, and clippy pass with zero warnings or errors.
  - Watch: Do not introduce any literal `px(...)`, colour, or spacing values in `render.rs` or `drag.rs` (`tests/theme.rs`). Keep `SidebarReorderDrag` separate from file `DragUi` so pane-to-sidebar copy/move drops still work.

## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| W7-T1 | Added `Root.sidebar_reorder` in `root/mod.rs` and Esc cancellation in `root/keys.rs` with supervisor approval. | The reorder state belongs to `Root`, and Esc must cancel the active reorder. |
| W7-T1 | Changed `sidebar::apply_order` to accept `&mut [Place]`. | Clippy rejected `&mut Vec<Place>` as an unnecessary pointer argument. |
| W7-T1 | Left the 5 live-window manual checks open. | They need a live window; no unit test closes them. |
| W7-T1 | Recorded `complexity.cyclomatic` on `answer_for` in `crates/bower-ui/src/root/drag.rs:235`. | Existing test or implementation style extended by this task. |
| W7-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/drag.rs:484`. | Existing test or implementation style extended by this task. |
| W7-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/drag.rs:502`. | Existing test or implementation style extended by this task. |
| W7-T1 | Recorded `complexity.cyclomatic` on `sidebar_truncated_name` in `crates/bower-ui/src/root/drag.rs:514`. | Existing test or implementation style extended by this task. |
| W7-T1 | Recorded `complexity.cyclomatic` on `on_key_press_inner` in `crates/bower-ui/src/root/keys.rs:95`. | Existing test or implementation style extended by this task. |
| W7-T1 | Recorded `smells.function-length` on `new` in `crates/bower-ui/src/root/mod.rs:410`. | Existing test or implementation style extended by this task. |
| W7-T1 | Recorded `complexity.cyclomatic` on `sidebar_element` in `crates/bower-ui/src/root/render.rs:667`. | Existing test or implementation style extended by this task. |
| W7-T1 | Recorded `smells.function-length` on `sidebar_element` in `crates/bower-ui/src/root/render.rs:667`. | Existing test or implementation style extended by this task. |
| W7-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/render.rs:712`. | Existing test or implementation style extended by this task. |
| W7-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/render.rs:801`. | Existing test or implementation style extended by this task. |
| W7-T1 | Recorded `complexity.cyclomatic` on `render` in `crates/bower-ui/src/root/render.rs:1298`. | Existing test or implementation style extended by this task. |
| W7-T1 | Recorded `smells.function-length` on `render` in `crates/bower-ui/src/root/render.rs:1298`. | Existing test or implementation style extended by this task. |
| W7-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/tests/drag.rs:1166`. | Existing test or implementation style extended by this task. |
| W7-T1 | Recorded `rust.panic` on `device_pointer_handles` in `crates/bower-ui/src/root/tests/drag.rs:1189`. | Existing test or implementation style extended by this task. |
| W7-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/tests/drag.rs:1195`. | Existing test or implementation style extended by this task. |
| W7-T1 | Recorded `rust.panic` on `sidebar_places_state` in `crates/bower-ui/src/root/tests/drag.rs:1207`. | Existing test or implementation style extended by this task. |
| W7-T1 | Recorded `rust.panic` on `sidebar_devices_state` in `crates/bower-ui/src/root/tests/drag.rs:1233`. | Existing test or implementation style extended by this task. |
| W7-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/tests/drag.rs:1248`. | Existing test or implementation style extended by this task. |
| W7-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/tests/drag.rs:1264`. | Existing test or implementation style extended by this task. |
| W7-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/tests/drag.rs:1286`. | Existing test or implementation style extended by this task. |
| W7-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/tests/drag.rs:1310`. | Existing test or implementation style extended by this task. |
| W7-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/tests/drag.rs:1345`. | Existing test or implementation style extended by this task. |
| W7-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/tests/drag.rs:1365`. | Existing test or implementation style extended by this task. |
| W7-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/tests/drag.rs:1386`. | Existing test or implementation style extended by this task. |
| W7-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/tests/drag.rs:1408`. | Existing test or implementation style extended by this task. |
| W7-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/tests/drag.rs:1454`. | Existing test or implementation style extended by this task. |
| W7-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/tests/drag.rs:1524`. | Existing test or implementation style extended by this task. |

| Review fix | Reject `PlaceKind::FavoriteFilesMore` in core `move_in_section` and UI reorder drag start/target. | The `… N more` row is a view row, not a movable favorite file. Core and pointer tests cover it. |
| Review fix | Merge prior `SidebarPersist.devices` keys in `persist_snapshot` into their old slots. | Unplugged device order survives reordering `Places` or collapsing a section. A core test covers the merge. |
| Review fix | Replaced the `expect` fallback in `follow_visible_cursor` and split `move_in_section`, `sidebar_element`, and `element_with_eject` into helpers. | Keeps the new production code below the codescan complexity, length, and panic findings. |
| Review fix | Count border focus width in `sidebar_truncated_name` and count section headings in `keyboard_menu_anchor`. | Tooltip width and row-relative menu anchors now match the drawn sidebar layout. |
