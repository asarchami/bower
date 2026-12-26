# ux-ergonomics: wave 4

Depends on: W3
Delivers: Main-window clickable breadcrumbs + `Ctrl+L` editable path bar with `~`/Tab completion, `Overlay::Frecency` + atomic `Persist::frecency` wiring, and draggable sidebar/split resize handles (`R-1`, `R-2`, `R-5`); and full file-picker view parity (metadata columns, `/` filter bar, clickable sort headers, New Folder in dir mode, dynamic visible rows from viewport height, right-click context menu, and preview panel, `R-11`, `R-12`).
Shared interfaces: W2 (`FrecencyStore`, `DiskPersist::frecency`), W3 (`PickerModel`/`PickerAction`/`PickerTarget`).

- [x] W4-T1 Add breadcrumbs, `Ctrl+L` path bar, `Overlay::Frecency`, `Persist::frecency`, and draggable resize handles | files: crates/bower/src/main.rs, crates/bower-ui/src/root/mod.rs, crates/bower-ui/src/root/render.rs, crates/bower-ui/src/root/drag.rs, crates/bower-ui/src/root/keys.rs, crates/bower-ui/src/root/overlay.rs, crates/bower-ui/src/root/frecency.rs, crates/bower-ui/src/root/tests/mod.rs, crates/bower-ui/src/root/tests/persistence.rs, crates/bower-ui/src/root/tests/nav_ux.rs | test: cargo test -p bower-ui -- nav_ux persistence && cargo test -p bower-ui --test theme && cargo test -p bower --lib | commit: feat(ui): add breadcrumbs, Ctrl+L path bar, frecency overlay, and draggable resize handles
  - Why: R-1, R-2, R-5, N-2, N-3, A-2, A-8, D-5
  - Context: Read `crates/bower-ui/src/root/{mod.rs:78-150,render.rs:291-337,455-499,712-758,drag.rs,keys.rs:175-210,overlay.rs:51-155}`, `crates/bower/src/main.rs:692-710`, and `crates/bower-ui/tests/theme.rs`. Reuse existing `KNOWN_SURFACES` (`"pane"`, `"overlay"`, `"input"`, `"palette"`, `"menu"`) and `const` dimensions so `tests/theme.rs` passes.
  - Steps:
    1. **Persist hook & frecency (`root/mod.rs`, `root/frecency.rs`, `main.rs`, `tests/mod.rs`, `tests/persistence.rs`)**:
       - Add `fn frecency(&self, rows: &[bower_core::frecency::FrecencyRow]);` to `Persist` (`root/mod.rs:78-85`), implement on `AppPersist` (`main.rs`), `NoopPersist` (`tests/mod.rs`), and `RecordingPersist` (`tests/persistence.rs`), load initial frecency rows at boot in `main.rs`, and record local directory visits on navigation.
       - Add `Overlay::Frecency` (`overlay.rs`, `keys.rs`) opened by `nav:frecency` with filter input, keyboard navigation, hover state, click-to-jump, and right-click menu (`Open`, `Open in new tab`, `Copy path`).
    2. **Breadcrumbs & `Ctrl+L` editable path bar (`root/render.rs`, `root/keys.rs`, `root/mod.rs`)**:
       - Render a clickable breadcrumb header above every pane (`pane_box` in `render.rs`): each ancestor segment has hover highlight, left-click navigates (`pane:goto`), right-click opens context menu (`Copy path`, `Open in new tab`), double-click or clicking empty bar space enters `Ctrl+L` editable path mode.
       - In `Ctrl+L` / `pane:goto` mode: expand `~` to `$HOME`, support `Tab` completion on a background worker (`N-2`, zero `std::fs` in `bower-ui` — use `self.storage.read_dir`), `Enter` navigates, `Esc` cancels.
    3. **Draggable sidebar & split resize handles (`root/render.rs`, `root/drag.rs`, `root/mod.rs`)**:
       - Add a draggable resize gutter between the sidebar and main column (clamping `self.sidebar_share` to `[0.10, 0.45]`, double-click resets to configured `general.ratio[0]`) and between split panes (clamping split `ratio` to `[0.15, 0.85]`, double-click resets to `0.5`), with hover accent highlight (`R-5`).
    4. Add headless GPUI & pointer tests in `crates/bower-ui/src/root/tests/nav_ux.rs` covering: breadcrumb segment click & hover, `Ctrl+L` `~` expansion + Tab completion, `Overlay::Frecency` jump & persistence, and dragging both sidebar and split resize gutters + clamping + double-click reset.
  - Done when: `cargo test -p bower-ui -- nav_ux persistence`, `cargo test -p bower-ui --test theme`, and `cargo test -p bower --lib` pass cleanly.
  - Watch: Zero inline style literals in `render.rs`, `overlay.rs`, `frecency.rs`, or `drag.rs` (`tests/theme.rs`).

- [x] W4-T2 Render picker metadata columns, `/` filter, sort headers, dynamic rows, context menu, and preview panel | files: crates/bower-ui/src/picker/view.rs, crates/bower-ui/src/picker/run.rs, crates/bower-ui/src/picker/tests.rs | test: cargo test -p bower-ui -- picker && cargo test -p bower-ui --test theme | commit: feat(picker): render metadata columns, quick-filter, sort headers, dynamic rows, menu, and preview
  - Why: R-11, R-12, N-2, N-3, AG-2, D-4
  - Context: Read `crates/bower-ui/src/picker/{view.rs:60-75,700-760,1015-1075,1575-1600,1825-1950}`, `run.rs`, `tests.rs:1315-1405`, and `crates/bower-ui/tests/theme.rs` (`picker_uses_token_helper_and_holds_no_hex_parser` + `views_hold_no_local_style_literal`).
  - Steps:
    1. **Dynamic row counts (`picker/view.rs`)**: Compute `visible_list_rows(viewport_height: f32) -> usize` and `visible_place_rows(viewport_height: f32) -> usize` from `window.viewport_size().height` (clamped to minimum `4` rows, `D-4`, `AG-2`), replacing hardcoded `LIST_ROWS = 20` / `PLACE_ROWS = 10` in `entry_window`, `place_first`, `scroll_places`, and `places_column`.
    2. **Columns, `/` filter, sort headers, New Folder (`picker/view.rs`)**:
       - Render aligned `Name | Size | Modified` clickable sort headers (with hover state and sort direction indicator) and render `size_label(entry.size)` + `stamp_label(entry.modified)` on each row.
       - Render the `/` quick-filter input bar when `quick_filter_open` is true (with hover/clear button).
       - Update `new_folder_section` (`L1577`) to check `self.model.allows_new_folder()` so New Folder renders in `Open { directory: true }` mode too.
       - Update `entry_icon` (`L1925`) to use `IconName::FileX` for broken symlinks (`entry.link_to.is_none()`).
    3. **Right-click context menu & preview panel (`picker/view.rs`)**:
       - Render the floating picker context menu when `model.menu_open` (`Open`, `New Folder` when allowed, `Copy Path`, `Toggle Preview`) with hover state and click dispatch.
       - Render a toggleable side preview panel when `model.preview_open`, loading bounded text/metadata preview off the UI thread via `storage.read_prefix` / `bower_core::preview` (`N-2`, `C-2`).
    4. Update existing picker tests (`tests.rs:1320-1397`) and add headless GPUI pointer tests covering: sort header click & reverse, `/` quick-filter, New Folder in `Open { directory: true }`, dynamic row count on small vs tall viewports, right-click menu open & row click, and preview panel toggle.
  - Done when: `cargo test -p bower-ui -- picker` and `cargo test -p bower-ui --test theme` pass cleanly.
  - Watch: `picker_uses_token_helper_and_holds_no_hex_parser` forbids any hex parsing or inline style literals in `crates/bower-ui/src/picker/*.rs`.

## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| W4-T1 | Added direct `nav:frecency` and `pane:goto` hooks in `crates/bower-ui/src/root/commands.rs` and updated `sidebar_default_share` on config reload in `events.rs`. | Direct command runs and reloaded ratio defaults need the new navigation and resize state. |
| W4-T1 | Updated the palette command count to 87 and the OpenPaths cursor test for dirs-first default sorting. | New commands and the new dirs-first default changed existing test expectations. |
| W4-T1 | Wired the W2-T3 `frecency_path` field in `main.rs` and added `Persist::frecency` implementations. | The boot `DiskPersist` literal and test persist hooks must satisfy the new trait and field. |
| W4-T1 | Recorded `complexity.cyclomatic` on `frecency_key` in `crates/bower-ui/src/root/frecency.rs:402`. | Existing test or implementation style extended by this task. |
| W4-T1 | Recorded `smells.function-length` on `frecency_key` in `crates/bower-ui/src/root/frecency.rs:402`. | Existing test or implementation style extended by this task. |
| W4-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/frecency.rs:492`. | Existing test or implementation style extended by this task. |
| W4-T1 | Recorded `complexity.cyclomatic` on `click_nav_menu_row` in `crates/bower-ui/src/root/frecency.rs:876`. | Existing test or implementation style extended by this task. |
| W4-T1 | Recorded `smells.nesting-depth` on `click_nav_menu_row` in `crates/bower-ui/src/root/frecency.rs:876`. | Existing test or implementation style extended by this task. |
| W4-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/frecency.rs:925`. | Existing test or implementation style extended by this task. |
| W4-T1 | Recorded `complexity.cyclomatic` on `overlay_panel_key` in `crates/bower-ui/src/root/keys.rs:198`. | Existing test or implementation style extended by this task. |
| W4-T1 | Recorded `smells.function-length` on `new` in `crates/bower-ui/src/root/mod.rs:392`. | Existing test or implementation style extended by this task. |
| W4-T1 | Recorded `complexity.cyclomatic` on `derive_overlay` in `crates/bower-ui/src/root/overlay.rs:122`. | Existing test or implementation style extended by this task. |
| W4-T1 | Recorded `complexity.cyclomatic` on `overlay_element_of` in `crates/bower-ui/src/root/overlay.rs:236`. | Existing test or implementation style extended by this task. |
| W4-T1 | Recorded `smells.nesting-depth` on `frecency_overlay_element` in `crates/bower-ui/src/root/overlay.rs:256`. | Existing test or implementation style extended by this task. |
| W4-T1 | Recorded `smells.function-length` on `frecency_overlay_element` in `crates/bower-ui/src/root/overlay.rs:256`. | Existing test or implementation style extended by this task. |
| W4-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/overlay.rs:263`. | Existing test or implementation style extended by this task. |
| W4-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/overlay.rs:299`. | Existing test or implementation style extended by this task. |
| W4-T1 | Recorded `smells.function-length` on `nav_menu_element_for` in `crates/bower-ui/src/root/overlay.rs:351`. | Existing test or implementation style extended by this task. |
| W4-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/overlay.rs:389`. | Existing test or implementation style extended by this task. |
| W4-T1 | Recorded `smells.parameter-count` on `add_breadcrumb_header` in `crates/bower-ui/src/root/render.rs:126`. | Existing test or implementation style extended by this task. |
| W4-T1 | Recorded `smells.function-length` on `breadcrumb_element` in `crates/bower-ui/src/root/render.rs:149`. | Existing test or implementation style extended by this task. |
| W4-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/render.rs:155`. | Existing test or implementation style extended by this task. |
| W4-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/render.rs:229`. | Existing test or implementation style extended by this task. |
| W4-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/render.rs:247`. | Existing test or implementation style extended by this task. |
| W4-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/render.rs:268`. | Existing test or implementation style extended by this task. |
| W4-T1 | Recorded `smells.function-length` on `pane_box` in `crates/bower-ui/src/root/render.rs:417`. | Existing test or implementation style extended by this task. |
| W4-T1 | Recorded `smells.parameter-count` on `pane_box` in `crates/bower-ui/src/root/render.rs:417`. | Existing test or implementation style extended by this task. |
| W4-T1 | Recorded `smells.parameter-count` on `split_column` in `crates/bower-ui/src/root/render.rs:536`. | Existing test or implementation style extended by this task. |
| W4-T1 | Recorded `smells.function-length` on `frame_element` in `crates/bower-ui/src/root/render.rs:947`. | Existing test or implementation style extended by this task. |
| W4-T1 | Recorded `complexity.cyclomatic` on `schedule_frames` in `crates/bower-ui/src/root/render.rs:1012`. | Existing test or implementation style extended by this task. |
| W4-T1 | Recorded `smells.function-length` on `render` in `crates/bower-ui/src/root/render.rs:1161`. | Existing test or implementation style extended by this task. |
| W4-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/render.rs:1188`. | Existing test or implementation style extended by this task. |
| W4-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/render.rs:1206`. | Existing test or implementation style extended by this task. |
| W4-T1 | Recorded `rust.panic` on `root_at` in `crates/bower-ui/src/root/tests/nav_ux.rs:72`. | Existing test or implementation style extended by this task. |
| W4-T1 | Recorded `rust.panic` on `split_root` in `crates/bower-ui/src/root/tests/nav_ux.rs:79`. | Existing test or implementation style extended by this task. |
| W4-T1 | Recorded `rust.panic` on `breadcrumb_segments_cover_every_ancestor` in `crates/bower-ui/src/root/tests/nav_ux.rs:102`. | Existing test or implementation style extended by this task. |
| W4-T1 | Recorded `rust.panic` on `breadcrumb_segment_hover_and_click_navigate` in `crates/bower-ui/src/root/tests/nav_ux.rs:126`. | Existing test or implementation style extended by this task. |
| W4-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/tests/nav_ux.rs:127`. | Existing test or implementation style extended by this task. |
| W4-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/tests/nav_ux.rs:135`. | Existing test or implementation style extended by this task. |
| W4-T1 | Recorded `smells.function-length` on `breadcrumb_right_click_menu_copies_and_opens_a_new_tab` in `crates/bower-ui/src/root/tests/nav_ux.rs:159`. | Existing test or implementation style extended by this task. |
| W4-T1 | Recorded `rust.panic` on `breadcrumb_right_click_menu_copies_and_opens_a_new_tab` in `crates/bower-ui/src/root/tests/nav_ux.rs:159`. | Existing test or implementation style extended by this task. |
| W4-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/tests/nav_ux.rs:160`. | Existing test or implementation style extended by this task. |
| W4-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/tests/nav_ux.rs:172`. | Existing test or implementation style extended by this task. |
| W4-T1 | Recorded `rust.panic` on `breadcrumb_empty_click_and_double_click_open_the_path_bar` in `crates/bower-ui/src/root/tests/nav_ux.rs:217`. | Existing test or implementation style extended by this task. |
| W4-T1 | Recorded `smells.function-length` on `ctrl_l_expands_tilde_and_tab_completes_the_path` in `crates/bower-ui/src/root/tests/nav_ux.rs:250`. | Existing test or implementation style extended by this task. |
| W4-T1 | Recorded `rust.panic` on `ctrl_l_expands_tilde_and_tab_completes_the_path` in `crates/bower-ui/src/root/tests/nav_ux.rs:250`. | Existing test or implementation style extended by this task. |
| W4-T1 | Recorded `rust.panic` on `enter_path_bar_relative` in `crates/bower-ui/src/root/tests/nav_ux.rs:303`. | Existing test or implementation style extended by this task. |
| W4-T1 | Recorded `rust.panic` on `ctrl_l_reports_a_missing_path_and_keeps_the_bar` in `crates/bower-ui/src/root/tests/nav_ux.rs:332`. | Existing test or implementation style extended by this task. |
| W4-T1 | Recorded `rust.panic` on `frecency_overlay_opens_from_the_palette_filters_and_jumps` in `crates/bower-ui/src/root/tests/nav_ux.rs:352`. | Existing test or implementation style extended by this task. |
| W4-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/tests/nav_ux.rs:353`. | Existing test or implementation style extended by this task. |
| W4-T1 | Recorded `smells.function-length` on `frecency_overlay_row_click_and_context_menu_work` in `crates/bower-ui/src/root/tests/nav_ux.rs:395`. | Existing test or implementation style extended by this task. |
| W4-T1 | Recorded `rust.panic` on `frecency_overlay_row_click_and_context_menu_work` in `crates/bower-ui/src/root/tests/nav_ux.rs:395`. | Existing test or implementation style extended by this task. |
| W4-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/tests/nav_ux.rs:396`. | Existing test or implementation style extended by this task. |
| W4-T1 | Recorded `smells.function-length` on `sidebar_gutter_drags_clamps_and_double_click_resets` in `crates/bower-ui/src/root/tests/nav_ux.rs:448`. | Existing test or implementation style extended by this task. |
| W4-T1 | Recorded `rust.panic` on `sidebar_gutter_drags_clamps_and_double_click_resets` in `crates/bower-ui/src/root/tests/nav_ux.rs:448`. | Existing test or implementation style extended by this task. |
| W4-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/tests/nav_ux.rs:470`. | Existing test or implementation style extended by this task. |
| W4-T1 | Recorded `smells.function-length` on `split_gutter_drags_clamps_and_double_click_resets` in `crates/bower-ui/src/root/tests/nav_ux.rs:512`. | Existing test or implementation style extended by this task. |
| W4-T1 | Recorded `rust.panic` on `split_gutter_drags_clamps_and_double_click_resets` in `crates/bower-ui/src/root/tests/nav_ux.rs:512`. | Existing test or implementation style extended by this task. |
| W4-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/tests/nav_ux.rs:513`. | Existing test or implementation style extended by this task. |
| W4-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/tests/nav_ux.rs:534`. | Existing test or implementation style extended by this task. |
| W4-T1 | Recorded `rust.panic` on `resize_gutters_clamp_on_both_split_axes` in `crates/bower-ui/src/root/tests/nav_ux.rs:567`. | Existing test or implementation style extended by this task. |
| W4-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/tests/nav_ux.rs:568`. | Existing test or implementation style extended by this task. |
| W4-T1 | Recorded `rust.panic` on `frecency_rows_load_from_the_handle_at_boot` in `crates/bower-ui/src/root/tests/nav_ux.rs:613`. | Existing test or implementation style extended by this task. |
| W4-T1 | Recorded `rust.panic` on `a_local_navigation_saves_the_frecency_rows` in `crates/bower-ui/src/root/tests/persistence.rs:533`. | Existing test or implementation style extended by this task. |
| W4-T1 | Recorded `smells.function-length` on `run_desktop_window` in `crates/bower/src/main.rs:144`. | Existing test or implementation style extended by this task. |
| W4-T1 | Recorded `smells.parameter-count` on `run_desktop_window` in `crates/bower/src/main.rs:144`. | Existing test or implementation style extended by this task. |
| W4-T1 | Recorded `smells.function-length` on `build_state` in `crates/bower/src/main.rs:737`. | Existing test or implementation style extended by this task. |
| W4-T2 | Used the existing `bower_core::WaylandClipboard` seam for `CopyFocusedPath` with a test seam in `picker/view.rs`. | No extra picker config field or external file change is needed. |
| W4-T2 | Kept preview text reads off the UI thread through `storage.read_prefix` with a 4096-byte cap. | Satisfies N-2 and C-2 without blocking the picker window. |
| W4-T2 | Recorded `rust.panic` on `copy` in `crates/bower-ui/src/picker/tests.rs:125`. | Existing test or implementation style extended by this task. |
| W4-T2 | Recorded `smells.function-length` on `picker_row_pointer_paths_cover_click_double_right_wheel_and_drop` in `crates/bower-ui/src/picker/tests.rs:1302`. | Existing test or implementation style extended by this task. |
| W4-T2 | Recorded `rust.panic` on `picker_row_pointer_paths_cover_click_double_right_wheel_and_drop` in `crates/bower-ui/src/picker/tests.rs:1302`. | Existing test or implementation style extended by this task. |
| W4-T2 | Recorded `rust.panic` on `picker_rows_follow_small_and_tall_viewports` in `crates/bower-ui/src/picker/tests.rs:1671`. | Existing test or implementation style extended by this task. |
| W4-T2 | Recorded `smells.function-length` on `picker_sort_headers_click_reverse_and_metadata_columns` in `crates/bower-ui/src/picker/tests.rs:1706`. | Existing test or implementation style extended by this task. |
| W4-T2 | Recorded `rust.panic` on `picker_sort_headers_click_reverse_and_metadata_columns` in `crates/bower-ui/src/picker/tests.rs:1706`. | Existing test or implementation style extended by this task. |
| W4-T2 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/picker/tests.rs:1715`. | Existing test or implementation style extended by this task. |
| W4-T2 | Recorded `smells.function-length` on `picker_quick_filter_filters_rows_and_clears` in `crates/bower-ui/src/picker/tests.rs:1785`. | Existing test or implementation style extended by this task. |
| W4-T2 | Recorded `rust.panic` on `picker_quick_filter_filters_rows_and_clears` in `crates/bower-ui/src/picker/tests.rs:1785`. | Existing test or implementation style extended by this task. |
| W4-T2 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/picker/tests.rs:1792`. | Existing test or implementation style extended by this task. |
| W4-T2 | Recorded `rust.panic` on `picker_new_folder_is_available_in_directory_open_mode` in `crates/bower-ui/src/picker/tests.rs:1841`. | Existing test or implementation style extended by this task. |
| W4-T2 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/picker/tests.rs:1848`. | Existing test or implementation style extended by this task. |
| W4-T2 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/picker/tests.rs:1866`. | Existing test or implementation style extended by this task. |
| W4-T2 | Recorded `smells.function-length` on `picker_context_menu_opens_and_dispatches_rows` in `crates/bower-ui/src/picker/tests.rs:1880`. | Existing test or implementation style extended by this task. |
| W4-T2 | Recorded `rust.panic` on `picker_context_menu_opens_and_dispatches_rows` in `crates/bower-ui/src/picker/tests.rs:1880`. | Existing test or implementation style extended by this task. |
| W4-T2 | Recorded `smells.function-length` on `picker_preview_panel_loads_text_and_toggles` in `crates/bower-ui/src/picker/tests.rs:1941`. | Existing test or implementation style extended by this task. |
| W4-T2 | Recorded `rust.panic` on `picker_preview_panel_loads_text_and_toggles` in `crates/bower-ui/src/picker/tests.rs:1941`. | Existing test or implementation style extended by this task. |
| W4-T2 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/picker/tests.rs:1950`. | Existing test or implementation style extended by this task. |
| W4-T2 | Recorded `complexity.cyclomatic` on `focus_stop` in `crates/bower-ui/src/picker/view.rs:161`. | Existing test or implementation style extended by this task. |
| W4-T2 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/picker/view.rs:275`. | Existing test or implementation style extended by this task. |
| W4-T2 | Recorded `complexity.cyclomatic` on `preview_text` in `crates/bower-ui/src/picker/view.rs:287`. | Existing test or implementation style extended by this task. |
| W4-T2 | Recorded `smells.nesting-depth` on `preview_text` in `crates/bower-ui/src/picker/view.rs:287`. | Existing test or implementation style extended by this task. |
| W4-T2 | Recorded `complexity.cyclomatic` on `for_hover` in `crates/bower-ui/src/picker/view.rs:365`. | Existing test or implementation style extended by this task. |
| W4-T2 | Recorded `smells.parameter-count` on `handle_key_down` in `crates/bower-ui/src/picker/view.rs:821`. | Existing test or implementation style extended by this task. |
| W4-T2 | Recorded `complexity.cyclomatic` on `quick_filter_key` in `crates/bower-ui/src/picker/view.rs:853`. | Existing test or implementation style extended by this task. |
| W4-T2 | Recorded `smells.parameter-count` on `quick_filter_key` in `crates/bower-ui/src/picker/view.rs:853`. | Existing test or implementation style extended by this task. |
| W4-T2 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/picker/view.rs:854`. | Existing test or implementation style extended by this task. |
| W4-T2 | Recorded `smells.function-length` on `places_column` in `crates/bower-ui/src/picker/view.rs:1320`. | Existing test or implementation style extended by this task. |
| W4-T2 | Recorded `smells.function-length` on `quick_filter_section` in `crates/bower-ui/src/picker/view.rs:1553`. | Existing test or implementation style extended by this task. |
| W4-T2 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/picker/view.rs:1593`. | Existing test or implementation style extended by this task. |
| W4-T2 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/picker/view.rs:1646`. | Existing test or implementation style extended by this task. |
| W4-T2 | Recorded `smells.function-length` on `preview_panel` in `crates/bower-ui/src/picker/view.rs:1761`. | Existing test or implementation style extended by this task. |
| W4-T2 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/picker/view.rs:1789`. | Existing test or implementation style extended by this task. |
| W4-T2 | Recorded `smells.function-length` on `context_menu` in `crates/bower-ui/src/picker/view.rs:1831`. | Existing test or implementation style extended by this task. |
| W4-T2 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/picker/view.rs:1839`. | Existing test or implementation style extended by this task. |
| W4-T2 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/picker/view.rs:1857`. | Existing test or implementation style extended by this task. |
| W4-T2 | Recorded `smells.function-length` on `entry_row` in `crates/bower-ui/src/picker/view.rs:1931`. | Existing test or implementation style extended by this task. |
| W4-T2 | Recorded `smells.function-length` on `render` in `crates/bower-ui/src/picker/view.rs:2568`. | Existing test or implementation style extended by this task. |
