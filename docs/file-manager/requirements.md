# file-manager: requirements

**Status:** planned
**Feature:** file-manager
**Builds on:** [initial](../initial/requirements.md), [overlays](../overlays/requirements.md)

Bower shows files and moves them. It cannot yet act as a full file manager. It
has no clipboard register, no metadata editor, no trash browser, no device
control, and no privileged path. It also draws a preview panel that shows only
metadata.

Oxeye already holds a preview overlay (`oxeye --preview FILE`). This feature
makes bower the manager and makes oxeye the preview. It adds archive
navigation, a durable undo journal, and a password path for privileged work.

## Behaviours

| ID | Requirement |
| --- | --- |
| R-96 | The window holds a sidebar, a main pane, and a one-line status bar at the bottom. The preview panel and the `preview:toggle` command are removed. |
| R-97 | `l` or `Right` on a file starts an oxeye preview of that file. On a directory it enters the directory. On an archive file it enters the archive. |
| R-98 | `Enter` opens a file in its default program, enters a directory, or extracts an archive file. A preview never changes the default program. |
| R-99 | One preview runs at a time. A second request while a preview runs is rejected. The next request works after the process exits. |
| R-100 | The preview starts `oxeye --preview <path>`. `preview.program` in `config.toml` names another program. When `preview.enabled` is false, `preview:open` shows a message and starts no process. |
| R-101 | A missing program shows a message and starts no process. |
| R-102 | A task item that fails with a permission denial asks once to retry the failed items of that task with elevated rights. A yes runs those items through the helper. |
| R-103 | `pane:elevate` turns on root mode for the focused pane after one authentication request. `pane:drop-elevation` turns it off. The pane shows a marker in root mode. |
| R-104 | Root mode reads and lists a directory that the user cannot read. A failed authentication leaves the pane unchanged. |
| R-105 | Every elevated call runs in a separate process started by `pkexec`. The window process holds no password and runs no elevated code. |
| R-106 | The helper accepts one request, runs the file operations, reports progress and the result, and exits. It opens no window and reads no config. |
| R-107 | The helper refuses `file:execute` and any operation outside the request. It runs no shell and no arbitrary program. |
| R-108 | Root mode is not written to the session file. A restart starts every pane without root mode. |
| R-109 | The register holds the marked entries or the cursor entry, plus a copy or cut flag. `file:yank`, `file:cut`, and `clipboard:clear` change it. |
| R-110 | `file:paste` copies the register into the focused pane directory. A cut register moves it, and a completed move clears the register. |
| R-111 | The system clipboard carries the `text/uri-list` of the register when `wl-copy` is present. A system paste reads `wl-paste` when it is present. |
| R-112 | `file:duplicate` copies each item beside its source with the keep-both name. |
| R-113 | `file:chmod`, `file:chown`, and `file:touch` change the mode, the owner and group, and the times of the item list. Each asks for its value in an input row. |
| R-114 | `file:properties` shows the path, kind, size, mode, owner, group, and three times of the cursor entry, or of each marked entry, in one overlay. |
| R-115 | `trash:browse` opens the sidebar Trash place in a pane. `trash:restore` restores the marks, and `trash:empty` removes every item after a confirm. A mark that names no trash item is rejected with a message. |
| R-116 | `device:mount`, `device:unmount`, and `device:eject` act on a mount row or a mount point. They use UDisks2 over D-Bus. A missing UDisks2 gives a message. |
| R-117 | `file:checksum` computes SHA-256 of each item on a task and shows the sums in a copyable overlay. |
| R-118 | `select:all`, `select:none`, `select:invert`, `select:glob`, and `select:same-ext` change the mark set. `select:glob` asks for a pattern. |
| R-119 | `file:copy-path`, `file:copy-name`, and `file:copy-uri` put one text on the system clipboard. |
| R-120 | `pane:follow-link` moves the pane to the target of a symlink. A directory target enters the directory, and a file target opens the parent with the cursor on the file. A broken link is rejected with a message. |
| R-121 | `archive:browse` enters the cursor archive at its root. The pane lists the directories and files inside. |
| R-122 | An archive location is read only. Copy out, open, preview, checksum, properties, folder size, select, and the current-listing search work inside. Paste, create, rename, delete, trash, cut, chmod, chown, touch, compress, extract, recursive search, and execute are rejected. |
| R-123 | At the archive root, `pane:parent` returns to the archive file in its folder. A damaged archive gives a message and no crash. |
| R-124 | An open or a preview of an archive entry extracts the entry to a temporary file under `$XDG_RUNTIME_DIR/bower/` and starts the program. A preview removes the file when the preview exits, and an open keeps it until the next bower start. |
| R-125 | The tab and the pane header show the archive name and the path inside the archive. |
| R-126 | `file:folder-size` computes the total size of each marked directory on a task. The size column and a notification show the result. |
| R-127 | `file:execute` runs an executable file in the pane directory after a confirm. A file without the execute bit is rejected. |
| R-128 | An undo journal survives a restart. `file:undo` reverts the last completed operation, and `file:redo` applies it again. |
| R-129 | `undo:history` lists the last 20 journal entries with the operation, the path, the time, and the state. `Enter` on a done row undoes it and every later done entry in order, and stops at the first failure. `Enter` on an undone row redoes up to that row. |
| R-130 | `file:delete` leaves the registry. `d` and `D` both run `file:trash`, so every delete goes to the freedesktop trash. `trash:empty` is the only permanent removal, and undo cannot revert it. |
| R-131 | The command palette lists every command of the File, Select, View, Tab, and App groups. It hides only the Navigate group and the `focus:` keys. |
| R-132 | Inside an archive, the palette hides every command that R-122 and R-138 reject. Every other group rule of R-131 stays. |
| R-133 | `Space` toggles the mark of the cursor entry and moves the cursor down one row. A file command that acts on entries applies to the mark set when it is not empty, and to the cursor entry otherwise. |
| R-134 | The app builds and runs on Wayland only. The `x11` feature and the X11 build are removed. |
| R-135 | The status bar shows the name, kind, size, mode, change time, mark count, item count, and focused pane path of the cursor entry. An empty pane shows the path, `0 items`, and `0 marked`. |
| R-136 | When the register is empty, `file:paste` reads `text/uri-list` from `wl-paste` and copies the listed local entries into the pane. A URI that does not name a local file is skipped with a message. |
| R-137 | `file:undo` and `file:redo` cover chmod, chown, and touch. The journal records the old mode, owner, group, and times. |
| R-138 | Inside an archive, `file:open-with` and `file:compress` are rejected, and `file:copy-uri` is rejected. `app:shell` and `app:terminal` start in the directory of the archive file. |
| R-139 | Root mode lists and reads entries for copy, move, trash, and metadata operations. A preview, checksum, or folder size of an entry that the user cannot read is rejected with a message. A shell, a terminal, or `file:execute` in a root-mode pane is refused. |
| R-140 | On start the journal drops records older than 30 days or past 100 entries, and sets the next id above the highest kept id. |
| R-141 | When a plan replaces an existing target, it moves the old target to `$XDG_STATE_HOME/bower/undo/backup/<id>/` before the write. Undo restores that target, and the backup is pruned with its record. |
| R-142 | A task that fails partway records the items that completed. Undo reverts those items. |
| R-143 | The context menu shows the same commands as the palette for the focused pane, and it hides the commands that R-122 and R-138 reject. |
| R-144 | An old `theme.toml` loads without error. `region.preview_bg` is accepted and ignored, and `region.status_bg` sets the new bar. |

## Quality attributes

| ID | Requirement |
| --- | --- |
| N-14 | The oxeye overlay shows its first frame within 400 ms for a local file under 10 MB. |
| N-15 | One retry asks for one password for the failed items of a task. It does not ask for each item. |
| N-16 | No file system call and no `pkexec` wait runs on the UI thread. |
| N-17 | The product stays one binary. The elevated helper is a hidden mode of the same binary. |
| N-18 | Root mode lists a directory of 10 000 entries within 2 s after authentication. |
| N-19 | Every new command has a palette row and a default key chord. |
| N-20 | An archive of 10 000 entries opens its root listing within 500 ms. |
| N-21 | The undo journal holds at least 100 entries, and one undo step takes under 500 ms for 1 000 paths. |
| N-22 | An archive entry preview above 256 MB is refused with a message and no extraction. |
| N-23 | A palette row reflects the focused pane on the same frame as a focus or directory change. |
| N-24 | The status bar updates on the same frame as a cursor move or a mark change. |

## Out of scope

| ID | Item |
| --- | --- |
| NG-13 | Network backends such as SFTP and SMB. |
| NG-14 | Writes inside an archive. The archive backend is read only. |
| NG-15 | Nested archives. One archive level opens. |
| NG-16 | Undo of `trash:empty`. |
| NG-17 | A preview panel inside the window. The panel is removed (R-96). |
| NG-18 | A long-lived root daemon or a setuid helper. |
| NG-19 | A preview of a root-only file in root mode. |
| NG-20 | A mount operation through the elevated helper. |
| AG-10 | A password on disk, in a log, in an argument, or in the environment. |
| AG-11 | A helper that runs a shell, a user command, or a program as root. |
| AG-12 | A root-mode pane that survives a restart. |
| AG-13 | A preview process that outlives bower. |
| AG-14 | An overwrite that drops a file without the conflict row. |
| AG-15 | An undo that overwrites a path that changed after the operation. |
| AG-16 | An archive entry path that leaves the archive root. |
| AG-17 | A delete or a trash that leaves no journal entry. |

## Constraints

| ID | Constraint |
| --- | --- |
| C-15 | `pkexec` and a running polkit agent are the only elevation path. |
| C-16 | Oxeye is an external program with no IPC and one file per call. |
| C-17 | Wayland only. The `x11` feature is removed, and `wayland` is the default build. |
| C-18 | An old `config.toml` loads without error. Removed keys are accepted and ignored. |
| C-19 | The new IDs start at R-96, N-14, NG-13, AG-10, C-15, Q-7, A-7, and D-79. |
| C-20 | The docs live in `docs/file-manager/` on `feat/file-manager`. |
| C-21 | The undo journal lives in `$XDG_STATE_HOME/bower/undo/`. The preview temp lives in `$XDG_RUNTIME_DIR/bower/`. |
| C-22 | The archive backend reads `zip`, `tar`, and `tar.gz` at one level. |
| C-23 | The app also writes the preview temp under `$XDG_RUNTIME_DIR/bower/`. This adds one write place to C-5 of initial. |

## Answered by you

| ID | Question | Answer |
| --- | --- | --- |
| Q-7 | Does the preview panel stay? | No. Remove the panel. Oxeye is the only preview, and it previews files only. |
| Q-8 | Which privilege mechanism? | `pkexec` only. |
| Q-9 | Where may elevated access apply? | Retry a denied task, and root mode on a pane for browsing. |
| Q-10 | Which operations are in scope? | The full list: clipboard, metadata, trash, devices, checksums, selection, archive navigation, undo, folder size, and execute. |
| Q-11 | Should a permanent delete be undoable? | Every delete goes to the trash. The sidebar Trash holds it, and undo restores from there. Emptying the trash is final. |
| Q-12 | Which platforms does the app target? | Wayland only. Remove X11. |
| Q-13 | Where does the file information live? | A status bar at the bottom. The right panel is removed. |

## Decisions made for you

Override any row by telling me the ID and what you want instead.

| ID | Question | Chose | Why |
| --- | --- | --- | --- |
| A-7 | Feature name | `file-manager` | It covers the operations, the preview, the archive view, and the privilege path. |
| A-8 | `l` and `Right` on a directory | Enter the directory | Oxeye accepts one file and shows an error for a directory. |
| A-9 | Preview concurrency | One process, one rejection | A second overlay would cover the first with no way to close it. |
| A-10 | X11 support | Removed from the app | The user wants Wayland only (Q-12). |
| A-11 | polkit policy | The default `org.freedesktop.policykit.exec` action | No policy file to install. The desktop agent prompts. |
| A-12 | Retry shape | One confirm row for the failed items of a task | One password for many files. A row per file is noise. |
| A-13 | System clipboard | `wl-copy` and `wl-paste` when present | No new clipboard protocol code. The internal register always works. |
| A-14 | Archive keys | `l` and `Right` enter the archive. `Enter` extracts it | The user's rule separates browsing from extraction. |
| A-15 | Undo scope | Persistent journal, redo, and a history overlay | A restart must not lose the last operation. |
| A-16 | Metadata edits | One input row per value | The typed row and the confirm row already exist (R-85). |
| A-17 | Device control | UDisks2 over D-Bus only | UDisks2 is the desktop standard and holds the mount policy. |
| A-18 | `config.toml` ratio | Two parts, and a three-part file drops the third | An old file must load (C-18). |
| A-19 | Preview crate | Delete `bower-preview` | The panel is gone, so the provider seam has no user. |
| A-20 | Feature split | One feature, eight ordered waves | The groups share one registry, one storage seam, and one UI. |
| A-21 | Delete path | One trash command. Remove `file:delete`, and bind `d` and `D` to `file:trash` | The sidebar Trash already shows the item, and two commands with one effect are noise. |
| A-22 | Archive preview temp | Under `$XDG_RUNTIME_DIR/bower/`, removed on exit | Runtime storage is private and cleaned at logout. |
| A-23 | Undo journal size | 100 entries or 30 days, whichever comes first | A bounded journal keeps the state directory small. |
| A-24 | History overlay | Last 20 entries, `Enter` undoes to that row | One gesture covers several steps. |
| A-25 | Archive copy out | A cross-scheme copy through the storage router | The plan builder and the task engine stay unchanged. |
| A-26 | Palette source | The registry, with no second list | One command table serves the palette, the keymap, and the context menu. |
| A-27 | Palette group filter | Hide Navigate only, and show Select | A selection is a file operation, and a cursor move is not. |
| A-28 | Palette context | The palette reads the focused pane | An impossible row is noise. |
| A-29 | `Space` after a toggle | Move the cursor down one row | A run of files takes one key per file, as Yazi does. |
| A-30 | Multi-item views | `file:properties`, `file:checksum`, and the copy-text commands read the mark set | The mark set is the item list for every file operation. |
| A-31 | File information | A one-line status bar, and no right panel | The list keeps its width, and oxeye is the preview. |
| A-32 | System paste | `file:paste` with an empty register reads `wl-paste` | The system clipboard is the second source, and the register stays first. |
| A-33 | Device control | UDisks2 only, and no helper mount | A root mount operation is a larger surface than a file write. |
| A-34 | Root-only preview | Rejected with a message | A root copy to a user temp is a new exfiltration path. |
| A-35 | Undo of metadata | The journal stores the old mode, owner, group, and times | A really good undo covers chmod, chown, and touch. |
| A-36 | Mount and archive shell | A shell in an archive starts in the container folder | The shell needs a real working directory. |
| A-37 | Overwrite undo | A replaced target goes to the undo backup before the write | A replace that loses the old file is not a good undo. |
| A-38 | Partial task undo | A failed task records its completed items | The done work must be revertible. |
| A-39 | Context menu source | The registry, with the palette availability rule | The palette and the menu must not disagree. |
| A-40 | Theme migration | Keep `preview_bg` as an ignored field and add `status_bg` | An old theme file must load. |
