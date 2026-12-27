# main-panel: wave 3

Depends on: W2
Delivers: Toolbar/view-mode/chevron icon helpers & surface sizing tokens, tab bar `+` button with hover & tooltip, `PaneEmpty` view-mode context menu rows, and Dolphin-style structured `PropertiesPanel` data/model.
Shared interfaces: `docs/main-panel/design.md` (`Approach` steps 3–5, `Mouse support`)

- [x] W3-T1 Add toolbar/view-mode icons and `pane`/`pane_header`/`tabbar`/`properties` surface tokens | files: crates/bower-ui/src/icons.rs, crates/bower-ui/src/surface.rs, crates/bower-ui/src/palette.rs | test: cargo test -p bower-ui icons && cargo test -p bower-ui surface && cargo test -p bower-ui --test theme | commit: feat(ui): add toolbar/view-mode icons and main-panel surface tokens
  - Why: R-1, R-2, R-3, R-4, R-7, R-9, N-2, A-7
  - Context: Read `crates/bower-ui/src/icons.rs`, `crates/bower-ui/src/surface.rs` (`ResolvedShape` and `builtin` for `"pane"`, `"pane_header"`, `"tabbar"`, `"properties"`), and `crates/bower-ui/tests/theme.rs`. Verified `IconName` variants: `Columns2`, `Rows2`, `Search`, `SlidersHorizontal`, `LayoutGrid`, `LayoutList`, `Columns3`, `Plus`, `ChevronUp`, `ChevronDown`, `ChevronRight`.
  - Steps:
    1. In `crates/bower-ui/src/icons.rs`, add helper functions for toolbar/view-mode/sort/column icons (`split_vertical_icon`, `split_horizontal_icon`, `search_icon`, `view_settings_icon`, `view_mode_icon(ViewMode)`, `new_tab_icon`, `sort_chevron_icon(bool)`, `folder_chevron_icon`).
    2. In `crates/bower-ui/src/surface.rs`, add sizing/spacing fields needed by `Icons` tiles (tile width, tile icon size, tile height), `Details` column widths (`size`, `modified`, `permissions`, `owner`, `group`, `type`), `Columns` Miller column width, `pane_header` toolbar button size, `tabbar` `+` button size, and `properties` label-column width, sourcing all colours from existing theme tokens.
    3. Add unit tests in `icons.rs` and `surface.rs`.
  - Done when: `cargo test -p bower-ui icons && cargo test -p bower-ui surface && cargo test -p bower-ui --test theme` pass with zero literal-style violations.
  - Watch: Do not add unregistered surface names outside `KNOWN_SURFACES`. Keep all numeric `px(...)` values inside `surface.rs`.

- [x] W3-T2 Add right-side `+` new-tab button with hover state and tooltip to `TabBar` | files: crates/bower-ui/src/tabbar.rs | test: cargo test -p bower-ui tabbar && cargo test -p bower-ui --test theme | commit: feat(ui): add + new-tab button to right side of tab bar
  - Why: R-9, N-2, C-2
  - Context: Read `crates/bower-ui/src/tabbar.rs` (`TabBar`, `element_with` L157–220).
  - Steps:
    1. Add `add_hover: bool` (and tooltip state/helper) on `TabBar` and an `on_add` hook parameter (or `element_with_add`) rendering `icons::new_tab_icon()` (`+`) aligned to the right side of the tab bar with `style.hover_bg` on hover and tooltip `"New tab"`.
    2. Add unit tests confirming the `+` button renders on the right, applies hover styling when `add_hover == true`, and keeps existing chip layout intact.
  - Done when: `cargo test -p bower-ui tabbar && cargo test -p bower-ui --test theme` pass.

- [x] W3-T3 Add View Mode rows to `PaneEmpty` context menu and upgrade `PropertiesPanel` to structured Dolphin fields | files: crates/bower-ui/src/menu.rs, crates/bower-ui/src/properties.rs | test: cargo test -p bower-ui menu && cargo test -p bower-ui properties | commit: feat(ui): add PaneEmpty view-mode menu rows and structured PropertiesPanel
  - Why: R-7, R-8, C-2
  - Context: Read `crates/bower-ui/src/menu.rs` (`MenuTarget::PaneEmpty` around L515–560) and `crates/bower-ui/src/properties.rs` (`PropertyRow` L136–205, `PropertiesPanel` L229–261).
  - Steps:
    1. In `menu.rs`, add a `"View Mode"` section (`view:mode-icons`, `view:mode-details`, `view:mode-columns`) to `MenuTarget::PaneEmpty` alongside `"Sort"`, `"Create"`, and `"View"`.
    2. In `properties.rs`, add structured `PropertyField { pub label: &'static str, pub value: String, pub copyable: bool }` rows on `PropertiesPanel` for single selection (`Name`, `Type` (MIME), `Location`, `Size` / computed folder size, `Permissions`, `Owner`, `Group`, `Target` when symlink, `Modified`, `Accessed`, `Changed`) and multi-selection summary (item count + combined size), while preserving existing `rows`/`line()` tests or updating them cleanly.
    3. Add unit tests for `PaneEmpty` view-mode rows and single/multi-selection `PropertiesPanel` fields.
  - Done when: `cargo test -p bower-ui menu && cargo test -p bower-ui properties` pass.

## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| W2-T1 follow-up | Updated the palette row count from 92 to 97 in `palette.rs` | The five new view commands from W2 enter the local palette; the old exact count failed |
| W3-T1 | Recorded pre-existing findings in touched files: `menu.rs` `ids_for_target` complexity/length and `every_target_builds_the_expected_entries` length, `surface.rs` `builtin` complexity/length | These functions already exceeded thresholds on the base commit; the task changed their tables only |
| W3-T2 | Recorded test window boilerplate duplication between `tabbar.rs` and `root/tests/drag.rs` | GPUI test setup is repeated across test modules and stays outside product code |
| W3-T3 | `Type` uses the pure suffix table and `Size` reads cached `dir_sizes` | The view makes no file-system call; W5/W6 add MIME enrichment and async folder size |
