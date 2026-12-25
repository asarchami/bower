# live-system: wave 5

Depends on: W4
Delivers: Generalized off-UI-thread local/archive `read_dir` + `disk_space` fetch across pane navigations and watch refreshes, with generation-based stale-reply dropping (`AG-3`) and zero regressions in synchronous `bower-ui` tests (`A-9`).
Shared interfaces: W1 (`Storage::disk_space`), W2 (`AppState.disk_space`), W4 (`Root` watch refresh).

- [x] W5-T1 Generalize off-UI-thread local/archive `read_dir` and `disk_space` fetch in `Root` | files: crates/bower-ui/src/root/mod.rs, crates/bower-ui/src/root/root_mode.rs, crates/bower-ui/src/root/events.rs, crates/bower-ui/src/root/commands.rs, crates/bower-ui/src/root/list.rs, crates/bower-ui/src/root/tick.rs, crates/bower-ui/src/root/render.rs, crates/bower-ui/src/root/tests/mod.rs, crates/bower-ui/src/root/tests/root_mode.rs, crates/bower/src/main.rs | test: cargo test -p bower-ui -- root_mode lists favorite_files && cargo test -p bower --lib | commit: feat(ui): move local read_dir and disk_space off the UI thread
  - Why: R-4, R-8, N-2, AG-3, A-7, A-9, D-4
  - Context: Read `crates/bower-ui/src/root/root_mode.rs` (L58-193, L251-336, L391-403), `crates/bower-ui/src/root/commands.rs` (L208-239 `run_outcome`), `crates/bower-ui/src/root/list.rs` (L531-605 `open_folder_place`/`open_file_favorite`), `crates/bower-ui/src/root/tick.rs` (L71-104 `reload_panes`), and `crates/bower-ui/src/root/render.rs` (L774-785). Existing synchronous tests in `lists.rs` and `favorite_files.rs` expect immediate synchronous reads when constructed with `handles()`.
  - Steps:
    1. Add `pub async_local_reads: bool` to `WindowHandles` (`root/mod.rs`), set to `true` in `crates/bower/src/main.rs` (`build_handles`) and `false` in `crates/bower-ui/src/root/tests/mod.rs` (`handles()`).
    2. Extend `RootRead` (`root/root_mode.rs`) to carry `disk_space: Option<DiskSpace>` and optional `select_name: Option<OsString>` (for `open_file_favorite` and archive container return) alongside `generation`, `pane`, `to`, `listing`, and `history`.
    3. Generalize `root_mode_navigation` / `start_root_read` into `async_local_navigation` / `start_local_read`:
       - Activate whenever `pane.root` is true OR (`self.async_local_reads` is true and target is local/archive).
       - Handle `"pane:enter"` / `"preview:open"` (resolving symlink target kind on the worker thread so symlink-to-file still opens the file instead of `ENOTDIR`, and archive files enter via `Location::archive`), `"pane:parent"` (including archive container return with cursor on the archive), `"pane:history-back"` / `"pane:history-forward"` (reading `pane.history.back.last()` / `forward.last()` without mutating history until `apply_root_read` succeeds), `"sidebar:goto"`, `"trash:browse"`, `open_folder_place`, `open_file_favorite`, and `reload_panes` / watch refresh.
       - On the worker thread (`"bower-pane-read"`), call `storage.read_dir(&to)` and `storage.disk_space(&to).ok().flatten()`, writing into `read_slot` only if `current.generation <= generation`.
       - In `poll_root_mode` / `apply_root_read`: drop replies where `done.generation != self.read_generation` (`AG-3`), update `pane` via `move_to`/`move_with_history`, restore `select_name` cursor if present, store `done.disk_space` in `self.state.disk_space`, sync `pane_watchers`, and mark `self.stale = true`.
    4. Also fetch initial `disk_space` for the active pane in `crates/bower/src/main.rs` at boot (or on first async refresh) so `StatusView` shows free/total space right away.
    5. Add tests in `crates/bower-ui/src/root/tests/root_mode.rs` with `async_local_reads: true` using a gated/slow test `Storage` proving:
       - `pane:enter` returns immediately without blocking the UI thread and updates `pane.at` + `state.disk_space` once the worker completes.
       - Starting a second navigation before the first finishes drops the stale first reply (`AG-3`).
       - A failed `pane:history-back` read does not corrupt `pane.history`.
       - All existing synchronous tests in `lists.rs` and `favorite_files.rs` remain green.
  - Done when: `cargo test -p bower-ui -- root_mode lists favorite_files` passes cleanly with both new async-read tests and all legacy sync tests green.
  - Watch: Do NOT mutate `pane.history` before the async worker succeeds (`PaneHistoryBack::run` in `nav_cmds.rs` mutates upfront, which is why `root_mode_navigation` intercepts it before `dispatch::run`).

## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| W5-T1 | Added `crates/bower-ui/src/root/events.rs` to the task file list. | `handle_fs_changed` lives there. W5 requires watch refreshes off the UI thread, so it now calls `start_local_refresh` when async reads are active. |
| W5-T1 | Applied the deferred W4 elevation guard in `root_mode.rs`. | W4 did not own `root_mode.rs`; `start_elevation_probe` and `prompt_retry_row` now return when elevation is disabled. |
| W5-T1 | Dropped the pane watcher when an async refresh read fails with a non-root pane. | A deleted or unmounted watched directory must not keep a stale watcher. |
| W5-T1 | Recorded the new `complexity.cyclomatic`, `smells.function-length`, `smells.parameter-count`, and `duplication.block` findings in `events.rs`, `root_mode.rs`, `tick.rs`, `mod.rs`, and `main.rs`. | The generalized read path and event refresh add branches and share setup with existing navigation code. |
| W5-T1 | Recorded `rust.panic` and `smells.function-length` on the new async read tests. | These are test-only setup findings that match the repository test style. |
