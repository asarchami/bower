# bower

Bower is a file manager. It shows one window with a sidebar, one or two panes,
and a one-line status bar at the bottom. It runs on Linux in a Wayland
session.

## Requirements

- The pinned nightly Rust channel in `rust-toolchain.toml`. `rustup` reads
  that file, so the build needs no separate toolchain step.
- The system packages for the build: `libwayland-dev`, `libxkbcommon-dev`,
  `libvulkan-dev`, `libfontconfig1-dev`, `libfreetype-dev`,
  `libasound2-dev`, `libssl-dev`, `libdbus-1-dev`, and `pkg-config`.
- `desktop-file-utils`, because `install.sh --check` runs
  `desktop-file-validate`.
- `oxeye` on `PATH` for `preview:open`. A missing program gives a message.
- `wl-copy` and `wl-paste` on `PATH` for the system clipboard. The internal
  register works without them.
- `pkexec` and a polkit agent for root mode.
- A session bus. The app uses `zbus` to answer the file manager and portal
  calls on that bus.

## Build and run

```sh
cargo build --release
cargo run -- <your-path>
```

A run with no path opens the current directory. A file path opens the parent
directory and puts the cursor on the file.

One line builds the crate with the Wayland backend:

```sh
cargo build -p bower-ui
```

CI builds the same feature set (R-134).

## Install

`./install.sh` copies `assets/org.bower.Bower.desktop` to
`$XDG_DATA_HOME/applications/` after one prompt. `./install.sh --check`
validates the entry with `desktop-file-validate` and copies no file.

The script copies no binary. Link the release build into `~/.local/bin`, so a
later rebuild updates the command and no copy drifts (D-58):

```sh
./scripts/dev-link.sh
```

The script builds `target/release/bower`, links `~/.local/bin/bower` to it, and
prints the version and the build time. Run it again after a pull. A copy works
too, but a copy holds an old binary until you repeat the copy:

```sh
install -m 755 target/release/bower <your-path>/bower
```

`BOWER_BIN_DIR` names another link directory. `bower --version` prints the
version and the build time of the binary that answers, so you can check the
link.

A running window keeps the old code in memory. Close every bower window before
the next start. The first process holds the socket `@bower-<uid>`, and a later
call sends its path to that window and exits.

The app writes in six places only (C-5, C-21, C-23, C-29):
`$XDG_CONFIG_HOME/bower/`, `$XDG_DATA_HOME/bower/`, and
`$XDG_STATE_HOME/bower/`. It also writes in `$XDG_RUNTIME_DIR/bower/`,
`$XDG_DATA_HOME/Trash/`, and `$XDG_DATA_HOME/applications/`. The config
directory holds `config.toml`, `keymap.toml`, and `theme.toml`. The data
directory holds `$XDG_DATA_HOME/bower/favorites.toml` for folder and file
favorites. The state directory
holds `$XDG_STATE_HOME/bower/session.toml`, the crash log, and the undo
journal.

The runtime directory holds preview temporary files. The trash directory
holds trashed files. The applications directory holds the desktop entry.

## Config files

Three files live in `$XDG_CONFIG_HOME/bower/` (default `~/.config/bower/`).
The first start writes a default copy
of each file. An existing file is never overwritten (R-45, R-46). The app does
not read a `~/.bower` directory.

`config.toml` holds the settings. One line:

```toml
[general]
leader = "\\"
ratio = [0.18, 0.82]
```

The preview, elevation, and undo keys:

```toml
[preview]
program = "oxeye"
enabled = true
overlay_args = ["--preview"]
archive_max_bytes = 268435456

[elevation]
enabled = true
timeout_seconds = 120

[operations]
undo_limit = 100
undo_max_age_days = 30
```

Bower accepts and ignores the old preview panel keys and `general.preview_delay`
(C-18).

`keymap.toml` holds the chords. One line:

```toml
[mgr]
"t" = "tab:new"
```

`theme.toml` holds the colours. One line:

```toml
[palette]
bg = "#14161a"
```

The status bar uses `region.status_bg`. Bower accepts and ignores the old
`region.preview_bg` key (R-144).

## Status bar

The window holds a sidebar, one or two panes, and a one-line status bar at the
bottom (R-96). The bar shows the name, kind, size, mode, change time, mark
count, item count, and path of the focused pane cursor entry (R-135). An empty
pane shows the path, `0 items`, and `0 marked`. The bar updates on the same
frame as a cursor move or a mark change (N-24). `region.status_bg` sets the bar
colour (R-144).

## Preview

`preview:open` (`l` or `Right`) starts `oxeye --preview <path>` as one overlay
(R-97, R-100). On a directory the key enters the directory. On an archive file
the key enters the archive root. `preview.program` in `config.toml` names
another program.

When `preview.enabled` is false, bower shows a message and starts no process.
A missing program shows a message and starts no process. Bower rejects a second
request while a preview runs, and the open preview stays (R-99). `pane:enter`
(`Enter`) opens a file in its default program, enters a directory, or extracts
an archive file (R-98). Bower kills the preview child on exit (AG-13).

An open or preview inside an archive extracts one entry to
`$XDG_RUNTIME_DIR/bower/` before the program starts (R-124). A preview removes
the temporary file when the preview exits. An open keeps the file until the
next bower start.

## Archive navigation

Bower browses `zip`, `tar`, and `tar.gz` files through a read-only archive
backend (R-121). `l` or `Right` on an archive file enters the archive root
(R-97). `archive:browse` (`,b`) enters the cursor archive. `pane:parent` at the
archive root returns to the archive file in its local folder (R-123). The tab
and pane header show the archive name and the path inside the archive (R-125).

A copy out to a local folder streams the entry bytes through the router (R-122).
Writes inside an archive fail with `not supported`, and no file changes.
`file:open-with`, `file:compress`, and `file:copy-uri` fail inside an archive
(R-138). `app:shell` and `app:terminal` start in the folder that holds the
archive file. A damaged archive gives a message and an empty listing.

## Undo journal

Each completed operation appends one record to
`$XDG_STATE_HOME/bower/undo/journal.jsonl` (R-128). The journal survives a
restart. `file:undo` (`u`) reverts the last completed operation. `file:redo`
(`Ctrl+Shift+Z`) applies it again. `undo:history` (`,H`) lists the last 20
records with the operation, path, time, and state (R-129).

On start bower drops records older than 30 days or past 100 entries (R-140). A
replace moves the old target to `$XDG_STATE_HOME/bower/undo/backup/<id>/` before
the write (R-141). A failed task records the items that completed (R-142).
`file:undo` refuses a path that changed after the operation (AG-15).

## Root mode

`pane:elevate` (`Ctrl+w r`) sends one `pkexec` probe for the focused pane
(R-103). A successful probe sets root mode and draws a marker in the pane
header. `pane:drop-elevation` (`Ctrl+w R`) clears root mode. Root mode lists and
reads entries for copy, move, trash, and metadata operations (R-104).

`pkexec` starts the same binary in the hidden `bower __elevated` mode, and the
window process holds no password (R-105, N-17). The helper accepts one `postcard`
request, uses a fixed operation list, and runs no shell or program (R-106,
R-107). The session file holds no root mode (R-108). Bower refuses a shell, a
terminal, or `file:execute` in a root-mode pane (R-139).

## Devices

`device:mount` (`,M`), `device:unmount` (`,U`), and `device:eject` (`,X`) act on
a mount row or a mount point (R-116). They use UDisks2 over D-Bus. A missing
UDisks2 gives a message. `device:eject` unmounts a mounted file system before
the eject.

## File operations

`file:yank` (`y`) and `file:cut` (`x`) fill the register with the mark set or the
cursor entry (R-109). `file:paste` (`p`) copies or moves the register into the
focused pane directory (R-110). When the register is empty, `file:paste` reads
`text/uri-list` from `wl-paste` (R-136). `wl-copy` writes the system clipboard
when it is present, and the internal register works without it (R-111).
`clipboard:clear` (`,k`) empties the register and clears `wl-copy`.

## Look and feel

- The sidebar and the status bar take a darker surface than the pane, so the
  three regions read as one window.
- The cursor row of the focused pane takes a warm tint and a 2 px accent bar.
  The cursor row of a pane without the focus takes a quiet tint and no bar.
  Focus another window and both regions take the quiet tint (R-13).
- A row under the pointer takes a soft tint, lighter than the cursor row.
  A click sets the cursor of that row and gives the region the focus.
- A dot file takes the muted text colour, so it steps back until you press `.`.
- Each row holds a kit icon: a folder for a directory, a link for a symlink,
  and a mark by suffix for a file (code, image, music, video, archive, text).
- The mouse works in both regions: a sidebar row takes the focus and the row
  cursor, and a second press opens that place in the pane.

## Default chords

The `<leader>` value is `\` by default.

### Navigate

| Command | Default chord |
| --- | --- |
| `pane:enter` | `Enter` |
| `pane:parent` | `h` |
| `pane:history-back` | `H` |
| `pane:history-forward` | `L` |
| `cursor:down` | `j`, `Down` |
| `cursor:up` | `k`, `Up` |
| `cursor:top` | `gg` |
| `cursor:bottom` | `G` |
| `cursor:page-down` | `Ctrl+d`, `PageDown` |
| `cursor:page-up` | `Ctrl+u`, `PageUp` |
| `sidebar:cursor-down` | `j` |
| `sidebar:cursor-up` | `k` |
| `sidebar:goto` | `l`, `Enter` |
| `find:current` | `/`, `<leader>f` |
| `find:recursive` | `<leader>/` |

### View

| Command | Default chord |
| --- | --- |
| `pane:close` | `Ctrl+w p q` |
| `focus:next` | `Ctrl+w f` |
| `focus:left` | `Ctrl+w h`, `Ctrl+h` |
| `focus:down` | `Ctrl+w j`, `Ctrl+j` |
| `focus:up` | `Ctrl+w k`, `Ctrl+k` |
| `focus:right` | `Ctrl+w l`, `Ctrl+l` |
| `view:split-v` | `Ctrl+w p v` |
| `pane:swap` | `Ctrl+w p x` |
| `view:split-h` | `Ctrl+w p s` |
| `view:sort-name` | `, n` |
| `view:sort-size` | `, s` |
| `view:sort-mtime` | `, m` |
| `view:sort-ext` | `, e` |
| `view:sort-reverse` | `, r` |
| `view:filter` | `f` |
| `view:toggle-hidden` | `.`, `, h` |
| `view:cycle-linemode` | `, c` |
| `sidebar:toggle` | `Ctrl+b` |
| `preview:open` | `l`, `Right` |
| `pane:follow-link` | `,l` |
| `pane:elevate` | `Ctrl+w r` |
| `pane:drop-elevation` | `Ctrl+w R` |

### Select

| Command | Default chord |
| --- | --- |
| `select:toggle` | `Space` |
| `select:visual` | `v` |
| `select:clear` | `Ctrl+Shift+Space` |
| `select:all` | `Ctrl+a` |
| `select:none` | `Ctrl+n` |
| `select:invert` | `,v` |
| `select:glob` | `,g` |
| `select:same-ext` | `,x` |

### File

| Command | Default chord |
| --- | --- |
| `sidebar:favorite-add` | `Ctrl+w a` |
| `sidebar:favorite-remove` | `d` |
| `sidebar:favorite-rename` | `r` |
| `sidebar:favorite-move-up` | `K` |
| `sidebar:favorite-move-down` | `J` |
| `paste:copy` | `yc` |
| `paste:move` | `ym` |
| `file:yank` | `y` |
| `file:cut` | `x` |
| `file:paste` | `p` |
| `clipboard:clear` | `,k` |
| `file:duplicate` | `,d` |
| `file:chmod` | `,p` |
| `file:chown` | `,o` |
| `file:touch` | `,t` |
| `file:properties` | `Ctrl+i` |
| `file:checksum` | `,C` |
| `file:folder-size` | `,z` |
| `file:copy-path` | `Ctrl+Shift+C` |
| `file:copy-name` | `,N` |
| `file:copy-uri` | `,L` |
| `file:execute` | `,R` |
| `device:mount` | `,M` |
| `device:unmount` | `,U` |
| `device:eject` | `,X` |
| `file:trash` | `d`, `D` |
| `file:undo` | `u` |
| `file:redo` | `Ctrl+Shift+Z` |
| `undo:history` | `,H` |
| `archive:browse` | `,b` |
| `file:rename` | `Ctrl+r` |
| `file:create-dir` | `md` |
| `file:create-file` | `mf` |
| `file:create-symlink` | `ms` |
| `file:create-hardlink` | `mh` |
| `file:open-with` | `<leader>o` |
| `file:extract` | `Ctrl+e` |
| `file:compress` | `Ctrl+Shift+e` |
| `drag:cancel` | `Esc` |

### Tab

| Command | Default chord |
| --- | --- |
| `tab:new` | `t`, `Ctrl+w t n` |
| `tab:close` | `q`, `Ctrl+w t q` |
| `tab:close-others` | `Ctrl+w t Q` |
| `tab:rename` | `r` |
| `tab:swap` | `x`, `Ctrl+w x` |
| `tab:next` | `]` |
| `tab:prev` | `[` |
| `tab:select` | `1` to `9` |

### App

| Command | Default chord |
| --- | --- |
| `file:keymap-reset` | `r` |
| `file:keymap-reset-all` | `R` |
| `task:list` | `?` |
| `task:cancel` | `d` |
| `input:cancel` | `Esc` |
| `input:context-menu` | `Ctrl+Shift+M` |
| `app:palette` | `Ctrl+Shift+P` |
| `app:command-line` | `:` |
| `app:shell` | `!` |
| `app:terminal` | `Ctrl+w t` |
| `app:keymap-editor` | `<leader>e` |
| `app:open-config` | `o` |
| `app:quit` | `q` |

## Screenshot

![the shell](docs/initial/shell-w2-t5.png)

The picture shows an early shell.

## Not in this release

- Network backends such as SFTP and SMB (NG-13).
- Writes inside an archive. The archive backend accepts no writes (NG-14).
- Nested archives. One archive level opens (NG-15).
- A long-lived root daemon or a setuid helper (NG-18).
- A preview of a root-only file in root mode (NG-19).

## Tests

```sh
cargo test --workspace
cargo deny check
cargo test --features stress -p bower-ui --test perf
```
