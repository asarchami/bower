# hyprland-desktop: wave 2

Depends on: W1
Delivers: `$TERMINAL` + Wayland terminal auto-detection, dynamic portal `OpenFile` `"writable"` + picker `app_id`/headless guard, CLI `--new-window`/`%U` + `user-dirs.dirs` parser + non-blocking `Instance` acceptor, PID-scoped preview stale-PID & exit cleanup in `bower-ui`, and `native_drag.rs` SSH rejection + `FileDragPaths` helper.
Shared interfaces: W1 helpers (`parse_file_uri`, `program_on_path`, `is_writable`, `runtime_root_dir`, `runtime_dir`).

- [x] W2-T1 Auto-resolve `$TERMINAL` and Wayland terminals when `[terminal].command` is empty or `"auto"` | files: crates/bower-config/src/config.rs, crates/bower-config/src/defaults.rs, crates/bower-core/src/commands/app_cmds.rs, crates/bower-core/src/commands/tests/app.rs | test: cargo test -p bower-config -p bower-core -- terminal app | commit: feat(core): resolve $TERMINAL and Wayland terminals in app:terminal
  - Why: R-8, A-3, C-3
  - Context: Read `crates/bower-config/src/config.rs` (L256-270, L452-456), `crates/bower-config/src/defaults.rs` (L45-46), `crates/bower-core/src/commands/app_cmds.rs` (L105-128), and `crates/bower-core/src/commands/tests/app.rs` (L105-123). `bower_fs::program_on_path` is exported from W1-T1. Rust 2024 makes `env::set_var` unsafe, so keep resolution pure and injectable for tests.
  - Steps:
    1. In `crates/bower-config/src/config.rs` (`Terminal::default`) and `crates/bower-config/src/defaults.rs` (`CONFIG_TEXT`), change the default `[terminal].command` from `"foot"` to `""` (keeping `the_default_text_parses_to_the_default_value` passing).
    2. In `crates/bower-core/src/commands/app_cmds.rs`, add `pub(crate) const FALLBACK_TERMINALS: &[&str] = &["ghostty", "kitty", "alacritty", "wezterm", "foot"];` and pure `pub(crate) fn resolve_terminal(template: &str, terminal_env: Option<&str>, on_path: impl Fn(&str) -> bool) -> Option<String>`:
       - Trim `template`; if non-empty and not equal to `"auto"` (case-insensitive), return `Some(trimmed.to_string())`.
       - Else if `terminal_env` trimmed is non-empty, return `Some(env_trimmed.to_string())`.
       - Else return the first entry in `FALLBACK_TERMINALS` where `on_path(name)` is `true`, else `None`.
    3. Update `AppTerminal::run` to call `resolve_terminal(cx.terminal_template, std::env::var("TERMINAL").ok().as_deref(), bower_fs::program_on_path)`. When `None`, return `Outcome::rejected("no terminal found; set [terminal].command or $TERMINAL")`.
    4. Update `crates/bower-core/src/commands/tests/app.rs`: replace the old `an_empty_template_is_rejected` assertion with unit tests on `resolve_terminal` covering explicit override (including `"foot"`), `"auto"`, `$TERMINAL` (including with args), fallback priority order (`ghostty` > `kitty` > `alacritty` > `wezterm` > `foot`), and `None` when none exist.
  - Done when: `cargo test -p bower-config -p bower-core -- terminal app` passes and `bower-core` introduces zero `std::fs` calls.
  - Watch: Do NOT pass `$TERMINAL` through `program_on_path` verbatim because users often set `$TERMINAL="kitty --single-instance"`; `process::spec_of` runs it via `sh -c`.

- [x] W2-T2 Compute portal `OpenFile` `"writable"` dynamically and add picker `app_id` + `WAYLAND_DISPLAY` guard | files: crates/bower-portal/src/result.rs, crates/bower-portal/src/service.rs, crates/bower-portal/src/boot.rs, crates/bower-ui/src/picker/run.rs | test: cargo test -p bower-portal -p bower-ui -- result service picker | commit: feat(portal): set picker app_id, Wayland display guard, and dynamic OpenFile writable
  - Why: R-1, R-3, R-10, A-1, A-8, A-9, D-4
  - Context: Read `crates/bower-portal/src/result.rs` (L50-99, L298-346), `crates/bower-portal/src/service.rs` (L785-815), `crates/bower-portal/src/boot.rs`, and `crates/bower-ui/src/picker/run.rs` (L156-169, L247-279). `bower_fs::is_writable` is exported from W1-T1.
  - Steps:
    1. In `crates/bower-portal/src/result.rs` (`accepted_map`, `PickerMode::Open`), replace `OwnedValue::from(false)` with `let writable = locals.iter().all(|at| bower_fs::is_writable(&at.path)); map.insert("writable".to_string(), OwnedValue::from(writable));`.
    2. Update existing tests in `crates/bower-portal/src/result.rs` and `crates/bower-portal/src/service.rs` that passed `/tmp/...` expecting `false`, and add explicit tests in `result.rs` proving a writable temp file yields `writable == true` and a read-only file/dir yields `writable == false`.
    3. In `crates/bower-ui/src/picker/run.rs` (`PickerRunner::open`), set `app_id: Some("org.bower.Bower.Picker".into())` on `WindowOptions`.
    4. In `crates/bower-portal/src/boot.rs`, after `Connection::session()` succeeds and right before `bower_ui::picker::run::run(...)`, check `std::env::var_os("WAYLAND_DISPLAY").filter(|v| !v.is_empty())`; if missing, return a clear error mentioning `WAYLAND_DISPLAY` so `bower __portal` prints to stderr and exits non-zero without panicking in GPUI.
  - Done when: `cargo test -p bower-portal -p bower-ui -- result service picker` and `cargo test -p bower --test portal_picker` pass.
  - Watch: Do NOT check `WAYLAND_DISPLAY` before `Connection::session()` in `bower-portal/src/boot.rs`, or `crates/bower/tests/portal_picker.rs::portal_hidden_mode_runs_the_boot_entry` (which runs with `env_clear()` expecting a D-Bus session-bus error) will fail.

- [x] W2-T3 Add CLI `--new-window` & `%U` decoding, `user-dirs.dirs` parser, and non-blocking `Instance` acceptor | files: crates/bower/src/cli.rs, crates/bower/src/lib.rs, crates/bower/src/instance.rs | test: cargo test -p bower --lib | commit: feat(bower): add --new-window, %U URI decoding, user-dirs parser, and Instance acceptor
  - Why: R-2, R-4, R-13, N-2, N-3, A-6, D-3
  - Context: Read `crates/bower/src/cli.rs` (L1-136), `crates/bower/src/lib.rs` (L31-70), and `crates/bower/src/instance.rs` (L15-98). `bower_shared::uri::parse_file_uri` is exported from W1-T1. `bower/src/main.rs` still reads `args.path` until W3-T1, so keep `args.first_path() -> Option<&Path>` (or keep `args.paths: Vec<PathBuf>` and update `main.rs` only in W3-T1 — wait: `main.rs` is in crate `bower` so keep `pub fn first_path(&self) -> Option<&Path>` OR keep `pub path: Option<PathBuf>` populated as `paths.first().cloned()` until W3-T1 so `bower` binary compiles cleanly during W2!).
  - Steps:
    1. In `crates/bower/src/cli.rs`:
       - Add `pub new_window: bool` and `pub paths: Vec<PathBuf>` to `Args` (keep `pub path: Option<PathBuf>` set to `paths.first().cloned()` so `main.rs` continues compiling cleanly before W3-T1).
       - Parse `--new-window` (and document it in `USAGE`), reject unknown `-` flags (e.g. `CliError::UnknownFlag(String)`), and accept multiple path arguments (`%U`).
       - For each path argument starting with `file://`, decode via `bower_shared::uri::parse_file_uri` (falling back to rejecting malformed `file://` URIs cleanly). Update `cli.rs` unit tests for `--new-window`, multi-path `%U`, and `file://` decoding.
    2. In `crates/bower/src/lib.rs`:
       - Add pure `parse_user_dirs(text: &str, home: &Path) -> Vec<(&'static str, PathBuf)>` that parses `$XDG_CONFIG_HOME/user-dirs.dirs` (`XDG_<KEY>_DIR="$HOME/..."`, `${HOME}/...`, quotes, `#` comments, relative paths under `home`, ignoring disabled `$HOME` / `$HOME/` entries) matching `bower_core::sidebar::USER_FOLDERS`.
       - Update `user_dirs()` to read `$XDG_CONFIG_HOME/user-dirs.dirs` (default `~/.config/user-dirs.dirs`) directly when present (spawning zero child processes, `N-3`), falling back to `xdg-user-dir` only when the file does not exist. Add unit tests for `parse_user_dirs`.
    3. In `crates/bower/src/instance.rs`:
       - Add `pub fn send_paths(name: &str, paths: &[PathBuf]) -> io::Result<()>` writing each path on its own line (`\n`) and flushing (preserving `send` for existing callers/tests).
       - Add `pub fn spawn_acceptor(self, tx: mpsc::Sender<Vec<PathBuf>>) -> io::Result<std::thread::JoinHandle<()>>` that calls `self.listener.set_nonblocking(false)?` before spawning a background thread iterating `self.listener.incoming()`, reading all non-empty lines until EOF (with `ACCEPT_TIMEOUT` read timeout) and sending `Vec<PathBuf>` over `tx`. Add unit tests verifying multi-path send/receive without blocking the caller.
  - Done when: `cargo test -p bower --lib` passes with new tests for `--new-window`, `%U` `file://` decoding, `parse_user_dirs`, and `Instance::spawn_acceptor`.
  - Watch: MUST call `self.listener.set_nonblocking(false)` before `self.listener.incoming()` in `spawn_acceptor`; `bind_name` sets `set_nonblocking(true)`, which would otherwise cause a 100% CPU `WouldBlock` spin loop. Also remember `user-dirs.dirs` is in `$XDG_CONFIG_HOME/user-dirs.dirs`, NOT `bower::config_dir()` (which appends `/bower`).

- [x] W2-T4 Implement stale-PID startup cleanup and exit cleanup for preview runtime in `bower-ui` | files: crates/bower-ui/src/root/preview.rs, crates/bower-ui/src/root/mod.rs, crates/bower-ui/src/root/tests/preview.rs | test: cargo test -p bower-ui -- preview | commit: fix(ui): clean only dead-PID preview dirs on start and current PID on exit
  - Why: R-12, AG-3, C-3, D-5
  - Context: Read `crates/bower-ui/src/root/preview.rs` (L84-88 `PreviewChild::drop`, L137-147 `clear_preview_runtime`), `crates/bower-ui/src/root/mod.rs` (L324-330 `Root::new`, L475-479 `Drop for Root`), and `crates/bower-ui/src/root/tests/preview.rs` (L189-203). W1-T5 added `bower_core::preview::runtime_root_dir()` and PID-scoped `runtime_dir()`.
  - Steps:
    1. In `crates/bower-ui/src/root/preview.rs`, update `clear_preview_runtime(storage: &dyn Storage)` to scan `runtime_root_dir()` via `storage.read_dir`:
       - Skip the current PID's directory (`std::process::id()`).
       - For any other numeric `<pid>` directory entry, check liveness via `storage.stat(&Location::new_local(format!("/proc/{pid}")))` (compliant with `C-3` / `clippy.toml` — no `std::fs`!). Remove the entry only if `/proc/<pid>` is not found (`Err`).
       - Leave live-PID directories and non-PID entries untouched.
    2. Add `pub(super) fn remove_current_preview_runtime(storage: &dyn Storage)` calling `let _ = storage.remove(&Location::new_local(bower_core::preview::runtime_dir()));`.
    3. In `crates/bower-ui/src/root/mod.rs` (`Drop for Root`), drop `self.preview_child = None;` first (so any running preview helper exits cleanly), then call `remove_current_preview_runtime(self.handles.storage.as_ref())`, alongside `self.save_session()`.
    4. Update `crates/bower-ui/src/root/tests/preview.rs` to prove: (a) a dead-PID directory (e.g. `u32::MAX`) under `runtime_root_dir()` is removed on `Root::new`, (b) a live-PID directory (e.g. current PID) is preserved on startup, and (c) dropping `Root` removes the current PID's directory.
  - Done when: `cargo test -p bower-ui -- preview` passes and `bower-ui` adds zero `std::fs` calls.
  - Watch: In `Drop for Root`, `self.preview_child = None;` MUST run before `remove_current_preview_runtime` so the child process does not race against directory removal.

- [x] W2-T5 Update `native_drag.rs` for `gpui-pre` external drag (SSH rejection + `FileDragPaths` builder + docs) | files: crates/bower-ui/src/native_drag.rs | test: cargo test -p bower-ui -- native_drag | commit: feat(ui): prepare native_drag for gpui-pre external drag and reject SSH rows
  - Why: R-5, C-2, D-1
  - Context: Read `crates/bower-ui/src/native_drag.rs` (L1-197). `gpui-pre 0.3.15` exposes `ExternalDragPayload::Files(FileDragPaths::new(entries: impl IntoIterator<Item = (PathBuf, bool)>))` via `bower_ui::gpui_prelude::*`.
  - Steps:
    1. Update the module doc comment in `crates/bower-ui/src/native_drag.rs` to remove the stale note claiming `gpui-kit` lacks native drag hooks.
    2. Add `pub const SSH_NATIVE_DRAG_MESSAGE: &str = "a native drag out of an ssh pane is rejected";` and update `NativeDrag::start` so `Scheme::Ssh { .. }` entries are rejected just like `Scheme::Archive { .. }` (`payload()` returns `None`).
    3. Add `pub fn external_drag_payload(entries: &[(Location, bool)]) -> Option<ExternalDragPayload>` returning `None` if `entries` is empty or any entry is non-`Scheme::Local`, and `Some(ExternalDragPayload::Files(FileDragPaths::new(...)))` for local `(PathBuf, is_dir)` pairs.
    4. Add unit tests verifying `NativeDrag::start` rejects SSH entries, and `external_drag_payload` returns `Some` for local files/dirs and `None` for empty, archive, or SSH lists.
  - Done when: `cargo test -p bower-ui -- native_drag` passes.
