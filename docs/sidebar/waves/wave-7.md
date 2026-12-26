# sidebar: wave 7

Depends on: W6
Delivers: Interactive left-drag sidebar reordering, `Places` heading drop-to-favorite, middle-click new tab, heading collapse click, hover eject button click, floating full-name hover tooltip overlay, pointer tests, and full workspace verification gate.
Shared interfaces: `docs/sidebar/design.md` (`Approach` step 4, `Mouse support`, `Testing`)

- [ ] W7-T1 Wire sidebar drag-to-reorder, pointer handlers, hover tooltip overlay, and run full verification gate | files: crates/bower-ui/src/root/drag.rs, crates/bower-ui/src/root/render.rs | test: cargo test --workspace && cargo test -p bower-ui --test theme && cargo clippy --workspace --all-targets | commit: feat(ui): add sidebar drag-reorder, pointer handlers, and hover tooltip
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
