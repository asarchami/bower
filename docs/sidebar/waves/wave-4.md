# sidebar: wave 4

Depends on: W3
Delivers: Overhauled `SidebarView` (plain headings, collapsible sections, uniform enlarged icons, active-location highlight, `Devices` free space & hover eject control, `Remote` connected dot, dimmed missing favorites, non-empty Trash cue, vertical scroll, hover tooltip, reorder drop indicator) and updated context menu (`SidebarDevice`, `Open in new tab`, reorder rows).
Shared interfaces: `docs/sidebar/design.md` (`Approach` steps 2–3, `Mouse support`)

- [x] W4-T1 Overhaul `SidebarView` layout, headings, icons, status cues, scroll, and tooltip | files: crates/bower-ui/src/sidebar.rs | test: cargo test -p bower-ui sidebar && cargo test -p bower-ui --test theme | commit: feat(ui): redesign sidebar view with sections, cues, scroll, and tooltip
  - Why: R-1, R-4, R-5, R-6, R-8, R-9, R-12, R-13, R-14, R-15, R-16, R-17, N-2, AG-2, C-2
  - Context: Read `crates/bower-ui/src/sidebar.rs`, `crates/bower-ui/src/surface.rs` (`ResolvedSurface` from W3-T2), and `docs/sidebar/design.md` (`Approach` step 3, `Mouse support`).
  - Steps:
    1. Add view fields on `SidebarView`: `active_location: Option<Location>`, `connected_destinations: BTreeSet<String>`, `reorder_target: Option<usize>`, `hover_tooltip: Option<(usize, String, (f32, f32))>`, and `scroll_handle: ScrollHandle`.
    2. Update `headings()` to emit plain-text headings with `SidebarSection`: `"Places"` (always when non-empty), `"Devices"` (only if any `PlaceKind::Device`), `"Remote"` (only if any `PlaceKind::Server`), `"Favorite files"` (only if any `PlaceKind::FavoriteFile`). Skip rendering rows of sections in `state.collapsed_sections`.
    3. Update `icon_element` to use the single uniform sidebar icon colour (`style.icon.get("sidebar").copied().unwrap_or(style.muted_fg)`) and enlarged icon size from `style.shape` (`icon_width` + `icon_size`), with zero numeric literals.
    4. Render row enhancements without shifting layout (`AG-2`):
       - Active-location highlight when `active_location.as_ref() == Some(&row.at)` (subtle accent marker/tint even when `focused == false`).
       - `Devices` rows: compact muted free-space suffix (format `state.device_free.get(&row.at)` using `bower_shared::format::bytes` or equivalent) and a hover-visible eject button hook (`on_eject` callback in `element_with` or separate hook parameter) using `icons::eject_icon()`.
       - `Remote` rows: subtle accent status dot when `connected_destinations` contains the row's destination.
       - Missing local favorites (`state.missing_places.contains(&row.at)`): dim row text/icon with `style.hidden_fg`.
       - `Trash` row when `state.trash_has_items`: subtle muted/accent dot indicator.
       - Reorder insertion indicator border when `reorder_target == Some(row.index)`.
    5. Wrap the sidebar column in a vertical scroll container (`overflow_y_scroll().track_scroll(&self.scroll_handle)`) and expose `scroll_to_cursor(&self)`.
    6. Add helper `tooltip_element(&self, window_size: (f32, f32)) -> Option<AnyElement>` drawing a floating `anchored` + `deferred` tooltip clamped via `menu::clamp_menu_origin` using `surface::resolve(&self.theme, "hint")` (no new surface name, no literal sizes/colours).
    7. Update existing `sidebar.rs` unit tests for plain headings and uniform icon colour, and add tests for `Devices` heading hiding when empty, collapsed sections, active-location highlight, free-space suffix, remote dot, dimmed missing row, trash indicator, and reorder indicator.
  - Done when: `cargo test -p bower-ui sidebar && cargo test -p bower-ui --test theme` pass with zero literal-style violations.
  - Watch: `crates/bower-ui/tests/theme.rs` scans every line of `sidebar.rs` outside `#[cfg(test)]` for literal `px(...)`, colours, sizes, and spacing—source every style value from `surface::resolve`.

- [x] W4-T2 Update context menu targets for `SidebarDevice`, `Open in new tab`, and all-section reorder | files: crates/bower-ui/src/menu.rs | test: cargo test -p bower-ui menu | commit: feat(ui): add SidebarDevice menu target, open-in-new-tab, and reorder rows
  - Why: R-3, R-4, R-7, R-11, C-2, D-1
  - Context: Read `crates/bower-ui/src/menu.rs` (`MenuTarget`, `can_run`, `target_of_place`, `ids_for_target`, `context_allows_row`, lines 51–585).
  - Steps:
    1. Add `MenuTarget::SidebarDevice` and map `PlaceKind::Device => MenuTarget::SidebarDevice` in `target_of_place`.
    2. In `ids_for_target`:
       - Add `"sidebar:open-in-new-tab"` to `SidebarFixed`, `SidebarDevice`, `SidebarServer`, `SidebarFolder`, and `SidebarFile`.
       - Define `SidebarDevice` sections: Open (`sidebar:goto`, `sidebar:open-in-new-tab`), Device (`device:unmount`, `device:eject`), Reorder (`sidebar:favorite-move-up`, `sidebar:favorite-move-down`).
       - Include `sidebar:favorite-move-up` / `sidebar:favorite-move-down` on `SidebarFixed` and `SidebarServer` as well (keeping `sidebar:favorite-remove` and `sidebar:favorite-rename` only on `SidebarFolder` and `SidebarFile`, `R-3`).
    3. Update `can_run` so `sidebar:favorite-move-up` and `sidebar:favorite-move-down` are allowed on any sidebar row (not just `context.is_favorite`), while `sidebar:favorite-remove` and `sidebar:favorite-rename` still require `context.is_favorite`.
    4. Add/update unit tests in `menu.rs` verifying `SidebarDevice`, `sidebar:open-in-new-tab` across sidebar targets, built-in `Places` non-removability, and reorder availability.
  - Done when: `cargo test -p bower-ui menu` passes.

## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| W4-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/sidebar.rs:61`. | Existing test or implementation style extended by this task. |
| W4-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/sidebar.rs:445`. | Existing test or implementation style extended by this task. |
| W4-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/sidebar.rs:474`. | Existing test or implementation style extended by this task. |
| W4-T1 | Recorded `complexity.cyclomatic` on `element_with_eject` in `crates/bower-ui/src/sidebar.rs:519`. | Existing test or implementation style extended by this task. |
| W4-T1 | Recorded `smells.function-length` on `element_with_eject` in `crates/bower-ui/src/sidebar.rs:519`. | Existing test or implementation style extended by this task. |
| W4-T1 | Recorded `smells.function-length` on `the_default_sidebar_keeps_the_surface_map_look` in `crates/bower-ui/src/sidebar.rs:804`. | Existing test or implementation style extended by this task. |
| W4-T1 | Recorded `smells.function-length` on `device_rows_show_compact_free_space_and_eject_on_hover` in `crates/bower-ui/src/sidebar.rs:1238`. | Existing test or implementation style extended by this task. |
| W4-T2 | Added a `MenuTarget::SidebarDevice` arm in `crates/bower-ui/src/root/keys.rs` and updated sidebar menu expectations in `root/tests/menu.rs` and `root/tests/ssh_pointer.rs`. | The new menu target must compile, and existing pointer tests needed the new sidebar rows. |
| W4-T2 | Recorded `complexity.cyclomatic` on `ids_for_target` in `crates/bower-ui/src/menu.rs:301`. | Existing test or implementation style extended by this task. |
| W4-T2 | Recorded `smells.function-length` on `ids_for_target` in `crates/bower-ui/src/menu.rs:301`. | Existing test or implementation style extended by this task. |
| W4-T2 | Recorded `smells.function-length` on `every_target_builds_the_expected_entries` in `crates/bower-ui/src/menu.rs:1206`. | Existing test or implementation style extended by this task. |
| W4-T2 | Recorded `smells.function-length` on `a_trash_fixed_row_adds_empty_trash_and_a_mount_row_adds_device_rows` in `crates/bower-ui/src/menu.rs:1424`. | Existing test or implementation style extended by this task. |
| W4-T2 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/menu.rs:1438`. | Existing test or implementation style extended by this task. |
| W4-T2 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/menu.rs:1481`. | Existing test or implementation style extended by this task. |
| W4-T2 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/menu.rs:1824`. | Existing test or implementation style extended by this task. |
| W4-T2 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/menu.rs:1844`. | Existing test or implementation style extended by this task. |
| W4-T2 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/menu.rs:1866`. | Existing test or implementation style extended by this task. |
| W4-T2 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/menu.rs:1891`. | Existing test or implementation style extended by this task. |
| W4-T2 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/menu.rs:2023`. | Existing test or implementation style extended by this task. |
| W4-T2 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/menu.rs:2046`. | Existing test or implementation style extended by this task. |
| W4-T2 | Recorded `complexity.cyclomatic` on `menu_context` in `crates/bower-ui/src/root/keys.rs:337`. | Existing test or implementation style extended by this task. |
| W4-T2 | Recorded `smells.function-length` on `menu_context` in `crates/bower-ui/src/root/keys.rs:337`. | Existing test or implementation style extended by this task. |
| W4-T2 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/tests/menu.rs:382`. | Existing test or implementation style extended by this task. |
| W4-T2 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/tests/menu.rs:395`. | Existing test or implementation style extended by this task. |
| W4-T2 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/tests/menu.rs:411`. | Existing test or implementation style extended by this task. |
| W4-T2 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/tests/ssh_pointer.rs:171`. | Existing test or implementation style extended by this task. |
| W4-T2 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/tests/ssh_pointer.rs:182`. | Existing test or implementation style extended by this task. |
