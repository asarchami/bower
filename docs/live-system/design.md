# live-system: design

This feature replaces Bower's `Local::{watch, mounts, free_space}` stubs with real Linux implementations (`notify`, `/proc/self/mounts` + UDisks2 D-Bus signals, `nix::sys::statvfs`), adds sidebar mount context-menu actions (`Mount`/`Unmount`/`Eject`), surfaces disk space and `Listing.truncated` in `StatusView`, wires `bower-config::Reloader` and ten previously unwired `config.toml` keys into `Root`, moves local `read_dir` off the UI thread, and feeds detected MIME types into `[opener]`. It adds zero new external crates.

## Current state

- `crates/bower-fs/src/storage.rs` (L47-95, L270-275): defines `WatchEvent::{Changed(Location), Rescan, Lost}`, `WatchSink`, `WatcherHandle`, `Mount { at, name, free }`, and `Storage::{free_space, mounts, watch}`.
- `crates/bower-fs/src/local.rs` (L21, L238-251): `READ_CAP = 100_000`; `free_space`, `mounts`, and `watch` return `ErrorKind::NotSupported`. `crates/bower-fs/Cargo.toml` already has `nix` (`user`, `fs`) and `zbus`, but not `notify.workspace = true` (already in root `Cargo.toml:34`).
- `crates/bower-fs/src/device.rs` (L43-65): already implements UDisks2 `mount`, `unmount`, `eject` via `zbus::blocking::Connection::system()`.
- `crates/bower-core/src/sidebar.rs` (L152-158, L319-341): `mount_places` maps `Mount` -> `Place { icon: "mount", kind: PlaceKind::Fixed }`; `load_into` replaces `Fixed` rows and keeps `Server` + `Favorite`, **dropping `FavoriteFile` / `FavoriteFilesMore`**.
- `crates/bower-ui/src/menu.rs` (L497-506, L598-605) & `crates/bower-core/src/commands/operation_cmds.rs` (L395-472): `DeviceMount`/`DeviceUnmount`/`DeviceEject` already exist and read `sidebar.current()` when `FocusId::Sidebar`; `menu.rs` restricts `is_mount_place` to `sidebar:goto` only (`docs/mouse/design.md` D-184).
- `crates/bower-core/src/state.rs` (L73-84, L389-424) & `crates/bower-ui/src/status.rs` (L24-155): `StatusInfo`/`StatusFields` have no `free_space`, `total_space`, or `truncated` field.
- `crates/bower-config/src/reload.rs`: `Reloader` (`ArcSwap<Loaded>`, `DEBOUNCE = 200ms`, `ReloadEvent::{Applied, Failed}`, `reload::watch`) is implemented but completely unwired.
- `crates/bower/src/main.rs` (L568-609, L699-729), `crates/bower-core/src/layout.rs` (L208-230), `crates/bower-ui/src/root/render.rs` (L32 `SIDEBAR_SHARE = 0.18`), `crates/bower-fs/src/elevated.rs` (L37), `crates/bower-fs/src/undo.rs` (L26), `crates/bower-core/src/commands/nav_cmds.rs` (L222-254, L316-339): ten `config.toml` keys are parsed into `settings.config` and then dropped; `open_entry` passes `None` as MIME to `opener::resolve`.
- `crates/bower-ui/src/root/root_mode.rs` (L58-193, L391-403) & `root/commands.rs` (L212-214): already runs `read_dir` on a background thread (`read_slot`, `read_generation`, `read_pending`, `window.on_next_frame`) for root-mode panes only; regular local navigations call `storage.read_dir` synchronously on the UI thread.
- `crates/bower/src/lib.rs` (L257-305) & `crates/bower-ui/src/picker/run.rs` (L60-69, L134-174): picker loads mounts once at startup into `PickerRunConfig.places`.

## Approach

1. **`bower-fs` live primitives & MIME detection** (`crates/bower-fs/Cargo.toml`, `src/{storage,local,device,mime,undo,lib}.rs`):
   - Add `notify.workspace = true` to `crates/bower-fs/Cargo.toml`.
   - Add `DiskSpace { pub free: u64, pub total: u64 }` and `Storage::disk_space(&self, at: &Location) -> Result<Option<DiskSpace>>` (default `Ok(None)`) in `storage.rs`, explicitly delegated through `Router` and `ElevatedRouter` (so default `Ok(None)` never swallows local disk space) (`R-4`, `A-1`).
   - Implement `Local::disk_space` and `Local::free_space` using `nix::sys::statvfs::statvfs(&at.path)` (`free = blocks_available * fragment_size`, `total = blocks * fragment_size`) (`R-4`).
   - Implement `Local::mounts` by parsing `/proc/self/mounts`, filtering out pseudo-filesystems (`proc`, `sysfs`, `tmpfs`, `devtmpfs`, `cgroup2`, `overlay`, `squashfs`, `devpts`, `mqueue`, `hugetlbfs`, `fuse.portal`, `autofs`, `tracefs`, `securityfs`, `pstore`, `efivarfs`, `bpf`, `debugfs`, `ramfs`), deduplicating mount points, and populating `Mount { at, name, free }` (`R-2`, `A-2`).
   - Add `device::watch_mounts(sink: impl Fn() + Send + Sync + 'static) -> Result<WatcherHandle>` in `device.rs`: probe UDisks2 availability (`NameHasOwner` / `GetManagedObjects`) first so minimal/container setups return `Err(NotSupported)`, then use `zbus::blocking::MessageIterator::for_match_rule` on `path_namespace("/org/freedesktop/UDisks2")` + `sender("org.freedesktop.UDisks2")` to catch `InterfacesAdded`, `InterfacesRemoved`, and child `PropertiesChanged`; on `WatcherHandle` drop, call `conn.close()` then `thread.join()` (never `graceful_shutdown()`, which deadlocks while `MessageIterator` is live) (`R-2`, `N-2`).
   - Implement `Local::watch(&self, at, sink)` using `notify::recommended_watcher` in `RecursiveMode::NonRecursive`, mapping create/modify/remove/rename events to `WatchEvent::Changed(at)` and `Rescan`/errors to `WatchEvent::Rescan` / `WatchEvent::Lost` (`R-1`).
   - Add `crates/bower-fs/src/mime.rs` (`detect_mime(path: &Path, allow_subprocess_fallback: bool) -> Option<String>`): parse `/usr/share/mime/globs2` once via `OnceLock`, match filename/extension by glob weight, and fall back to `xdg-mime query filetype` (bounded 1 s timeout) only when `allow_subprocess_fallback` is true and globs2 has no match (`R-9`, `N-3`, `A-5`, `C-2`, `C-3`).
   - Add `Journal::load_with_limits(state_home: Option<PathBuf>, max_records: usize, max_age_days: u64)` in `undo.rs` (using saturating `i64` arithmetic; keeping `Journal::load` delegating to `100` / `30`) and `ElevatedStorage::with_timeout(timeout: Option<Duration>) -> Self` in `elevated.rs` so all 5 production call sites share one constructor (`R-6`).
2. **Core state, sidebar, config keys, and `[opener]` MIME** (`crates/bower-core/src/{state,sidebar,layout,command,undo,commands/*}.rs`):
   - Extend `StatusInfo` (`state.rs`) with `pub free_space: Option<u64>`, `pub total_space: Option<u64>`, and `pub truncated: bool`; set `truncated` from `pane.listing.truncated` (`R-4`, `R-7`).
   - Fix `sidebar::load_into` (`sidebar.rs`) to call `sync_favorite_files(state)` before clamping cursor so `PlaceKind::FavoriteFile` and `PlaceKind::FavoriteFilesMore` survive mount refreshes (`R-2`, `AG-1`).
   - Add `PaneDefaults { show_hidden: bool, sort: SortKey, reverse: bool }` (with `SortName -> SortKey` conversion) and `RuntimeConfig` on `AppState` (`pane_defaults`, `confirm_delete`, `elevation_enabled`, `elevation_timeout_seconds`, `extract_beside`, `undo_limit`), defaulting to `Config::default()` so all 11 `CmdCtx` construction sites stay unchanged (`R-6`, `A-8`).
   - Wire `confirm_delete` into `FileTrash` (`file_cmds.rs`) and `FileDelete` (`ssh_cmds.rs`) (`Always` / `Big >= 100 MiB` using cached pane `Entry.size` without blocking on SSH / `Never`, `A-4`); wire `elevation_enabled` + `elevation_timeout_seconds` into `PaneElevate` (`nav_cmds.rs`), `metadata_storage` (`metadata_cmds.rs`), `undo_step_storage` (`undo_cmds.rs`), and `Root` retry/probe paths; wire `extract_beside` via `extract_target_with(at, extract_beside)` (keeping 1-arg `extract_target(at)` wrapper for tests, `A-3`); wire `undo_limit` into `UndoState::load_with_limits` (`undo.rs`, `state.rs`).
   - Wire `bower_fs::mime::detect_mime` into `open_entry` (`nav_cmds.rs`) before `opener::resolve(cx.opener_rules, suffix, mime.as_deref())` (`R-9`).
3. **UI surfaces: mount context menu, `StatusView`, live watchers, hot-reload, and async local `read_dir`** (`crates/bower-ui/src/{menu,status,dispatch,picker/*,root/*}.rs`, `crates/bower/src/{main,lib,session}.rs`):
   - **Mount context menu** (`menu.rs`): when `MenuTarget::SidebarFixed` and `context.is_mount_place`, include `"sidebar:goto"` (`Open`), `"device:mount"` (`Mount`), `"device:unmount"` (`Unmount`), and `"device:eject"` (`Eject`) (`R-3`).
   - **`StatusView`** (`status.rs`): conditionally append formatted free/total disk space (e.g., `"42.1 GiB / 512 GiB free"`) when `free_space` is `Some` and a `"truncated (100k+)"` badge when `truncated == true` (keeping the 9-field baseline when both are absent so existing tests stay green) (`R-4`, `R-7`).
   - **Live FS watch, UDisks2 mounts, and `Reloader` hot-reload** (`main.rs`, `root/{events,mod,render}.rs`, `dispatch.rs`, `picker/{run,view,model}.rs`, `bower-portal/src/boot.rs`):
     - Extend `ExternalEvent` with `FsChanged(Location)`, `MountsChanged`, `ConfigReloaded(Box<Loaded>)`, and `ConfigReloadFailed(String)`.
     - Maintain per-visible-pane `WatcherHandle`s on `Root` (debounced at 150 ms, ignoring `ErrorKind::NotSupported` on archive/elevated panes) that send `ExternalEvent::FsChanged(dir)` and trigger async reload of matching panes while preserving cursor/marks (`R-1`, `N-2`).
     - Start `device::watch_mounts` in `main.rs` and in `bower-portal/src/boot.rs`: store `Entity<PickerView>` in `PickerRunner`'s `WindowEntry` and add `PickerRequestMessage::RefreshPlaces(Vec<Place>)` so open picker windows and `config.places` refresh live on hotplug (`R-2`). On `MountsChanged` in `Root`, re-read `storage.mounts()` off the UI thread and update `state.sidebar` via `sidebar::load_into` (`AG-1`).
     - Start `bower_config::reload::watch` in `main.rs` forwarding `Applied` -> `ConfigReloaded(reloader.current())` and `Failed(err)` -> `ConfigReloadFailed(err.to_string())` (`R-5`, `AG-2`). On `ConfigReloaded`, update `Root.theme`, reset `hover_token_set = false` so `set_hover_tokens` re-applies `gpui-component` tokens, swap `dispatcher.bindings` + `hints.refresh(&bindings)`, update `sidebar_share` (`general.ratio[0]`), `state.linemode`, `state.config` (`A-6`), `opener_rules`, `terminal_template`, `shell_template`, `preview`, `search_*`, and `favorites` prompts. On `ConfigReloadFailed`, push an error `Notice` without mutating live config (`AG-2`).
     - Replace hardcoded `SIDEBAR_SHARE = 0.18` in `root/render.rs` with `self.sidebar_share` initialized from `config.general.ratio[0]` (`R-6`).
     - Pass `elevation.timeout_seconds` (`0` -> `None`, else `Some(Duration::from_secs(s))`) to `ElevatedStorage::with_timeout` when `elevation.enabled` is true (`R-6`).
   - **Off-UI-thread local `read_dir`** (`root/{root_mode,commands,list,tick,render}.rs`):
     - Generalize `Root`'s existing `read_slot` + `read_generation` + `read_pending` + `window.on_next_frame` mechanism (controlled by `WindowHandles.async_local_reads`, `true` in production `main.rs`, `false` in legacy sync tests, `A-9`) to handle all local/archive pane navigations (`pane:enter` including symlink target resolution & archive enter, `pane:parent` including archive container return, `pane:history-back`/`forward` deferring history mutation until success, `sidebar:goto`, `trash:browse`, `open_folder_place`, `open_file_favorite`, and watch refreshes), also fetching `storage.disk_space(&to)` on the same background thread (`R-4`, `R-8`, `N-2`, `AG-3`, `A-7`).

## Components

| Component | Responsibility | New / changed | Serves |
| --- | --- | --- | --- |
| `crates/bower-fs/Cargo.toml`, `src/{storage,local,router,device,mime,undo,lib}.rs` | `DiskSpace`, `Local::{disk_space, free_space, mounts, watch}`, UDisks2 signal watcher, `mime::detect_mime`, `Journal::load_with_limits` | new + changed | R-1, R-2, R-4, R-6, R-9, C-2, C-3 |
| `crates/bower-core/src/{state,sidebar,layout,command,undo,commands/*}.rs` | `StatusInfo` disk space + `truncated`, `sidebar::load_into` fix, 10 config keys wiring, MIME pass-through to `opener::resolve` | changed | R-2, R-4, R-6, R-7, R-9, AG-1 |
| `crates/bower-ui/src/{menu,status,dispatch,picker/run}.rs` | Mount context menu (`Mount`/`Unmount`/`Eject`), `StatusView` disk space + truncated badge, `Dispatcher::set_bindings`, picker live mounts | changed | R-2, R-3, R-4, R-5, R-7 |
| `crates/bower-ui/src/root/{mod,events,render,root_mode,commands,list,tick}.rs` | Per-pane debounced `WatcherHandle`, live `ExternalEvent` reload/mounts/fs-watch handling, `general.ratio`, off-UI-thread local `read_dir` + `disk_space` | changed | R-1, R-2, R-4, R-5, R-6, R-8, N-2, AG-2, AG-3 |
| `crates/bower/src/{main,lib,session}.rs` | Boot with `Reloader` + `reload::watch`, `device::watch_mounts`, `PaneDefaults`, `elevation` timeout/enabled, `undo_limit` | changed | R-2, R-5, R-6 |

## Data and interfaces

Shared across waves (land in W1 & W2):

```rust
// crates/bower-fs/src/storage.rs (W1)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DiskSpace {
    pub free: u64,
    pub total: u64,
}
// On Storage trait:
fn disk_space(&self, at: &Location) -> Result<Option<DiskSpace>> { Ok(None) }

// crates/bower-fs/src/device.rs (W1)
pub fn watch_mounts(sink: impl Fn() + Send + Sync + 'static) -> Result<WatcherHandle>;

// crates/bower-fs/src/mime.rs (W1)
pub fn detect_mime(path: &Path, allow_subprocess_fallback: bool) -> Option<String>;

// crates/bower-core/src/layout.rs (W2)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PaneDefaults {
    pub show_hidden: bool,
    pub sort: SortKey,
    pub reverse: bool,
}

// crates/bower-ui/src/root/events.rs (W3)
pub enum ExternalEvent {
    OpenPaths(Vec<PathBuf>),
    ShowProperties(Vec<PathBuf>),
    Activate,
    FsChanged(Location),
    MountsChanged,
    ConfigReloaded(Box<bower_config::Loaded>),
    ConfigReloadFailed(String),
}
```

## Edge cases and errors

| Case | Behaviour | Serves |
| --- | --- | --- |
| Burst file writes in a watched directory (e.g. `cargo build`) | Debounce `FsChanged` per pane (150 ms) and coalesce into one background reload | R-1, N-2 |
| Watched directory deleted or unmounted (`WatchEvent::Lost`) | Drop stale watcher; if read fails on refresh, fall back cleanly with notice without panicking | R-1 |
| UDisks2 daemon unavailable (minimal/container session) | `device::watch_mounts` returns `Err`, logged/ignored gracefully; `/proc/self/mounts` still populates mounts at boot | R-2 |
| Hotplug refreshes sidebar while user has `FavoriteFile` rows | `sidebar::load_into` preserves `Server`, `Favorite`, `FavoriteFile`, and `FavoriteFilesMore` | R-2, AG-1 |
| User saves invalid TOML in `config.toml`, `theme.toml`, or `keymap.toml` | `Reloader` retains previous `Loaded`; `Root` pushes an error `Notice` naming the file/line | R-5, AG-2 |
| Rapid navigation across slow FUSE/NFS mounts | `read_generation` increments on each request; stale worker replies are dropped on arrival | R-8, AG-3 |
| `elevation.enabled = false` | `pane:elevate` and elevated retry prompt reject with `"elevation is disabled in config.toml"` and never spawn `pkexec` | R-6 |
| `elevation.timeout_seconds = 0` | Passed as `None` (no timeout) to `ElevatedStorage::with_pkexec` | R-6 |
| `/usr/share/mime/globs2` absent | Falls back cleanly to `xdg-mime` (when MIME rules exist) or `None` (suffix rules still match) | R-9, N-3 |

## Mouse support

This feature adds pointer context-menu actions for sidebar mount rows (`R-3`) and read-only status/picker updates (`R-2`, `R-4`, `R-7`).

| Surface | Left | Right | Double | Wheel | Drag |
| --- | --- | --- | --- | --- | --- |
| Sidebar mount row (`icon == "mount"`) | Navigate focused pane to mount point (unchanged); hover highlight via `SidebarView.hover` | Opens context menu with `Open` (`sidebar:goto`), `Mount` (`device:mount`), `Unmount` (`device:unmount`), `Eject` (`device:eject`) (R-3) | Same as left (unchanged) | Scroll sidebar (unchanged) | Drop target to copy/move into mount point (unchanged) |
| Picker places mount row | Navigate picker to mount point (unchanged); live-updated on hotplug; hover via `PickerHover::Place` | None (picker places are single-click navigation shortcuts) | Same as left | Scroll places list | None |
| Status bar (free/total space & truncated badge) | Read-only display; no click action | None (status bar is non-interactive telemetry) | None | None | None |

## Decisions

| ID | Decision | Why | Rejected | Serves |
| --- | --- | --- | --- | --- |
| D-1 | Add `Storage::disk_space` returning `Option<DiskSpace { free, total }>` alongside `free_space` | Preserves existing `Storage` trait callers (`SshStorage`, tests) while giving `StatusView` both free and total bytes | Changing `free_space` signature everywhere | R-4, A-1 |
| D-2 | Parse `/proc/self/mounts` in `Local::mounts` + UDisks2 D-Bus signals in `device::watch_mounts` | Works in headless/container tests without UDisks2 while giving instant USB hotplug on desktop | Polling `/proc/self/mounts` on a timer | R-2, N-2, A-2 |
| D-3 | Parse `/usr/share/mime/globs2` once (`OnceLock`) in `bower-fs::mime` with `xdg-mime` fallback | Zero new crates (`C-2`), 0 subprocesses on common extensions (`N-3`), keeps `bower-core` free of `std::fs` (`C-3`) | Adding `mime_guess` or always spawning `xdg-mime` | R-9, N-3, C-2, C-3 |
| D-4 | Generalize `Root`'s existing `read_slot` + `read_generation` + `window.on_next_frame` pattern for all local `read_dir` + `disk_space` | Reuses proven GPUI background-read plumbing without introducing a second async runtime | Calling `Local::read_dir` synchronously on UI thread | R-8, N-2, AG-3, A-7 |
| D-5 | Route FS watch, mount hotplug, and config reload through `ExternalEvent` (already polled on a 50 ms `window.spawn` loop) | Wakes idle windows cleanly with `&mut Window` + `&mut Context<Self>` and zero extra timers | Polling in `tick_tasks()` (stops when idle) | R-1, R-2, R-5, N-2 |

## Testing

| Requirement | How it is proven | Command or check |
| --- | --- | --- |
| R-1, R-2, R-4, R-6, R-9 | Unit tests in `bower-fs` (`Local::watch` on tempdir, `/proc/self/mounts` parser, `Local::disk_space`/`free_space`, `mime::detect_mime` with globs2, `Journal::load_with_limits`) | `cargo test -p bower-fs` |
| R-2, R-4, R-6, R-7, R-9 | Unit tests in `bower-core` (`sidebar::load_into` preserving favorite files, `StatusInfo` free/total/truncated, `ConfirmDelete`, `elevation.enabled`, `extract_beside`, `PaneDefaults`, `[opener]` MIME rule match) | `cargo test -p bower-core` |
| R-1, R-3, R-4, R-5, R-6, R-7, R-8 | Headless GPUI & pointer tests in `bower-ui` (sidebar mount right-click menu `Mount`/`Unmount`/`Eject`, `StatusView` disk space + truncated badge, `ConfigReloaded`/`ConfigReloadFailed` preserving live state, `general.ratio`, async local `read_dir` + stale-generation drop) | `cargo test -p bower-ui` |
| R-2, R-5, R-6 | Unit/integration tests in `bower` (boot wiring of `Reloader`, `PaneDefaults`, `elevation.timeout_seconds`, `undo_limit`) | `cargo test -p bower` |
| N-1 | Full workspace gate | `cargo test --workspace && cargo check -p bower --no-default-features && cargo clippy --workspace --all-targets -- -D warnings && cargo fmt --all -- --check && cargo deny check` |

## Risks

| Risk | Mitigation |
| --- | --- |
| `notify` inotify watch limit (`max_user_watches`) on large systems | Watch only visible pane directories non-recursively (typically 1–2 watches per window) and drop `WatcherHandle` immediately on navigation or pane close. |
| Async local `read_dir` changes timing in existing synchronous `bower-ui` tests | Provide a deterministic test drain helper (matching existing `root_mode.rs` tests) and keep `Pane::move_to` synchronous inside `bower-core` unit tests. |
| Config reload resetting user's manual per-pane `show_hidden` or `sort` | Apply reloaded `show_hidden`/`sort`/`reverse` to `pane_defaults` for new panes only (`A-6`), while immediately applying global settings (`theme`, `keymap`, `ratio`, `linemode`, etc.). |

## Wave order

W1 → W2 → W3 → W4 → W5 → W6.
- **W1** (3 parallel tasks) lands `bower-fs` live primitives (`DiskSpace`, `Local::{disk_space, free_space, mounts, watch}`, `Router`/`ElevatedRouter` delegation, `device::watch_mounts`, `Journal::load_with_limits`, `ElevatedStorage::with_timeout`).
- **W2** (4 parallel tasks, depends on W1) lands `bower-core` `RuntimeConfig`/`PaneDefaults`/`StatusInfo`/`sidebar::load_into` fix, `bower-fs::mime::detect_mime`, `bower-ui` mount context menu + `Dispatcher::set_bindings`, and `PickerRunner`/`PickerView` `RefreshPlaces`.
- **W3** (3 parallel tasks, depends on W2) lands `bower-core` command wiring (`[opener]` MIME, `confirm_delete`, `elevation`, `extract_beside`), `StatusView` disk space + truncated badge, and `bower-portal` live UDisks2 mount updates.
- **W4** (1 task, depends on W3) lands `Root` + `main.rs`/`session.rs` live wiring (`Reloader` hot-reload, per-pane debounced FS watch, UDisks2 sidebar mount refresh, `general.ratio`, and boot config wiring).
- **W5** (1 task, depends on W4) lands generalized off-UI-thread local/archive `read_dir` + `disk_space` fetch in `Root` (`async_local_reads` seam, deferred history mutation, stale-generation tests).
- **W6** (1 task, depends on W5) runs the full workspace verification gate (`N-1`), updates docs status, and records live desktop manual checks.
