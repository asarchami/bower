# live-system: wave 6

Depends on: W5
Delivers: Verified workspace passing all automated quality, security, and layer gates (`N-1`), plus live desktop manual checklist recorded for sign-off.
Shared interfaces: none.

- [x] W6-T1 Run full workspace verification gate and finalize `live-system` docs | files: docs/live-system/requirements.md, docs/live-system/tasks.md, docs/README.md | test: cargo test --workspace && cargo check -p bower --no-default-features && cargo clippy --workspace --all-targets -- -D warnings && cargo fmt --all -- --check && cargo deny check | commit: docs(live-system): mark live-system done after verification gate
  - Why: N-1, C-1, C-2, C-3
  - Context: Read `docs/live-system/requirements.md`, `docs/live-system/tasks.md`, and `docs/README.md`. Confirm zero new crates were added to `Cargo.toml` (`C-2`) and `clippy.toml` `disallowed-methods` passes (`C-3`).
  - Steps:
    1. Run the full automated gate:
       - `cargo test --workspace`
       - `cargo check -p bower --no-default-features`
       - `cargo clippy --workspace --all-targets -- -D warnings`
       - `cargo fmt --all -- --check`
       - `cargo deny check`
    2. Inspect `git diff main..HEAD` to confirm no secrets, no unintended file touches, and no edits to other feature folders under `docs/`.
    3. Update `docs/live-system/requirements.md` (`**Status:** done`), `docs/README.md` (`live-system` status `done`), and check off all tasks in `docs/live-system/tasks.md` and `waves/wave-*.md`.
  - Done when: Every automated gate command exits 0, `git diff` is clean of secrets/scope violations, and docs status reflects `done` (with live desktop manual checks below).
  - Watch: Never edit another feature folder under `docs/`.

## Live desktop manual checks

Run on a live Hyprland desktop session after W6-T1 passes:

- [ ] Creating, renaming, or deleting a file in a terminal refreshes the open Bower pane automatically within ~200 ms without losing cursor/marks (`R-1`).
- [ ] Plugging in and unplugging a USB drive adds and removes the mount row live in both the main sidebar (preserving favorite files) and an open portal file picker (`R-2`).
- [ ] Right-clicking a sidebar mount row offers `Open`, `Mount`, `Unmount`, and `Eject`, and unmounting/ejecting a USB drive works (`R-3`).
- [ ] `StatusView` displays accurate free/total disk space for the focused pane (`R-4`) and displays `truncated (100k+)` in a 100k+ entry directory (`R-7`).
- [ ] Editing `theme.toml`, `keymap.toml`, or `config.toml` (`general.ratio`, `general.linemode`, `general.confirm_delete`, etc.) applies live without restarting Bower, and saving invalid TOML shows an error notice while keeping the previous valid config (`R-5`, `R-6`).
- [ ] Navigating into a slow FUSE/NFS mount or huge local directory keeps the window responsive and never freezes GPUI rendering (`R-8`).
- [ ] Opening a file matched by a `mime = "..."` rule in `[opener]` invokes the configured opener instead of `xdg-open` (`R-9`).

## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| W6-T1 | Left the live desktop manual checks unchecked. | They need a live Hyprland desktop window and no unit test closes them. |
| W6-T1 | Verified the full gate: workspace tests, no-default-features check, clippy, fmt, and deny all pass. | These commands prove N-1 in this session. |
| W6-T1 | Reviewed all 93 new findings from the final codescan diff against base `63c6701` and recorded each below. | Every finding is test-only setup, an existing large function, or a shared setup block in the wave scope. |
| W6-T1 | Recorded `complexity.cyclomatic` on `change_mode` in `crates/bower-core/src/commands/metadata_cmds.rs:451`. | The new branch extends an existing dispatch, event, or read path. |
| W6-T1 | Recorded `complexity.cyclomatic` on `change_owner` in `crates/bower-core/src/commands/metadata_cmds.rs:515`. | The new branch extends an existing dispatch, event, or read path. |
| W6-T1 | Recorded `smells.parameter-count` on `sized_trash_run` in `crates/bower-core/src/commands/tests/file.rs:26`. | The helper keeps the existing signature or wave contract. |
| W6-T1 | Recorded `smells.function-length` on `trash_confirm_follows_the_confirm_delete_rule` in `crates/bower-core/src/commands/tests/file.rs:272`. | The existing function grew with the new live-system path. |
| W6-T1 | Recorded `rust.panic` on `trash_confirm_follows_the_confirm_delete_rule` in `crates/bower-core/src/commands/tests/file.rs:272`. | Test-only panic-shaped call that matches the repository test style. |
| W6-T1 | Recorded `rust.panic` on `extract_beside_false_extracts_into_the_parent_directory` in `crates/bower-core/src/commands/tests/file.rs:921`. | Test-only panic-shaped call that matches the repository test style. |
| W6-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-core/src/commands/tests/file.rs:927`. | The new code reuses a nearby test or navigation setup block. |
| W6-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-core/src/commands/tests/file.rs:937`. | The new code reuses a nearby test or navigation setup block. |
| W6-T1 | Recorded `rust.panic` on `set_cached_size` in `crates/bower-core/src/commands/tests/file_delete.rs:53`. | Test-only panic-shaped call that matches the repository test style. |
| W6-T1 | Recorded `smells.parameter-count` on `sized_remote_run` in `crates/bower-core/src/commands/tests/file_delete.rs:76`. | The helper keeps the existing signature or wave contract. |
| W6-T1 | Recorded `rust.panic` on `sized_remote_run` in `crates/bower-core/src/commands/tests/file_delete.rs:76`. | Test-only panic-shaped call that matches the repository test style. |
| W6-T1 | Recorded `smells.function-length` on `file_delete_confirm_follows_the_confirm_delete_rule` in `crates/bower-core/src/commands/tests/file_delete.rs:135`. | The existing function grew with the new live-system path. |
| W6-T1 | Recorded `rust.panic` on `file_delete_confirm_follows_the_confirm_delete_rule` in `crates/bower-core/src/commands/tests/file_delete.rs:135`. | Test-only panic-shaped call that matches the repository test style. |
| W6-T1 | Recorded `rust.panic` on `entering_an_archive_with_extract_here_extracts_into_the_parent_dir` in `crates/bower-core/src/commands/tests/nav.rs:237`. | Test-only panic-shaped call that matches the repository test style. |
| W6-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-core/src/commands/tests/nav.rs:245`. | The new code reuses a nearby test or navigation setup block. |
| W6-T1 | Recorded `rust.panic` on `a_mime_rule_opens_a_pdf_with_the_custom_opener` in `crates/bower-core/src/commands/tests/nav.rs:350`. | Test-only panic-shaped call that matches the repository test style. |
| W6-T1 | Recorded `rust.panic` on `root_mode_undo_rejects_an_elevated_record_when_elevation_is_disabled` in `crates/bower-core/src/commands/tests/root_mode.rs:30`. | Test-only panic-shaped call that matches the repository test style. |
| W6-T1 | Recorded `complexity.cyclomatic` on `run_undo_action` in `crates/bower-core/src/commands/undo_cmds.rs:222`. | The new branch extends an existing dispatch, event, or read path. |
| W6-T1 | Recorded `smells.function-length` on `run_undo_action` in `crates/bower-core/src/commands/undo_cmds.rs:222`. | The existing function grew with the new live-system path. |
| W6-T1 | Recorded `smells.parameter-count` on `load_into` in `crates/bower-core/src/sidebar.rs:320`. | The helper keeps the existing signature or wave contract. |
| W6-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-core/src/sidebar.rs:671`. | The new code reuses a nearby test or navigation setup block. |
| W6-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-core/src/sidebar.rs:680`. | The new code reuses a nearby test or navigation setup block. |
| W6-T1 | Recorded `smells.parameter-count` on `load_undo_with_limits` in `crates/bower-core/src/state.rs:347`. | The helper keeps the existing signature or wave contract. |
| W6-T1 | Recorded `rust.panic` on `runtime_config_reads_the_fields_from_one_config` in `crates/bower-core/src/state.rs:608`. | Test-only panic-shaped call that matches the repository test style. |
| W6-T1 | Recorded `rust.panic` on `the_status_carries_the_disk_space_and_the_truncated_flag` in `crates/bower-core/src/state.rs:706`. | Test-only panic-shaped call that matches the repository test style. |
| W6-T1 | Recorded `rust.panic` on `a_status_without_disk_space_or_truncation_stays_empty` in `crates/bower-core/src/state.rs:735`. | Test-only panic-shaped call that matches the repository test style. |
| W6-T1 | Recorded `rust.panic` on `undo_state_load_with_limits_keeps_the_last_records` in `crates/bower-core/src/undo.rs:832`. | Test-only panic-shaped call that matches the repository test style. |
| W6-T1 | Recorded `rust.panic` on `disk_space_and_free_space_report_a_local_directory` in `crates/bower-fs/src/local.rs:1186`. | Test-only panic-shaped call that matches the repository test style. |
| W6-T1 | Recorded `rust.panic` on `parse_mounts_skips_pseudo_file_systems_and_unescapes_paths` in `crates/bower-fs/src/local.rs:1207`. | Test-only panic-shaped call that matches the repository test style. |
| W6-T1 | Recorded `rust.panic` on `watch_reports_a_created_file_in_a_watched_directory` in `crates/bower-fs/src/local.rs:1235`. | Test-only panic-shaped call that matches the repository test style. |
| W6-T1 | Recorded `rust.panic` on `detect_mime_matches_from_globs2_without_subprocess_fallback` in `crates/bower-fs/src/mime.rs:259`. | Test-only panic-shaped call that matches the repository test style. |
| W6-T1 | Recorded `rust.panic` on `a_router_delegates_disk_space_to_the_local_backend` in `crates/bower-fs/src/router.rs:930`. | Test-only panic-shaped call that matches the repository test style. |
| W6-T1 | Recorded `rust.panic` on `an_elevated_router_delegates_disk_space_to_the_base_router` in `crates/bower-fs/src/router.rs:942`. | Test-only panic-shaped call that matches the repository test style. |
| W6-T1 | Recorded `rust.panic` on `a_custom_limit_keeps_the_last_three_records` in `crates/bower-fs/src/undo.rs:651`. | Test-only panic-shaped call that matches the repository test style. |
| W6-T1 | Recorded `rust.panic` on `the_largest_age_limit_keeps_an_old_record` in `crates/bower-fs/src/undo.rs:668`. | Test-only panic-shaped call that matches the repository test style. |
| W6-T1 | Recorded `rust.panic` on `set_bindings_swaps_the_bindings_and_clears_the_pending_sequence` in `crates/bower-ui/src/dispatch.rs:205`. | Test-only panic-shaped call that matches the repository test style. |
| W6-T1 | Recorded `complexity.cyclomatic` on `ids_for_target` in `crates/bower-ui/src/menu.rs:300`. | The new branch extends an existing dispatch, event, or read path. |
| W6-T1 | Recorded `smells.function-length` on `ids_for_target` in `crates/bower-ui/src/menu.rs:300`. | The existing function grew with the new live-system path. |
| W6-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/menu.rs:1323`. | The new code reuses a nearby test or navigation setup block. |
| W6-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/picker/run.rs:334`. | The new code reuses a nearby test or navigation setup block. |
| W6-T1 | Recorded `smells.function-length` on `picker_refresh_places_updates_every_open_window` in `crates/bower-ui/src/picker/run.rs:351`. | The existing function grew with the new live-system path. |
| W6-T1 | Recorded `rust.panic` on `picker_refresh_places_updates_every_open_window` in `crates/bower-ui/src/picker/run.rs:351`. | Test-only panic-shaped call that matches the repository test style. |
| W6-T1 | Recorded `complexity.cyclomatic` on `eq` in `crates/bower-ui/src/root/events.rs:48`. | The new branch extends an existing dispatch, event, or read path. |
| W6-T1 | Recorded `complexity.cyclomatic` on `poll_external_events` in `crates/bower-ui/src/root/events.rs:140`. | The new branch extends an existing dispatch, event, or read path. |
| W6-T1 | Recorded `complexity.cyclomatic` on `handle_fs_changed` in `crates/bower-ui/src/root/events.rs:335`. | The new branch extends an existing dispatch, event, or read path. |
| W6-T1 | Recorded `smells.function-length` on `handle_fs_changed` in `crates/bower-ui/src/root/events.rs:335`. | The existing function grew with the new live-system path. |
| W6-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/events.rs:356`. | The new code reuses a nearby test or navigation setup block. |
| W6-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/events.rs:372`. | The new code reuses a nearby test or navigation setup block. |
| W6-T1 | Recorded `smells.function-length` on `new` in `crates/bower-ui/src/root/mod.rs:360`. | The existing function grew with the new live-system path. |
| W6-T1 | Recorded `smells.parameter-count` on `handle_key_down` in `crates/bower-ui/src/root/render.rs:648`. | The helper keeps the existing signature or wave contract. |
| W6-T1 | Recorded `smells.function-length` on `frame_element` in `crates/bower-ui/src/root/render.rs:701`. | The existing function grew with the new live-system path. |
| W6-T1 | Recorded `smells.function-length` on `begin_local_read` in `crates/bower-ui/src/root/root_mode.rs:151`. | The existing function grew with the new live-system path. |
| W6-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/root_mode.rs:194`. | The new code reuses a nearby test or navigation setup block. |
| W6-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/root_mode.rs:283`. | The new code reuses a nearby test or navigation setup block. |
| W6-T1 | Recorded `smells.function-length` on `apply_local_listing` in `crates/bower-ui/src/root/root_mode.rs:321`. | The existing function grew with the new live-system path. |
| W6-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/root_mode.rs:338`. | The new code reuses a nearby test or navigation setup block. |
| W6-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/root_mode.rs:353`. | The new code reuses a nearby test or navigation setup block. |
| W6-T1 | Recorded `complexity.cyclomatic` on `async_local_navigation` in `crates/bower-ui/src/root/root_mode.rs:458`. | The new branch extends an existing dispatch, event, or read path. |
| W6-T1 | Recorded `smells.parameter-count` on `start_navigation` in `crates/bower-ui/src/root/root_mode.rs:523`. | The helper keeps the existing signature or wave contract. |
| W6-T1 | Recorded `complexity.cyclomatic` on `entry_navigation` in `crates/bower-ui/src/root/root_mode.rs:541`. | The new branch extends an existing dispatch, event, or read path. |
| W6-T1 | Recorded `smells.function-length` on `entry_navigation` in `crates/bower-ui/src/root/root_mode.rs:541`. | The existing function grew with the new live-system path. |
| W6-T1 | Recorded `complexity.cyclomatic` on `sidebar_navigation` in `crates/bower-ui/src/root/root_mode.rs:653`. | The new branch extends an existing dispatch, event, or read path. |
| W6-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/root_mode.rs:746`. | The new code reuses a nearby test or navigation setup block. |
| W6-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/root_mode.rs:762`. | The new code reuses a nearby test or navigation setup block. |
| W6-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/root_mode.rs:776`. | The new code reuses a nearby test or navigation setup block. |
| W6-T1 | Recorded `rust.panic` on `custom_loaded` in `crates/bower-ui/src/root/tests/events.rs:164`. | Test-only panic-shaped call that matches the repository test style. |
| W6-T1 | Recorded `rust.panic` on `events_config_reloaded_updates_the_live_state` in `crates/bower-ui/src/root/tests/events.rs:188`. | Test-only panic-shaped call that matches the repository test style. |
| W6-T1 | Recorded `smells.function-length` on `events_mounts_changed_updates_mounts_and_keeps_favorite_files` in `crates/bower-ui/src/root/tests/events.rs:268`. | The existing function grew with the new live-system path. |
| W6-T1 | Recorded `rust.panic` on `events_fs_changed_refreshes_a_pane_and_keeps_cursor_and_marks` in `crates/bower-ui/src/root/tests/events.rs:328`. | Test-only panic-shaped call that matches the repository test style. |
| W6-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/tests/menu.rs:396`. | The new code reuses a nearby test or navigation setup block. |
| W6-T1 | Recorded `smells.function-length` on `async_pane_enter_reads_off_thread_and_updates_disk_space` in `crates/bower-ui/src/root/tests/root_mode.rs:216`. | The existing function grew with the new live-system path. |
| W6-T1 | Recorded `rust.panic` on `async_pane_enter_reads_off_thread_and_updates_disk_space` in `crates/bower-ui/src/root/tests/root_mode.rs:216`. | Test-only panic-shaped call that matches the repository test style. |
| W6-T1 | Recorded `smells.function-length` on `async_second_navigation_drops_the_stale_first_reply` in `crates/bower-ui/src/root/tests/root_mode.rs:272`. | The existing function grew with the new live-system path. |
| W6-T1 | Recorded `rust.panic` on `async_second_navigation_drops_the_stale_first_reply` in `crates/bower-ui/src/root/tests/root_mode.rs:272`. | Test-only panic-shaped call that matches the repository test style. |
| W6-T1 | Recorded `rust.panic` on `async_failed_history_back_keeps_the_history` in `crates/bower-ui/src/root/tests/root_mode.rs:346`. | Test-only panic-shaped call that matches the repository test style. |
| W6-T1 | Recorded `complexity.cyclomatic` on `reload_panes` in `crates/bower-ui/src/root/tick.rs:71`. | The new branch extends an existing dispatch, event, or read path. |
| W6-T1 | Recorded `smells.function-length` on `reload_panes` in `crates/bower-ui/src/root/tick.rs:71`. | The existing function grew with the new live-system path. |
| W6-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/tick.rs:107`. | The new code reuses a nearby test or navigation setup block. |
| W6-T1 | Recorded `rust.panic` on `the_bar_shows_free_space_when_the_total_is_absent` in `crates/bower-ui/src/status.rs:301`. | Test-only panic-shaped call that matches the repository test style. |
| W6-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/status.rs:322`. | The new code reuses a nearby test or navigation setup block. |
| W6-T1 | Recorded `rust.panic` on `the_bar_shows_the_truncated_badge_after_the_disk_space` in `crates/bower-ui/src/status.rs:338`. | Test-only panic-shaped call that matches the repository test style. |
| W6-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/status.rs:339`. | The new code reuses a nearby test or navigation setup block. |
| W6-T1 | Recorded `smells.function-length` on `recomputing_picker_places_keeps_root_user_dirs_and_favorites_when_mounts_change` in `crates/bower/src/lib.rs:357`. | The existing function grew with the new live-system path. |
| W6-T1 | Recorded `rust.panic` on `recomputing_picker_places_keeps_root_user_dirs_and_favorites_when_mounts_change` in `crates/bower/src/lib.rs:357`. | Test-only panic-shaped call that matches the repository test style. |
| W6-T1 | Recorded `smells.function-length` on `run_desktop_window` in `crates/bower/src/main.rs:144`. | The existing function grew with the new live-system path. |
| W6-T1 | Recorded `smells.parameter-count` on `run_desktop_window` in `crates/bower/src/main.rs:144`. | The helper keeps the existing signature or wave contract. |
| W6-T1 | Recorded `smells.parameter-count` on `append_cli_tab` in `crates/bower/src/main.rs:561`. | The helper keeps the existing signature or wave contract. |
| W6-T1 | Recorded `smells.parameter-count` on `replace_first_tab_with_defaults` in `crates/bower/src/main.rs:592`. | The helper keeps the existing signature or wave contract. |
| W6-T1 | Recorded `smells.function-length` on `build_state` in `crates/bower/src/main.rs:727`. | The existing function grew with the new live-system path. |
| W6-T1 | Recorded `smells.parameter-count` on `build_places` in `crates/bower/src/main.rs:870`. | The helper keeps the existing signature or wave contract. |
| W6-T1 | Recorded `smells.parameter-count` on `append_extra_tabs` in `crates/bower/src/main.rs:890`. | The helper keeps the existing signature or wave contract. |
| W6-T1 | Recorded `smells.parameter-count` on `to_state_with_defaults` in `crates/bower/src/session.rs:168`. | The helper keeps the existing signature or wave contract. |
| W6-T1 | Recorded `rust.panic` on `session_restore_applies_the_pane_defaults` in `crates/bower/src/session.rs:379`. | Test-only panic-shaped call that matches the repository test style. |

| Review fix | Recorded `rust.panic` on `tabs::duplicate` and the new pane-default tests in `tabs.rs` and `commands/tests/nav.rs`. | These are test-only or existing panic-shaped calls that match the repository test style. |
| Review fix | Recorded `duplication.block` on the new `events_open_paths_inherits_pane_defaults` test. | The test reuses the nearby OpenPaths setup block. |
