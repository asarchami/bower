# main-panel: wave 4

Depends on: W3
Delivers: Sortable sticky `Details` column headers and configurable detail columns inside `PaneView`.
Shared interfaces: `docs/main-panel/design.md` (`Approach` step 5, `Mouse support`)

- [x] W4-T1 Implement `Details` headers, rows, and column formatting in `PaneView` | files: crates/bower-ui/src/pane.rs | test: cargo test -p bower-ui pane && cargo test -p bower-ui --test theme | commit: feat(ui): implement sortable Details headers and columns
  - Why: R-2, R-3, N-1, N-2, C-2
  - Steps:
    1. Render sticky sortable headers with sort chevrons for `Name` plus enabled detail columns.
    2. Render aligned row cells and the detail column menu callback.
    3. Add `selected_item_anchor` geometry for the selected row.
    4. Add unit tests for headers, cells, sorting, hover, and virtualization.
  - Done when: pane and theme tests pass.
