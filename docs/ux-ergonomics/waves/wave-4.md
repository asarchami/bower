# ux-ergonomics: wave 4

Depends on: W3
Delivers: Main-window clickable breadcrumbs + `Ctrl+L` editable path bar with `~`/Tab completion, `Overlay::Frecency` + atomic `Persist::frecency` wiring, and draggable sidebar/split resize handles (`R-1`, `R-2`, `R-5`); and full file-picker view parity (metadata columns, `/` filter bar, clickable sort headers, New Folder in dir mode, dynamic visible rows from viewport height, right-click context menu, and preview panel, `R-11`, `R-12`).
Shared interfaces: W2 (`FrecencyStore`, `DiskPersist::frecency`), W3 (`PickerModel`/`PickerAction`/`PickerTarget`).

- [ ] W4-T1 Add breadcrumbs, `Ctrl+L` path bar, `Overlay::Frecency`, `Persist::frecency`, and draggable resize handles | files: crates/bower/src/main.rs, crates/bower-ui/src/root/mod.rs, crates/bower-ui/src/root/render.rs, crates/bower-ui/src/root/drag.rs, crates/bower-ui/src/root/keys.rs, crates/bower-ui/src/root/overlay.rs, crates/bower-ui/src/root/frecency.rs, crates/bower-ui/src/root/tests/mod.rs, crates/bower-ui/src/root/tests/persistence.rs, crates/bower-ui/src/root/tests/nav_ux.rs | test: cargo test -p bower-ui -- nav_ux persistence && cargo test -p bower-ui --test theme && cargo test -p bower --lib | commit: feat(ui): add breadcrumbs, Ctrl+L path bar, frecency overlay, and draggable resize handles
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

- [ ] W4-T2 Render picker metadata columns, `/` filter, sort headers, dynamic rows, context menu, and preview panel | files: crates/bower-ui/src/picker/view.rs, crates/bower-ui/src/picker/run.rs, crates/bower-ui/src/picker/tests.rs | test: cargo test -p bower-ui -- picker && cargo test -p bower-ui --test theme | commit: feat(picker): render metadata columns, quick-filter, sort headers, dynamic rows, menu, and preview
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
