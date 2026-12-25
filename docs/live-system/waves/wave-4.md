# live-system: wave 4

Depends on: W3
Delivers: Live `bower-config::Reloader` hot-reload (`config.toml`, `theme.toml`, `keymap.toml`), per-visible-pane debounced `Local::watch` auto-refresh, live UDisks2 sidebar mount refresh (preserving favorite files), `general.ratio` sidebar share, and boot wiring of all 10 `config.toml` keys in `main.rs` and `session.rs`.
Shared interfaces: W1 (`Local::watch`, `device::watch_mounts`, `Journal::load_with_limits`, `ElevatedStorage::with_timeout`), W2 (`RuntimeConfig`, `PaneDefaults`, `sidebar::load_into`, `Dispatcher::set_bindings`), `design.md` `ExternalEvent`.

- [x] W4-T1 Wire `Reloader` hot-reload, debounced FS watch, UDisks2 sidebar refresh, `general.ratio`, and boot config in `Root` and `bower` | files: crates/bower/src/main.rs, crates/bower/src/session.rs, crates/bower-ui/src/root/mod.rs, crates/bower-ui/src/root/events.rs, crates/bower-ui/src/root/render.rs, crates/bower-ui/src/root/tests/mod.rs, crates/bower-ui/src/root/tests/events.rs | test: cargo test -p bower -p bower-ui -- events session && cargo check -p bower --no-default-features | commit: feat(live): wire Reloader hot-reload, debounced FS watch, UDisks2 mounts, and boot config keys
  - Why: R-1, R-2, R-5, R-6, N-2, AG-1, AG-2, A-6, D-5
  - Context: Read `crates/bower/src/main.rs` (L107-155, L240-250 `boot_storage`, L489-550 `cli_tab`/`replace_first_tab`/`hydrate_restored`, L565-610 `load_settings`, L646-756 `build_state`/`build_handles`/`build_places`), `crates/bower/src/session.rs` (L160-235), `crates/bower-config/src/reload.rs`, `crates/bower-ui/src/root/mod.rs` (L84-147 `WindowHandles`, L324-365 `Root::new`), `crates/bower-ui/src/root/events.rs`, and `crates/bower-ui/src/root/render.rs` (L32 `SIDEBAR_SHARE`, L614-643 `set_hover_tokens`, L710-720).
  - Steps:
    1. **Extend `ExternalEvent` (`crates/bower-ui/src/root/events.rs`)**:
       - Add `FsChanged(Location)`, `MountsChanged`, `ConfigReloaded(Box<bower_config::Loaded>)`, and `ConfigReloadFailed(String)`.
       - Implement handlers in `Root::handle_external_event`:
         - `ConfigReloaded(loaded)`: update `self.theme = loaded.theme.clone()`, set `self.hover_token_set = false` (so `set_hover_tokens` re-applies `gpui-component` hover/active tokens on next frame), rebuild `Bindings` via `loaded.keymap.compile(&self.dispatcher.registry, &loaded.config.general.leader)` and call `self.dispatcher.set_bindings(bindings)` + `self.hints.refresh(&self.dispatcher.bindings)`, update `self.sidebar_share = loaded.config.general.ratio[0]`, `self.state.linemode = loaded.config.general.linemode`, `self.state.config = RuntimeConfig::from_config(&loaded.config)` (`A-6`), `self.opener_rules`, `self.terminal_template`, `self.shell_template`, `self.preview`, `self.favorite_prompt_dir`, `self.favorite_prompt_file`, `self.hint_delay`, `self.session_restore`, and `self.search_*`; rebuild `SidebarView`/`TabBar`/`TaskPanel` with the new theme and refresh.
         - `ConfigReloadFailed(msg)`: push an error `Notice` without mutating any live config (`AG-2`).
         - `MountsChanged`: re-read `self.storage.mounts()` on a background thread (or via a non-blocking slot) and apply `sidebar::load_into(&mut self.state.sidebar, &self.fixed_folders, &mounts, ...)` so `FavoriteFile`/`FavoriteFilesMore` rows survive (`AG-1`), then rebuild views.
         - `FsChanged(dir)`: coalesce bursts with a 150 ms debounce per directory and reload visible panes at `dir` while preserving cursor and marks (`R-1`).
    2. **Per-visible-pane `WatcherHandle` (`crates/bower-ui/src/root/mod.rs`, `render.rs`)**:
       - Store `pane_watchers: HashMap<Location, WatcherHandle>` and an `Option<mpsc::Sender<ExternalEvent>>` (or internal watch channel) on `Root`.
       - Add `Root::sync_pane_watchers(&mut self)`: diff currently visible local pane directories against `pane_watchers`, drop removed handles, and call `self.storage.watch(&dir, sink)` for new local dirs (ignoring `ErrorKind::NotSupported` on archive/elevated panes). Call `sync_pane_watchers` on init and whenever panes change directory or tabs switch.
    3. **`general.ratio` & `elevation` in `Root` (`root/mod.rs`, `root/render.rs`)**:
       - Add `pub sidebar_share: f32` (default `0.18`) and `pub fixed_folders: FixedFolders` (default `FixedFolders::default()`) to `WindowHandles`; replace hardcoded `SIDEBAR_SHARE` in `root/render.rs:712` with `self.sidebar_share`.
       - In `Root::new`, construct `probe_storage` using `ElevatedStorage::with_timeout(...)` from `state.config.elevation_timeout_seconds`, and guard `start_elevation_probe` / `prompt_retry_row` when `!self.state.config.elevation_enabled`.
    4. **Boot wiring in `crates/bower/src/main.rs` & `session.rs`**:
       - Load `Config` first so `boot_storage` creates `ElevatedStorage::with_timeout` from `config.elevation.timeout_seconds` (only attaching elevated router when `config.elevation.enabled` is true).
       - Load `Journal::load_with_limits(None, config.operations.undo_limit, config.operations.undo_max_age_days)` for both `TaskEngine` and `AppState::load_undo_with_limits`.
       - Apply `PaneDefaults` (`show_hidden`, `sort`, `reverse`) in `cli_tab`, `append_cli_tab`, `replace_first_tab`, and `session::to_state` (keeping `replace_first_tab` existing unit tests passing), set `state.linemode = config.general.linemode`, `state.config = RuntimeConfig::from_config(&config)`, and pass `sidebar_share: config.general.ratio[0]` + `fixed_folders` in `WindowHandles`.
       - Construct `Arc::new(Reloader::new(loaded))` and start `bower_config::reload::watch(&config_dir, reloader, ...)` forwarding `Applied`/`Failed` into `event_tx`; start `bower_fs::device::watch_mounts(...)` (ignoring `Err` if UDisks2 unavailable) forwarding `MountsChanged` into `event_tx`. Keep both handles alive until `run_window` returns.
    5. Add tests in `crates/bower-ui/src/root/tests/events.rs` covering: `ConfigReloaded` updating `theme`, `sidebar_share`, `linemode`, `dispatcher.bindings`, and `state.config`; `ConfigReloadFailed` preserving previous valid state and pushing an error notice; `MountsChanged` updating sidebar mounts while preserving `FavoriteFile` rows; and `FsChanged` refreshing a pane when a file is created on disk.
  - Done when: `cargo test -p bower -p bower-ui -- events session` and `cargo check -p bower --no-default-features` pass cleanly.
  - Watch: Do NOT call `window.activate_window()` for background `FsChanged`, `MountsChanged`, `ConfigReloaded`, or `ConfigReloadFailed` events — only `OpenPaths`, `ShowProperties`, and `Activate` should raise/focus the window!

## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| W4-T1 | Deferred the `elevation_enabled` guard in `start_elevation_probe` and `prompt_retry_row` to W5-T1. | These methods live in `root/root_mode.rs`, which W4 does not own. W5 includes that file. Core commands already reject disabled elevation. |
| W4-T1 | Kept `ExternalEvent`'s manual `PartialEq` by comparing the loaded config, keymap, and theme. | `Loaded` does not implement `PartialEq` and existing tests compare events. |
| W4-T1 | Recorded `complexity.cyclomatic` on `ExternalEvent::eq`, `poll_external_events`, and `handle_fs_changed`; recorded `smells.nesting-depth` and `duplication.block` on `handle_fs_changed`. | The new event match, watch poll, and pane refresh extend existing event paths. W5 replaces the synchronous refresh with the async read path. |
| W4-T1 | Recorded `smells.function-length` on `Root::new`, `frame_element`, `run_desktop_window`, and `build_state`; recorded `smells.parameter-count` on `handle_key_down`, `run_desktop_window`, `append_cli_tab`, `replace_first_tab_with_defaults`, `build_places`, `append_extra_tabs`, and `to_state_with_defaults`. | Boot and root wiring add fields and helper parameters to existing functions. |
| W4-T1 | Recorded `rust.panic` and `smells.function-length` on the new event and session tests. | These are test-only setup findings that match the repository test style. |
