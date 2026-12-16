# file-picker: requirements

**Status:** draft
**Feature:** file-picker
**Builds on:** [initial](../initial/requirements.md), [file-manager](../file-manager/requirements.md), [favorites](../favorites/requirements.md)

Bower is a file manager. Linux applications ask a desktop portal for file
dialogs. The portal frontend sends the request to a backend. This feature
makes Bower a FileChooser backend and supplies a Bower picker window and the
user files that select it.

## Behaviours

| ID | Requirement |
| --- | --- |
| R-225 | Bower exposes a D-Bus activatable backend `org.freedesktop.impl.portal.desktop.bower` at `/org/freedesktop/portal/desktop`. It implements `org.freedesktop.impl.portal.FileChooser` version 4 with `OpenFile`, `SaveFile`, and `SaveFiles`. |
| R-226 | `OpenFile` supports single and multiple selection, `directory=true` folder selection, `filters`, `current_filter`, `current_folder`, `choices`, `title`, `accept_label`, and `modal`. It returns `uris`, `choices`, and `current_filter`. |
| R-227 | `SaveFile` supports `current_name`, `current_file`, `current_folder`, `filters`, `current_filter`, and `choices`. It returns one `file://` URI, `choices`, and `current_filter`. `SaveFiles` selects a folder and returns one `file://` URI for each requested name in order. |
| R-228 | Every backend call exports an `org.freedesktop.impl.portal.Request` object at the handle path and emits `Created`. The method reply stays pending until accept, cancel, or `Close`. A late result drops. Concurrent requests keep separate state. |
| R-229 | The picker window shows the request title and accept label, the current folder, a file or folder list, filters, choices, and a save name field when needed. It uses Bower storage, keyboard, pointer, hover, and accessibility rules. |
| R-230 | A user install script adds the `.portal` file, the D-Bus activation file, and a systemd user unit. It sets `org.freedesktop.impl.portal.FileChooser=bower;gtk` in `portals.conf` and leaves other portal interfaces unchanged. |
| R-231 | The install helper documents and can opt in toolkit routing: GTK portal variables, the Firefox file-picker preference, and `QT_QPA_PLATFORMTHEME=xdgdesktopportal`. It keeps a backup and a rollback path. |
| R-232 | A diagnostic mode reports the active FileChooser backend, the backend service state, the selected install files, and the relevant session variables. It prints the commands for a live D-Bus trace. |
| R-233 | The install helper can opt in Bower as the default `inode/directory` handler. It keeps the existing `org.freedesktop.FileManager1` service and prints the reversal command. |

## Quality attributes

| ID | Requirement |
| --- | --- |
| N-46 | A portal dialog runs outside the running Bower file-manager window. Closing a dialog releases its window, request state, and child resources. |
| N-47 | Request parsing, result mapping, filter matching, URI encoding, cancellation, and concurrency run in tests without a live dialog. An opt-in test uses a private session bus and the real xdg-desktop-portal frontend. |

## Out of scope

| ID | Item |
| --- | --- |
| NG-45 | Forced replacement of toolkit dialogs in applications that never call the portal. |
| NG-46 | Windows and macOS file dialogs. |
| NG-47 | Remote KIO or GVFS locations in the first release. |
| NG-48 | Rich previews or thumbnails inside the picker. |
| NG-49 | Replacement of the `org.freedesktop.portal.Desktop` frontend. |

## Constraints

| ID | Constraint |
| --- | --- |
| C-43 | The feature adds no new runtime dependency beyond the existing workspace crates and `zbus`. |
| C-44 | `bower-core` and `bower-ui` keep no direct file system call. File reads use `bower-fs` storage. |
| C-45 | The first release targets Linux Wayland sessions. Hyprland is the first test session. |
| C-46 | The repository `AGENTS.md` mouse parity rule applies to every new picker control and row. |

## Decisions made for you

Override any row by telling me the ID and what you want instead.

| ID | Question | Chose | Why |
| --- | --- | --- | --- |
| A-101 | Process shape | A separate `bower-portal` service binary shares `bower-ui` code. | It avoids the file-manager single-instance socket and keeps a portal crash away from the main window. |
| A-102 | UI ownership | The picker view lives in `bower-ui`. D-Bus code lives in the `bower-portal` crate. | The UI keeps no D-Bus or file system call. |
| A-103 | Sandbox file access | The backend returns host `file://` URIs. The portal frontend performs document-portal export. | This follows the portal contract and avoids a second sandbox bridge. |
| A-104 | Install scope | A new user script handles user files. Existing `install.sh` keeps its one-target contract. | It avoids a breaking change to the current installer. |
| A-105 | FileChooser fallback | `org.freedesktop.impl.portal.FileChooser=bower;gtk`. | The `gtk` backend stays as a fallback for a missing or failed Bower backend. |
| A-106 | First file scope | Local filesystem paths only. | Portal results need local `file://` URIs. Remote support can follow. |
| A-107 | Save collisions | `SaveFile` asks before replacing an existing file. `SaveFiles` adds a numeric suffix when a name exists. | The user keeps control of one explicit save, and a batch save stays one action. |
| A-108 | Toolkit environment | The helper prints and optionally writes user environment settings. It never forces variables on the whole system. | Reports show global GTK portal variables can break some applications. |
