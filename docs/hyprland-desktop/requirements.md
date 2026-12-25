# hyprland-desktop: requirements

**Status:** planned
**Feature:** hyprland-desktop
**Builds on:** [initial](../initial/requirements.md), [file-picker](../file-picker/requirements.md), [fs-hardening](../fs-hardening/requirements.md)

Bower runs on Hyprland/Wayland, but several desktop-integration seams are broken or unwired: windows set no `app_id` (breaking Hyprland `windowrulev2` and `xdg_activation_v1`), single-instance and D-Bus receivers are dropped unused (D-1), headless boot hangs (D-2), clipboard calls omit MIME types (`text/uri-list` / `x-special/gnome-copied-files`), external drag-and-drop is unwired despite native `gpui-pre` support, `app:terminal` ignores `$TERMINAL`, and several portal/`pkexec`/runtime-dir edge cases fail on multi-window or minimal Hyprland setups. This feature closes those desktop gaps.

## Behaviours

| ID | Requirement |
| --- | --- |
| R-1 | Main window sets Wayland `app_id` to `"org.bower.Bower"` and portal file-picker window sets `app_id` to `"org.bower.Bower.Picker"`. |
| R-2 | Running window polls the single-instance socket (`bower-<uid>`), `org.freedesktop.FileManager1` (`ShowItems`, `ShowItemProperties`), and `org.freedesktop.Application` (`Open`, `Activate`) via non-blocking background channels, opens/selects the requested path in a tab (or properties overlay), and calls `window.activate_window()` (closes `initial` D-1). |
| R-3 | Starting the main GUI or portal file-picker without a Wayland display (`WAYLAND_DISPLAY` unset or empty) prints a clear error to stderr and exits non-zero before opening a window (closes `initial` D-2). |
| R-4 | CLI accepts `--new-window` to bypass single-instance forwarding and open an independent window, and decodes `file://` URIs passed from `Exec=bower %U`. |
| R-5 | External Wayland Drag-IN (`on_drop::<ExternalPaths>`) copies dropped local paths into the target pane directory, and external Drag-OUT (`external_drag_payload` -> `ExternalDragPayload::Files`) exports local pane rows as `text/uri-list` while rejecting archive and SSH rows. |
| R-6 | Wayland clipboard (`wl-copy` / `wl-paste`) writes `x-special/gnome-copied-files` (`cut` + `file://` URIs) on cut and `text/uri-list` (RFC 2483 `\r\n` `file://` URIs) on copy; paste probes `wl-paste --list-types` and reads `x-special/gnome-copied-files` first (preserving external `cut` vs `copy`), then `text/uri-list`, then plain text. |
| R-7 | `assets/org.bower.Bower.desktop` sets `DBusActivatable=false` so desktop launchers and `xdg-open` invoke `Exec=bower %U` reliably instead of failing on a missing `org.bower.Bower.service`. |
| R-8 | `app:terminal` uses an explicit `[terminal].command` override when configured; otherwise it resolves `$TERMINAL`, then the first available Wayland terminal on `PATH` (`ghostty`, `kitty`, `alacritty`, `wezterm`, `foot`). |
| R-9 | `bower-portal` and `scripts/install-file-picker.sh` split `XDG_CURRENT_DESKTOP` on `:` per the xdg-desktop-portal spec when locating `<desktop>-portals.conf`, and `bower-portal.service` declares `PartOf=graphical-session.target` and `After=graphical-session.target`. |
| R-10 | Portal `OpenFile` response sets `"writable"` from actual path writeability instead of hardcoding `false`. |
| R-11 | `ElevatedStorage::spawn_helper` captures `pkexec` stderr and includes it in the error message when helper spawn or exit fails. |
| R-12 | Archive preview temp files live under `$XDG_RUNTIME_DIR/bower/<pid>/`; startup removes only dead-PID directories and exit cleans the current PID directory so concurrent Bower windows never delete each other's active previews. |
| R-13 | `bower::user_dirs()` parses `$XDG_CONFIG_HOME/user-dirs.dirs` directly instead of spawning 4 sequential `xdg-user-dir` subprocesses on every boot. |

## Quality attributes

| ID | Requirement |
| --- | --- |
| N-1 | `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --all -- --check`, and `cargo deny check` pass. |
| N-2 | Single-instance socket and D-Bus receivers never block the GPUI frame loop (0 ms synchronous sleep on the UI thread). |
| N-3 | `bower::user_dirs()` spawns zero child processes when `$XDG_CONFIG_HOME/user-dirs.dirs` exists. |

## Out of scope

| ID | Item |
| --- | --- |
| NG-1 | Live filesystem watching, UDisks2 hotplug, or `Local::free_space` (planned in `live-system`). |
| NG-2 | Breadcrumbs, sort toggles, conflict dialog, bulk rename, or picker metadata columns (planned in `ux-ergonomics`). |
| NG-3 | Custom Wayland drag-icon surfaces or `x-special/gnome-copied-files` on Drag-OUT (`gpui-pre-linux` emits `text/uri-list` with no icon surface). |
| AG-1 | Blocking the GPUI UI thread on `Instance::accept_one` (200 ms sleep) or D-Bus calls. |
| AG-2 | Silently dropping paths forwarded by a second `bower <path>` invocation or `FileManager1` call. |
| AG-3 | Deleting another running Bower instance's active archive preview temp files on startup. |

## Constraints

| ID | Constraint |
| --- | --- |
| C-1 | Docs live in `docs/hyprland-desktop/` on branch `feat/hyprland-desktop`. |
| C-2 | Keep `gpui-kit = "=0.12.0"` (`gpui-pre = 0.3.15`) unchanged; use its built-in `WindowOptions.app_id`, `activate_window()`, `on_drop::<ExternalPaths>`, and `external_drag_payload`. |
| C-3 | Keep `bower-core` free of direct `std::fs` calls; keep `bower-ui` free of direct `std::fs` calls except test harnesses. |

## Answered by you

| ID | Question | Answer |
| --- | --- | --- |
| Q-1 | Feature scope and ordering | Feature 2 of 4 (`hyprland-desktop`), after `fs-hardening`. |
| Q-2 | External drag-and-drop | Include it — seam audit confirmed `gpui-pre 0.3.15` already supports both Wayland Drag-IN and Drag-OUT natively with zero patching. |

## Decisions made for you

Override any row by telling me the ID and what you want instead.

| ID | Question | Chose | Why |
| --- | --- | --- | --- |
| A-1 | Picker `app_id` value | `"org.bower.Bower.Picker"` (main stays `"org.bower.Bower"`). | Lets Hyprland `windowrulev2` float/center the picker without affecting tiled main windows. |
| A-2 | `DBusActivatable` fix | Set `DBusActivatable=false` in `org.bower.Bower.desktop`. | Avoids installing an extra session D-Bus activation unit while `Exec=bower %U` already forwards to the running instance via R-2. |
| A-3 | Terminal default in `config.toml` | Empty string `""` (or `"auto"`) means resolve `$TERMINAL` then `ghostty`/`kitty`/`alacritty`/`wezterm`/`foot`; existing explicit `command = "foot"` keeps working. | Preserves existing user configs while automatically working on any Hyprland setup out of the box. |
| A-4 | `wl-copy` multi-MIME strategy | Write `x-special/gnome-copied-files` when `wl-copy --type` is supported, and write `text/uri-list` as primary fallback / second offer if needed; on paste, probe `wl-paste --list-types` once to pick `x-special/gnome-copied-files` -> `text/uri-list` -> default. | Standard `wl-copy` only holds one MIME type per invocation; probing `--list-types` on paste gives clean interop with Nautilus/Dolphin/Thunar/Firefox/Electron without breaking plain-text paste. |
| A-5 | `UseIn=Hyprland` in `bower.portal` | Keep `UseIn=Hyprland` in `install-file-picker.sh` unless overridden via `--desktop`, while fixing `:` splitting for `XDG_CURRENT_DESKTOP`. | Avoids hijacking non-Hyprland sessions on multi-DE systems while fixing `Hyprland:wlroots`. |
| A-6 | Multi-path CLI `%U` | Decode `file://` URIs; when multiple paths are passed, open the first in the active tab (and additional paths in tabs or accept `--new-window`). | Matches `Exec=bower %U` without rejecting multi-file desktop launches. |
| A-7 | Close `initial` defects D-1 & D-2 | Update `docs/initial/tasks.md` D-1/D-2 rows only if requested; otherwise leave `docs/initial/` untouched per Global Scope rule ("Never edit another feature folder"). | Respects the global Scope rule strictly. |
| A-8 | `WAYLAND_DISPLAY` guard placement for `bower __portal` | Check `WAYLAND_DISPLAY` after D-Bus session connection (right before `application().run()`) rather than at CLI entry. | Preserves existing `portal_hidden_mode_runs_the_boot_entry` test that verifies D-Bus session-bus errors under `env_clear()`. |
| A-9 | Writability check implementation for portal `OpenFile` | Add `bower_fs::is_writable` using `nix::unistd::access(..., AccessFlags::W_OK)` (enabling `nix` `fs` feature on existing `nix = "0.32"`). | Accurate for Linux UID/GID, supplementary groups, ACLs, and read-only mounts; keeps `bower-portal` free of `std::fs` with zero new crates. |
| A-10 | Idle window wake-up for `ExternalEvent` | Use a `window.spawn` loop polling `mpsc::Receiver<ExternalEvent>` every 50 ms when an event receiver is present. | `Root::tick_tasks` stops when idle and has no `&mut Window`; `window.spawn` wakes idle windows immediately and calls `window.activate_window()` with zero new dependencies. |
| A-11 | External Drag-IN drop onto tab bar for file paths | Open dropped directories in new tabs; for dropped files, open their parent directory with cursor on the file; reject unreadable/missing paths with a notice. | Matches desktop expectations when dragging files or folders onto the tab bar. |
