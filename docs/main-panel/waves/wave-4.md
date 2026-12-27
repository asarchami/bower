# main-panel: wave 4

Depends on: W3
Delivers: Full `Details` (sticky clickable sortable column headers + configurable columns), `Icons` (virtualized responsive grid with larger icons above names and 2D cursor math), and `Columns` (horizontal scrollable Miller columns strip) inside `PaneView`.
Shared interfaces: `docs/main-panel/design.md` (`Approach` step 5, `Mouse support`)

- [x] W4-T1 Implement `Details` sortable headers, virtualized responsive `Icons` grid, and Miller `Columns` view in `PaneView` | files: crates/bower-ui/src/pane.rs | test: cargo test -p bower-ui pane && cargo test -p bower-ui --test theme | commit: feat(ui): implement Icons grid, sortable Details columns, and Miller Columns view
  - Why: R-2, R-3, R-4, N-1, N-2, C-2, D-4
  - Context: Read `crates/bower-ui/src/pane.rs` (`RowSource`, `PaneDelegate`, `PaneView` L808–870), `crates/bower-ui/src/surface.rs` (tokens from W3-T1), and `docs/main-panel/design.md` (`Approach` step 5, `Mouse support`).
  - Steps:
    1. **`Details` view**:
       - Render a sticky column header row above the virtualized `List` showing `Name` plus each enabled `DetailsColumn` (`Size`, `Modified`, `Permissions`, `Owner`, `Group`, `Type`), with active sort direction chevron (`icons::sort_chevron_icon(reverse)`), hover tint, and click callback to sort/reverse by that column (plus right-click callback for column toggles).
       - Render aligned per-column cells for each row using widths from `surface::resolve(&theme, "pane")`.
    2. **`Icons` view**:
       - Add pure helper `icon_grid_columns(viewport_width: f32, tile_width: f32, gap: f32) -> usize` (clamped `>= 1`) and 2D navigation helpers (`grid_step_horizontal`, `grid_step_vertical`, `tile_origin_in_pane`).
       - Virtualize the grid by rendering `ceil(len / cols)` rows in GPUI's `List` (`D-4`), each row containing up to `cols` tiles with larger centered kit icon above a 2-line truncated name, preserving selection/cursor/hover/drag/right-click styling.
    3. **`Columns` view (Miller columns)**:
       - Render a horizontal scrollable strip of column views (`columns_trail` + active pane listing), showing folder `ChevronRight` markers, active-path highlighting in ancestor columns, and callbacks for clicking/right-clicking entries in any column.
    4. Expose geometry helpers (`selected_item_anchor(view_mode, cursor, scroll_offset, pane_bounds, cols) -> (f32, f32)`) so `,,` anchors directly below the selected row/tile/column item (`R-5`).
    5. Add unit tests for `icon_grid_columns` (including narrow width clamping to 1), 2D grid navigation, `Details` column rendering + header sort indicators, `Columns` strip rendering, and `selected_item_anchor`.
  - Done when: `cargo test -p bower-ui pane && cargo test -p bower-ui --test theme` pass with zero literal-style violations.
  - Watch: Keep all tile/column sizes in `surface.rs` (`tests/theme.rs`). Ensure `Icons` view stays virtualized (`D-4`).

## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| W4-T1 | Kept the 5-parameter `selected_item_anchor(view_mode, cursor, scroll_offset, pane_bounds, cols)` and its `_with` surface variant / `PaneView` method | Wave 4 and wave 6 contracts name these geometry helpers; codescan parameter-count findings on these three signatures stay accepted |
| W4-T1 | Split helper logic into internal context structs (`RowPointer`, `DetailsHeaderContext`, `ColumnCellContext`, `PaneElementSnapshot`) | Removes parameter-count, complexity, length, and duplication findings without changing the public view API |
