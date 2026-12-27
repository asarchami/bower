# main-panel: wave 9

Depends on: W8
Delivers: Fixes from the second `feature-verify` pass — scroll-aware `,,` menu anchors, `Ctrl+j` path-bar cancellation, keyboard parity for sorting and property copy, popover hover tokens, and reconciled R-7 timestamp wording plus task-file scope lists.
Shared interfaces: `docs/main-panel/design.md` (`Approach`, `Mouse support`)

- [x] W9-T1 Fix scroll-aware pane menu anchors, `Ctrl+j` path-bar exit, and C-2 keyboard parity gaps | files: crates/bower-ui/src/root/keys.rs, crates/bower-ui/src/root/overlay.rs, crates/bower-ui/src/root/list.rs, crates/bower-ui/src/root/mod.rs, crates/bower-ui/src/root/commands.rs, crates/bower-ui/src/pane.rs, crates/bower-ui/src/properties.rs, crates/bower-ui/src/root/render.rs, crates/bower-core/src/commands/view_cmds.rs, crates/bower-core/src/catalog.rs, crates/bower-core/src/commands/mod.rs, crates/bower-core/tests/registry.rs, crates/bower-core/src/commands/tests/view.rs, crates/bower-ui/src/root/tests/drag.rs, crates/bower-ui/src/root/tests/menu.rs, crates/bower-ui/src/root/tests/nav_ux.rs, crates/bower-fs/src/desktop_apps.rs, crates/bower-fs/src/sort.rs | test: cargo test -p bower-ui && cargo test -p bower-core && cargo test -p bower-ui --test theme && cargo clippy --workspace --all-targets -- -D warnings && cargo fmt --all -- --check | commit: fix(ui): anchor pane menus with scroll and close C-2 keyboard gaps
  - Why: R-5, R-12, R-13, C-2
  - Context: Read `crates/bower-ui/src/root/keys.rs` (`pane_menu_geometry`, `breadcrumb_chord`, `properties_key`), `crates/bower-ui/src/pane.rs` (`selected_item_anchor_with`, `columns_scroll`), `crates/bower-ui/src/root/list.rs` (`pane_list`, `scroll_pane`), and `crates/bower-ui/src/root/overlay.rs` (`view_settings_line`, `open_with_line`, `properties_element`). `pane.scroll` is never updated, and the Columns strip offset is not passed to the anchor.
  - Steps:
    1. Store the live vertical list scroll offset and the Columns horizontal `ScrollHandle` offset so `pane_menu_geometry` uses the actual scrolled item position. Add tests that scroll `Details`, `Icons`, and `Columns`, then assert `keyboard_menu_anchor` stays directly below the selected item.
    2. In `breadcrumb_chord`, cancel the active path bar before setting `FocusId::Pane(pane_id)`. Add a test for `Ctrl+k`, `Enter`, `Ctrl+j` that asserts `path_bar.active == false` and later typed keys reach the pane.
    3. Add keyboard-reachable sorting for `Permissions`, `Owner`, `Group`, and `Type` (commands registered in the catalog and palette, or view-settings rows) with tests. Add a keyboard copy path for `Properties` fields (field cursor plus copy key) with a test, while keeping `Esc` and `Enter` close behavior.
    4. Change view-settings and open-with row hover painting to use `style.hover_bg` as the design `Mouse support` table requires, and keep selected-row active styling separate. Add or update pointer tests.
  - Done when: `cargo test -p bower-ui && cargo test -p bower-core && cargo test -p bower-ui --test theme && cargo clippy --workspace --all-targets -- -D warnings && cargo fmt --all -- --check` pass.
  - Watch: Do not introduce literal `px(...)`, colour, or spacing values outside `surface.rs`.

- [x] W9-T2 Reconcile the R-7 timestamp wording and task-file scope records | files: docs/main-panel/requirements.md, docs/main-panel/design.md, docs/main-panel/tasks.md, docs/main-panel/waves/wave-1.md, docs/main-panel/waves/wave-2.md, docs/main-panel/waves/wave-3.md, docs/main-panel/waves/wave-6.md, docs/main-panel/waves/wave-7.md, docs/main-panel/waves/wave-8.md | test: grep -q 'Changed' docs/main-panel/requirements.md && grep -q 'W9-T1' docs/main-panel/tasks.md | commit: docs(main-panel): reconcile timestamp wording and task file scope
  - Why: R-7, C-2, AG-2
  - Context: `docs/main-panel/requirements.md` R-7 says `Created/Modified/Accessed` while `design.md` and `properties.rs` show `Modified/Accessed/Changed`; `Entry` carries `ctime` only. Several wave `files:` lines omit files that the implementation commits changed: `palette.rs`, W2's `root/events.rs`, `root/search.rs`, `main.rs`, `commands/tests/nav.rs`, W6's `root/commands.rs`, `root/tests/nav_ux.rs`, `root/tests/menu.rs`, W7's `pane.rs`, `root/overlay.rs`, and W8's `bower-fs/src/local.rs`, `sort.rs`, `lib.rs`.
  - Steps:
    1. In `requirements.md` R-7, replace `Created` with `Changed` and note it uses the entry change time. Record the decision in the wave-9 Decisions table.
    2. Add the missing files to the `files:` lines of W2, W3, W6, W7, and W8, or cite the scope-exception decision row that names them, so every changed file maps to a named task.
    3. Keep `design.md` consistent with `Modified/Accessed/Changed`.
  - Done when: the grep test passes and every changed source file maps to a task `files:` list or a recorded scope-exception decision.
  - Watch: Do not change any code or test assertions in this docs-only task.

## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| W9-T1 | Stored live list and Columns scroll offsets in `Root` and zeroed `ListItem` padding on grid and columns rows | Uses the actual scrolled geometry for R-5 and aligns tile/cell positions with the anchor formula |
| W9-T1 | Fixed desktop app precedence on malformed entries, reaper fallback, and sort comparator tests | Clears the remaining minor nits without changing the public interfaces |
| W9-T1 | Added `Permissions`, `Owner`, `Group`, and `Type` rows to the View settings Sort section | Gives the Details header sorts a keyboard path through the same `toggle_sort_key` action |
| W9-T1 | Used `j`/`k` to select a copyable Properties field and `y` to copy it | Keeps pointer and keyboard copy paths on the same `copy_property_value` action |
| W9-T2 | Changed R-7 to `Modified/Accessed/Changed` | `Entry` carries `ctime`, not a filesystem creation time; the implementation already shows `Changed` |
| W9-T2 | Updated the Details header right-click row to open View settings at the pointer | The View settings popover already contains the column toggles |
