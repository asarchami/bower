# hyprland-desktop: design

This feature wires Bower's existing Wayland/D-Bus/single-instance plumbing into the live GPUI window, sets distinct Wayland `app_id`s, enables native `gpui-pre` external Drag-IN and Drag-OUT, adds Wayland clipboard MIME interop (`x-special/gnome-copied-files` + `text/uri-list`), and fixes Hyprland startup/portal/terminal/`pkexec`/preview-temp edge cases. It adds zero new crates (only enabling the `"fs"` feature on the existing `nix = "0.32"` workspace dependency) and zero `gpui-kit` patches.

## Current state

- `crates/bower/src/main.rs`:
  - L96-107 binds `_bound` (`Instance`), `_received` (`FileManagerRequest`), and `#[cfg(feature = "portal")] _portal_received` (`PortalRequest`) and drops all three unused instead of passing them to `run_window` (`L138`).
  - L551-572 `run_window` leaves `WindowOptions.app_id: None` and does not check `WAYLAND_DISPLAY` before booting GPUI.
- `crates/bower-ui/src/picker/run.rs` (L156-163, L247-279): picker `WindowOptions` leaves `app_id: None` and `run()` has no `WAYLAND_DISPLAY` guard.
- `crates/bower/src/instance.rs` (L48, L57-98): `bind_name` sets `listener.set_nonblocking(true)`, `send` writes one line, and `accept_one` polls in a 5 ms sleep loop up to 200 ms reading one line.
- `crates/bower/src/cli.rs` (L52-108): accepts at most one path (`CliError::TooManyPaths`), has no `--new-window`, and does not decode `file://` URIs despite `Exec=bower %U`.
- `crates/bower/src/lib.rs` (L50-70): `user_dirs()` spawns 4 sequential `xdg-user-dir` subprocesses on every boot.
- `crates/bower-ui/src/root/tick.rs` & `render.rs` (L770-804): `start_task_poll` exits when `task_tick_active()` is false (idle window), and `tick_tasks(&mut self)` has no `&mut Window` to call `window.activate_window()`.
- `crates/bower-ui/src/properties.rs` (L199-242): `PropertiesPanel::with_names` populates metadata from `cached_entry` across open tabs' listings only.
- `crates/bower-ui/src/native_drag.rs`, `pane.rs` (L423-544), `root/render.rs` (L163-242, L490-577): `native_drag.rs` is unused outside tests with stale doc comments; pane rows and tab bar do not wire `on_drag`/`external_drag_payload` or `on_drop::<ExternalPaths>`.
- `crates/bower-core/src/register.rs` (L206-240) & `crates/bower-core/src/commands/file_cmds.rs` (L67-96, L775-809): `Clipboard` returns `Result<Option<()>>` / `Result<Option<String>>` (4 `StubClipboard` test doubles across `bower-core` and `bower-ui`), `WaylandClipboard` calls `wl-copy`/`wl-paste` with `&[]`, and `paste_system` hardcodes `cut = false`.
- `crates/bower-config/src/config.rs` (L256-270), `defaults.rs` (L45-46), & `crates/bower-core/src/commands/app_cmds.rs` (L105-128): `[terminal].command` defaults to `"foot"` and ignores `$TERMINAL`. `bower-fs/src/find.rs` (L57-74) already has a private `program_on_path`.
- `assets/org.bower.Bower.desktop` (L11): declares `DBusActivatable=true` with no `org.bower.Bower.service`.
- `crates/bower-portal/src/check.rs` (L68-87) & `scripts/install-file-picker.sh` (L24-37, L159-169, L660-665): `XDG_CURRENT_DESKTOP` is lowercased without splitting on `:` (in both install and `run_uninstall`), and `bower-portal.service` lacks `PartOf`/`After=graphical-session.target` (with exact unit text asserted in `crates/bower/tests/portal_install.rs:211-216`).
- `crates/bower-portal/src/result.rs` (L76): `accepted_map` hardcodes `"writable": false` on `PickerMode::Open` (asserted by existing tests in `result.rs` and `service.rs`).
- `crates/bower-fs/src/elevated.rs` (L453-485, L654-685): `spawn_helper` sets `stderr(Stdio::null())`.
- `crates/bower-core/src/preview.rs` (L99-135) & `crates/bower-ui/src/root/preview.rs` (L137-147): `runtime_dir()` is `$XDG_RUNTIME_DIR/bower`, `Local::create_dir` is non-recursive, `clear_preview_runtime` deletes all entries on startup, and `Root::drop` (`root/mod.rs:475-479`) does not clean up the current process's preview temp dir.

## Approach

1. **Shared URI parser & `bower-fs` helpers** (`Cargo.toml`, `crates/bower-shared/src/uri.rs`, `crates/bower-fs/src/{find,local,lib}.rs`):
   - Add `parse_file_uri(text: &str) -> Result<Option<PathBuf>, String>` in `bower-shared/src/uri.rs` so `cli.rs`, `file_manager.rs`, and `register.rs` share one decoder (`R-4`, `R-6`).
   - Export `bower_fs::program_on_path(name: &str) -> bool` from `find.rs` (`R-8`, `C-3`).
   - Enable `"fs"` on workspace `nix = "0.32"` and add `bower_fs::is_writable(path: &Path) -> bool` in `local.rs` using `nix::unistd::access(target, AccessFlags::W_OK)` (falling back to the nearest existing ancestor when `path` does not exist) (`R-10`, `A-9`, `C-3`).
2. **Wayland clipboard MIME interop** (`crates/bower-core/src/register.rs`, `commands/file_cmds.rs`, and the 4 `StubClipboard`s):
   - Keep `Clipboard::copy(&self, text: &str) -> Result<Option<()>>` and add `copy_files(&self, items: &[Location], cut: bool) -> Result<Option<()>>` and `paste_files(&self) -> Result<Option<ClipboardFiles>>` (with default fallback methods or explicit impls on all 4 `StubClipboard`s) (`R-6`).
   - In `WaylandClipboard::copy_files`: format RFC 2483 `\r\n` `file://` URIs and call `wl-copy --type text/uri-list` when `cut == false`, or `"cut\n" + uris` with `wl-copy --type x-special/gnome-copied-files` when `cut == true` (`R-6`, `A-4`, `D-2`).
   - In `WaylandClipboard::paste_files`: run `wl-paste --list-types`; return `Ok(None)` cleanly on `NotFound` or empty-clipboard exit status 1; if `x-special/gnome-copied-files` is listed, read it and parse leading `copy`/`cut` + URIs; else if `text/uri-list` is listed, read it with `cut = false`; else fall back to plain `paste()` with `cut = false`. Pass `cut` through `paste_system` -> `submit_paste` (`R-6`).
3. **Wayland `app_id`, headless guard, CLI `--new-window`/`%U`, `user_dirs`, and non-blocking `ExternalEvent`** (`crates/bower/src/{cli,lib,instance,main}.rs`, `crates/bower-portal/src/boot.rs`, `crates/bower-ui/src/picker/run.rs`, `crates/bower-ui/src/root/{mod,events,render}.rs`):
   - Guard `WAYLAND_DISPLAY` (non-empty) before opening main GUI (`main.rs`, right after `--help`/`--version`) and in `bower-portal/src/boot.rs` *after* D-Bus `Connection::session()` (preserving `portal_hidden_mode_runs_the_boot_entry`) (`R-3`, `A-8`, `D-4`).
   - Set `app_id: Some("org.bower.Bower".into())` in `main.rs::run_window` and `app_id: Some("org.bower.Bower.Picker".into())` in `picker/run.rs` (`R-1`, `A-1`).
   - Extend `cli::Args` with `new_window: bool` and `paths: Vec<PathBuf>` (decoding `file://` URIs via `parse_file_uri`, `R-4`, `A-6`). Update `Instance` with `send_paths` (multi-line framing) and `spawn_acceptor(self, tx)` (sets `listener.set_nonblocking(false)` on a background thread so `incoming()` blocks cleanly without busy-looping, `R-2`, `N-2`, `AG-1`, `D-3`).
   - Bridge `Instance`, `FileManagerRequest`, and `#[cfg(feature = "portal")] PortalRequest` into one `mpsc::Receiver<ExternalEvent>` passed via `WindowHandles.events: Option<mpsc::Receiver<ExternalEvent>>`.
   - Start a once-per-window `window.spawn` loop in `root/render.rs` (only when `events.is_some()`) polling every 50 ms (`A-10`): drain `ExternalEvent` via `Root::handle_external_event` (`root/events.rs`), open tabs / focus file cursor, load parent directory listing before opening properties overlay on `ShowProperties` (so `PropertiesPanel` has metadata), rebuild views, and call `window.activate_window()` (`R-2`, `AG-2`).
   - Parse `$XDG_CONFIG_HOME/user-dirs.dirs` directly in `crates/bower/src/lib.rs::user_dirs()`, spawning `xdg-user-dir` only when the file does not exist (`R-13`, `N-3`).
4. **Native Wayland External Drag-IN & Drag-OUT** (`crates/bower-ui/src/native_drag.rs`, `pane.rs`, `root/drag.rs`, `root/render.rs`):
   - **Drag-OUT**: On pane rows (`pane.rs`), chain `.on_drag(PaneDrag { ... }, |_, _, _, cx| cx.new(|_| Empty))` followed immediately by `.external_drag_payload::<PaneDrag>(...)` (matching GPUI's required order). Export the full marked set (or dragged row) as `ExternalDragPayload::Files(FileDragPaths::new(...))` for local rows, returning `None` for `Scheme::Archive` or `Scheme::Ssh`. When promoting (`Some(...)`), clear `root.drag`, `root.sidebar.drag_leave()`, and `root.drag_suppress_click` because Wayland grabs the pointer and suppresses `MouseUpEvent` (`R-5`, `C-2`, `D-1`).
   - **Drag-IN**: Attach `.on_drop::<ExternalPaths>(...)` on `pane-box` (copies dropped local files into that pane's directory, rejecting archive/SSH targets with a notice) and on `tab-bar` / `tab-chip` (opens dropped directories in new tabs, or parent dir with cursor for files, `R-5`, `A-11`).
5. **Terminal, `.desktop`, portal, `pkexec`, and PID-scoped preview runtime**:
   - `crates/bower-config/src/{config,defaults}.rs` & `crates/bower-core/src/commands/app_cmds.rs`: default `[terminal].command` to `""`; factor pure `resolve_terminal(template, terminal_env, on_path)` checking explicit non-empty/non-`"auto"` config -> `$TERMINAL` -> `["ghostty", "kitty", "alacritty", "wezterm", "foot"]` via `bower_fs::program_on_path` (`R-8`, `A-3`, `C-3`).
   - `assets/org.bower.Bower.desktop`: `DBusActivatable=false` (`R-7`, `A-2`).
   - `crates/bower-portal/src/check.rs` & `scripts/install-file-picker.sh` (install + `run_uninstall`) & `crates/bower/tests/portal_install.rs`: split `XDG_CURRENT_DESKTOP` on `:` and add `PartOf=graphical-session.target` + `After=graphical-session.target` (`R-9`, `A-5`).
   - `crates/bower-portal/src/result.rs` & `service.rs`: compute `"writable"` on `PickerMode::Open` via `locals.iter().all(|at| bower_fs::is_writable(&at.path))` (`R-10`, `A-9`).
   - `crates/bower-fs/src/elevated.rs`: pipe `stderr` in `spawn_helper`, drain up to 4 KiB on a detached reader thread over an `mpsc` channel, and append trimmed stderr in `finish_exchange` on failure/timeout/non-zero exit with a short `recv_timeout` so grandchildren cannot hang exit (`R-11`).
   - `crates/bower-core/src/preview.rs` & `crates/bower-ui/src/root/{preview,mod}.rs`: expose `runtime_root_dir()` (`$XDG_RUNTIME_DIR/bower`) and `runtime_dir()` (`$XDG_RUNTIME_DIR/bower/<pid>`), ensure both dirs exist in `extract_temp` (`Local::create_dir` is non-recursive), clean only dead numeric `<pid>` dirs on startup using `storage.stat(&Location::new_local(format!("/proc/{pid}")))` (`C-3`), and drop `preview_child` before removing the current PID dir in `Root::drop` (`R-12`, `AG-3`, `D-5`).

## Components

| Component | Responsibility | New / changed | Serves |
| --- | --- | --- | --- |
| `Cargo.toml`, `crates/bower-shared/src/uri.rs`, `crates/bower-fs/src/{find,local,lib}.rs` | `parse_file_uri`, `program_on_path`, `is_writable` (`nix` `fs` feature) | changed | R-4, R-6, R-8, R-10, C-3 |
| `crates/bower-core/src/register.rs`, `commands/file_cmds.rs`, `StubClipboard`s | `x-special/gnome-copied-files` + `text/uri-list` copy/paste with `cut` | changed | R-6 |
| `crates/bower-fs/src/elevated.rs` | Bounded `pkexec` stderr capture on helper failure | changed | R-11 |
| `assets/org.bower.Bower.desktop`, `crates/bower-portal/src/check.rs`, `scripts/install-file-picker.sh`, `tests/portal_install.rs` | `DBusActivatable=false`, `:` desktop split, systemd graphical target | changed | R-7, R-9 |
| `crates/bower-core/src/preview.rs`, `crates/bower-ui/src/root/{preview,mod}.rs` | PID-scoped runtime dir, dead-PID startup cleanup, exit cleanup | changed | R-12, AG-3 |
| `crates/bower-config/src/{config,defaults}.rs`, `crates/bower-core/src/commands/app_cmds.rs` | `$TERMINAL` + Wayland terminal auto-detection | changed | R-8 |
| `crates/bower-portal/src/{result,service,boot}.rs`, `crates/bower-ui/src/picker/run.rs` | Dynamic `OpenFile` `writable`, picker `app_id` & `WAYLAND_DISPLAY` guard | changed | R-1, R-3, R-10 |
| `crates/bower/src/{cli,lib,instance,main}.rs` | `--new-window`, `%U`, `user-dirs.dirs`, `Instance` acceptor, main `app_id`, `WAYLAND_DISPLAY` guard, unified `ExternalEvent` bridge | changed | R-1, R-2, R-3, R-4, R-13, N-2, N-3 |
| `crates/bower-ui/src/root/events.rs`, `root/{mod,render}.rs` | Idle-safe `window.spawn` event drain, tab/properties handling, `activate_window()` | new + changed | R-2, N-2, AG-1, AG-2 |
| `crates/bower-ui/src/{native_drag,pane}.rs`, `crates/bower-ui/src/root/{drag,render}.rs` | Native Wayland Drag-IN (`ExternalPaths`) & Drag-OUT (`external_drag_payload`) | changed | R-5, C-2 |

## Data and interfaces

Shared across waves (land in W1 & W2):

```rust
// crates/bower-shared/src/uri.rs (W1-T1)
pub fn parse_file_uri(text: &str) -> std::result::Result<Option<PathBuf>, String>;

// crates/bower-fs/src/lib.rs (W1-T1)
pub fn program_on_path(name: &str) -> bool;
pub fn is_writable(path: &Path) -> bool;

// crates/bower-core/src/register.rs (W1-T2)
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClipboardFiles {
    pub items: Vec<Location>,
    pub skipped: Vec<String>,
    pub cut: bool,
}

pub trait Clipboard {
    fn copy(&self, text: &str) -> Result<Option<()>>;
    fn paste(&self) -> Result<Option<String>>;
    fn copy_files(&self, items: &[Location], cut: bool) -> Result<Option<()>> { /* default */ }
    fn paste_files(&self) -> Result<Option<ClipboardFiles>> { /* default */ }
}

// crates/bower-core/src/preview.rs (W1-T5)
pub fn runtime_root_dir() -> PathBuf; // $XDG_RUNTIME_DIR/bower
pub fn runtime_dir() -> PathBuf;      // $XDG_RUNTIME_DIR/bower/<pid>

// crates/bower-ui/src/root/events.rs (re-exported from bower_ui, W3-T1)
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExternalEvent {
    OpenPaths(Vec<PathBuf>),
    ShowProperties(Vec<PathBuf>),
    Activate,
}
```

## Edge cases and errors

| Case | Behaviour | Serves |
| --- | --- | --- |
| `WAYLAND_DISPLAY` unset or empty (main or picker) | Print clear error to stderr and exit non-zero before `application().run()` (picker checks after D-Bus connect) | R-3, A-8 |
| `--new-window` passed while Bower is running | Skips socket connect/bind; opens independent window without stealing socket | R-4 |
| `Instance` socket receives multiple `%U` paths | Reads all non-empty lines until EOF into `ExternalEvent::OpenPaths` | R-2, R-4 |
| `ShowItemProperties` for path whose parent is not open | Loads/opens parent directory tab first so `PropertiesPanel` has metadata, then opens properties overlay + activates window | R-2 |
| External drag-OUT promoted to Wayland | Clears `Root.drag`, `sidebar.drag_leave()`, and `drag_suppress_click` because Wayland suppresses `MouseUpEvent` | R-5 |
| External drag-OUT from archive or SSH pane | `external_drag_payload` returns `None`; no broken Wayland URI offered | R-5 |
| External drag-IN onto archive or SSH pane | Rejected cleanly with notice; no panic or partial write | R-5 |
| `wl-paste --list-types` exits 1 (empty Wayland clipboard) | Returns `Ok(None)` cleanly without error or redundant `wl-paste` call | R-6 |
| `$TERMINAL` unset and no known terminal on `PATH` | Rejects `app:terminal` with clear message naming `[terminal].command` | R-8 |
| `XDG_CURRENT_DESKTOP="Hyprland:wlroots"` | Checks `hyprland-portals.conf`, then `wlroots-portals.conf`, then `portals.conf` (install, check, and uninstall) | R-9 |
| Two Bower windows running; second exits | Removes only `$XDG_RUNTIME_DIR/bower/<pid2>/` after dropping `preview_child`; first window's preview files stay intact | R-12, AG-3 |
| Missing or malformed `$XDG_CONFIG_HOME/user-dirs.dirs` | Ignores malformed lines; spawns `xdg-user-dir` only when file is absent | R-13, N-3 |

## Mouse support

This feature wires external Wayland drag-and-drop onto existing pane and tab-bar surfaces (`R-5`). All existing internal pointer bindings stay unchanged. No new context-menu row is added because external drag-and-drop is a direct manipulation gesture rather than a menu action.

| Surface | Left | Right | Double | Wheel | Drag |
| --- | --- | --- | --- | --- | --- |
| Pane row (local) | Focus + select (unchanged) | Context menu (unchanged) | Open/enter (unchanged) | Scroll (unchanged) | Internal drag; leaving window promotes to Wayland `text/uri-list` via `external_drag_payload` and clears `Root.drag` (R-5) |
| Pane row (archive / SSH) | Unchanged | Unchanged | Unchanged | Unchanged | Internal/none; `external_drag_payload` returns `None` (R-5) |
| Pane body (external drop target) | Unchanged | Unchanged | Unchanged | Unchanged | Accepts Wayland `ExternalPaths` drop (`on_drop`) → copies dropped local files into that pane's directory (R-5) |
| Tab bar & tab chips (external drop target) | Unchanged | Unchanged | Unchanged | Unchanged | Accepts Wayland `ExternalPaths` drop (`on_drop`) → opens dropped directories (or file parents) in new tabs (R-5, A-11) |

## Decisions

| ID | Decision | Why | Rejected | Serves |
| --- | --- | --- | --- | --- |
| D-1 | Use built-in `gpui-pre 0.3.15` `on_drop::<ExternalPaths>` and `external_drag_payload` | Already implemented for Wayland (`wl_data_device`/`wl_data_source`) and headless-testable with zero crate changes | Patching or upgrading `gpui-kit` | R-5, C-2 |
| D-2 | Write `x-special/gnome-copied-files` when `cut == true` and `text/uri-list` (`\r\n`) when `cut == false`, probing `--list-types` on paste | `wl-copy` holds one MIME type per invocation; gives cut interop with GTK/Qt/Electron and universal copy interop with browsers/apps | Always writing plain text without `--type` | R-6, A-4 |
| D-3 | Background thread for `Instance` socket acceptor (`set_nonblocking(false)` + `incoming()`) feeding `mpsc::Sender<ExternalEvent>` | Avoids 200 ms UI-thread sleep and 100% CPU `WouldBlock` busy-loop while unifying socket, `FileManager1`, and `Application` events | Polling `accept_one()` directly inside GPUI tick | R-2, N-2, AG-1 |
| D-4 | Check `WAYLAND_DISPLAY` before booting GPUI (after D-Bus connect in `bower-portal`) | Zero extra dependencies, instant failure in headless/TTY/SSH environments, preserves portal D-Bus error test | Calling `wl_display_connect` via FFI | R-3, A-8 |
| D-5 | Scope preview runtime dir to `$XDG_RUNTIME_DIR/bower/<pid>/` and check `/proc/<pid>` via `storage.stat` | Standard Linux PID-liveness check compliant with `C-3` (`clippy.toml` disallows `std::fs` in `bower-ui`) | Deleting all of `$XDG_RUNTIME_DIR/bower/` on every start | R-12, AG-3, C-3 |
| D-6 | Use `window.spawn` 50 ms poll loop for `ExternalEvent` when receiver is `Some` | `Root::tick_tasks` stops when idle and has no `&mut Window`; `window.spawn` wakes idle windows and calls `window.activate_window()` | Polling inside `tick_tasks()` | R-2, N-2, A-10 |

## Testing

| Requirement | How it is proven | Command or check |
| --- | --- | --- |
| R-1, R-2, R-3, R-4, R-13 | Unit tests in `bower` (`cli`, `instance`, `lib` `user_dirs`, headless guard) + `bower-ui` (`events` tests) + live Hyprland check | `cargo test -p bower -p bower-ui -- cli instance user_dirs events` |
| R-5 | Headless GPUI pointer/drag tests in `bower-ui` using `on_drop::<ExternalPaths>` and `external_drag_files` test hook | `cargo test -p bower-ui -- drag native_drag` |
| R-6, R-8 | Unit tests in `bower-core` (`register.rs` MIME parse/format, `app_cmds.rs` pure `resolve_terminal`) and `bower-config` | `cargo test -p bower-config -p bower-core -- register file_cmds terminal app` |
| R-7, R-9, R-10 | Unit tests in `bower-portal` (`check.rs`, `result.rs`, `service.rs`), `bower` (`portal_install`), `bash -n`, `desktop-file-validate` | `cargo test -p bower-portal && cargo test -p bower --test portal_install && bash -n scripts/install-file-picker.sh` |
| R-11 | Unit test in `bower-fs` (`elevated.rs` stderr capture on failing helper) | `cargo test -p bower-fs -- elevated` |
| R-12 | Unit tests in `bower-core` & `bower-ui` (`preview` PID dir, stale-PID cleanup, exit cleanup) | `cargo test -p bower-core -p bower-ui -- preview` |
| N-1 | Full workspace gate including `--no-default-features` check | `cargo test --workspace && cargo check -p bower --no-default-features && cargo clippy --workspace --all-targets -- -D warnings && cargo fmt --all -- --check && cargo deny check` |

## Risks

| Risk | Mitigation |
| --- | --- |
| `wl-copy` only offers one MIME type per invocation (`--type`) | Copy writes `text/uri-list` (universal); cut writes `x-special/gnome-copied-files` (preserves cut semantics). Paste probes `--list-types` for both plus plain-text fallback. |
| `pkexec` grandchild keeps stderr pipe open on timeout | Drain stderr up to 4 KiB on a detached thread with a 100 ms `recv_timeout` in `finish_exchange` so timeout cleanup never hangs. |
| Existing `config.toml` files have `command = "foot"` written by old defaults | Treat explicit `"foot"` in an existing file as user config; only auto-detect when `command` is empty or `"auto"` (and default newly written `config.toml` to `""`). |
| Wayland external drag-OUT suppresses `MouseUpEvent` | Clear `Root.drag`, `sidebar.drag_leave()`, and `drag_suppress_click` inside `external_drag_payload` when promoting. |

## Wave order

W1 → W2 → W3 → W4 → W5.
- **W1** (5 parallel tasks) lands shared URI/FS helpers (`parse_file_uri`, `program_on_path`, `is_writable`), clipboard MIME interop, `pkexec` stderr capture, `.desktop` + portal `:` split + systemd target, and PID-scoped preview dir in `bower-core`.
- **W2** (5 parallel tasks, depends on W1) lands `$TERMINAL` auto-detection, portal `OpenFile` dynamic `writable` + picker `app_id`/guard, CLI `--new-window`/`%U` + `user-dirs.dirs` + `Instance` acceptor, PID-scoped preview cleanup in `bower-ui`, and `native_drag.rs` SSH/helper updates.
- **W3** (1 task, depends on W2) wires main `app_id`, `WAYLAND_DISPLAY` guard, unified `ExternalEvent` bridge in `main.rs`, and idle-safe `window.spawn` event handling + `activate_window()` in `bower-ui`.
- **W4** (1 task, depends on W3) wires native Wayland Drag-IN (`ExternalPaths`) and Drag-OUT (`external_drag_payload`) on pane rows, pane body, and tab bar, with headless GPUI drag tests.
- **W5** (1 task, depends on W4) runs the full workspace verification gate (`N-1`), `--no-default-features` check, `desktop-file-validate`, `bash -n`, and updates feature status.
