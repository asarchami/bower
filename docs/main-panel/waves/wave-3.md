# main-panel: wave 3

Depends on: W2
Delivers: Toolbar icon helpers and surface sizing tokens, tab bar `+` button with hover and tooltip, and structured `PropertiesPanel` data/model.
Shared interfaces: `docs/main-panel/design.md` (`Approach` steps 3-4, `Mouse support`)

- [x] W3-T1 Add toolbar icons and `pane`/`pane_header`/`tabbar`/`properties` surface tokens | files: crates/bower-ui/src/icons.rs, crates/bower-ui/src/surface.rs, crates/bower-ui/src/palette.rs | test: cargo test -p bower-ui icons && cargo test -p bower-ui surface && cargo test -p bower-ui --test theme | commit: feat(ui): add toolbar icons and main-panel surface tokens
  - Why: R-1, R-3, R-7, R-9, N-2, A-7
  - Steps:
    1. In `icons.rs`, add helpers for toolbar and sort chevron icons.
    2. In `surface.rs`, add detail column widths, toolbar button, add button, and properties label-column tokens.
    3. Add unit tests in `icons.rs` and `surface.rs`.
  - Done when: icon, surface, and theme tests pass.

- [x] W3-T2 Add right-side `+` new-tab button with hover state and tooltip to `TabBar` | files: crates/bower-ui/src/tabbar.rs | test: cargo test -p bower-ui tabbar && cargo test -p bower-ui --test theme | commit: feat(ui): add + new-tab button to right side of tab bar
  - Why: R-9, N-2, C-2
  - Steps:
    1. Add `add_hover` and a right-side `+` button with `style.hover_bg` and tooltip `"New tab"`.
    2. Add unit tests for layout, hover styling, and chips.
  - Done when: tabbar and theme tests pass.

- [x] W3-T3 Upgrade `PropertiesPanel` to structured Dolphin fields | files: crates/bower-ui/src/properties.rs | test: cargo test -p bower-ui properties | commit: feat(ui): add structured PropertiesPanel
  - Why: R-7, C-2
  - Steps:
    1. Build key/value fields for Name, Type, Location, Size, Permissions, Owner, Group, Target, and timestamps.
    2. Add unit tests.
  - Done when: properties tests pass.
