# live-system: requirements

**Status:** planned
**Feature:** live-system
**Builds on:** [initial](../initial/requirements.md), [mouse](../mouse/requirements.md), [hyprland-desktop](../hyprland-desktop/requirements.md)

Bower currently stubs filesystem watching, mount discovery, and disk free space, never wires `bower-config::Reloader` or ten `config.toml` keys into the live window, blocks the UI thread on local `read_dir`, hides `Listing.truncated`, and passes `None` as MIME type to `[opener]`. This feature makes Bower react live to filesystem changes, USB hotplug, disk space, and config edits while keeping large/slow directories responsive.

## Behaviours

| ID | Requirement |
| --- | --- |
| R-1 | `Local::watch` watches a local directory via `notify` and emits `WatchEvent`; `Root` watches visible local pane directories and triggers debounced auto-refresh without losing cursor/selection or stalling on burst writes. |
| R-2 | `Local::mounts` lists real mounted filesystems (excluding pseudo-fs); a background UDisks2 D-Bus signal listener (`InterfacesAdded`, `InterfacesRemoved`, `PropertiesChanged`) refreshes sidebar and file-picker mount rows live on USB hotplug without dropping favorite files. |
| R-3 | Sidebar mount rows expose `Mount`, `Unmount`, and `Eject` in their right-click context menu (calling existing `device:mount`, `device:unmount`, `device:eject` commands; closes `docs/mouse/design.md` D-184). |
| R-4 | `Local::free_space` (and `Storage::disk_space`) reports available and total bytes via `statvfs`, and `StatusView` displays free/total disk space for the focused pane. |
| R-5 | `bower-config::Reloader` watches `$XDG_CONFIG_HOME/bower` and hot-reloads `config.toml`, `theme.toml`, and `keymap.toml` into `Root` (updating `Theme`, `gpui-component` hover tokens, `Dispatcher.bindings`, `HintPanel`, and runtime settings) while surfacing parse errors as a notice without losing the previous valid config. |
| R-6 | Honor the ten unwired `config.toml` keys at boot and on reload: `general.show_hidden`, `general.sort`, `general.reverse`, `general.linemode`, `general.ratio` (replacing hardcoded `SIDEBAR_SHARE = 0.18`), `general.confirm_delete`, `elevation.enabled`, `elevation.timeout_seconds`, `archive.extract_beside`, and `operations.undo_limit`. |
| R-7 | `StatusView` displays a clear truncation indicator whenever the focused pane's `Listing.truncated` is `true` (at `READ_CAP = 100_000`). |
| R-8 | Local/archive pane `read_dir` navigations (`pane:enter`, `pane:parent`, `pane:history-back`, `pane:history-forward`, `sidebar:goto`, `trash:browse`, and watch refreshes) run off the GPUI UI thread with generation-based stale-reply dropping so huge local dirs and slow FUSE/NFS mounts never freeze rendering. |
| R-9 | `open_entry` detects the entry's MIME type and passes it to `opener::resolve` instead of `None` so `[opener]` MIME rules match real files. |

## Quality attributes

| ID | Requirement |
| --- | --- |
| N-1 | `cargo test --workspace`, `cargo check -p bower --no-default-features`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --all -- --check`, and `cargo deny check` pass. |
| N-2 | Directory watching, UDisks2 listening, config hot-reload, and local `read_dir` never block the GPUI UI thread. |
| N-3 | MIME detection spawns zero child processes for extensions present in `/usr/share/mime/globs2`. |

## Out of scope

| ID | Item |
| --- | --- |
| NG-1 | Breadcrumbs, `Ctrl+L` path bar, natural sort, conflict modal, bulk rename, extra archive formats, or picker metadata columns (planned in `ux-ergonomics`). |
| NG-2 | Recursive directory watching (`notify` watches only the visible pane directory non-recursively) or watching SSH/archive panes. |
| AG-1 | Refreshing sidebar mounts on hotplug in a way that wipes `PlaceKind::FavoriteFile` or `PlaceKind::FavoriteFilesMore` rows. |
| AG-2 | Reloading a malformed `config.toml`/`theme.toml`/`keymap.toml` overwriting the live valid state or crashing the window. |
| AG-3 | Stale async `read_dir` results from an earlier navigation overwriting a newer directory listing. |

## Constraints

| ID | Constraint |
| --- | --- |
| C-1 | Docs live in `docs/live-system/` on branch `feat/live-system`. |
| C-2 | Add zero new external crates to `Cargo.toml` (reuse existing workspace `notify = "9"`, `nix = { version = "0.32", features = ["user", "fs"] }`, and `zbus = "5"`). |
| C-3 | Keep `bower-core` and `bower-ui` free of direct `std::fs` calls (`clippy.toml` `disallowed-methods`). |

## Answered by you

| ID | Question | Answer |
| --- | --- | --- |
| Q-1 | Feature scope and ordering | Feature 3 of 4 (`live-system`), after `hyprland-desktop`, scoped from `INTER_SESSION_NOTES.md`. |

## Decisions made for you

Override any row by telling me the ID and what you want instead.

| ID | Question | Chose | Why |
| --- | --- | --- | --- |
| A-1 | `free_space` vs free/total space API | Keep `Storage::free_space(&self, at) -> Result<Option<u64>>` and add `DiskSpace { free: u64, total: u64 }` + `Storage::disk_space(&self, at) -> Result<Option<DiskSpace>>` with a default returning `Ok(None)`. | Preserves existing `Storage` callers and `SshStorage` while giving `StatusView` both free and total bytes for local mounts. |
| A-2 | `Local::mounts` discovery source | Parse `/proc/self/mounts` filtered to real/removable mount points (excluding pseudo-fs like `proc`, `sysfs`, `tmpfs`, `cgroup2`, `overlay`, `squashfs`, `devtmpfs`) paired with UDisks2 D-Bus signals for live hotplug. | Works even without UDisks2 running (containers/minimal setups) while giving instant USB hotplug on Hyprland desktops. |
| A-3 | `archive.extract_beside = false` behavior | `true` (default) extracts into `<parent>/<stem>/`; `false` extracts directly into the archive's parent directory without a `<stem>` subfolder. | Matches standard file-manager extract-here vs extract-into-folder semantics. |
| A-4 | `general.confirm_delete` thresholds | `Always` prompts; `Never` skips confirmation on `file:trash` and `file:delete`; `Big` prompts when total selected size >= `confirm_row` threshold (`100 MiB`, matching `bower-ui/src/input.rs`). | Reuses the already-implemented `ConfirmDelete` policy convention in `bower-ui`. |
| A-5 | Zero-crate MIME detection strategy | Parse `/usr/share/mime/globs2` once (`OnceLock`) in `bower-fs::mime`; fall back to `xdg-mime query filetype` (bounded timeout) only when globs2 has no match and `[opener]` defines MIME rules. | Zero new crates (`C-2`), zero subprocesses on common extensions (`N-3`), and keeps `bower-core` free of `std::fs` (`C-3`). |
| A-6 | Hot-reload effect on per-pane view flags | Apply `theme`, `keymap`, `ratio`, `linemode`, `confirm_delete`, `elevation`, `extract_beside`, `opener`, `terminal`, `shell`, `preview`, `search`, `favorites` live; apply updated `show_hidden`/`sort`/`reverse` defaults to newly opened tabs/panes without clobbering manual per-pane toggles in open tabs. | Matches user expectations when tweaking config without disrupting the current browsing state. |
| A-7 | Off-UI-thread local `read_dir` architecture | Generalize `Root`'s existing `read_slot` + `read_generation` + `background_pending()` + `window.on_next_frame` pattern to all local/archive pane reads (replacing synchronous UI-thread reads). | Reuses a proven, already-tested GPUI pattern in `root/root_mode.rs` with minimal new machinery. |
| A-8 | Where runtime config keys live in `bower-core` | Store `RuntimeConfig` (`pane_defaults`, `confirm_delete`, `elevation_enabled`, `elevation_timeout_seconds`, `extract_beside`, `undo_limit`) on `AppState` with `Default` matching `Config::default()`. | Avoids modifying all 11 `CmdCtx` construction sites while letting hot-reload update one struct on `Root`. |
| A-9 | Synchronous `bower-ui` tests vs async local `read_dir` | Add `WindowHandles.async_local_reads: bool` (`true` in production `main.rs`, `false` in `root/tests/mod.rs:handles()`, `true` in dedicated async-read tests). | Production always reads local/archive dirs off the UI thread without breaking dozens of existing synchronous unit tests that assert immediately without a frame loop. |
