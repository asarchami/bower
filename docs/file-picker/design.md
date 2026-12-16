# file-picker: design

This feature adds a Bower XDG Desktop Portal FileChooser backend and a Bower
picker window. The research note in [research.md](research.md) holds the
protocol and toolkit findings.

## Current state

- `crates/bower` uses `zbus` in `portal.rs` and `file_manager.rs` for
  `org.freedesktop.Application` and `org.freedesktop.FileManager1`. A service
  runs on a thread and sends requests to the window loop.
- `crates/bower-ui` holds GPUI views with no file system call. `Root` owns one
  window state and opens one window from the binary crate.
- `crates/bower-fs` owns the storage seam and already uses `zbus` in
  `device.rs`. `crates/bower-core` holds state and pure models.
- `assets/org.bower.Bower.desktop` declares `inode/directory` and
  `DBusActivatable=true`. `install.sh` copies that one file.
- The captured Hyprland session runs `xdg-desktop-portal`,
  `xdg-desktop-portal-gtk`, and `xdg-desktop-portal-hyprland`. The `gtk`
  backend serves `org.freedesktop.impl.portal.FileChooser`. No KDE portal
  unit appears in the captured paths. A Dolphin-style picker can still come
  from a KDE application that uses `KFileWidget` directly.

## Approach

1. **Portal crate and binary.** Add workspace crate `bower-portal` with a
   binary target. It depends on `bower-ui`, `bower-fs`, `bower-core`,
   `bower-config`, `bower-shared`, and `zbus`. The service owns a blocking or
   async zbus connection on a worker. It maps each backend request to one
   picker window and one request entry. The service uses no file system call
   in `bower-ui` or `bower-core`.
2. **D-Bus surface.** Export `org.freedesktop.impl.portal.FileChooser` at
   `/org/freedesktop/portal/desktop` on
   `org.freedesktop.impl.portal.desktop.bower`. Export the `version` property
   as `4`. Implement `OpenFile`, `SaveFile`, and `SaveFiles`. Each call
   exports `org.freedesktop.impl.portal.Request` at the `handle` path before
   it waits. It emits `Created`. A `Close` call marks the request cancelled,
   wakes the worker, and answers the pending call. The interface runs calls
   concurrently, so `Close` reaches an open request while its method reply
   waits (R-228, research section 2).
3. **Request model.** Put pure request types in
   `crates/bower-portal/src/request.rs`. Decode D-Bus `a{sv}` options into a
   typed `PickerRequest`: mode (`Open`, `Save`, `SaveFiles`), title,
   accept label, modal flag, multiple flag, directory flag, filters, current
   filter, current folder, current file or name list, and choices. Validate
   and cap text lengths, list counts, path bytes, and choice counts. Return
   response `2` for bad input, `1` for cancel, and `0` for success.
4. **Result model.** Put result assembly in `result.rs`. Convert selected
   local paths to percent-encoded `file://` URIs. Drop a path that is not a
   local path. Build `uris`, `choices`, and `current_filter` for the reply.
   `SaveFile` returns one URI. `SaveFiles` returns one URI per requested file
   in order. It applies the collision rule from A-107 (R-226, R-227).
5. **Picker UI.** Add a `picker` module in `bower-ui`. `PickerModel` holds
   mode, current folder listing, cursor, filter, choices, save name, error
   line, and busy state. `PickerView` draws one large centered window using
   existing Bower colours and rows. The top row holds the title, path bar, and
   close action. The main row holds places and a file list. The footer holds
   filters, choices, the save name field, Cancel, and the accept label. Each
   row and control has a stable id, hover state, accessible label, and the
   keyboard and pointer paths required by C-46 (R-229).
6. **UI actions.** Use the storage seam for directory reads and path checks.
   Open a directory on double click or Enter. Toggle a mark on Ctrl click or
   space in multiple mode. Accept with Enter or the accept button. Cancel
   with Esc, the close action, or a backdrop click. In folder mode select one
   folder. In save mode edit the name field and confirm an existing target
   before accept. On close, send one `PickerOutcome` to the portal worker.
   Drop a late user action after the request closes.
7. **Window and service loop.** `bower-portal` starts the GPUI application,
   serves D-Bus, and maps one request to one window. The portal request thread
   waits on an outcome channel. The window close event sends Cancel. A
   `Close` call sends Cancel into the window loop and closes the window. The
   service removes the request entry after the method reply. It keeps the
   process alive for the next D-Bus activation (R-228, N-46).
8. **Install files and script.** Add `scripts/install-file-picker.sh` with
   `--check`, `--install`, `--route-toolkits`, `--default-files`, and
   `--uninstall` or the smallest matching set. It writes the `.portal` file
   to `$XDG_DATA_HOME/xdg-desktop-portal/portals/bower.portal`, the D-Bus
   service file to `$XDG_DATA_HOME/dbus-1/services/`, and a systemd user unit
   under `$XDG_CONFIG_HOME/systemd/user/`. It patches only the FileChooser key
   in `$XDG_CONFIG_HOME/xdg-desktop-portal/portals.conf` and keeps a backup.
   It restarts `xdg-desktop-portal.service` after a change (R-230, A-104,
   A-105).
9. **Toolkit and default handler helpers.** The script prints the environment
   lines for GTK, Firefox, and Qt and writes an optional
   `~/.config/environment.d/bower-portals.conf`. It can add
   `application/x-bower-default` style opt-in only when named. It can set
   `inode/directory` to `org.bower.Bower.desktop` in `~/.config/mimeapps.list`
   and keep a backup (R-231, R-233, A-108).
10. **Diagnostics.** Add `bower-portal --check`. It prints the .portal file
    path, the D-Bus service path, the active `org.freedesktop.portal.Desktop`
    owner and FileChooser backend, the systemd user unit state, and the
    relevant environment variables. It prints the `dbus-monitor` command for
    a live trace (R-232).

## Data and interfaces

```rust
// crates/bower-portal/src/request.rs
pub enum PickerMode {
    Open { multiple: bool, directory: bool },
    Save { current_name: Option<String>, current_file: Option<PathBuf> },
    SaveFiles { files: Vec<OsString> },
}

pub struct FilterPattern {
    pub kind: FilterKind, // Glob or Mime
    pub pattern: String,
}

pub struct Choice {
    pub id: String,
    pub label: String,
    pub options: Vec<(String, String)>,
    pub initial: String,
}

pub struct PickerRequest {
    pub mode: PickerMode,
    pub title: String,
    pub accept_label: Option<String>,
    pub modal: bool,
    pub filters: Vec<(String, Vec<FilterPattern>)>,
    pub current_filter: Option<String>,
    pub current_folder: Option<PathBuf>,
    pub choices: Vec<Choice>,
}

pub enum PickerOutcome {
    Accepted { paths: Vec<PathBuf>, choices: Vec<(String, String)>, current_filter: Option<String> },
    Cancelled,
    Failed(String),
}
```

```ini
# $XDG_DATA_HOME/xdg-desktop-portal/portals/bower.portal
[portal]
DBusName=org.freedesktop.impl.portal.desktop.bower
Interfaces=org.freedesktop.impl.portal.FileChooser
UseIn=Hyprland
```

```ini
# $XDG_CONFIG_HOME/xdg-desktop-portal/portals.conf
[preferred]
org.freedesktop.impl.portal.FileChooser=bower;gtk
```

The UI module exports `PickerModel`, `PickerAction`, and `PickerView`. The
portal crate exports `PickerRequest`, `PickerOutcome`, and the D-Bus service
entry point. The install script names no binary copy. It uses the existing
Bower link path or `BOWER_PORTAL_BIN`.

## Edge cases and errors

| Case | Behaviour | Serves |
| --- | --- | --- |
| Application calls `Close` before the dialog opens | Answer the pending call as cancel and export no window. | R-228 |
| Two applications open pickers at once | Open two windows with separate request ids. A close of one keeps the other. | R-228, N-46 |
| The window closes or the compositor destroys it | Send Cancel and answer response `1`. | R-228, N-46 |
| Bad option type, too many entries, or a bad handle | Answer response `2` and show no dialog. | R-228 |
| Selected path is not local or not valid UTF-8 bytes | Encode the bytes into a `file://` URI. Drop a path with no local form. | R-226, R-227 |
| Save target exists | Show one overwrite confirmation row. Cancel keeps the dialog. | R-227, A-107 |
| SaveFiles target name exists | Choose a unique name with a numeric suffix and return it. | R-227, A-107 |
| Directory filter or selection is ambiguous | Start in `current_folder` when valid. Otherwise use home. | R-226 |
| Backend disabled or missing | The portal uses `gtk` from the fallback list. | A-105 |
| Install reruns | Keep one copy of each file and keep one FileChooser key. | R-230 |
| Install fails to restart the portal | Print the failed unit and leave the files. Print the rollback steps. | R-230 |

## Decisions

| ID | Decision | Why | Rejected | Serves |
| --- | --- | --- | --- | --- |
| D-220 | Add one `bower-portal` crate and binary beside the main app. | The portal is a separate service with its own D-Bus name and window loop. | Add portal windows to the file-manager process. | A-101, N-46 |
| D-221 | Keep picker state in `bower-ui` and D-Bus in `bower-portal`. | The UI stays free of D-Bus and file system calls. | Put portal handling in `bower-ui`. | C-44, A-102 |
| D-222 | Use one D-Bus worker and one UI channel with request ids. | One service handles concurrent calls and keeps `Close` nonblocking. | Block the UI thread on each call. | R-228, N-46 |
| D-223 | Return host `file://` URIs and leave sandbox export to the frontend. | The portal frontend owns the document portal rules. | Export files from the backend. | A-103 |
| D-224 | Use a separate install script with key-level config edits. | Existing `install.sh` keeps its narrow contract and user config stays clear. | Rewrite the whole `portals.conf` file. | R-230, A-104 |
| D-225 | Put `gtk` after `bower` in the FileChooser list. | A missing backend keeps a working picker. | Set `none` or use no fallback. | A-105 |
| D-226 | Register only local path selection in V1. | The portal contract returns local `file://` URIs. | Add remote KIO or GVFS support in the first release. | A-106, NG-47 |
| D-227 | Confirm one overwrite and suffix a batch collision. | The two save modes have different user intent. | Prompt once per file in a batch. | A-107 |
| D-228 | Keep environment changes user-level and opt-in. | Toolkit portal flags have app-specific effects and need a rollback path. | Set global `/etc/environment` values. | A-108 |

## Testing

| Requirement | How it is proven | Command or check |
| --- | --- | --- |
| R-225, R-226, R-227 | Unit tests decode options, encode URIs, apply filters, build results, and encode choice values. | `cargo test -p bower-portal` |
| R-228 | Private-bus tests call a fake frontend or the real xdg-desktop-portal frontend. Tests cover accept, cancel, `Close`, bad input, and two open requests. | `cargo test -p bower-portal` and an opt-in D-Bus test script |
| R-229 | Model, keyboard, pointer, hover, accessibility, and window close tests. | `cargo test -p bower-ui picker` and a manual Hyprland window check |
| R-230, R-231, R-233 | Script tests use a temporary HOME and XDG directories. Tests check idempotence, backup, fallback, rollback, and untouched keys. | `cargo test -p bower` and `bash -n scripts/install-file-picker.sh` |
| R-232 | `bower-portal --check` prints the expected paths and environment fields in a temp XDG home. | `cargo test -p bower-portal check` |
| N-46, N-47 | Closing a dialog releases the request slot. Two requests do not mix results. A real frontend round trip runs in the private bus test. | `cargo test --workspace` and the opt-in D-Bus test |

## Risks and limits

| Risk | Mitigation |
| --- | --- |
| An application never calls the portal | Provide the toolkit matrix and a live D-Bus check. Patch or replace the app dialog path only where a real user needs it. |
| A window cannot attach to a Wayland parent from another process | Test focus and modal behavior on Hyprland. Keep `parent_window` parse-only in V1. |
| A backend `Close` call blocks behind a pending method reply | Send work to a per-request channel and prove `Close` in a private-bus test. |
| A malformed option or huge list stalls the service | Apply strict caps and return response `2` before any window opens. |
| A bad `portals.conf` edit hides other interfaces | Change one key, keep a backup, and test with other interfaces unchanged. |
| A toolkit environment variable breaks an app | Use opt-in files and per-app testing. Provide one rollback command. |
| A sandboxed app gets an unsafe path | Return only host `file://` URIs and let the frontend document portal control access. |
| Existing file-manager behavior regresses | Keep `install.sh` and the existing D-Bus services unchanged. Run the full workspace suite after each phase. |

## Phases

1. **Protocol and model.** Add the `bower-portal` crate with pure request and
   result models. Add unit tests for options, filters, URI bytes, choices, and
   `SaveFiles` names.
2. **D-Bus service.** Add the FileChooser backend, Request objects, `Close`,
   and a stub outcome channel. Prove it on a private session bus with the real
   frontend.
3. **Picker window.** Add `bower-ui::picker` with navigation, selection,
   filters, choices, save field, keyboard, mouse, and accessibility tests.
4. **System setup.** Add the install script, diagnostic command, user files,
   environment helper, and default directory handler option.
5. **Application audit.** Test Firefox, Chromium or Electron, a GTK app, a Qt
   app, a KDE app, a Flatpak app, and a terminal tool. Record each route and
   the apps that need a separate change.
