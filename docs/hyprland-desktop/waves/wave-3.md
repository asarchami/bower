# hyprland-desktop: wave 3

Depends on: W2
Delivers: Main window Wayland `app_id` (`"org.bower.Bower"`), `WAYLAND_DISPLAY` headless guard, `--new-window` single-instance bypass, multi-path `%U` forwarding, unified non-blocking `ExternalEvent` channel (`Instance` + `FileManager1` + `org.freedesktop.Application`), and idle-safe `Root` event handling with `window.activate_window()`.
Shared interfaces: `design.md` Data and interfaces (`ExternalEvent`, `WindowHandles.events`), W2 `cli::Args`, `Instance::spawn_acceptor`.

- [x] W3-T1 Wire main `app_id`, `WAYLAND_DISPLAY` guard, unified `ExternalEvent` bridge, and idle-safe `Root` event loop | files: crates/bower/src/main.rs, crates/bower-ui/src/lib.rs, crates/bower-ui/src/root/mod.rs, crates/bower-ui/src/root/events.rs, crates/bower-ui/src/root/render.rs, crates/bower-ui/src/root/tests/mod.rs, crates/bower-ui/src/root/tests/events.rs | test: cargo test -p bower -p bower-ui -- events && cargo check -p bower --no-default-features | commit: feat(desktop): wire app_id, headless guard, and non-blocking ExternalEvent handoff
  - Why: R-1, R-2, R-3, R-4, N-2, AG-1, AG-2, A-1, A-6, A-10, D-3, D-4, D-6
  - Context: Read `crates/bower/src/main.rs` (L67-140, L202-247, L493-572), `crates/bower-ui/src/root/mod.rs` (L89-125 `WindowHandles`, L324-350 `Root::new`), `crates/bower-ui/src/root/render.rs` (L584 `prepare_frame`, L744 `schedule_frames`), and `crates/bower-ui/src/properties.rs` (L199-242 `cached_entry`). Note `portal::serve` in `main.rs` is gated behind `#[cfg(feature = "portal")]`.
  - Steps:
    1. Create `crates/bower-ui/src/root/events.rs` defining `#[derive(Clone, Debug, PartialEq, Eq)] pub enum ExternalEvent { OpenPaths(Vec<PathBuf>), ShowProperties(Vec<PathBuf>), Activate }` and re-export `ExternalEvent` from `crates/bower-ui/src/lib.rs`.
    2. Add `pub events: Option<mpsc::Receiver<ExternalEvent>>` to `WindowHandles` in `crates/bower-ui/src/root/mod.rs` (defaulting to `None` in `crates/bower-ui/src/root/tests/mod.rs:handles()`) and track `events_poll_active: bool` on `Root`.
    3. Implement `Root::handle_external_event(&mut self, event: ExternalEvent, window: &mut Window, cx: &mut Context<Self>)` in `crates/bower-ui/src/root/events.rs`:
       - `OpenPaths(paths)`: for each path, resolve `(dir, cursor)` (directory -> open dir; file -> open parent dir with cursor on file name), open a new tab (or focus existing tab if single path matches) via `self.handles.storage.read_dir(&dir)` and `Tab::new(...)`, set active tab & focus.
       - `ShowProperties(paths)`: if the parent directory of the first path is not already open in any tab, open/load it first via `storage.read_dir` so `PropertiesPanel::with_names` has full `cached_entry` metadata; then populate `state.properties` (capped at `PROPERTIES_CAP`), `state.properties_rest`, and `state.properties_open = true`.
       - `Activate`: focus/raise only.
       - For every handled event, call `self.rebuild_views(window, cx)`, `window.activate_window()`, and `cx.notify()`.
    4. In `crates/bower-ui/src/root/render.rs` (`schedule_frames`), when `self.handles.events.is_some()` and `!self.events_poll_active`, set `self.events_poll_active = true` and start a once-per-window `window.spawn(cx, ...)` loop that sleeps `50 ms` on `cx.background_executor().timer(...)`, drains `try_recv()` from `self.handles.events`, and calls `handle_external_event` (exiting cleanly if the channel disconnects or the `WeakEntity` drops).
    5. In `crates/bower/src/main.rs`:
       - Add `require_wayland_display()` checking `std::env::var_os("WAYLAND_DISPLAY").filter(|v| !v.is_empty())`; call it right after `--help`/`--version` (before `bind_or_forward` / `boot_storage`) and print a clear error to stderr + return `ExitCode::FAILURE` when missing (`R-3`).
       - Respect `args.new_window`: when `true`, skip `bind_or_forward` completely (`R-4`). When `false`, forward `args.paths` via `Instance::send_paths` if another instance is already running, or bind `Instance` and spawn its acceptor (`Instance::spawn_acceptor`) forwarding into `event_tx: mpsc::Sender<ExternalEvent>`.
       - Spawn lightweight forwarder threads bridging `file_manager::serve` (`FileManagerRequest { paths, properties }` -> `ShowProperties` or `OpenPaths`) and `#[cfg(feature = "portal")] portal::serve` (`PortalRequest { paths, open_uri }` -> `OpenPaths` when non-empty else `Activate`) into `event_tx`, and pass `events: Some(event_rx)` in `WindowHandles`.
       - Open any additional CLI `args.paths` beyond the first as extra tabs (`A-6`).
       - In `run_window`, set `app_id: Some("org.bower.Bower".into())` on `WindowOptions` (`R-1`).
    6. Add unit tests in `crates/bower-ui/src/root/tests/events.rs` (testing `OpenPaths` for dir + file cursor, `ShowProperties` for an unvisited path verifying metadata is populated, and `Activate` via `TestAppContext`) and a binary/unit test in `crates/bower` verifying `WAYLAND_DISPLAY=""` exits non-zero with a clear stderr message.
  - Done when: `cargo test -p bower -p bower-ui -- events` and `cargo check -p bower --no-default-features` pass cleanly.
  - Watch: Preserve `#[cfg(feature = "portal")]` around `portal::serve` in `main.rs` so `--no-default-features` compiles. Do NOT poll `ExternalEvent` in `tick_tasks()` — `start_task_poll` exits when idle and has no `&mut Window`.

## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| W3-T1 | Added `Default` to `bower_core::keymap::Bindings` and used it in the test handles. | The test helper must avoid a panic call and needs a fallback binding. |
| W3-T1 | Added `crates/bower/tests/headless_display.rs` to run the binary without `WAYLAND_DISPLAY`. | A subprocess test avoids unsafe environment changes in a unit test. |
| W3-T1 | Left the long `Root::new` initializer unchanged and recorded the codescan finding. | `Root::new` was already over 50 code lines before this feature. Splitting its field initializer is outside this task. |
