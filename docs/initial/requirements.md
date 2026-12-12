# initial — requirements

**Status:** planned
**Feature:** initial
**Name:** bower
**Source of behaviour:** Yazi 26.9.1 (<https://github.com/sxyazi/yazi>)

## 1. Purpose

Yazi is a terminal file manager. This project gives the same workflow a native
window. The app targets Hyprland and serves as the default file manager there.
The app keeps the keyboard-first model and adds pointer input, native drag and
drop, and a real preview panel.

The user reaches for this app to move files fast. The user does not want a
window that hides the file list behind dialog boxes.

## 2. Layout

```text
┌──────────────┬────────────────────────────┬───────────────┐
│  sidebar     │  main pane                 │  preview      │
│              │  current directory only    │               │
│  ★ Favorites │  ..                        │  name          │
│    Home      │  src/                      │  kind, size    │
│    Downloads │  Cargo.toml                │  modified      │
│    Pictures  │  README.md                 │  ───────────   │
│    Trash     │                            │  icon          │
│  ──────────  │                            │               │
│  ▸ /          │                            │               │
└──────────────┴────────────────────────────┴───────────────┘
```

The main pane shows one directory. The panel on the left holds places and
favorites. The panel on the right shows a preview of the hovered entry. The
first release shows the kind icon and the metadata rows (D-14).

Split view divides the main pane into two panes. The sidebar stays on the left.
The preview follows the focused pane (R-72). Split view keeps one sidebar and
one preview panel (R-71).

## 3. Users

- **Primary:** a developer who uses Yazi today, runs Hyprland, and wants a GUI.
- **Secondary:** a desktop user who finds a terminal file manager hard to learn.

## 4. Behaviour requirements (R)

### 4.1 Layout and navigation

| ID | Requirement | Level |
| --- | --- | --- |
| R-1 | The window holds three regions: sidebar, main pane, preview panel. The user resizes each region. | MUST |
| R-2 | The main pane shows the content of one directory. It does not show a parent column. | MUST |
| R-3 | The `cursor:down`, `cursor:up`, `cursor:top`, `cursor:bottom`, `cursor:page-down`, and `cursor:page-up` commands move the cursor. The arrow keys and the page keys also move the cursor. | MUST |
| R-4 | The `pane:enter` command, a double click, or `Enter` enters a directory. The `pane:parent` command leaves to the parent directory. | MUST |
| R-5 | Hover on an entry updates the preview panel after a short delay. A hover in the pane without focus changes no preview (R-72). | MUST |
| R-6 | The sidebar lists Home, Desktop, Downloads, Documents, Pictures, Trash, and the mount points. | MUST |
| R-7 | The user adds, removes, renames, and reorders a favorite in the sidebar. The commands are `sidebar:favorite-add`, `sidebar:favorite-remove`, `sidebar:favorite-rename`, `sidebar:favorite-move-up`, and `sidebar:favorite-move-down`. | MUST |
| R-8 | A click on a sidebar place moves the focused pane to that directory. | MUST |
| R-9 | The `sidebar:toggle` and `preview:toggle` commands each collapse and restore one region. A collapsed region keeps its width in the config. | MUST |
| R-10 | The app keeps a directory jump history. The `pane:history-back` and `pane:history-forward` commands walk the history. | MUST |

### 4.2 Split view

| ID | Requirement | Level |
| --- | --- | --- |
| R-11 | The `view:split-v` command splits the main pane into two panes side by side. The `view:split-h` command stacks them. | MUST |
| R-12 | Each pane keeps its own directory, cursor, selection, sort, filter, and history. A new pane starts from the `[general]` defaults in `config.toml`. A config change never resets a live pane. | MUST |
| R-13 | The `focus:left`, `focus:down`, `focus:up`, and `focus:right` commands move the focus between panes. | MUST |
| R-14 | The `paste:copy` and `paste:move` commands move or copy a selection from one pane to the other. | MUST |
| R-15 | The first release supports at most two panes. | MUST |
| R-16 | The `pane:close` command closes the focused pane and gives its space to the other pane. | MUST |
| R-71 | Split view keeps one sidebar and one preview panel. Only the main pane splits (D-8). | MUST |
| R-72 | The preview panel follows the focused pane. A press in the pane without focus gives that pane the focus. A click on an entry in that pane sets its cursor and the preview. A hover alone changes no preview. | MUST |

### 4.3 Preview

| ID | Requirement | Level |
| --- | --- | --- |
| R-17 | The preview panel shows the name, kind, size, time, and permissions of the hovered entry. | MUST |
| R-23 | A preview failure shows a short message in the panel. The window does not crash. | MUST |
| R-58 | The preview panel shows one icon for the kind of the hovered entry. | MUST |

The first release shows the kind icon and the metadata rows only. The content
providers wait for a later release (D-14). Section 11 holds the deferred items.
An external preview application plugs into the same seam (R-78, D-25).

### 4.4 Selection and file operations

| ID | Requirement | Level |
| --- | --- | --- |
| R-25 | The `select:toggle` command marks an entry. A mark survives a directory change. | MUST |
| R-26 | The `select:visual` command starts a range at the cursor and follows the cursor. The `select:toggle` command toggles the mark of each entry in the range. The `input:cancel` command leaves the range and keeps the marks. The `select:clear` command drops every mark. | MUST |
| R-27 | The `file:copy`, `file:move`, `file:trash`, and `file:delete` commands work on the mark set or on the cursor entry. The `file:trash` command sends to trash. The `file:delete` command asks for a confirm unless `confirm_delete = "never"` (R-45). | MUST |
| R-28 | The `file:create-dir`, `file:create-file`, `file:create-symlink`, and `file:create-hardlink` commands each create one entry. Each command asks for the name in a palette input row (R-70). | MUST |
| R-29 | The `file:rename` command renames one entry. A mark set of two entries or more opens one staged form. The form shows the old name and the new name of each row with a preview. | MUST |
| R-30 | Every long operation reports progress in the task list. The `task:list` command shows the list. The `task:cancel` command cancels one task. | MUST |
| R-31 | The app runs several operations at the same time and keeps the window responsive. | MUST |
| R-32 | The `view:sort-name`, `view:sort-size`, `view:sort-mtime`, and `view:sort-ext` commands sort the pane. The `view:sort-reverse` command reverses the order. | MUST |
| R-33 | The `view:filter` command filters the current directory with a glob pattern. An empty pattern drops the filter. | MUST |
| R-73 | The `find:current` command searches the names in the current directory. The search is not recursive. | MUST |
| R-74 | The search matches a fuzzy pattern. | SHOULD |
| R-75 | The search reads the loaded listing and runs no file system call. The result list follows each keystroke. | MUST |
| R-34 | The `find:recursive` command finds entries below the current directory. The find engines include `fd` and `rg`. | MUST |
| R-35 | The `view:toggle-hidden` command shows or hides hidden files. The `view:cycle-linemode` command walks the row columns: name only, permissions, size, and time. | MUST |
| R-36 | The `file:open-with` command opens an entry in an external program. The rules match by MIME type and by extension. | MUST |
| R-37 | The `app:shell` command runs a shell command in the current directory. The `app:terminal` command starts the user terminal there (D-16). | MUST |
| R-38 | The `file:extract` command extracts an archive. The `file:compress` command builds an archive from the mark set (D-27). | SHOULD |

### 4.5 Input

| ID | Requirement | Level |
| --- | --- | --- |
| R-39 | The window accepts files from other apps by drag and drop. The window starts a native drag. | MUST |
| R-40 | The `input:context-menu` command and a right click open a context menu. A double click enters an entry. The scroll wheel moves the cursor. | MUST |
| R-41 | The app shows a notification area for errors and for finished tasks. | MUST |
| R-42 | A `:` command line and a command palette give access to every action by name. The `app:palette` command opens the palette. The `:` key opens the command line. | MUST |
| R-59 | A left press and a move over an entry starts a drag of that entry. A marked entry drags the full mark set. | MUST |
| R-60 | A drop on a pane copies the entries into the directory of that pane. `Shift` at the drop moves them instead. | MUST |
| R-61 | A drop on a sidebar place copies the entries into that place. `Shift` at the drop moves them instead. | MUST |
| R-62 | A drop on a tab chip copies the entries into the focused pane of that tab and activates the tab. `Shift` at the drop moves them instead. | MUST |
| R-63 | A drop on the preview panel goes to the focused pane (D-20). | MUST |
| R-64 | The target under the pointer shows a highlight during a drag. An invalid target shows a rejected mark. | MUST |
| R-65 | The `drag:cancel` command cancels a drag before the drop. No file operation runs. | MUST |
| R-66 | A drag that leaves the window becomes a native drag. Another app can take the entries. | MUST |
| R-67 | A chord that starts a longer binding shows a hint panel after a delay. The panel lists each next key with the command title. | MUST |
| R-68 | The hint panel reads the live keymap. A user chord (R-50) appears in the panel, and a `<leader>` entry appears expanded (D-23). | MUST |
| R-69 | The hint panel closes on a complete chord, on the `input:cancel` command, and on an unmatched key. | MUST |
| R-70 | A command that needs an argument asks for it in a palette input row. The command line runs the same command. | MUST |
| R-82 | The hint panel, the command palette, and the task list draw over the three regions as overlays. An overlay takes no layout space and no focus. The pointer falls through to the row below. | MUST |
| R-83 | `Esc` closes the open overlay first. `Esc` with no overlay runs `input:cancel` (R-69). | MUST |
| R-84 | `Enter` in the palette runs the command under the cursor. A `:` line runs the same command with its arguments (R-42, R-70). | MUST |

The default keymap follows Neovim key names where both tools hold the same
command (D-19). The user remaps every chord in `keymap.toml` (R-50). A
requirement names a command, not a chord (D-22). The default chords live in
`design.md` section 9.1.

Every action command in these tables holds a row in the registry table in
`design.md` section 9.1 (D-29). A requirement that names no command is a rule,
a pointer gesture, or a service entry. Examples are R-1 (layout), R-60 (a
drop) and R-51 (a desktop entry).

### 4.6 Tabs and session

| ID | Requirement | Level |
| --- | --- | --- |
| R-43 | The app supports several tabs. The `tab:new`, `tab:close`, `tab:rename`, `tab:swap`, `tab:next`, `tab:prev`, and `tab:select` commands manage them. | MUST |
| R-44 | The app restores the last session: tabs, split state, directories, and cursor positions. The first tab follows R-77. The session file lives in the state directory (D-26). | MUST |
| R-56 | A tab bar above the panes shows the tab index and the current directory name. A digit or a click selects a tab. | MUST |
| R-57 | The user reorders a tab by drag on the tab bar. | COULD |

### 4.7 Configuration

| ID | Requirement | Level |
| --- | --- | --- |
| R-45 | The app reads `config.toml`, `keymap.toml`, and `theme.toml` from `~/.config/bower/`. The three schemas live in `design.md` section 3. | MUST |
| R-46 | The app writes the default files on the first start. It does not overwrite an existing file. | MUST |
| R-47 | The `app:keymap-editor` command opens a settings screen. The screen shows the bound key, the command, and a conflict warning. | MUST |
| R-48 | The settings screen runs `file:keymap-reset`, `file:keymap-reset-all`, and `app:open-config`. It opens the file in the user editor (D-31). | MUST |
| R-49 | A change to a config file applies without a restart. A syntax error keeps the last good config and shows a message. | MUST |
| R-50 | The user remaps every command in `keymap.toml` with a key chord. | MUST |
| R-76 | `config.toml` holds a leader as a chord sequence. A `keymap.toml` entry may write `<leader>` in a chord, and the loader expands it (D-23). | MUST |

### 4.8 Desktop integration

| ID | Requirement | Level |
| --- | --- | --- |
| R-51 | A desktop entry declares the app as the handler for `inode/directory`. | MUST |
| R-52 | `bower <path>` opens the window at that path. A second call adds a tab in the running window. | MUST |
| R-77 | `bower` with no argument opens the current directory in the first tab (D-24). A path that names a file opens its parent directory and puts the cursor on the file. | MUST |
| R-53 | The app answers an `org.freedesktop.portal.OpenURI` request and an `org.freedesktop.portal.OpenDirectory` request. | SHOULD |
| R-54 | The window runs on Wayland under Hyprland with fractional scaling. The app does not need XWayland. | MUST |
| R-55 | The window shows the file actions of the desktop through the file manager interface D-Bus service. | COULD |

## 5. Quality requirements (N)

| ID | Requirement | Level |
| --- | --- | --- |
| N-1 | A cold start shows the first frame in less than 300 ms on a warm cache. | MUST |
| N-2 | A directory with 100 000 entries scrolls at 120 frames per second. | MUST |
| N-3 | No file system call or decode runs on the UI thread. | MUST |
| N-4 | A key press changes the cursor within one frame. | MUST |
| N-5 | A preview failure shows a message in the panel. The app does not crash. | MUST |
| N-6 | The app memory stays below 500 MB with a 100 000 entry directory. | SHOULD |
| N-7 | Every action has a keyboard path. Every control has a screen reader name. | MUST |
| N-8 | The app reads its text from translation files. English ships first. | SHOULD |
| N-9 | The app builds and runs on Linux. A macOS build arrives in a later release (D-15). The app does not target Windows. | MUST |
| N-10 | A remote backend reaches the same feature set later. No path type or file call bypasses the storage layer. | MUST |
| N-11 | The hint panel draws on the first frame after `hint_delay` elapses. An overlay draws on the frame that opens it, with no second layout pass of the three regions. | MUST |

## 6. Non-goals (NG)

| ID | Non-goal |
| --- | --- |
| NG-1 | A terminal emulator. The app starts the user's terminal when the user asks (D-16). |
| NG-2 | A text editor. The app starts an editor. |
| NG-3 | A Lua plugin runtime in the first release. |
| NG-4 | The Yazi data distribution service and the Yazi package manager. |
| NG-5 | Inline image protocols for terminals (Kitty, Sixel, iTerm2). |
| NG-6 | An SSH or remote backend in the first release. See C-8 and N-10. |
| NG-7 | A parent column in the main pane, as in Yazi. |
| NG-8 | A file index, a sync client, or cloud storage. |
| NG-9 | A rich preview of video, PDF, or office files without an external tool. |

## 7. Anti-goals (AG)

| ID | Anti-goal |
| --- | --- |
| AG-1 | A dialog box for a routine operation. The pane does the work. |
| AG-2 | A menu tree that hides a command. The command palette finds every command. |
| AG-3 | A blocking copy that freezes the window. |
| AG-4 | A pixel copy of Yazi in a window. The GUI adds pointer input and native chrome. |
| AG-5 | A config format that breaks on a Yazi upgrade. |
| AG-6 | A keymap that only a config file edits. |

## 8. Constraints (C)

| ID | Constraint |
| --- | --- |
| C-1 | Rust, edition 2024. The toolchain is the pinned nightly channel in `rust-toolchain.toml`, because `gpui-kit` 0.12.0 calls two unstable library items (D-35). |
| C-2 | The UI uses `gpui-kit` 0.12 and its `gpui` 0.2 pin. The app uses no other GUI framework. |
| C-3 | One binary. The app ships no runtime that the user installs. |
| C-4 | Config lives in `~/.config/bower/`. The app follows the XDG base directory rule. |
| C-5 | The app writes files in four places only: the config directory, the trash directory, `$XDG_DATA_HOME/applications/` for the desktop entry, and `$XDG_STATE_HOME/bower/` for the session file and the crash log (D-26). |
| C-6 | The licence is MIT. The app calls no GPL-only library. |
| C-7 | The app pins `gpui-kit` to one minor version. A `gpui-kit` upgrade is a separate change. |
| C-8 | All file access goes through one storage interface. The first release ships one local implementation. |
| C-9 | The binary, the config directory, and the desktop entry all carry the name `bower`. |

## 9. Decisions (D)

These decisions are proposals. The user confirmed every decision that comes
from an answered question. The answer sits in section 10. D-14 to D-17 come
from the answers in section 10.

| ID | Decision | Reason |
| --- | --- | --- |
| D-1 | The app copies the Yazi interaction model, not the Yazi source. The app links no `yazi-*` crate. | The Yazi crates depend on a terminal renderer. |
| D-2 | The app keeps its own TOML schema. The schema borrows Yazi key names where the meaning matches. | Yazi config changes with each release. |
| D-3 | The app models Yazi actions as typed commands. The keymap maps a key chord to a command name. | One command type serves the keymap, the palette, and the context menu. |
| D-4 | The app uses `gpui-kit` `List` and `VirtualList` for a pane. It does not use `Table` for a pane. | A pane needs one column and a custom row. |
| D-5 | Long work runs on a task engine with a priority queue. Preview work has the lowest priority. | The user sees the cursor move before the preview. |
| D-6 | The app uses the `trash` crate for the trash operation. | The crate follows the freedesktop rule on Linux. |
| D-7 | Preview handlers run in a worker thread or a separate process. | A bad file must not stop the window. |
| D-8 | One preview panel serves the focused pane. The panel does not split with the panes. | The window keeps three regions, and each pane keeps its width (R-71, R-72). |
| D-9 | The first release supports two panes. The pane tree holds one split. | Two panes cover the compare and the move use case. |
| D-10 | The storage interface holds a path type, a read call, a write call, and a directory stream. | A remote backend can arrive later without a change to the panes. |
| D-11 | The keymap screen edits the same TOML file that the app reads. The screen is not a second store. | One source of truth prevents a drift. |
| D-12 | The product name is `bower`. A duck dabbles and a bowerbird collects bright objects. | The name is short, it is free on crates.io, and it fits a place that holds files. |
| D-13 | A tab owns its pane tree. Two tabs never share a pane or a split state. | Each tab keeps one job, for example a project folder or a download folder. |
| D-14 | The preview panel shows a kind icon and the metadata rows in the first release. The provider interface admits text, image, directory, and archive content later. | A large or bad file cannot slow the first release. The panel keeps its place in the layout. (OQ-3) |
| D-15 | The first release builds and runs on Linux. The macOS build arrives later, on the developer Mac. The app does not target Windows. | One tested platform keeps the first release small. A second platform needs its own CI runner and native menu. (OQ-2) |
| D-16 | The app starts the terminal of the user. The app holds no terminal emulator. An embedded terminal is a separate later feature. | An embedded terminal adds a second input model and a second process to guard. NG-1 stays. (OQ-1) |
| D-17 | The app reads only `~/.config/bower/`. It does not read a `~/.config/yazi/` tree. | One config source keeps the loader small. C-4 already names the directory. (OQ-4) |
| D-18 | A plain drop copies the entries. `Shift` at the drop moves them. | Copy keeps the source. A move can destroy a target file, so the plain gesture takes no risk. The user confirmed this choice. |
| D-19 | The default keymap follows Neovim key names for the commands that both tools hold. A remap changes no hint text and no palette entry. | A Neovim user needs no new muscle memory. The command id, not the chord, holds the meaning (D-3). |
| D-20 | The preview panel passes a drop to the focused pane. When R-20 lands, a drop on a previewed directory targets that directory. | The panel is a viewer, not a container (D-8). One rule covers both releases. |
| D-21 | The start point of a drag picks the meaning on the tab bar. A drag from a pane drops files into a tab. A drag from a tab chip reorders the tabs (R-57). | One surface holds two gestures, so the origin separates them without a modifier key. |
| D-22 | A requirement names a command, not a chord. The default chords live in the design and in `keymap.toml`. | A user remap must not change the requirements. One name serves the keymap, the palette, and the hint panel (D-3). |
| D-23 | `config.toml` holds `leader` as a chord sequence. A keymap entry writes `<leader>`, and the loader expands it. The default is `\`. | A Neovim user keeps one habit. The chord parser already reads a sequence, so a compound leader needs no second rule. |
| D-24 | A process start with no path opens the current directory in the first tab. The session restores the other tabs, the split, and the cursors. | A terminal call must land where the user stands. A desktop start still restores the workspace. |
| D-25 | An external preview application is one `PreviewProvider` behind the preview seam. It answers with a rendered image for the panel, or it opens its own window beside the panel. The panel never embeds a foreign window. | One seam serves video, PDF, office files, and a separate preview app (R-22, R-78). The app keeps one panel (D-8). |

D-18 to D-25 also come from an answer. The user confirmed D-18 in the text.

| ID | Decision | Reason |
| --- | --- | --- |
| D-26 | The session file and the crash log live in `$XDG_STATE_HOME/bower/`. The desktop entry lives in `$XDG_DATA_HOME/applications/`. C-5 names these four write locations. | Each directory follows its own XDG rule. C-5 must name the writes, or the app breaks its own constraint (R-44, R-51). |
| D-27 | One `ArchiveEngine` in `bower-fs` uses the `zip`, `tar`, and `flate2` crates. The format comes from the file suffix. | All three carry a permissive licence, so C-6 holds. One seam serves `file:extract` and `file:compress` (R-38). |
| D-28 | Text comes from Fluent files in `assets/i18n/en-US/`. The `i18n` module in `bower-core` loads them at start. | One message file per area needs no build step. English ships first and a second language needs one directory (N-8). |
| D-29 | One command registry is the source of truth. Every command id is `area:verb`, and `design.md` section 9.1 holds the full table. | A requirement, the keymap, the palette, and the context menu read one list. The old docs held three names for `file:trash` (R-42, D-3). |
| D-30 | `find:recursive` starts `fd` or `rg` as a child process. The app falls back to a `walkdir` walk inside `bower-fs` when the program is absent. | R-34 names both engines. The fallback keeps the command useful on a small system. |
| D-31 | `file:keymap-reset-all` writes `Command::default_keys` into the whole file. The row reset writes one section entry. | One reset rule serves both buttons, and `keymap.toml` stays the only store (R-48, D-11). |
| D-32 | `AppState` holds a `FocusId` that names the sidebar, a pane, or the preview. One chord walks the three regions in order. | R-9 and N-7 need a keyboard path to the sidebar, and the design held no sidebar focus (DR-13). |
| D-33 | `syntect` sits in `bower-preview` for the text provider. No `gpui-component` crate enters the tree. | C-2 allows one GUI framework. A text highlighter is not a GUI framework, so the ban still holds. |
| D-34 | The `Storage` trait is synchronous. A caller runs it on the io pool, and the cancel token is one `Arc<AtomicBool>`. | Section 4 already sends blocking `std::fs` to four worker threads (N-3). An async `dyn` trait would need a runtime at every call site for no gain. |
| D-35 | The toolchain is one pinned nightly channel in `rust-toolchain.toml`, at the date in that file. CI reads the same file. The pin returns to stable when `gpui-kit` builds on stable. | `gpui-kit` 0.12.0 calls `str::trim_prefix` and `std::hint::cold_path`, and both are unstable. C-2 holds gpui-kit, so C-1 yields until upstream changes. One file holds the channel, so the exit is one line. |
| D-36 | `IconId`, and the `size_label`, `age_label`, and `stamp_label` helpers, live in `bower-shared`. `bower-core` reads `bower-preview`, because `PreviewState` holds a `PreviewBody`. | `bower-core` and `bower-preview` both name the icon id, and both render a size and a time. One shared copy keeps one text rule (R-17, R-35). The crate edge runs one way, so no cycle starts. |
| D-37 | `CancelToken` lives in `bower-shared`. `bower-core` and `bower-preview` re-export it. | `bower-fs` must stop a copy inside one chunk (R-31), and `bower-fs` cannot read `bower-core`. One shared type keeps one cancel path (D-34). |
| D-38 | `Command::default_keys` returns chord text, as `&'static [&'static str]`. The keymap loader parses the text at start, and `file:keymap-reset-all` writes the text into `keymap.toml`. | A `Sequence` holds a `Box<[Chord]>`, so the old signature could only ever answer an empty list, and D-31 needs a real default. Text is the form that the reset writes (R-48). |
| D-39 | The app answers `org.freedesktop.Application.Open` and `Activate` through `zbus`, and `bower.desktop` sets `DBusActivatable=true` with the id `org.bower.Bower`. The ashpd crate stays out of the tree. | ashpd is a portal client, and an incoming `OpenURI` or `OpenDirectory` request never reaches an app directly. The portal launches the handler with `%U` or starts the D-Bus-activated app, so the service interface is the real seam (R-53). One dependency tree stays small (C-6). |
| D-40 | `bower-core` builds a `ProcessSpec` for `app:shell` and `app:terminal`, and the app spawns the child. `CmdCtx` holds the two command templates. | A test cannot read a child process, so the core answers a value that the caller starts (R-37). The child inherits the pane directory, and the app waits for nothing. |
| D-41 | A `Sequence` cannot be `'static`, so `Command::default_keys` answers text and the loader parses it at start. `file:keymap-reset-all` writes that text. | A default chord must reach the reset writer and the loader (D-31, R-48). Text is the form that both read. |
| D-42 | Every drawn text element names a theme token. A missing token falls back to a named pair, and a contrast test covers the default theme and the fallback pair. | Dark text on a dark surface came from a view that set no colour (R-45, N-7). A token read keeps one rule, and the test keeps it readable. |
| D-43 | A command that starts a child stores a `ProcessSpec` in `AppState::open_request`, and the root starts it and clears the field. | A test cannot read a child, and a terminal handler must not block the window (D-40, R-36). |
| D-44 | The opener child holds no pipe and its own process group. | A `text/plain` handler that is a terminal editor waits for a terminal. The detach keeps the window answering (R-36, R-37). |
| D-45 | The pane list entity lives for the window lifetime. A state change updates the delegate in place and the selection through `set_selected_index`. | A new entity on each key press runs a layout pass and the window stops answering (N-4). The in-place update keeps 1000 keys over 100 000 rows under 100 ms. |
| D-46 | `focus:left` and `focus:right` cross the split first and then walk the regions. `focus:left` from a pane reaches the sidebar, and a second `focus:left` wraps to the preview. `Ctrl+h`, `Ctrl+j`, `Ctrl+k`, and `Ctrl+l` join the `Ctrl+w` forms, and `view:toggle-hidden` moves to `, h`. | A Vim user expects `Ctrl+h` and `Ctrl+l` for the window command. `Ctrl+h` then belongs to the focus, so the hidden toggle takes `, h` (R-13, R-35). |
| D-47 | One rule serves the mouse and the keyboard. A press names a region, and a pane press sets the row under the pointer as the app cursor. The list is `selectable`, and the root mirrors the kit selection into the app state. | A user needs the same result from a click and from a chord (R-8, R-72). One path keeps one rule, and the list entity stays alive (D-45). |
| D-48 | The keymap section follows the focus region: the sidebar reads the `sidebar` section and a pane reads `mgr`. A key that the region section does not bind falls back to `mgr`. | `j` on the sidebar must not move a hidden pane (R-13, D-32). The fallback keeps `Ctrl+h` and the app keys live in every region. |
| D-49 | `view:toggle-hidden` holds `.` and `, h`. | A Yazi user presses `.` for hidden files (R-35). The comma form stays for a user who binds the leader prefix. |
| D-50 | The root element of the window tracks one focus handle, and the pane list keeps no gpui focus. Every chord reaches the root listener. | The list consumed `Enter` and a typed character such as `.`, so a toggle never ran (R-35, R-8). One focus owner makes one key path. |
| D-51 | `root::key_name` maps the Linux keysym names of the punctuation keys to their characters, for example `period` to `.`. | The platform reports a keysym name and the keymap holds a character, so a dot or a comma reached no command (R-35, R-42). |
| D-52 | A printable key reads `keystroke.key_char`, and the punctuation fallback in `key_name` stays. A row icon comes from the kit asset set by kind, suffix, and place token. | The platform key name differed from the keymap text, so the dot key ran nothing (R-35). The kit holds the icon set, so a view needs no font glyph and no asset of its own (R-58). |
| D-53 | The binary prints its version and its own modification time on start. | A stale window or a stale build looked the same as a fresh one (R-49). One line names the build, and a reader compares it with the commit time. |
| D-54 | `full_registry` chains every `*_commands()` list, and a test runs a wired id and fails on the stub text. | Three lists were not chained, so the dot key, the sort keys, the filter, the create commands, and the two app commands ran the catalog stub (R-35, R-42). |
| D-55 | The window registers the kit asset source. The sidebar takes `palette.sidebar`, a hidden row takes `row.hidden`, and a pane without the focus takes the quiet cursor tint with no accent bar. | An SVG icon needs an asset source, and a view that names no source draws nothing (R-58). The three surfaces and the two cursor tints show the region of the focus (R-13, R-35). |
| D-56 | The window registers `gpui_kit_assets::AllAssets`, and the focus flag follows both the region and `Window::is_window_active`. | The default asset set holds 106 icons and misses file-code, house, trash, and image (R-58). A window without the compositor focus keeps the quiet cursor (R-13). |
| D-57 | A pane row is one element with one background. The kit paints the selected row from `list_active`, and the root sets `list_active` to the cursor tint and `list_hover` to the soft tint. The app cursor names the current row, and an unfocused pane holds no kit selection. | A wrapper painted the middle and left the edges to the kit, so a row showed two colours and a stray border (R-45, R-13). One element gives one edge. Four measured states: cursor `#382f24`, unfocused cursor `#2a2f37`, hover `#1b1e24`, surface `#14161a`. |
| D-58 | `scripts/dev-link.sh` builds the release binary and links `~/.local/bin/bower` to `target/release/bower`. `bower --version` prints the version and the build time. | A symlink keeps the command equal to the newest build, and a copy drifts (C-9). The build line lets a reader confirm the binary that answers (D-53). The app writes nothing there, so C-5 holds. |
| D-59 | `Root` derives one overlay from the state flags, in the order palette, task list, hint panel. A command writes a flag and never touches a view. | Three independent overlay fields need a priority rule for keys and for drawing, and a wrong rule fails quietly (R-82, R-83). One derived value keeps the command seam at `AppState`. |
| D-60 | The hint timer reads `Window::on_next_frame` between the prefix press and the open frame, and the panel stores a start instant. | The delay is 300 ms, and the app holds no async runtime for it. A frame tick stops when the prefix clears (N-11). A spawn with a sleep needs a cancel path for each new prefix. |
| D-61 | `CmdCtx` gains one `answer: Option<&Answer>` field, and one `ask` helper returns `NeedsInput` when no answer holds the prompt. | Ten call sites ask for text, and one field serves the typed row and the confirm row (R-70, R-27). The prompt in `Answer` tells the two apart. One field per command grows the context with each new ask. |

## 10. Answered questions (OQ)

| ID | Question | Answer |
| --- | --- | --- |
| OQ-1 | Does the app embed a terminal in a panel? | No in the first release. The app keeps the option open for a later release (D-16). |
| OQ-2 | Which platform comes second after Linux? | macOS. The developer adds it later on a Mac laptop (D-15). |
| OQ-3 | Does the preview panel show a video thumbnail or only an icon? | The first release shows one kind icon and the metadata rows (D-14). |
| OQ-4 | Does the app read an existing `~/.config/yazi/` tree? | No. The app keeps its own config at `~/.config/bower/` (D-17, C-4). |

A closed question becomes a decision in section 9, a deferred item in
section 11, or a change to a requirement.

## 11. Deferred to a later release

The ID stays the same, so the design and the tasks keep their citations.

| ID | Item | Reason |
| --- | --- | --- |
| R-18 | Text and source code with syntax highlighting in the panel. | D-14. |
| R-19 | Image in the panel. | D-14. |
| R-20 | Directory content as a list in the panel. | D-14. |
| R-21 | Archive file list in the panel. | D-14. |
| R-22 | Video, PDF, and office files through an external tool. | D-14. The tool is the external provider (R-78). |
| R-24 | Scroll inside the panel without a cursor change. | The panel holds no content yet. |
| R-78 | The app hands an entry to an external preview application. The default viewer of the entry stays untouched (D-25). | Not in the first release. The seam is defined now. |
| R-79 | The external application answers with a rendered image, or it opens its own window beside the panel. The provider declares its shape. | Not in the first release. D-25 names both shapes, so one protocol serves each app. |
| R-80 | The user sets the external preview command and its rules by MIME type and by extension in `config.toml`. | Not in the first release. R-22 uses the same rule table. |
| R-81 | A preview application that hangs or fails closes without a crash. The panel shows a message. | Not in the first release. It follows R-23 and DR-7. |
