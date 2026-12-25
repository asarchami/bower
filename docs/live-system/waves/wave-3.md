# live-system: wave 3

Depends on: W2
Delivers: Core commands honoring `[opener]` MIME detection, `general.confirm_delete`, `elevation.enabled`/`timeout_seconds`, and `archive.extract_beside`; `StatusView` displaying free/total disk space and `truncated` badge; and `bower-portal` pushing live UDisks2 mount updates to the picker.
Shared interfaces: W1 (`ElevatedStorage::with_timeout`, `device::watch_mounts`), W2 (`AppState.config`, `StatusInfo`, `bower_fs::mime::detect_mime`, `PickerRequestMessage::RefreshPlaces`).

- [x] W3-T1 Wire `[opener]` MIME detection, `confirm_delete`, `elevation`, and `extract_beside` in `bower-core` commands | files: crates/bower-core/src/commands/nav_cmds.rs, crates/bower-core/src/commands/file_cmds.rs, crates/bower-core/src/commands/ssh_cmds.rs, crates/bower-core/src/commands/metadata_cmds.rs, crates/bower-core/src/commands/undo_cmds.rs, crates/bower-core/src/commands/tests/nav.rs, crates/bower-core/src/commands/tests/file.rs, crates/bower-core/src/commands/tests/file_delete.rs, crates/bower-core/src/commands/tests/root_mode.rs | test: cargo test -p bower-core -- commands | commit: feat(core): wire MIME opener resolution and runtime config keys in commands
  - Why: R-6, R-9, A-3, A-4, A-5, A-8, C-3
  - Context: Read `crates/bower-core/src/commands/nav_cmds.rs` (L222-254 `open_entry`, L320-341 `extract_target`, L470-492 `PaneElevate`), `file_cmds.rs` (L123-152 `trash_items`, L493-504 `extract_targets`), `ssh_cmds.rs` (L320-355 `FileDelete`), `metadata_cmds.rs` (L436-443 `metadata_storage`), and `undo_cmds.rs` (L304-325 `undo_step_storage`). `crates/bower-core/src/preview.rs:680-690` calls 1-arg `commands::extract_target(&at)` in tests.
  - Steps:
    1. **MIME opener (`nav_cmds.rs`)**: In `open_entry`, check `let has_mime_rules = cx.opener_rules.iter().any(|r| r.mime.is_some());`, compute `let mime = if has_mime_rules { bower_fs::mime::detect_mime(&at.path, true) } else { None };`, and pass `mime.as_deref()` into `opener::resolve(cx.opener_rules, suffix, mime.as_deref())`.
    2. **`archive.extract_beside` (`nav_cmds.rs`, `file_cmds.rs`)**: Add `pub(crate) fn extract_target_with(at: &Location, beside: bool) -> Location` (when `beside == true`, `<parent>/<stem>`; when `beside == false`, `<parent>` directly) and keep `pub(crate) fn extract_target(at: &Location) -> Location` calling `extract_target_with(at, true)`. Use `cx.state.config.extract_beside` in `extract_archive` (`nav_cmds.rs`) and `extract_items`/`extract_targets` (`file_cmds.rs`).
    3. **`general.confirm_delete` (`file_cmds.rs`, `ssh_cmds.rs`)**: Add a shared helper `needs_delete_confirm(state: &AppState, items: &[Location]) -> bool` using `BIG_DELETE_BYTES = 100 * 1024 * 1024`: `Always` -> `true`, `Never` -> `false`, `Big` -> sum cached `Entry.size` across open panes for `items` `>= BIG_DELETE_BYTES` (never blocking on SSH `stat`). Apply in `trash_items` (`file_cmds.rs`) and `FileDelete::run` (`ssh_cmds.rs`) when `cx.answer.is_none()`.
    4. **`elevation.enabled` & `elevation.timeout_seconds` (`nav_cmds.rs`, `metadata_cmds.rs`, `undo_cmds.rs`)**:
       - In `PaneElevate::run`, reject with `"elevation is disabled in config.toml"` when `!cx.state.config.elevation_enabled`.
       - Add helper `elevated_from_config(config: &RuntimeConfig) -> ElevatedStorage` using `ElevatedStorage::with_timeout((config.elevation_timeout_seconds > 0).then(|| Duration::from_secs(config.elevation_timeout_seconds)))`, and use it in `metadata_storage` (`metadata_cmds.rs`) and `undo_step_storage` (`undo_cmds.rs`), rejecting if `!cx.state.config.elevation_enabled`.
    5. Add unit tests in `commands/tests/{nav,file,file_delete,root_mode}.rs` covering: `[opener]` MIME rule match (`application/pdf` -> custom opener), `extract_beside = false` extracting into parent dir, `ConfirmDelete::{Always, Big, Never}` on `FileTrash` and `FileDelete`, and `elevation.enabled = false` rejecting `PaneElevate`.
  - Done when: `cargo test -p bower-core -- commands` passes with all new tests green and zero `std::fs` calls in `bower-core`.
  - Watch: Keep `TestRun` defaulting to `AppState::new` (`RuntimeConfig::default()`, i.e. `ConfirmDelete::Always`, `extract_beside: true`, `elevation_enabled: true`) so all existing tests stay green.

- [x] W3-T2 Display free/total disk space and `Listing.truncated` badge in `StatusView` | files: crates/bower-ui/src/status.rs | test: cargo test -p bower-ui -- status | commit: feat(ui): show disk free/total space and truncated badge in StatusView
  - Why: R-4, R-7, A-1
  - Context: Read `crates/bower-ui/src/status.rs` (L14-175, L212-227). Existing test `the_bar_names_the_eight_fields_of_the_cursor_entry` asserts `view.text().split(SEPARATOR).count() == 9` when `free_space`, `total_space`, and `truncated` are absent/false.
  - Steps:
    1. Extend `StatusFields` in `crates/bower-ui/src/status.rs` with `pub disk_space: Option<String>` and `pub truncated: Option<String>`.
    2. In `StatusFields::new(info: &StatusInfo)`:
       - When `info.free_space` is `Some(free)` and `info.total_space` is `Some(total)`, format `Some(format!("{} / {} free", size_label(free), size_label(total)))`; when only `free` is `Some(free)`, format `Some(format!("{} free", size_label(free)))`; else `None`.
       - When `info.truncated` is `true`, set `truncated: Some("truncated (100k+)".to_string())`; else `None`.
    3. Update `StatusFields::line(&self)` to join the 9 base fields with `SEPARATOR` and append `disk_space` and `truncated` segments only when `Some`.
    4. Add unit tests in `status.rs` verifying free/total disk space formatting, free-only formatting (SSH `statvfs`), truncated badge display, and that the 9-field baseline test remains unchanged when both are absent.
  - Done when: `cargo test -p bower-ui -- status` passes cleanly.

- [x] W3-T3 Wire live UDisks2 mount refresh into `bower-portal` picker boot | files: crates/bower-portal/src/boot.rs, crates/bower/src/lib.rs | test: cargo test -p bower-portal -p bower --lib | commit: feat(portal): refresh picker places live on UDisks2 mount signals
  - Why: R-2, N-2
  - Context: Read `crates/bower-portal/src/boot.rs` (L80-115) and `crates/bower/src/lib.rs` (L190-305 `PortalAdapter`, `picker_places`, `assemble_picker_places`). W1-T2 added `bower_fs::device::watch_mounts` and W2-T4 added `PickerRequestMessage::RefreshPlaces(Vec<Place>)`.
  - Steps:
    1. In `crates/bower/src/lib.rs`, expose a reusable helper (or closure stored/invoked by `PortalAdapter` / `PickerRunConfig`, or `refresh_places` callback) that recomputes `picker_places` from `storage.mounts()` + `user_dirs()` + saved favorites so hotplug never drops favorites or `"Root"`.
    2. In `crates/bower-portal/src/boot.rs` (`boot::run`), after `WAYLAND_DISPLAY` check and before `bower_ui::picker::run::run(...)`, start `bower_fs::device::watch_mounts` (ignoring `Err` if UDisks2 is unavailable so minimal setups still run); on each signal, rebuild places off the UI thread and send `PickerRequestMessage::RefreshPlaces(places)` into `ui_requests_tx`. Keep the `WatcherHandle` alive until `picker::run::run` returns.
    3. Add unit test in `crates/bower/src/lib.rs` verifying recomputing picker places with an updated mount list preserves `"Root"`, `user_dirs`, and favorites while adding/removing the mount.
  - Done when: `cargo test -p bower-portal -p bower --lib` and `cargo test -p bower --test portal_picker` pass cleanly.

## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| W3-T1 | Removed the `cx.answer.is_some()` bypass from the delete confirm condition. | `ConfirmDelete::Never` must skip confirmation without an answer shortcut. |
| W3-T1 | Skipped the target conflict prompt when `archive.extract_beside = false`. | The target is the existing parent folder, so the prompt would always fire. Extraction uses the existing replace policy. |
| W3-T1 | Recorded `complexity.cyclomatic` on `metadata_cmds::change_mode` and `change_owner`, and on `undo_cmds::run_undo_action`; recorded `smells.function-length` on `run_undo_action`. | The elevation guard adds one branch to these existing dispatch paths. |
| W3-T1 | Recorded the new test findings in `commands/tests/{file,file_delete,nav,root_mode}.rs`. | They are test-only panic, parameter-count, length, and duplication findings that match nearby tests. |
| W3-T2 | Recorded `rust.panic` and `duplication.block` on the new status tests. | The tests reuse nearby listing setup and use the repository expect style. |
| W3-T3 | Added a private `place_source` field to `PortalAdapter` and returned `PickerBoot` from `into_run_config`. | `boot::run` needs a reusable refresh closure. `PickerBoot` also implements `From<PickerRunConfig>`, and the codebase has no external struct literals for `PortalAdapter`. Risk: an external literal would fail to compile. |
| W3-T3 | Recorded `smells.function-length` and `rust.panic` on the new picker place test in `crates/bower/src/lib.rs`. | This is a test-only setup that matches the existing test style. |
