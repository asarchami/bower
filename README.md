# bower

Bower is a file manager. It shows one window with a sidebar, one or two panes,
and a preview panel. It runs on Linux, on Wayland and on X11.

## Requirements

- The pinned nightly Rust channel in `rust-toolchain.toml`. `rustup` reads
  that file, so the build needs no separate toolchain step.
- The system packages for the build: `libwayland-dev`, `libxkbcommon-dev`,
  `libvulkan-dev`, `libfontconfig1-dev`, `libfreetype-dev`, `libx11-dev`,
  `libasound2-dev`, `libssl-dev`, `libdbus-1-dev`, and `pkg-config`.
- `desktop-file-utils`, because `install.sh --check` runs
  `desktop-file-validate`.
- A session bus. The app uses `zbus` to answer the file manager and portal
  calls on that bus.

## Build and run

```sh
cargo build --release
cargo run -- <your-path>
```

A run with no path opens the current directory. A file path opens the parent
directory and puts the cursor on the file.

The first line builds the X11 backend and the second line builds the Wayland
backend. Both lines build one crate:

```sh
cargo build -p bower-ui
cargo build -p bower-ui --no-default-features --features wayland
```

CI builds both feature sets (DR-6).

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

The app writes in four places only (C-5, D-26): `~/.config/bower/`, the trash
directory, `$XDG_DATA_HOME/applications/`, and `$XDG_STATE_HOME/bower/`. The
last directory holds the session file and the crash log.

## Config files

Three files live in `~/.config/bower/`. The first start writes a default copy
of each file. An existing file is never overwritten (R-45, R-46). The app does
not read a `~/.bower` directory.

`config.toml` holds the settings. One line:

```toml
[general]
leader = "\\"
```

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

## Look and feel

- The sidebar takes a darker surface than the pane, so the three regions read
  as one window with three panels.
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
| `pane:enter` | `l`, `Enter` |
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
| `find:current` | `<leader>f` |
| `find:recursive` | `<leader>/` |

### View

| Command | Default chord |
| --- | --- |
| `pane:close` | `Ctrl+w c` |
| `focus:next` | `Ctrl+w f` |
| `focus:left` | `Ctrl+w h`, `Ctrl+h` |
| `focus:down` | `Ctrl+w j`, `Ctrl+j` |
| `focus:up` | `Ctrl+w k`, `Ctrl+k` |
| `focus:right` | `Ctrl+w l`, `Ctrl+l` |
| `view:split-v` | `Ctrl+w v` |
| `view:split-h` | `Ctrl+w s` |
| `view:sort-name` | `,n` |
| `view:sort-size` | `,s` |
| `view:sort-mtime` | `,m` |
| `view:sort-ext` | `,e` |
| `view:sort-reverse` | `,r` |
| `view:filter` | `f` |
| `view:toggle-hidden` | `.`, `, h` |
| `view:cycle-linemode` | `,c` |
| `sidebar:toggle` | `Ctrl+b` |
| `preview:toggle` | `Ctrl+p` |

### Select

| Command | Default chord |
| --- | --- |
| `select:toggle` | `Space` |
| `select:visual` | `v` |
| `select:clear` | `Ctrl+Shift+Space` |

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
| `file:copy` | `y` |
| `file:move` | `x` |
| `file:trash` | `d` |
| `file:delete` | `D` |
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
| `tab:new` | `t` |
| `tab:close` | `q`, `Ctrl+w q` |
| `tab:rename` | `r`, `Ctrl+w r` |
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
| `app:shell` | `!` |
| `app:terminal` | `Ctrl+w t` |
| `app:keymap-editor` | `<leader>e` |
| `app:open-config` | `o` |
| `app:quit` | `q` |

## Screenshot

![the shell](docs/initial/shell-w2-t5.png)

The picture shows an early shell.

## Not in this release

- The preview content providers: text with syntax highlight (R-18), image
  (R-19), directory list (R-20), and archive list (R-21).
- Video, PDF, and office files through an external tool (R-22).
- The preview scroll without a cursor move (R-24).
- The external preview application (R-78, R-79), its rules in `config.toml`
  (R-80), and its failure message (R-81).

## Tests

```sh
cargo test --workspace
cargo deny check
cargo test --features stress -p bower-ui --test perf
```
