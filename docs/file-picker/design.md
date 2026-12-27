# file-picker: design

This feature adds a Bower XDG Desktop Portal FileChooser backend and a Bower
picker window. The research note in [research.md](research.md) holds the
protocol and toolkit findings.

## Current state

- `crates/bower/src/portal.rs` serves `org.freedesktop.Application` with zbus
  async handlers. The handlers send requests to a `std::sync::mpsc` channel.
  `crates/bower/src/main.rs` creates `_portal_received`.
  `run_window` does not drain it yet.
- `crates/bower/src/file_manager.rs` serves `org.freedesktop.FileManager1`.
  `crates/bower-fs/src/device.rs` uses zbus for UDisks2.
- `crates/bower/src/cli.rs` holds one optional path, `--help`, and `--version`.
  It rejects unknown flags. `main.rs` checks hidden `__elevated` before the
  regular parse, the socket, and the window.
- `crates/bower/src/main.rs` holds the only window boot in `run_window` with
  `open_window`. `crates/bower-ui/src/root/mod.rs` owns one `Root` and one
  `AppState`. No window close hook exists yet.
- `crates/bower-fs/src/storage.rs` holds `read_dir`, `stat`, `create_dir`,
  `create_file`, `mounts`, and the other storage calls. `Local::create_file`
  uses `create_new(true)`. `stat` reads `symlink_metadata`.
- `crates/bower-core/src/plan.rs` holds `keep_both_name`. It gives
  `name (1).ext` and then `name (2).ext`. A name without a dot keeps that rule.
- `crates/bower-core/src/sidebar.rs` holds `boot_places`, `fixed_places`, and
  `favorite_places`. The caller reads `xdg-user-dir` and the mount list.
  `crates/bower/src/favorites.rs` reads
  `$XDG_DATA_HOME/bower/favorites.toml`. `crates/bower-config` reads
  `config.toml` and `theme.toml`.
- `crates/bower-ui/src/colour.rs` holds theme tokens. `accessibility.rs`
  holds region, row, and state labels. `assets/i18n/en-US/bower.ftl` holds the
  Fluent messages. Existing views draw literal text in several places.
- `crates/bower-shared/src/uri.rs` holds only `percent_decode`. Two private
  encoders exist in `crates/bower-core/src/register.rs` and
  `crates/bower-ui/src/native_drag.rs`.
- `assets/org.bower.Bower.desktop` declares `inode/directory` and
  `DBusActivatable=true`. Root `install.sh` copies that one file.
- The captured Hyprland session runs `xdg-desktop-portal` 1.22.1. Its
  `org.freedesktop.portal.FileChooser` frontend reports version 4.
  The installed backend `FileChooser` XML has no `version` property.
  The installed backend `Request` XML holds `Close`.
  The portal documentation also names a `Created` signal and a Request
  version property.

## Approach

1. **Shared picker contract.** Add `crates/bower-core/src/picker.rs` with pure
   request, mode, filter, choice, and outcome types. Add the pure rules there.
   Export the module from `bower-core`. It holds no D-Bus and no file call
   (R-226, R-227, R-238, C-44, C-49, D-221).

2. **URI helper.** Add `percent_encode_path` and `file_uri` to
   `crates/bower-shared/src/uri.rs`. Replace the two private encoders.
   Encode each byte outside the unreserved set except `/` (R-226, R-227,
   D-221).

3. **Portal crate mapping.** Add workspace crate `bower-portal` as a library.
   It depends on `bower-core`, `bower-fs`, `bower-config`, `bower-shared`,
   `bower-ui`, and `zbus`. `request.rs` decodes arguments and options into
   `PickerRequest`. `result.rs` builds the result map for each mode. Both
   validate and cap every field (R-225 to R-227, R-237, C-43, D-221).

4. **Binary entry points.** Add hidden `bower __portal` mode and visible
   `bower --portal-check` diagnostic. Both run before the regular CLI parse,
   the single-instance socket, and the main window boot. `__portal` calls the
   service entry. `--portal-check` prints the diagnostic and exits (R-225,
   R-232, C-47, D-220, D-233).

5. **D-Bus method surface.** `crates/bower-portal/src/service.rs` exports
   `org.freedesktop.impl.portal.FileChooser` on a zbus connection on a worker.
   Each call exports a Request object at the `handle` path before it waits.
   It then emits `Created`. The service checks the caller owner and validates
   the handle (R-228, R-237, N-46, N-47, D-231).

6. **Pending reply wake path.** A small `oneshot` module uses
   `Arc<Mutex<State>>` and `Waker`. The async method awaits an outcome without
   a new channel dependency. `Close` wakes the wait with cancel (R-228, C-43,
   N-47, D-222).

7. **Picker model and actions.** Add `crates/bower-ui/src/picker/` with
   `PickerModel`, `PickerAction`, `PickerFocus`, and `PickerView`.
   The model holds the request, folder, history, and sorted entries.
   It also holds the cursor, marks, filter, choices, save name, path edit,
   hidden flag, places, error line, overwrite row, new-folder field, and busy
   flag. One action table serves keys and pointer paths (R-229, R-234,
   R-235, R-236, A-109, A-111, D-230, D-235, D-236).

8. **Picker window per request.** `crates/bower-ui/src/picker/run.rs` opens
   one GPUI window per active request. It keeps a map from request id to
   window. The app uses explicit quit mode and stays alive after the last
   window closes. It quits when the request channel closes (R-229, N-46,
   D-230, D-238).

9. **Picker view.** `view.rs` draws the path bar, places, list, filter,
   choices, save name, New Folder, Cancel, Accept, overwrite row, and error
   line. It uses theme tokens, Fluent ids, stable ids, hover, accessible
   labels, and focus stops. The places column matches the Bower sidebar
   surface, glyph icons, row layout, and section headings (`Places`,
   `Devices`, `Remote`, and `Favorite files` when the section holds rows).
   Long place and entry names use end ellipsis with a floating full-name
   tooltip. There is no Preview button, preview panel, internal title row, or
   Close button. The window close event sends Cancel (R-229, R-234 to R-236,
   R-239 to R-241, N-46, C-46, D-230, D-239, D-240).

10. **Storage flow.** The UI receives `Arc<dyn Storage>` and a places list
    from `bower-portal`. `bower-portal` reads places with `xdg-user-dir`,
    `storage.mounts`, `boot_places`, `favorite_places`, and
    `favorite_file_places`. Each listing, stat, and New Folder call runs on
    the io worker. The UI sends one `PickerOutcome` per request. It drops late
    actions after close (R-229, R-234, N-48, C-44, D-230, D-235).

11. **Install script flags.** Add `scripts/install-file-picker.sh`.
    Its flags are `--check`, `--install`, `--uninstall`, and `--no-restart`.
    The other flags are `--route-toolkits`, `--firefox-profile DIR`, and
    `--default-files` (R-230, R-231, R-233, C-48).

12. **Install file writes.** It writes the `.portal` file to
    `$XDG_DATA_HOME/xdg-desktop-portal/portals/bower.portal`.
    It writes the D-Bus service file to `$XDG_DATA_HOME/dbus-1/services/`.
    It writes the systemd user unit to `$XDG_CONFIG_HOME/systemd/user/`
    (R-230, A-104, A-105, C-48, D-224).

13. **Portal configuration edit.** The script changes only the FileChooser key
    in the active user portal configuration. It keeps a backup. It reloads
    systemd and enables and restarts `bower-portal.service`. It restarts
    `xdg-desktop-portal.service` when `--no-restart` is absent. It stays
    idempotent and offers rollback (R-230, C-48, D-224, D-225).

14. **Toolkit environment route.** `--route-toolkits` writes an optional
    `$XDG_CONFIG_HOME/environment.d/bower-portals.conf` with GTK and Qt lines.
    It prints the Firefox `about:config` steps (R-231, A-108, D-228).

15. **Firefox and directory helpers.** With `--firefox-profile DIR` the
    script writes or updates `DIR/user.js` with a backup.
    `--default-files` edits `$XDG_CONFIG_HOME/mimeapps.list`.
    It keeps `org.freedesktop.FileManager1` unchanged. Every change prints a
    reversal command (R-231, R-233, A-116, C-48, D-228, D-234).

16. **Diagnostics.** `bower --portal-check` reads the active configuration
    path, install file paths, and the `org.freedesktop.portal.Desktop` owner.
    It reads the active FileChooser backend, the frontend FileChooser version,
    and the systemd user unit state. It also reads the relevant session
    variables. It prints the `dbus-monitor` and `busctl` commands for a live
    trace (R-232, C-48, D-233).

## Components

| Component | Responsibility | New or changed | Serves |
| --- | --- | --- | --- |
| `crates/bower-core/src/picker.rs` | Pure picker types, filter and MIME rules, choice defaults, name rules, caps | new | R-226, R-227, R-235, R-238, C-49 |
| `crates/bower-shared/src/uri.rs` | Byte path percent encoder and `file://` URI builder | changed | R-226, R-227 |
| `crates/bower-portal/` | D-Bus decode, result map, service, Request objects, caller check, diagnostic data | new | R-225 to R-228, R-232, R-237 |
| `crates/bower-ui/src/picker/` | Picker model, actions, keys, view, hover, accessibility, multi-window boot | new | R-229, R-234 to R-236, N-48 |
| `crates/bower/src/main.rs`, `cli.rs` | Hidden `__portal` mode and `--portal-check` diagnostic | changed | R-225, R-232, C-47 |
| `scripts/install-file-picker.sh` | Install, config edit, toolkit and MIME opt-in, backup, rollback | new | R-230, R-231, R-233 |
| `assets/i18n/en-US/bower.ftl` | Picker message ids | changed | R-236 |
| `README.md` | Install helper, paths, diagnostic, reversal commands | changed | R-230 to R-233, C-48 |

## Data and interfaces

Wave 1 defines all types below before parallel work starts.

```rust
// crates/bower-core/src/picker.rs
pub const MAX_TEXT_BYTES: usize = 4096;
pub const MAX_LIST_ITEMS: usize = 1024;
pub const MAX_PATH_BYTES: usize = 4096;

pub enum PickerMode {
    Open { multiple: bool, directory: bool },
    Save { current_name: Option<String>, current_folder: Option<Location>, current_file: Option<Location> },
    SaveFiles { files: Vec<OsString> },
}

pub enum FilterKind { Glob, Mime }
pub struct FilterPattern { pub kind: FilterKind, pub pattern: String }
pub struct Filter { pub name: String, pub patterns: Vec<FilterPattern> }

pub enum ChoiceKind { List(Vec<(String, String)>), Bool }
pub struct Choice { pub id: String, pub label: String, pub kind: ChoiceKind, pub initial: String }

pub struct PickerRequest {
    pub mode: PickerMode,
    pub title: String,
    pub accept_label: Option<String>,
    pub modal: bool,
    pub parent_window: Option<String>,
    pub current_folder: Option<Location>,
    pub filters: Vec<Filter>,
    pub current_filter: Option<Filter>,
    pub choices: Vec<Choice>,
}

pub enum PickerOutcome {
    Accepted { paths: Vec<Location>, choices: Vec<(String, String)>, current_filter: Option<Filter> },
    Cancelled,
    Failed(String),
}

pub fn filter_matches(filter: &Filter, name: &OsStr) -> bool;
pub fn mime_matches(pattern: &str, name: &OsStr) -> bool;
pub fn initial_choice_value(choice: &Choice) -> String;
pub fn valid_file_name(name: &OsStr) -> bool;
pub fn unique_file_name(name: &OsStr, taken: &dyn Fn(&OsStr) -> bool) -> OsString;
```

```rust
// crates/bower-shared/src/uri.rs
pub fn percent_encode_path(bytes: &[u8]) -> String;
pub fn file_uri(at: &Location) -> Option<String>;
```

```rust
// crates/bower-portal
pub fn decode_request(mode: PickerMode, title: &str, options: &HashMap<String, OwnedValue>)
    -> Result<PickerRequest, RequestError>;
pub fn result_map(outcome: PickerOutcome, mode: &PickerMode)
    -> Result<HashMap<String, OwnedValue>, RequestError>;
pub fn serve(connection: zbus::Connection, requests: RequestSender, outcomes: OutcomeReceiver)
    -> zbus::Result<()>;
```

```rust
// crates/bower-ui/src/picker/model.rs
pub enum PickerFocus { Places, List, Path, Filter, Choices, SaveName, NewFolder, Cancel, Accept, Overwrite }

pub enum PickerAction {
    MoveCursor(i32), Top, Bottom, Page(i32), Enter, ToggleMark, MarkRange,
    SelectAll, Back, Forward, Up, OpenLocation(String), ToggleHidden,
    SetFilter(usize), SetChoice(String, String), SaveName(String),
    NewFolder(String), ConfirmOverwrite(bool), Cancel, Accept, Close,
}

pub struct PickerModel {
    pub request: PickerRequest,
    pub folder: Location,
    pub history: DirHistory,
    pub entries: Vec<PickerEntry>,
    pub cursor: usize,
    pub marks: BTreeSet<Location>,
    pub filter: Option<Filter>,
    pub choices: Vec<ChoiceState>,
    pub save_name: String,
    pub path_edit: Option<String>,
    pub hidden: bool,
    pub places: Vec<Place>,
    pub error: Option<String>,
    pub overwrite: Option<Location>,
    pub new_folder: Option<String>,
    pub focus: PickerFocus,
    pub hover: Option<PickerFocus>,
    pub busy: bool,
}
```

The model calls only `Storage::read_dir`, `Storage::stat`, and
`Storage::create_dir` through the worker seam. It keeps no direct file system
call (C-44).

```ini
# $XDG_DATA_HOME/xdg-desktop-portal/portals/bower.portal
[portal]
DBusName=org.freedesktop.impl.portal.desktop.bower
Interfaces=org.freedesktop.impl.portal.FileChooser
UseIn=Hyprland
```

```ini
# $XDG_CONFIG_HOME/xdg-desktop-portal/portals.conf or the active desktop-specific file
[preferred]
org.freedesktop.impl.portal.FileChooser=bower;gtk
```

```ini
# $XDG_DATA_HOME/dbus-1/services/org.freedesktop.impl.portal.desktop.bower.service
[D-BUS Service]
Name=org.freedesktop.impl.portal.desktop.bower
Exec=/absolute/path/bower __portal
SystemdService=bower-portal.service
```

```ini
# $XDG_CONFIG_HOME/systemd/user/bower-portal.service
[Unit]
Description=Bower file chooser portal backend
[Service]
Type=dbus
BusName=org.freedesktop.impl.portal.desktop.bower
ExecStart=/absolute/path/bower __portal
[Install]
WantedBy=default.target
```

The active portal configuration is
`$XDG_CONFIG_HOME/xdg-desktop-portal/${XDG_CURRENT_DESKTOP,,}-portals.conf`
when that file exists. Otherwise it is
`$XDG_CONFIG_HOME/xdg-desktop-portal/portals.conf`.
The helper creates the file with only the FileChooser key when no user file
exists. Lower-precedence system files keep their other interfaces.
The helper keeps a backup beside each changed file and prints one rollback
command.

## Mouse support

| Surface | Left click | Double click | Right click | Wheel | Drag |
| --- | --- | --- | --- | --- | --- |
| Place row | Open place | Open place | Select row, no menu | Scroll places | Reject drop |
| Breadcrumb segment | Open parent segment | None | No menu | None | None |
| Location entry | Focus and place caret | Select all | No menu | None | None |
| File or folder row | Select and focus. Ctrl toggles mark | Enter folder or accept file | Select row without open, no menu | Move cursor | No drag start. Reject drop |
| List empty area | Focus list | None | No menu | Scroll list | None |
| Filter combo | Open filter list | None | No menu | None | None |
| Choice control | Select option or toggle check box | None | No menu | None | None |
| Save name field | Focus and place caret | Select all | No menu | None | None |
| New Folder field or button | Focus field or open it | None | No menu | None | None |
| Cancel button | Cancel request | None | No menu | None | None |
| Accept button | Accept request | None | No menu | None | None |
| Overwrite confirmation row | Confirm overwrite | None | No menu | None | None |
| Error line retry action | Retry read or action | None | No menu | None | None |

Every clickable row and control shows a hover tint. Each pointer path calls
the same `PickerAction` as its key path. The picker has no right-click menu in
V1 because its rows hold only select, open, and accept actions (NG-52). It
starts no drag and accepts no drop (NG-51).

A separate picker window has no backdrop and no internal title row. Its
Cancel button, `Esc`, and window close event cancel the request. Pointer
checks cover each row and control in the GPUI test seam (C-46, R-236, R-240,
AG-37). A manual check on Hyprland covers the hover look and window close.

## Keyboard and accessibility

| Key | Action |
| --- | --- |
| `Up`, `Down`, `PageUp`, `PageDown`, `Home`, `End` | Move the list cursor |
| `Enter` | Enter a folder or accept the selection |
| `Space` | Toggle the mark in multiple mode |
| `Ctrl` click, `Shift` click, `Ctrl+A` | Toggle one mark, mark a range, mark all visible entries |
| `Tab`, `Shift+Tab` | Walk the focus stops Places, List, Path, Filter, Choices, SaveName, NewFolder, Cancel, Accept |
| `Esc` | Cancel the request |
| `Ctrl+L` | Open the location entry |
| `Ctrl+H` | Move the focus to the places column |
| `Ctrl+J`, `Ctrl+K` | Move the places cursor between Places, Devices, Remote, and Favorite files |
| `.` | Toggle hidden files |
| `Ctrl+Shift+N` | Open New Folder in save modes |

Each focus stop reports its AccessKit role, name, and state. List rows report
`ListItem` with the name, kind, marked state, and cursor state. Buttons report
`Button`. Fields report `TextInput`. The picker text uses Fluent ids in
`assets/i18n/en-US/bower.ftl` and theme tokens from `colour::token`. The
picker adds no global keymap rows because it is a separate modal service
(A-111, R-236, D-230).

## Edge cases and errors

| Case | Behaviour | Serves |
| --- | --- | --- |
| `Close` before the dialog opens | Reply cancel with response `1`, export no window, remove no object that was not created. | R-228 |
| Two applications open pickers at once | Open two windows with separate request ids and state. A close of one keeps the other. | R-228, N-46 |
| Caller is not the owner of `org.freedesktop.portal.Desktop` | Reject the call with response `2` and open no window. | R-237, AG-38 |
| Handle path is malformed, duplicate, or already used | Reply response `2` and open no window. | R-228, R-237 |
| Bad option type, oversized text, too many entries, or bad path bytes | Reply response `2` and open no window. Unknown option keys drop. | R-237, AG-33 |
| `current_file` set with `current_name` and `current_folder` | Use the valid `current_file` parent and file name first. | R-238, A-113 |
| Non-UTF-8 file name or selected path | Keep raw bytes. Encode each byte outside the unreserved set in the `file://` URI. | R-226, R-227, AG-38 |
| Selected path is not local | Drop it from `uris`. Return response `2` when no URI remains. | R-226, R-227, AG-38 |
| `current_folder` is missing, relative, or unreadable | Start at home. Show the reason on the error line when the folder fails to read. | R-234, R-238 |
| Folder is empty or the filter matches no file | Show the empty message. Keep the path bar, Cancel, and Accept rules active. | R-234, R-235 |
| Filter hides a file that the user types by path | Accept the typed local path. Return the selected filter. | R-235, A-114 |
| New Folder name exists or is invalid | Keep the field open and show one error line. Do not create a directory. | R-234, R-237 |
| Symlink points to a directory | Enter it as a folder. Return the symlink path as selected. | R-229, R-235 |
| Save target exists | Show one overwrite confirmation row. Cancel keeps the dialog. | R-227, A-107 |
| SaveFiles name is empty, holds `/`, is `.` or `..`, or holds NUL | Reply response `2` and open no window. | R-227, R-237, AG-34 |
| SaveFiles target name exists | Choose `name (1).ext` with `keep_both_name` and return URIs in input order. | R-227, A-107, AG-34 |
| SaveFiles `files` list is empty | Reply response `2` and open no window. | R-227, R-237 |
| Storage read or accept check fails | Send `PickerOutcome::Failed(reason)`, reply response `2`, and show one error line while the window stays open for retry. | R-228, R-234, AG-33 |
| Window closes or the compositor destroys it | Send Cancel, reply response `1`, and remove the request entry and object. | R-228, N-46, AG-36 |
| Late user action after close | Drop it. It answers no other request. | R-228, AG-36 |
| Bower `.portal` or interface is absent | The frontend uses `gtk` from the fallback list. | A-105, D-225 |
| Bower is selected and its service fails | The call fails with response `2`. The frontend does not retry `gtk`. `--portal-check` reports the failure. | A-105, R-232, D-225 |
| Install reruns | Keep one copy of each file and one FileChooser key. Keep one backup. | R-230, AG-35 |
| Active desktop-specific portal config exists | Edit that file, not `portals.conf`. Keep every other key. | R-230, D-224 |
| Portal restart fails | Print the failed unit and the rollback steps. Leave the files in place. | R-230 |
| Frontend reports FileChooser version 3 | Diagnostic warns that version 4 is absent and that Electron may fall back. | R-232 |
| Firefox profile is absent or not named | Print `about:config` steps and write no profile file. | R-231, A-116 |
| Default directory handler change fails | Print the failed file and keep the old entry. Print the reversal command. | R-233 |

## Decisions

| ID | Decision | Why | Rejected | Serves |
| --- | --- | --- | --- | --- |
| D-220 | Use hidden `bower __portal` mode and a `bower-portal` library crate. | The portal runs in a separate process and stays one binary. | Add a second `bower-portal` binary. | A-101, C-47, N-46 |
| D-221 | Put pure picker types in `bower-core`, D-Bus in `bower-portal`, and views in `bower-ui`. | The crate graph stays acyclic and the UI keeps no D-Bus or file call. | Put shared types in `bower-portal`. | A-102, C-44, C-49 |
| D-222 | Use async zbus handlers and a small `oneshot` waker channel per request. | `Close` reaches an open request without an extra runtime dependency. | Block one handler thread per call or add a channel crate. | R-228, C-43, N-47 |
| D-223 | Return host `file://` URIs and leave sandbox export to the frontend. | The portal frontend owns the document portal rules. | Export files from the backend. | A-103 |
| D-224 | Edit the active user portal configuration and keep other keys with a backup. | A desktop-specific user file takes precedence, and other interfaces must stay. | Rewrite the whole `portals.conf` file. | R-230, A-104, C-48 |
| D-225 | Put `gtk` after `bower` in the FileChooser list. | It covers a missing `.portal` file or interface at selection. It is no runtime retry. | Set `none` or promise runtime fallback. | A-105, R-230 |
| D-226 | Register only local path selection in V1. | The portal contract returns local `file://` URIs. | Add remote KIO or GVFS support in the first release. | A-106, NG-47 |
| D-227 | Create no file in save modes. Use `keep_both_name` for SaveFiles collisions and `current_file` first. | The application writes the file. The picker returns a path only. | Create or truncate a file at accept. | R-227, R-238, A-107, A-113 |
| D-228 | Keep environment changes user-level and opt-in with backup and reversal. | Toolkit portal flags have app-specific effects. Firefox preferences belong to a profile. | Set global `/etc/environment` values or scan every profile. | R-231, A-108, A-116 |
| D-229 | Match MIME filters with a built-in suffix table in `bower-core`. | C-43 forbids a MIME crate, and filters are advisory. | Add a MIME dependency or call an external tool for each row. | R-226, R-235, A-114, A-115 |
| D-230 | Add a dedicated picker model, delegate, focus type, and fixed action keys. | Existing `Root` and `PaneDelegate` hold one app state and one pane id. The picker needs its own state and focus. | Reuse `Root` or add picker rows to `keymap.toml`. | R-229, R-234 to R-236, C-46, N-48 |
| D-231 | Authorize the frontend owner and validate the handle, options, and caps before a window opens. | A direct caller or malformed input must not open a dialog or stall the service. | Trust all session-bus callers. | R-228, R-237, AG-33, AG-38 |
| D-232 | Parse `parent_window` and `modal` in V1 but attach no parent window. | A Wayland parent window cannot attach reliably from another process. | Wait for a working cross-process modal protocol. | A-110, R-228, NG-53 |
| D-233 | Make `--portal-check` read-only and exit before socket and window start. | The diagnostic must work when the main window and backend service are absent. | Print from the running window loop. | R-232, C-47, C-48 |
| D-234 | Edit `mimeapps.list` around the existing default and leave `FileManager1` untouched. | The reversal must restore the old handler and file-manager calls must keep working. | Replace the whole MIME file or rename the service. | R-233, C-48 |
| D-235 | Read places through the binary adapter and pass them to the picker. | `bower-ui` keeps no file call, and `boot_places` already builds the fixed and mount rows. | Read `xdg-user-dir` and favorites in the view. | R-234, A-112, C-44 |
| D-236 | Show path and validation errors on one error line and keep the dialog open. | A bad path or failed read must allow a retry without a new portal request. | Close the dialog on an error. | R-234, R-237, AG-33 |
| D-237 | Put `current_folder` on `PickerRequest` for every mode. | `Open` and `SaveFiles` need the R-238 start folder, and their `PickerMode` variants hold no folder field. | Drop the option or widen every mode variant. | R-238 |
| D-238 | Use explicit GPUI quit mode and quit when the request channel closes. | The portal process must serve later requests after the last picker window closes. | Rely on D-Bus activation for every request. | R-228, N-46 |
| D-239 | Reuse the Bower sidebar surface metrics, glyphs, row layout, and section headings for picker places. Long names use ellipsis and a full-name tooltip. | The picker left column must match the familiar Bower sidebar and remain readable with long names. | Show a separate flat text list with custom headings. | R-239, R-241, A-112 |
| D-240 | Remove the picker internal title row and Close button. Keep the request title as the compositor window title. | The title row repeats the window title and the Close button conflicts with Cancel and window close. | Keep the request title and a duplicate Close control. | R-240, R-229 |

## Testing

| Requirement | How it is proven | Command or check |
| --- | --- | --- |
| R-225, R-226, R-227, R-238 | Unit tests decode every option and default, check filter and MIME rules, validate names, build each result map, and check URI bytes. | `cargo test -p bower-core picker` and `cargo test -p bower-portal` |
| R-237, AG-33, AG-34, AG-38 | Unit tests cover caller owner, bad handle, duplicate handle, caps, bad names, empty files, non-local paths, and URI order. | `cargo test -p bower-portal` |
| R-228, N-46, N-47, AG-36 | Private-bus tests cover Request export, `Created`, accept, cancel, `Close`, two open requests, late result drop, and object removal. An opt-in test uses the real frontend. | `cargo test -p bower-portal service` and `scripts/test-file-picker-portal.sh` |
| R-229, R-234, R-235, R-236, N-48, AG-37 | Model, key, pointer, hover, accessibility, Fluent, theme, filter, choice, path, hidden, New Folder, overwrite, and window close tests. | `cargo test -p bower-ui picker` and manual check M-1 |
| R-230, R-231, R-232, R-233, C-48, AG-35 | Script tests use a temporary HOME, XDG directories, a fake `systemctl`, and `--no-restart`. Tests cover idempotence, active config file, backup, rollback, uninstall, toolkit routes, MIME revert, and untouched keys. | `cargo test -p bower portal_install` and `bash -n scripts/install-file-picker.sh` |
| R-225, R-228, R-232, N-47 | Binary tests cover hidden `__portal` dispatch and `--portal-check` output in a temporary XDG home. | `cargo test -p bower portal_picker` and `cargo test -p bower portal_check` |
| All requirements | Full workspace regression and the live Hyprland checks. | `cargo test --workspace`, manual checks M-1 to M-5 |

## Risks and limits

| Risk | Mitigation |
| --- | --- |
| An application never calls the portal | Provide the toolkit matrix and a live D-Bus check. Patch or replace the app dialog path only where a real user needs it. |
| A window cannot attach to a Wayland parent from another process | Parse `parent_window` and `modal` only. Test focus and window close on Hyprland. |
| GPUI window close or last-window exit differs from the plan | Add a close-hook test and manual check M-1. Keep the process alive with no window only when no request is active. |
| A malformed option or huge list stalls the service | Apply caps and handle checks before any window opens. A `Close` path uses a separate waker. |
| A bad portal config edit hides other interfaces | Edit only the active user file and one key. Keep a backup and test another interface key unchanged. |
| A desktop-specific portal config takes precedence | Detect and edit the active desktop-specific file first. Test both files. |
| A toolkit environment variable breaks an app | Write only opt-in `environment.d` lines and per-profile Firefox pref. Provide one reversal command. |
| A sandboxed app gets an unsafe path | Return only host `file://` URIs with `writable=false`. The frontend document portal controls access. |
| A MIME filter disagrees with the system MIME database | Keep the suffix table small and advisory. The path entry accepts an outside file. |
| Toolkit route claims for GTK 3, Firefox, and Chromium are unverified | Mark them unverified in research. Record the live app audit in M-3 before release. |
| Existing file-manager behavior regresses | Keep `install.sh`, `org.freedesktop.Application`, and `FileManager1` unchanged. Run the full workspace suite after each phase. |

## Wave order

W1 -> W2: the portal mapping and UI model build on the core picker contract and
URI helper. W2 -> W3: the service and view build on the mapping and model.
W3 -> W4: the binary modes, script routing, and README use the service,
window boot, and script core. W1-T3 -> W4-T2: the routing task extends the
install script after its core file and tests exist.
