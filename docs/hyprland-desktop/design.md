# hyprland-desktop: design

This feature wires Bower's existing Wayland/D-Bus/single-instance plumbing into the live GPUI window, sets distinct Wayland `app_id`s, enables native `gpui-pre` external Drag-IN and Drag-OUT, adds Wayland clipboard MIME interop (`x-special/gnome-copied-files` + `text/uri-list`), and fixes Hyprland startup/portal/terminal/`pkexec`/preview-temp edge cases. It requires zero new dependencies and zero `gpui-kit` patches.

## Current state

- `crates/bower/src/main.rs`:
  - L101-112 binds `_bound` (`Instance`), `_received` (`FileManagerRequest`), and `_portal_received` (`PortalRequest`) and never passes them to `run_window` (`L138`).
  - L550-571 `run_window` leaves `WindowOptions.app_id: None` and does not check `WAYLAND_DISPLAY` before booting GPUI.
- `crates/bower-ui/src/picker/run.rs` (L157-170): picker `WindowOptions` leaves `app_id: None`.
- `crates/bower/src/instance.rs` (L68-82): `Instance::accept_one` sleeps in a 5 ms loop up to 200 ms.
- `crates/bower/src/cli.rs`: accepts at most one path, no `--new-window`, and does not decode `file://` URIs despite `Exec=bower %U`.
- `crates/bower/src/lib.rs` (L49-70): `user_dirs()` spawns 4 sequential `xdg-user-dir` subprocesses on every boot.
- `crates/bower-ui/src/native_drag.rs`: unused outside tests; stale doc comment says `gpui-kit` lacks a native drag hook, whereas `gpui-pre-0.3.15` already exposes `on_drop::<ExternalPaths>` and `external_drag_payload` -> `ExternalDragPayload::Files(FileDragPaths)`.
- `crates/bower-core/src/register.rs` (L200-237) & `crates/bower-core/src/commands/file_cmds.rs` (L67-96, L758-808): `WaylandClipboard` invokes `wl-copy` / `wl-paste` with `&[]` (plain text only, no `cut` flag).
- `crates/bower-config/src/config.rs` (L256-270) & `crates/bower-core/src/commands/app_cmds.rs` (L106-127): `[terminal].command` defaults to `"foot"` and ignores `$TERMINAL`.
- `assets/org.bower.Bower.desktop` (L11): declares `DBusActivatable=true` with no `org.bower.Bower.service`.
- `crates/bower-portal/src/check.rs` (L58-87) & `scripts/install-file-picker.sh` (L22-37, L152-169): `XDG_CURRENT_DESKTOP` is lowercased without splitting on `:`, and `bower-portal.service` lacks `PartOf`/`After=graphical-session.target`.
- `crates/bower-portal/src/result.rs` (L76): `accepted_map` hardcodes `"writable": false` on `PickerMode::Open`.
- `crates/bower-fs/src/elevated.rs` (L441-484): `spawn_helper` sets `stderr(Stdio::null())`.
- `crates/bower-ui/src/root/preview.rs` (L137-147): `clear_preview_runtime` deletes everything under `$XDG_RUNTIME_DIR/bower/` on every start.

## Approach

1. **Wayland `app_id`, headless guard, and `--new-window` / `%U` CLI** (`crates/bower/src/cli.rs`, `main.rs`, `crates/bower-ui/src/picker/run.rs`):
   - Check `std::env::var_os("WAYLAND_DISPLAY")` (non-empty) before opening a GUI window; print a clear error to stderr and exit 1 if absent (`R-3`).
   - Add `--new-window` to `cli::Args` (`R-4`); when set, skip `bind_or_forward` and open a fresh window. Decode `file://` URIs via `bower_shared::uri` (or `percent_decode`) and accept multiple `%U` paths (`Vec<PathBuf>`, `A-6`).
   - Set `app_id: Some("org.bower.Bower".into())` in `main.rs::run_window` and `app_id: Some("org.bower.Bower.Picker".into())` in `picker/run.rs` (`R-1`, `A-1`).
2. **Non-blocking single-instance & D-Bus handoff** (`crates/bower/src/instance.rs`, `main.rs`, `crates/bower-ui/src/root/`):
   - Add an `ExternalEvent` enum (`OpenPaths(Vec<PathBuf>)`, `ShowProperties(Vec<PathBuf>)`, `Activate`) and an `mpsc::Receiver<ExternalEvent>` passed into `WindowHandles` (`R-2`, `N-2`).
   - Spawn one background acceptor thread for `Instance` (using blocking `UnixListener::incoming` or short non-UI loop) and forward `_received` (`FileManager1`) and `_portal_received` (`org.freedesktop.Application`) into the unified `ExternalEvent` channel (`AG-1`).
   - Drain `ExternalEvent` in `Root::tick` (`root/tick.rs`): open paths in new tab(s) (or focus/cursor on a file path), open properties overlay when `ShowProperties`, and call `window.activate_window()` (which uses `xdg_activation_v1` now that `app_id` is set, `R-2`, `AG-2`).
3. **Native Wayland External Drag-IN & Drag-OUT** (`crates/bower-ui/src/native_drag.rs`, `crates/bower-ui/src/root/drag.rs`, `render.rs`, `pane.rs`):
   - **Drag-IN**: Attach `.on_drop::<ExternalPaths>(...)` on the pane container and tab bar in `root/render.rs` / `drag.rs`. Convert local `ExternalPaths` into a copy `Plan` targeting the focused/hovered pane directory (rejecting archive/SSH targets via existing plan checks) (`R-5`).
   - **Drag-OUT**: Attach `.external_drag_payload::<PaneDrag>(...)` alongside `.on_drag` on pane rows (`root/drag.rs` / `pane.rs`). Return `Some(ExternalDragPayload::Files(FileDragPaths::new(...)))` for local paths (marking dirs vs files), and `None` for archive or SSH rows (`R-5`, `C-2`). Update `native_drag.rs` doc comments and reuse its local-only filter helper.
4. **Wayland Clipboard MIME interop** (`crates/bower-core/src/register.rs`, `crates/bower-core/src/commands/file_cmds.rs`):
   - Extend `Clipboard` trait with `copy_files(&self, paths: &[Location], cut: bool)` and `paste_files(&self) -> Result<Option<(Vec<Location>, bool)>>` (keeping `copy`/`paste` for plain text) (`R-6`).
   - In `WaylandClipboard::copy_files`, format `x-special/gnome-copied-files` (`"copy\nfile://..."` or `"cut\nfile://..."` with RFC 2483 `\r\n` or `\n`) and invoke `wl-copy --type x-special/gnome-copied-files` (or `text/uri-list` when `cut == false` if preferred — see `D-2`) (`R-6`).
   - In `WaylandClipboard::paste_files`, probe `wl-paste --list-types`: if `x-special/gnome-copied-files` is offered, read it and parse the leading `copy`/`cut` line + `file://` URIs; else if `text/uri-list` is offered, read `--type text/uri-list` with `cut = false`; else fall back to `wl-paste` plain text (`R-6`, `A-4`).
   - Wire `FilePaste` (`file_cmds.rs`) to pass the parsed `cut` boolean from `paste_files` into `submit_paste(cx, items, cut, target)`.
5. **Terminal resolution, `.desktop`, portal, `pkexec`, preview runtime, `user_dirs`** (disjoint small fixes):
   - `assets/org.bower.Bower.desktop`: change `DBusActivatable=true` -> `DBusActivatable=false` (`R-7`, `A-2`).
   - `crates/bower-config/src/config.rs` & `crates/bower-core/src/commands/app_cmds.rs`: default `[terminal].command` to `""` (empty = auto-resolve); resolve explicit config first, else `$TERMINAL`, else first found on `PATH` from `["ghostty", "kitty", "alacritty", "wezterm", "foot"]` (`R-8`, `A-3`).
   - `crates/bower-portal/src/check.rs` & `scripts/install-file-picker.sh`: split `XDG_CURRENT_DESKTOP` on `:` and check each lowercased token in order for `<token>-portals.conf` before falling back to `portals.conf`; add `PartOf=graphical-session.target` and `After=graphical-session.target` to `bower-portal.service` (`R-9`).
   - `crates/bower-portal/src/result.rs`: compute `"writable"` on `PickerMode::Open` by checking whether every selected path (or its parent if missing) is writable instead of hardcoding `false` (`R-10`).
   - `crates/bower-fs/src/elevated.rs`: capture `stderr(Stdio::piped())` in `spawn_helper` and include bounded stderr text (e.g. up to 512 bytes) in the error message when helper spawn/exit fails (`R-11`).
   - `crates/bower-ui/src/root/preview.rs` & `crates/bower-core/src/preview.rs`: scope runtime preview temp files to `$XDG_RUNTIME_DIR/bower/<pid>/`; on startup remove only stale numeric `<pid>` subdirectories whose `/proc/<pid>` does not exist, and on exit remove the current PID's subdirectory (`R-12`, `AG-3`).
   - `crates/bower/src/lib.rs`: parse `$XDG_CONFIG_HOME/user-dirs.dirs` (`XDG_<KEY>_DIR="$HOME/..."`) directly in Rust, falling back to `xdg-user-dir` only when the file is absent (`R-13`, `N-3`).

## Components

| Component | Responsibility | New / changed | Serves |
| --- | --- | --- | --- |
| `crates/bower/src/cli.rs` | `--new-window` flag, `file://` URI decoding, multi-path `%U` | changed | R-4 |
| `crates/bower/src/instance.rs` | Non-UI background acceptor forwarding to `mpsc::Sender` | changed | R-2, N-2 |
| `crates/bower/src/main.rs` | `WAYLAND_DISPLAY` guard, `app_id`, unified `ExternalEvent` channel | changed | R-1, R-2, R-3, R-4 |
| `crates/bower/src/lib.rs` | Parse `user-dirs.dirs` without spawning `xdg-user-dir` | changed | R-13, N-3 |
| `crates/bower-ui/src/picker/run.rs` | Set picker `app_id = "org.bower.Bower.Picker"` | changed | R-1 |
| `crates/bower-ui/src/root/mod.rs`, `tick.rs`, `drag.rs`, `render.rs` | Drain `ExternalEvent` + `activate_window()`, wire `ExternalPaths` Drag-IN & `external_drag_payload` Drag-OUT | changed | R-2, R-5 |
| `crates/bower-ui/src/native_drag.rs` | Local-only external drag helper + updated docs | changed | R-5 |
| `crates/bower-core/src/register.rs`, `commands/file_cmds.rs` | `x-special/gnome-copied-files` + `text/uri-list` copy/paste with `cut` | changed | R-6 |
| `crates/bower-config/src/config.rs`, `crates/bower-core/src/commands/app_cmds.rs` | `$TERMINAL` + Wayland terminal auto-detection | changed | R-8 |
| `assets/org.bower.Bower.desktop` | `DBusActivatable=false` | changed | R-7 |
| `crates/bower-portal/src/check.rs`, `result.rs`, `scripts/install-file-picker.sh` | `:` desktop split, systemd graphical target, `OpenFile` `writable` | changed | R-9, R-10 |
| `crates/bower-fs/src/elevated.rs` | Capture `pkexec` stderr on failure | changed | R-11 |
| `crates/bower-core/src/preview.rs`, `crates/bower-ui/src/root/preview.rs` | PID-scoped runtime dir + stale-PID cleanup | changed | R-12, AG-3 |

## Data and interfaces

Shared across waves (land in W1):

```rust
// crates/bower-ui/src/root/mod.rs (or bower-core)
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExternalEvent {
    OpenPaths(Vec<PathBuf>),
    ShowProperties(Vec<PathBuf>),
    Activate,
}

// crates/bower-core/src/register.rs
pub struct ClipboardFiles {
    pub items: Vec<Location>,
    pub cut: bool,
}

pub trait Clipboard {
    fn copy(&self, text: &str) -> Result<()>;
    fn paste(&self) -> Result<Option<String>>;
    fn copy_files(&self, items: &[Location], cut: bool) -> Result<()>;
    fn paste_files(&self) -> Result<Option<ClipboardFiles>>;
}
```

## Edge cases and errors

| Case | Behaviour | Serves |
| --- | --- | --- |
| `WAYLAND_DISPLAY` unset or empty | Print clear error to stderr and exit non-zero before `Application::new()` | R-3 |
| `--new-window` passed while Bower is running | Skips socket connect/bind; opens independent window without stealing socket | R-4 |
| External drag-OUT started from archive or SSH pane | `external_drag_payload` returns `None`; no broken Wayland URI offered | R-5 |
| External drag-IN dropped onto archive or SSH pane | Rejected cleanly with notice; no panic or partial write | R-5 |
| `wl-paste --list-types` returns neither file MIME type | Falls back to plain `wl-paste` URI parsing, then empty | R-6 |
| `$TERMINAL` unset and no known terminal on `PATH` | Rejects `app:terminal` with clear message naming `[terminal].command` | R-8 |
| `XDG_CURRENT_DESKTOP="Hyprland:wlroots"` | Checks `hyprland-portals.conf`, then `wlroots-portals.conf`, then `portals.conf` | R-9 |
| Two Bower windows running; second exits | Removes only `$XDG_RUNTIME_DIR/bower/<pid2>/`; first window's preview files stay intact | R-12, AG-3 |
| Missing or malformed `$XDG_CONFIG_HOME/user-dirs.dirs` | Ignores malformed lines; falls back cleanly without crashing | R-13 |

## Mouse support

This feature wires external Wayland drag-and-drop onto existing pane and tab-bar surfaces (`R-5`). All existing internal pointer bindings stay unchanged.

| Surface | Left | Right | Double | Wheel | Drag |
| --- | --- | --- | --- | --- | --- |
| Pane row (local) | Focus + select (unchanged) | Context menu (unchanged) | Open/enter (unchanged) | Scroll (unchanged) | Internal drag; leaving window promotes to Wayland `text/uri-list` via `external_drag_payload` (R-5) |
| Pane row (archive / SSH) | Unchanged | Unchanged | Unchanged | Unchanged | Internal/none; `external_drag_payload` returns `None` (R-5) |
| Pane body (external drop target) | Unchanged | Unchanged | Unchanged | Unchanged | Accepts Wayland `ExternalPaths` drop (`on_drop`) → copies dropped local files into pane directory (R-5) |
| Tab bar (external drop target) | Unchanged | Unchanged | Unchanged | Unchanged | Accepts Wayland `ExternalPaths` drop (`on_drop`) → opens dropped directories in new tabs (R-5) |

## Decisions

| ID | Decision | Why | Rejected | Serves |
| --- | --- | --- | --- | --- |
| D-1 | Use built-in `gpui-pre 0.3.15` `on_drop::<ExternalPaths>` and `external_drag_payload` | Already implemented for Wayland (`wl_data_device`/`wl_data_source`) and headless-testable with zero crate changes | Patching or upgrading `gpui-kit` | R-5, C-2 |
| D-2 | Write `x-special/gnome-copied-files` on `copy_files` when `cut == true` and `text/uri-list` (or `gnome-copied-files`) on `copy`, probing `--list-types` on paste | Preserves copy/cut interop with GTK/Electron/Dolphin/Nautilus while still working with `text/uri-list`-only consumers | Always writing plain text without `--type` | R-6 |
| D-3 | Background thread for `Instance` socket acceptor feeding `mpsc::Sender<ExternalEvent>` | Avoids 200 ms UI-thread sleep (`accept_one`) and unifies socket, `FileManager1`, and `Application` events in one `Root::tick` drain | Polling `accept_one()` directly inside GPUI tick | R-2, N-2, AG-1 |
| D-4 | Check `WAYLAND_DISPLAY` before booting GPUI instead of probing Wayland socket manually | Zero extra dependencies, instant failure in headless/TTY/SSH environments | Calling `wl_display_connect` via FFI | R-3 |
| D-5 | Scope preview runtime dir to `$XDG_RUNTIME_DIR/bower/<pid>/` and check `/proc/<pid>` for stale cleanup | Standard Linux PID-liveness check with zero dependencies; prevents cross-instance deletion | Deleting all of `$XDG_RUNTIME_DIR/bower/` on every start | R-12, AG-3 |

## Testing

| Requirement | How it is proven | Command or check |
| --- | --- | --- |
| R-1, R-2, R-3, R-4, R-13 | Unit tests in `bower` (`cli`, `instance`, `lib` `user_dirs` parser, headless check) + live Hyprland check | `cargo test -p bower` |
| R-5 | Headless GPUI tests in `bower-ui` using `on_drop::<ExternalPaths>` and `external_drag_files` test hook | `cargo test -p bower-ui -- drag` |
| R-6, R-8 | Unit tests in `bower-core` (`register.rs` MIME parse/format with fake clipboard, `app_cmds.rs` `$TERMINAL` resolution) | `cargo test -p bower-core -- register app` |
| R-9, R-10 | Unit tests in `bower-portal` (`check.rs` colon-separated `XDG_CURRENT_DESKTOP`, `result.rs` `writable` check) + `bash -n scripts/install-file-picker.sh` | `cargo test -p bower-portal` |
| R-11 | Unit test in `bower-fs` (`elevated.rs` stderr capture on failing helper) | `cargo test -p bower-fs -- elevated` |
| R-12 | Unit tests in `bower-core`/`bower-ui` (`preview` PID dir & stale-PID cleanup) | `cargo test -p bower-core -p bower-ui -- preview` |
| N-1 | Full workspace gate + `codescan` diff/secrets | `cargo test --workspace && cargo clippy --workspace --all-targets -- -D warnings && cargo fmt --all -- --check && cargo deny check` |

## Risks

| Risk | Mitigation |
| --- | --- |
| `wl-copy` only offers one MIME type per invocation (`--type`) | When copying (`cut == false`), `text/uri-list` is universally accepted by browsers/Discord/file managers; when cutting (`cut == true`), `x-special/gnome-copied-files` carries cut semantics for GTK/Electron/Qt file managers. Document clearly and test both in `register.rs`. |
| `ExternalEvent` receiver polling frequency in `Root::tick` | Drain in existing periodic tick (already ~50 ms for task/search polling); zero extra timer overhead. |
| Existing `config.toml` files have `command = "foot"` written by old defaults | Treat explicit `"foot"` in an existing file as user config; only auto-detect when `command` is empty or `"auto"` (and default newly written `config.toml` to `""` / `"auto"`). |

## Wave order

W1 → W2 → W3 → W4.
- **W1** lands independent foundational changes across disjoint crates: clipboard MIME (`bower-core/src/register.rs`, `file_cmds.rs`), `$TERMINAL` resolution (`bower-config`, `app_cmds.rs`), portal `:` split + `writable` + `.desktop` (`bower-portal`, `assets/`, `scripts/`), `pkexec` stderr (`bower-fs/src/elevated.rs`), and PID-scoped preview runtime (`bower-core/src/preview.rs`).
- **W2** lands CLI `--new-window`/`%U`, `user-dirs.dirs` parser, headless guard, `Instance` background acceptor, `ExternalEvent` type, and `app_id` on main + picker (`bower/src/*`, `bower-ui/src/picker/run.rs`, `bower-ui/src/root/mod.rs` + `preview.rs`).
- **W3** wires `ExternalEvent` draining + `activate_window()` in `Root::tick` and native Wayland Drag-IN / Drag-OUT in `bower-ui/src/native_drag.rs` + `root/drag.rs` + `render.rs`, with headless GPUI pointer/drag tests.
- **W4** runs the full workspace verification gate (`N-1`), `desktop-file-validate`, `bash -n scripts/install-file-picker.sh`, and updates `docs/hyprland-desktop/` status.
