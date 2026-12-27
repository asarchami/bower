# file-picker: requirements

**Status:** done
**Feature:** file-picker
**Builds on:** [initial](../initial/requirements.md), [file-manager](../file-manager/requirements.md), [favorites](../favorites/requirements.md), [mouse](../mouse/requirements.md)

Bower is a file manager. Linux applications ask a desktop portal for file
dialogs. The portal frontend sends the request to a backend. This feature
makes Bower a FileChooser backend and supplies a Bower picker window and the
user files that select it.

## Behaviours

| ID | Requirement |
| --- | --- |
| R-225 | Bower exposes a D-Bus activatable backend `org.freedesktop.impl.portal.desktop.bower` at `/org/freedesktop/portal/desktop`. It implements `org.freedesktop.impl.portal.FileChooser` with `OpenFile`, `SaveFile`, and `SaveFiles`. The frontend advertises version 4. The backend interface has no `version` property. |
| R-226 | `OpenFile` takes the `handle`, `app_id`, `parent_window`, and `title` arguments and the options `accept_label`, `modal`, `multiple`, `directory`, `filters`, `current_filter`, `current_folder`, and `choices`. Defaults are `modal=true`, `multiple=false`, and `directory=false`. `multiple=true` with `directory=true` returns several folders. It returns `uris`, `choices`, `current_filter`, and `writable=false`. |
| R-227 | `SaveFile` takes the shared arguments and options `accept_label`, `modal`, `filters`, `current_filter`, `choices`, `current_name`, `current_folder`, and `current_file`. It returns one URI, `choices`, and `current_filter`. `SaveFiles` takes `accept_label`, `modal`, `choices`, `current_folder`, and `files`. It returns one URI per file in input order and `choices`. Save modes create no file. `SaveFile` confirms an existing target. `SaveFiles` returns a unique `name (n).ext` for a collision. Both reject an invalid file name. |
| R-228 | Every backend call exports an `org.freedesktop.impl.portal.Request` object at the `handle` path before it waits and emits `Created`. The method reply stays pending until accept, cancel, or `Close`. `Close` answers cancel with response `1`. A late result drops. Concurrent requests keep separate state. The service removes the object after the reply. It rejects a bad or duplicate handle with response `2`. |
| R-229 | The picker window shows the accept label, the current folder, a file or folder list, filters, choices, and a save name field when needed. It uses Bower storage, keyboard, pointer, hover, theme, and accessibility rules. |
| R-230 | An install script adds the `.portal` file, the D-Bus activation file, and a systemd user unit. It edits the active user portal configuration and sets `org.freedesktop.impl.portal.FileChooser=bower;gtk` there. It keeps other keys, keeps a backup, reloads systemd, enables and starts the backend unit, restarts the frontend, and stays idempotent. It offers rollback and uninstall. |
| R-231 | The install helper documents and can opt in toolkit routing: GTK and Qt environment variables in `environment.d`, and the Firefox file-picker preference in its profile, with a ready `user.js` and backup. It keeps a backup and a rollback path for every change. |
| R-232 | A diagnostic command reports the active portal configuration path, the selected install files, the active FileChooser backend, the frontend FileChooser version, the backend service state, and the relevant session variables. It prints the commands for a live D-Bus trace. |
| R-233 | The install helper can opt in Bower as the default `inode/directory` handler. It edits `mimeapps.list` with a backup, keeps the existing `org.freedesktop.FileManager1` service, and prints the reversal command. |
| R-234 | The picker has a places column, back, forward, and up actions, a breadcrumb, and an editable location entry that accepts `~` and absolute paths. It lists directories first by name, toggles hidden files with default off, and adds a New Folder action in save modes. It shows empty, unreadable, and error states. It has no Preview button or preview panel. |
| R-235 | Selection supports one or many files and folders with Ctrl click, Shift range, `Space`, and `Ctrl+A`. Keys cover arrows, Home, End, PageUp, PageDown, Tab focus, Enter, double click, Esc, `Ctrl+L`, `Ctrl+H`, `Ctrl+J`, `Ctrl+K`, `.`, and `Ctrl+Shift+N`. `Ctrl+H` focuses the places column. In the places column, `Ctrl+J` and `Ctrl+K` move between Places, Devices, Remote, and Favorite files. Filters hide non-matching files and keep directories. The location entry accepts a path outside the filter. Choices are a combo box or a boolean check box. |
| R-236 | Each clickable picker row and control has a hover state. Each pointer path calls the same action as its key path. The picker has screen-reader roles, names, states, and focus order. Its text uses Fluent message ids and its colours use theme tokens. |
| R-237 | The backend accepts calls only from the owner of `org.freedesktop.portal.Desktop`. It ignores unknown options. It validates and caps strings, lists, paths, choices, and file names. Bad input returns response `2` and opens no window. |
| R-238 | The start folder uses a valid `current_file` parent, then `current_folder`, then home. The `SaveFile` name uses `current_file`, then `current_name`, then stays empty until valid. The first filter starts from a matching `current_filter`. Each choice with an empty initial value starts from its first option, or `false` for a boolean. |
| R-239 | The picker places column matches the Bower sidebar: it uses the same place surface style, kit glyph icons, row layout, and section headings (`Places`, `Devices` when devices exist, `Remote` when saved servers exist, and `Favorite files` when file favorites exist). Folder favorites sit under `Places`. |
| R-240 | The picker window has no internal title row and no Close button. The location bar starts the content, and `Esc`, Cancel, and window close still cancel the request. |
| R-241 | A picker place name or entry name that exceeds its column ends with an ellipsis. Hovering a truncated name shows a floating tooltip with the full name. |

## Quality attributes

| ID | Requirement |
| --- | --- |
| N-46 | A portal dialog runs outside the running Bower file-manager window. Closing a dialog releases its window, request state, and child resources. The portal process stays alive between requests and quits when its request channel closes. |
| N-47 | Request parsing, result mapping, filter matching, URI encoding, cancellation, and concurrency run in tests without a live dialog. An opt-in test uses a private session bus and the real xdg-desktop-portal frontend. |
| N-48 | All storage calls run off the UI thread. The picker lists a 10 000-entry folder within 300 ms after it opens and keeps key handling within one frame. |

## Out of scope

| ID | Item |
| --- | --- |
| NG-45 | Forced replacement of toolkit dialogs in applications that never call the portal. |
| NG-46 | Windows and macOS file dialogs. |
| NG-47 | Remote KIO or GVFS locations in the first release. |
| NG-48 | Any preview button, preview panel, rich preview, or thumbnail inside the picker. |
| NG-49 | Replacement of the `org.freedesktop.portal.Desktop` frontend. |
| NG-50 | Recent files and last-folder memory in the first release. |
| NG-51 | Rename, delete, trash, move, copy, drag and drop, and recursive search inside the picker. |
| NG-52 | Right-click context menus on picker rows and controls in the first release. |
| NG-53 | Transient or modal attachment of the picker window to the caller window in the first release. |

## Anti-goals

| ID | Failure to prevent |
| --- | --- |
| AG-33 | A malformed or huge request opens a window or stalls the service. |
| AG-34 | A `SaveFiles` name leaves the chosen folder or URI order differs from input order. |
| AG-35 | The install helper hides another portal interface or sets a global environment variable. |
| AG-36 | A picker window, request object, or child resource survives its close, or a late result answers a new request. |
| AG-37 | A pointer path runs a different action than its key path, or a control lacks its hover or screen reader name. |
| AG-38 | The backend returns a non-file URI, a path outside the user selection, or accepts a caller other than the frontend owner. |

## Constraints

| ID | Constraint |
| --- | --- |
| C-43 | The feature adds no new runtime dependency beyond the existing workspace crates and `zbus`. |
| C-44 | `bower-core` and `bower-ui` keep no direct file system call. File reads use `bower-fs` storage. |
| C-45 | The first release targets Linux Wayland sessions. Hyprland is the first test session. |
| C-46 | The repository `AGENTS.md` mouse parity rule applies to every new picker control and row. |
| C-47 | The product stays one binary. The portal service is the hidden `bower __portal` mode and the diagnostic is `bower --portal-check`. `bower-portal` is a library crate only. C-3 and N-17 hold. |
| C-48 | The install helper and diagnostic write only the named XDG portal, D-Bus, systemd, environment, and MIME files plus backups. The running app keeps C-4, C-5, and initial D-17. |
| C-49 | Pure picker types and rules live in `bower-core` with no D-Bus or file system call. `bower-portal` decodes D-Bus and runs the service. `bower-ui` draws the view. |

## Decisions made for you

Override any row by telling me the ID and what you want instead.

| ID | Question | Chose | Why |
| --- | --- | --- | --- |
| A-101 | Process shape | The same `bower` binary in hidden `__portal` mode shares `bower-ui` code. | It avoids the single-instance socket, keeps crash isolation, and keeps C-3 and N-17. |
| A-102 | UI ownership | Pure types live in `bower-core`, the view in `bower-ui`, and D-Bus code in the `bower-portal` crate. | The UI keeps no D-Bus or file system call, and the crate graph stays acyclic. |
| A-103 | Sandbox file access | The backend returns host `file://` URIs. The portal frontend performs document-portal export. | This follows the portal contract and avoids a second sandbox bridge. |
| A-104 | Install scope | A new user script handles user files. Existing `install.sh` keeps its one-target contract. | It avoids a breaking change to the current installer. |
| A-105 | FileChooser fallback | `org.freedesktop.impl.portal.FileChooser=bower;gtk`. | The frontend uses `gtk` when the Bower `.portal` file or interface is absent at selection. A runtime backend failure has no retry. |
| A-106 | First file scope | Local filesystem paths only. | Portal results need local `file://` URIs. Remote support can follow. |
| A-107 | Save collisions | `SaveFile` asks before replacing an existing file. `SaveFiles` uses `name (1).ext` from `keep_both_name`. Neither mode creates a file. | The user keeps control of one explicit save, and a batch save stays one action. |
| A-108 | Toolkit environment | The helper prints and optionally writes user environment settings. It never forces variables on the whole system. | Reports show global GTK portal variables can break some applications. |
| A-109 | Picker scope | V1 includes places, history, path entry, hidden toggle, name sort, save New Folder, filters, choices, and multi-select. It excludes previews, search, rename, delete, and drag and drop. | A file picker needs navigation and save basics without becoming a second file manager. |
| A-110 | Parent and modal | V1 parses `modal` and `parent_window`. The picker is its own top-level window with no parent attach. | A Wayland parent window cannot attach reliably from another process. |
| A-111 | Picker keys | Picker actions use fixed dialog keys through `PickerAction`, not `keymap.toml`. | The portal service is a separate process, and dialog keys follow toolkit habits. |
| A-112 | Places sources | Places are Home, Desktop, Downloads, Documents, Pictures, root, mounts, Bower folder favorites, and Bower file favorites. Trash drops. | These are the folders and files a picker uses to choose a target. |
| A-113 | Save start values | `current_file` sets the folder and name first. Then `current_folder` sets the folder and `current_name` sets the name. An empty name keeps Accept disabled. | `current_file` describes an existing save target, and a blank name has no safe default. |
| A-114 | Filter and choice rules | A filter hides non-matching files and keeps directories. A path entry accepts an outside path. An empty choice initial picks the first option or `false`. Results include every choice id in order. | Filters guide selection without blocking it, and every input choice needs one result. |
| A-115 | MIME matching | A built-in suffix table in `bower-core` handles common MIME types and `type/*` wildcards. Unknown types use `application/octet-stream`. | C-43 forbids a MIME crate, and filters are advisory. |
| A-116 | Firefox preference | The helper prints `about:config` steps and can write `user.js` for a named profile with a backup. It scans no profile by default. | Firefox preferences belong to one profile, not the session environment. |
