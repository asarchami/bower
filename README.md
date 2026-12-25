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
favorites. It also holds `$XDG_DATA_HOME/bower/servers.toml` for saved SSH
servers. The state directory
holds `$XDG_STATE_HOME/bower/session.toml`, the crash log, and the undo
journal.

The runtime directory holds preview temporary files. The trash directory
holds trashed files. The applications directory holds the desktop entry. The
running app writes no portal helper file. The install helper writes the user
files in the next section.

## File chooser portal

`scripts/install-file-picker.sh` installs the user-level FileChooser portal
backend. It writes only user files and backups. It never writes `/etc` or a
system environment file (D-228, C-48).

| Flag | Result |
| --- | --- |
| `--install` | Write the portal file, D-Bus service, systemd user unit, and active portal config. |
| `--uninstall` | Remove the written files and restore each backup. |
| `--check` | Report the installed state of the portal files and config. |
| `--no-restart` | Skip the `xdg-desktop-portal.service` restart. |
| `--route-toolkits` | Write `environment.d/bower-portals.conf` and print the Firefox steps. |
| `--firefox-profile DIR` | Write or update `DIR/user.js` for one profile. |
| `--default-files` | Set Bower as the `inode/directory` handler in `mimeapps.list`. |

Example commands:

```sh
./scripts/install-file-picker.sh --install
./scripts/install-file-picker.sh --install --route-toolkits
./scripts/install-file-picker.sh --install --default-files
./scripts/install-file-picker.sh --install --firefox-profile <DIR>
```

The opt-in flags work with `--install` or alone. The helper changes no file on
a second run and keeps one backup. It reads
`$XDG_DATA_HOME` and `$XDG_CONFIG_HOME`. It uses `~/.local/share` and
`~/.config` when a variable is unset. A normal install reloads systemd, enables
and restarts `bower-portal.service`, and restarts `xdg-desktop-portal.service`.

The helper writes these user files:

- `$XDG_DATA_HOME/xdg-desktop-portal/portals/bower.portal`
- `$XDG_DATA_HOME/dbus-1/services/org.freedesktop.impl.portal.desktop.bower.service`
- `$XDG_CONFIG_HOME/systemd/user/bower-portal.service`
- `$XDG_CONFIG_HOME/xdg-desktop-portal/portals.conf` or the active `*-portals.conf`
- `$XDG_CONFIG_HOME/environment.d/bower-portals.conf` with `--route-toolkits`
- `$XDG_CONFIG_HOME/mimeapps.list` with `--default-files`
- `DIR/user.js` with `--firefox-profile DIR`

The helper writes one backup at `<file>.bak` before it changes an existing
file. The portal config edit changes only the `org.freedesktop.impl.portal.FileChooser`
key. It keeps every other key. The `mimeapps.list` edit changes only
`inode/directory`. It keeps other entries and the
`org.freedesktop.FileManager1` service.

`--route-toolkits` writes the GTK and Qt variables at user level. It also
prints the Firefox `about:config` steps for
`widget.use-xdg-desktop-portal.file-picker`. The helper scans no Firefox
profile without `--firefox-profile DIR`. Run
`dbus-update-activation-environment --systemd` after the session environment
change.

The helper prints a reversal command after a change. To reverse all changes,
run:

```sh
./scripts/install-file-picker.sh --uninstall
./scripts/install-file-picker.sh --uninstall --firefox-profile <DIR>
```

The uninstall action removes fresh helper files and restores every backup.
Add `--no-restart` to skip the portal restart. A failed `--default-files` edit
keeps the old entry and prints the failed file and the reversal command.

`bower --portal-check` prints the diagnostic. It reports the active portal
configuration path, install file paths, FileChooser backend, frontend version,
unit state, and session variables. It also prints `dbus-monitor` and `busctl`
commands for a live trace. The diagnostic writes no file (R-232, D-233).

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

`theme.toml` holds the colours, border widths, corner radii, and shadow. It
stays a TOML file, and the app has no theme editor. The theme file is the only
theme source. The app loads the theme at startup (R-241).

The colour keys:

```toml
[palette]
bg = "#14161a"
transparent = "#00000000"
```

The border, radius, and shadow keys with their default values:

```toml
[border]
width = 1.0
focus_width = 2.0

[radius]
panel = 0.0
control = 0.0
row = 0.0

[shadow]
color = "#00000000"
offset_x = 0.0
offset_y = 0.0
blur = 0.0
spread = 0.0
```

`border.width` sets the normal outline, and `border.focus_width` sets the
active row left bar. `radius.panel`, `radius.control`, and `radius.row` round
the panel, control, and row surfaces. `shadow.color` accepts a hex colour or a
palette reference. A zero alpha or zero size gives no shadow. The default
radius is 0 and the default shadow is clear, so the look does not change
(R-244, R-245, R-246).

Each named surface takes one optional `[surface.<name>]` table. An example
with the main keys, commented out:

```toml
# [surface.palette]
# bg = "palette.bg"
# fg = "palette.fg"
# muted_fg = "palette.muted"
# accent = "palette.accent"
# rejected = "palette.rejected"
# hidden_fg = "palette.muted"
# hover_bg = "palette.hover"
# active_bg = "palette.cursor"
# marked_bg = "palette.marked"
# opacity = 1.0
# icon.dir = "palette.accent"
# font.family = "monospace"
# font.size = 12.0
# font.weight = 400.0
# heading.size = 11.0
# heading.color = "palette.muted"
# heading.margin_top = 4.0
# heading.padding_top = 6.0
# heading.border_color = "palette.muted"
# heading.border_width = 1.0
# border.color = "palette.muted"
# border.width = 1.0
# border.focus_color = "palette.accent"
# border.focus_width = 2.0
# radius = 0.0
# shape.padding_x = 8.0
# shape.padding_y = 6.0
# shape.item_padding_x = 6.0
# shape.item_padding_y = 2.0
# shape.gap = 2.0
# shape.item_gap = 8.0
# shape.button_padding_x = 12.0
# shape.button_padding_y = 4.0
# shape.margin_x = 0.0
# shape.margin_y = 0.0
# shape.row_height = 21.0
# shape.icon_width = 16.0
# shape.key_width = 60.0
# shape.width_share = 0.55
# caret.color = "palette.accent"
# caret.width = 2.0
# caret.height = 16.0
# separator.color = "palette.muted"
# separator.height = 1.0
# separator.margin_x = 4.0
# separator.margin_y = 2.0
# shadow.color = "#00000000"
# shadow.offset_x = 0.0
# shadow.offset_y = 0.0
# shadow.blur = 0.0
# shadow.spread = 0.0
```

A missing surface or key falls back to the current built-in value, so an old
`theme.toml` keeps its current look (R-259). An unknown surface name gives a
config error (R-251). The default `theme.toml` lists the 33 known surface
names and the full commented key set (R-262, D-265).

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

## SSH

Bower browses an SSH host through the system `ssh` binary and the SFTP
subsystem. Bower reads no part of `~/.ssh/config`. OpenSSH applies the host,
port, user, identity, proxy, and agent settings. Bower sets fixed safety
options.

The connection has no TTY, no forwarding, no local command, no shared
master, and no password prompt. Bower refuses an unknown or changed host
key. The message tells you to verify the host with OpenSSH once.

### Add and saved servers

The command palette and the sidebar context menu hold `Add SSH server`
(`ssh:add`). It has no default chord. It asks for one destination token,
such as an OpenSSH config alias or `<user>@<host>`. The token holds no slash,
no whitespace, no control byte, and no leading `-`.

A duplicate destination reuses its existing sidebar row. A successful
connection opens the destination in the active pane. A failed connection
keeps the active tab and pane as they were.

Bower saves each destination in `$XDG_DATA_HOME/bower/servers.toml`. The file
holds the destination text only. It holds no password, key, or passphrase.

Saved server rows sit before the favorites and show an `SSH` badge. The
sidebar menu for a server row holds Connect, Reconnect, Remove, and Add SSH
server. Remove drops only the saved row. A live connection and the favorites
stay.

### Favorites and tab scope

A remote folder or file favorite uses the stored text
`ssh://<destination><path>`. The stored row holds no session id. The sidebar
shows an `SSH` badge on the row. Opening a remote favorite binds it to the
active tab connection. Bower connects a new session when the tab has none.
Favorite add refuses a remote name that is not UTF-8.

Each tab owns each live SSH connection. One tab can hold several
destinations. A split pane shares the connection of its tab for that
destination. A new tab opens a separate connection for a remote location. A
paste from another tab binds the remote source to the active tab connection.

A restored tab starts at local home. The session file saves no remote pane
and no session id. Closing a tab cancels its tasks and closes its sessions.
Other tabs stay live.

### Reconnect

A dropped or failed connection shows `Connection lost` in the pane header
and a Retry button. The palette, the pane context menu, the saved server
menu, and the Retry button run `Reconnect` (`ssh:reconnect`). Reconnect
cancels the tasks of that session and starts a new child for the same
session.

The remote marks and pane paths stay valid. Reconnect refuses a ready
session. The owner name cache starts empty again. Properties show numeric
IDs until a new lookup returns.

### Permanent delete

The palette and the remote pane context menu hold `Delete permanently`
(`file:delete`). It shows on remote panes only and has no default chord.
`file:trash` (`d`, `D`) refuses a remote entry and names `file:delete`.
Delete and trash refuse a mark set with mixed local and remote schemes.

The confirmation names the item count and the host. It states that undo is
not available. A non-empty remote folder loses its children first. An SSH
operation writes no undo backup and no undo journal record.

### Limits

A read, write, or copy uses a bounded buffer and reports progress. The
transfer obeys the server packet, read, write, and handle limits when the
server offers `limits@openssh.com`. Without that extension, bower uses
32 KiB chunks and one handle per call. A write flushes with
`fsync@openssh.com` when the server offers it.

A cancel stops the transfer at the next chunk and removes the new partial
target. A same-session copy uses `copy-data` when the server offers it. Other
optional extensions control overwrite rename, hard links, symlink metadata,
owner names, free space, and home lookup. Bower uses a clear fallback or an
error when an extension is absent.

Remote panes refuse trash, undo, archive browse, preview, open-with,
terminal, shell, search, root elevation, mount, and device actions. A remote
operation has no background watch poll. The pane refreshes after navigation
and operations.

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

- Network backends other than SSH SFTP, such as SMB (NG-13).
- Writes inside an archive. The archive backend accepts no writes (NG-14).
- Nested archives. One archive level opens (NG-15).
- A long-lived root daemon or a setuid helper (NG-18).
- A preview of a root-only file in root mode (NG-19).

## Tests

```sh
cargo test --workspace
cargo deny check
cargo test --features stress -p bower-ui --test perf
BOWER_SSH_TEST_DESTINATION=<test-destination> cargo test -p bower-fs -- --ignored live_ssh
```

The live SSH test runs only with `BOWER_SSH_TEST_DESTINATION`. It uses no
saved destination and no secret.
