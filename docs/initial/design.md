# initial — design

**Status:** done
**Feature:** initial
**Name:** bower
**Requirements:** [requirements.md](requirements.md)

## 1. Shape of the app

Bower is one binary with one window. The window holds three regions: a sidebar
on the left, one or two panes in the middle, and a preview panel on the right.
The app talks to the file system through one storage interface (C-8).

The app is a Rust workspace. Each crate has a narrow job. A crate boundary
keeps the UI code away from the file system calls (N-3, N-10).

## 2. Workspace layout

| Crate | Job | Depends on |
| --- | --- | --- |
| `bower` | Binary: argument parsing, single instance, window boot, desktop entry install, session file. | `bower-ui` |

The window boot was missing from the wave files until W9-T8. The binary
printed the first directory and exited, so no view reached a window.
| `bower-core` | State: layout tree, panes, marks, commands, keymap resolution, focus ring, task engine, `i18n` module. No gpui view code, no `std::fs`. | `bower-fs`, `bower-config`, `bower-preview` |
| `bower-fs` | `Storage` trait, the local backend, sort, filter, walk, watch, operation plans, the archive engine, the `trash` call, the `fd` and `rg` runners. | `bower-shared` |
| `bower-preview` | Preview providers: the metadata and kind-icon providers in the first release, plus the provider interface for text, image, directory, archive, and external tool later (D-14). | `bower-fs`, `bower-shared` |
| `bower-config` | TOML schema, defaults, validation, hot reload, `toml_edit` writer. | none |
| `bower-ui` | gpui-kit views: sidebar, pane, preview, task list, tab bar, keymap editor, palette, context menu, hint panel, notifications. | `bower-core`, `bower-preview`, `bower-config` |
| `bower-shared` | `Location`, `Entry`, `Kind`, ids, errors, the icon id, the size and time text, small helpers. | none |

`bower-core` holds `PreviewState`, so it reads `bower-preview` (D-36). The edge
runs one way: `bower-preview` reads `bower-fs` and `bower-shared`, never
`bower-core`.

Rule: `bower-core`, `bower-fs`, `bower-preview`, and `bower-config` never
import `gpui`. A test enforces this rule with `cargo metadata` (section 15).

Rule: `bower-core` and `bower-ui` never call `std::fs`. `clippy.toml` lists the
`std::fs` functions under `disallowed-methods` for those crates.

Dependency rule: `gpui-kit` 0.12 and its `gpui` 0.2 pin are the only GUI
framework (C-2). A helper crate is not a GUI framework, so the tree admits
`nucleo-matcher` in `bower-core`, and `syntect` in `bower-preview` (D-33). No
`gpui-component` crate enters the tree. Section 24 lists every dependency with
its licence.

## 3. Shared interfaces

These types land in wave 1. Every later wave uses them. A change to one of
these types pauses every other wave (`tasks.md` section 6).

### 3.1 Location and Entry

```rust
// bower-shared
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct Location {
    pub scheme: Scheme,          // Local | Ssh(alias) later
    pub path: PathBuf,           // backend-relative, always absolute and normalized
}

pub enum Kind { Dir, File, Symlink, Fifo, Socket, Char, Block }

#[derive(Clone)]
pub struct Entry {
    pub name: OsString,
    pub kind: Kind,
    pub size: u64,
    pub modified: Option<SystemTime>,
    pub perms: Option<Perms>,    // None when the backend cannot report it
    pub link_to: Option<Location>,
    pub hidden: bool,
}

#[derive(Clone)]
pub struct Listing {
    pub at: Location,
    pub entries: Arc<[Entry]>,
    pub generation: u64,         // bumped on every fresh read
    pub readable: bool,
    pub truncated: bool,         // the backend hit an entry cap
}
```

`Entry` holds no absolute path. The pane builds a `Location` when it needs one.
This rule keeps an SSH entry and a local entry the same shape (N-10).

### 3.2 Storage

```rust
// bower-fs
pub type BoxReader = Box<dyn std::io::Read + Send>;

pub trait Storage: Send + Sync {
    fn scheme(&self) -> Scheme;
    fn read_dir(&self, at: &Location) -> Result<Listing>;
    fn stat(&self, at: &Location) -> Result<Entry>;
    fn read_prefix(&self, at: &Location, max: u64) -> Result<Vec<u8>>;
    fn read(&self, at: &Location, range: Range<u64>) -> Result<BoxReader>;
    fn write(&self, at: &Location, data: &[u8]) -> Result<()>;
    fn create_dir(&self, at: &Location) -> Result<()>;
    fn create_file(&self, at: &Location) -> Result<()>;
    fn remove(&self, at: &Location) -> Result<()>;
    fn trash(&self, at: &Location) -> Result<()>;
    fn rename(&self, from: &Location, to: &Location) -> Result<()>;
    fn copy(&self, from: &Location, to: &Location, watch: Progress) -> Result<()>;
    fn symlink(&self, target: &Location, at: &Location) -> Result<()>;
    fn hard_link(&self, from: &Location, to: &Location) -> Result<()>;
    fn free_space(&self, at: &Location) -> Result<Option<u64>>;
    fn mounts(&self) -> Result<Vec<Mount>>;
    fn watch(&self, at: &Location, sink: WatchSink) -> Result<WatcherHandle>;
}
```

`Storage` holds no cursor state and no UI state. A pane holds a listing. A
task holds a plan. The trait returns data only.

The trait is synchronous (D-34). A caller runs it on the io pool, so a slow
call holds one worker and no frame (N-3). An `async fn` in a `dyn` trait would
need one runtime on every call path for no gain, because section 4 already
sends the work to a blocking pool.

`Progress` is a cheap callback that sends `Bytes(u64)` and `Done` to the task
engine. It coalesces the messages to one per 100 ms.

`trash` follows the freedesktop trash rule and delegates to the `trash` crate
(D-6). A backend that holds no trash falls back to `remove` and reports the
substitution in the task list.

### 3.3 Command and keymap

```rust
// bower-core
pub struct CommandId(&'static str);            // "pane:enter", "file:trash", "view:split-v"
                                              // section 9.1 holds the full list (D-29)

pub struct Chord { pub mods: Mods, pub key: Key }
pub struct Sequence(pub Box<[Chord]>);          // "Ctrl+w v" is two chords

pub trait Command: Send + Sync {
    fn id(&self) -> CommandId;
    fn title(&self) -> &'static str;
    fn group(&self) -> Group;                   // Navigate | Select | File | View | App
    fn default_keys(&self) -> &'static [&'static str];   // "Ctrl+w v", D-38
    fn run(&self, cx: &mut CmdCtx) -> Outcome;
}

pub struct CmdCtx<'a> {
    pub state: &'a mut AppState,                // panes, marks, layout
    pub storage: &'a Arc<dyn Storage>,
    pub tasks: &'a TaskEngine,
    pub notify: &'a Notifier,
    pub target: FocusId,                        // Sidebar | Pane(..) | Preview (D-32)
}
```

The `tasks` field joins `CmdCtx` in W4-T4 and the `notify` field in W9-T4.
The three fields above are frozen in W1 (`tasks.md` section 5).

`default_keys` answers chord text, not a parsed `Sequence`, because a
`Sequence` holds a `Box<[Chord]>` and no value of that type can be `'static`
(D-38). The keymap loader parses the text at start, and
`file:keymap-reset-all` writes it back into `keymap.toml` unchanged (D-31).

`Outcome` is `Handled`, `NeedsInput(InputSpec)`, or `Rejected(reason)`. A
command never opens a dialog on its own. It returns `NeedsInput`, and the view
draws an inline field in the pane (AG-1).

### 3.4 Layout and pane state

```rust
// bower-core
pub enum Axis { Horizontal, Vertical }

pub enum Node {
    Leaf(PaneId),
    Split { axis: Axis, ratio: f32, first: Box<Node>, second: Box<Node> },
}

pub struct Pane {
    pub id: PaneId,
    pub at: Location,
    pub listing: Listing,
    pub cursor: usize,
    pub scroll: f32,
    pub sort: SortKey,
    pub filter: Option<Glob>,
    pub show_hidden: bool,
    pub history: DirHistory,
    pub back_stack: Vec<Listing>,               // last 8 listings, instant paint (R-10)
}

pub struct Tab {
    pub id: TabId,
    pub root: Node,                             // the pane tree of this tab
    pub panes: SlotMap<PaneId, Pane>,
    pub focus: PaneId,
    pub title: String,                          // R-56, defaults to the folder name
}

pub struct AppState {
    pub tabs: Vec<Tab>,
    pub active: usize,
    pub marks: MarkSet,                         // keyed by Location, app-wide
    pub focus: FocusId,                         // Sidebar | Pane(..) | Preview (D-32)
    pub sidebar: SidebarState,
    pub preview: PreviewState,
    pub tasks_open: bool,                        // the task list panel (R-30)
}
```

The first release allows one `Split` node in a tab (R-15, D-9). The view
rejects a second split with a notification. The marks belong to the app, not
to a tab, so a mark survives a tab change (R-25).

`focus` names one of the three regions. `focus:next` walks sidebar, pane one,
pane two, preview, and back (D-32). `focus:left` and `focus:right` cross the
split first and then step one region in the same order (D-46). A press in a
region sets the focus to that region (R-72, R-8).

### 3.5 Task engine

```rust
// bower-core
pub type TaskId = u64;
pub struct TaskEngine { /* sender to the io pool */ }

pub struct Plan {
    pub kind: PlanKind,                         // Copy | Move | Trash | Delete | Extract | Compress
    pub items: Vec<PlanItem>,                   // (from, to, conflict policy)
    pub total_bytes: Option<u64>,
}

impl TaskEngine {
    pub fn submit(&self, plan: Plan, priority: Priority) -> TaskId;
    pub fn cancel(&self, id: TaskId);
    pub fn snapshot(&self) -> Vec<TaskView>;     // drawn in the task panel
}
```

### 3.6 Config

```toml
# ~/.config/bower/config.toml
[general]
show_hidden     = false
preview_delay   = 120          # ms
sort            = "name"       # name | size | mtime | ext  (R-32)
reverse         = false
ratio           = [0.18, 0.62, 0.20]   # sidebar, main, preview  (R-1)
linemode        = "name"       # name | permissions | size | time  (R-35)
follow_symlinks = false
confirm_delete  = "always"     # always | big | never  (R-27)
hint_delay      = 300          # ms, chord hint panel (R-67)
leader          = "\\"         # chord sequence (R-76, D-23)

[preview]
collapsed     = false          # R-9
width         = 0.20           # restored value when the panel expands
scroll_step   = 3              # later release (R-24)
text_max_bytes = 8388608       # later release (R-18)
text_max_lines = 2000          # later release (R-18)
image_max_px   = 4096          # physical pixels, later release (R-19)

[session]
restore = true                 # R-44, D-26

[terminal]
command = "foot"               # started by app:terminal (R-37, D-16)

[shell]
command = "$SHELL -l"          # run by app:shell in the pane directory (R-37)

[search]
recursive_engine = "auto"      # auto | fd | rg | walk  (R-34, D-30)
max_depth        = 8

[archive]
extract_beside = true          # false extracts into the pane directory (R-38)

[favorites]
items = [
  { name = "Home",      path = "~" },
  { name = "Downloads", path = "~/Downloads" },
]

[opener]
rules = [
  { mime = "inode/directory", open = "self" },
  { suffix = "rs",  open = "code {path}" },
]
```

```toml
# ~/.config/bower/keymap.toml  (R-50)
[mgr]
"j"        = "cursor:down"
"C-d"      = "cursor:page-down"
"Space"    = "select:toggle"
"C-b"      = "sidebar:toggle"
"C-p"      = "preview:toggle"
"C-w v"    = "view:split-v"
"C-w s"    = "view:split-h"
"C-w c"    = "pane:close"
"C-w f"    = "focus:next"
"C-h"      = "focus:left"
"C-j"      = "focus:down"
"C-k"      = "focus:up"
"C-l"      = "focus:right"
"."        = "view:toggle-hidden"
"C-w t"    = "app:terminal"
"gg"       = "cursor:top"
"t"        = "tab:new"
"?"        = "task:list"
"<leader>f" = "find:current"
"<leader>/" = "find:recursive"
"<leader>e" = "app:keymap-editor"

[tab]
"1"      = "tab:select 1"
"["      = "tab:prev"
"]"      = "tab:next"
"q"      = "tab:close"
"r"      = "tab:rename"
"x"      = "tab:swap"

```

The keymap is a table of sections. A section is one focus context. A chord
string parses into a `Sequence`. The loader expands `<leader>` before the
parse, so the trie holds a plain chord (R-76, D-23).
The loader rejects a duplicate chord inside one section (R-47). A value holds a
command id and an optional argument after one space, for example
`"1" = "tab:select 1"`, so the loader reads the id for the registry check and
the trie binding. A preview scroll row arrives with R-24, so the shipped file
names no preview command.

### 3.7 Support types

These types carry the fields that section 9.1 and the views read. They live in
`bower-core` unless the comment names another crate.

```rust
// bower-core
pub enum FocusId { Sidebar, Pane(PaneId), Preview }
pub enum Group { Navigate, Select, File, View, Tab, App }
pub struct Mods { pub ctrl: bool, pub alt: bool, pub shift: bool, pub sup: bool }
pub struct Key(pub PlatformKey);               // bower-shared, no gpui type

pub enum SortKey { Name, Size, Mtime, Ext }
pub struct Glob { pub pattern: String, units: Vec<Unit> }   // parsed once (R-75)
pub struct MarkSet(HashMap<Location, ()>);

pub struct DirHistory {
    pub back: Vec<Location>,
    pub forward: Vec<Location>,
}
pub struct Place {
    pub name: String,
    pub icon: IconId,
    pub at: Location,
    pub kind: PlaceKind,                       // Fixed | Favorite
}
pub struct SidebarState {
    pub places: Vec<Place>,
    pub cursor: usize,
    pub collapsed: bool,
}
pub struct PreviewState {
    pub body: PreviewBody,
    pub collapsed: bool,
    pub width: f32,
    pub key: Option<PreviewKey>,
}

// bower-core, task engine
pub enum PlanKind { Copy, Move, Trash, Delete, Extract, Compress }
pub enum ConflictPolicy { Ask, Replace, KeepBoth, Skip }
pub struct PlanItem { pub from: Location, pub to: Location, pub policy: ConflictPolicy }
pub enum Priority { User, Background }
pub struct TaskView {
    pub id: TaskId,
    pub kind: PlanKind,
    pub done: u64,
    pub total: Option<u64>,
    pub state: TaskState,                       // Running | Done | Failed | Cancelled
}
pub struct CancelToken(Arc<AtomicBool>);         // bower-shared, D-37
impl CancelToken {
    pub fn new() -> Self;
    pub fn cancel(&self);
    pub fn is_cancelled(&self) -> bool;
}

// bower-fs
pub struct Progress(pub Box<dyn Fn(ProgressMsg) + Send + Sync>);
pub enum ProgressMsg { Bytes(u64), Done, Failed(String) }
pub struct WatchSink(pub Box<dyn Fn(WatchEvent) + Send + Sync>);
pub enum WatchEvent { Changed(Location), Rescan, Lost }
pub struct WatcherHandle(pub Box<dyn Send + Sync>);
pub struct Mount { pub at: Location, pub name: String, pub free: Option<u64> }
pub struct Perms { pub mode: u32 }
pub enum Scheme { Local, Ssh { alias: String } }

// bower-shared
pub struct IconId(pub String);                   // a theme icon token, for example "dir"
pub struct BowerError { pub kind: ErrorKind, pub message: String, pub at: Option<Location> }
pub enum ErrorKind { NotFound, Denied, NotSupported, Io, Conflict, Parse, Cancelled }
```

`PlatformKey` is a name such as `"j"`, `"Space"`, or `"F5"`. The keymap trie
holds a plain `Key` and a `Sequence`, so a test builds a chord without a gpui
window. `bower-ui` converts a `Sequence` into a gpui binding at draw time.
No gpui type crosses into `bower-core` (section 2).

`IconId`, and the `size_label`, `age_label`, and `stamp_label` helpers of
`bower-shared::format`, serve both `bower-core` and `bower-preview` (D-36).
`bower-core::state` re-exports `IconId`, so a wave 1 call site keeps its path.

### 3.8 `theme.toml`

The theme holds tokens only (R-45). A view reads a token by name and holds no
colour value.

```toml
# ~/.config/bower/theme.toml
[palette]
bg          = "#14161a"       # pane surface
sidebar     = "#0f1115"       # one step darker than the pane
fg          = "#e8e6e3"
muted       = "#9aa0a6"
accent      = "#d7a86e"
rejected    = "#e06c75"
marked      = "#2a2f37"       # marked row, and the cursor of a pane without focus
cursor      = "#382f24"       # cursor row of the focused pane
hover       = "#1b1e24"       # row under the pointer, softer than the cursor

[region]
sidebar_bg  = "palette.sidebar"
pane_bg     = "palette.bg"
preview_bg  = "palette.bg"
border      = "palette.muted"

[row]
name        = "palette.fg"
meta        = "palette.muted"
hidden      = "palette.muted"  # a dot file
marked_bg   = "palette.marked"
hover_bg    = "palette.hover"
cursor_bg   = "palette.cursor"

[icon]
dir         = "palette.accent"
file        = "palette.fg"
symlink     = "palette.muted"
broken      = "palette.rejected"

[text]
family      = "monospace"
size        = 13.0
```

A token value is a hex colour or a `palette.<name>` reference. The loader
builds one map and rejects a missing reference with a `ConfigError` (R-49).

## 4. Runtime and threads

| Pool | Count | Work |
| --- | --- | --- |
| UI | 1 | gpui `App`. Draws. Never blocks (N-3). |
| `bower-io` | 4 | Blocking `std::fs`, directory reads, copies, hashes. |
| `bower-preview` | 2 | Decode, parse, archive listing, external tool output. |

- Jobs go to `bower-io` through a `crossbeam` channel with two priority
  levels: user and background (D-5).
- Each worker returns a `Event` on a `flume` channel. One gpui `cx.spawn` loop
  drains the channel, applies the event, and calls `cx.notify()`.
- The drain loop handles at most 500 events per frame. It yields when the frame
  budget runs out.
- A `TaskId` carries a `CancellationToken`. A worker checks the token between
  items and inside a copy chunk of 1 MiB.
- A listing request carries a generation number. The drain step drops a stale
  result, and the pane draws its last good listing.

## 5. Pane rendering

- A pane draws a `gpui-kit` `List` with a stable `ListDelegate`.
- A listing with `readable = false` draws one message row in place of the
  entries, and the path stays in the pane (R-23). A listing with
  `truncated = true` appends one row that names the entry cap.
- The row count comes from `listing.entries.len()`. Only visible rows build an
  element. A 100 000 entry directory draws about 40 rows (N-2).
- The row shows an icon, a name, and the columns that `linemode` selects.
  `name` draws the name only. `permissions` adds the mode bits. `size` adds a
  byte count and a unit. `time` adds the modification time in a short form
  (R-35). `view:cycle-linemode` walks the four values.
- A marked row and a hovered row use theme tokens, not hard-coded colours.
  The token set lives in section 3.8.
- The view draws in logical pixels. A compositor scale changes the surface
  size and no layout value (R-54). The kind icons are SVG files, so a second
  asset is unnecessary at a larger scale.
- The search box builds a result list from `listing.entries` only (R-73, R-75).
  The glob filter narrows the same list. Section 22 holds the search rules.
- `pane:history-back` and `pane:history-forward` walk the two stacks in
  `history`. Both stacks cap at 64 locations. A fresh read follows in the
  background (R-10). `back_stack` holds the last 8 listings, so a step back
  paints with no read.

Row states (D-55, D-57):

- A row is one element with one background, so the colour holds from the left
  edge to the right edge. A wrapper that paints only the content leaves the
  edges to the kit, and the row then shows two colours.
- The cursor row of the focused pane reads `row.cursor_bg`. The cursor row of a
  pane without the focus reads `row.marked_bg` and holds no accent bar, so the
  region of the focus is easy to see (R-13).
- A row under the pointer reads `row.hover_bg`, a tint softer than the cursor.
  The kit paints its own hover from `list_hover`, and `Root` sets that token to
  `row.hover_bg` once. The kit also paints the selected row from `list_active`,
  and `Root` sets that token to `row.cursor_bg`. The app cursor names the
  current row, and an unfocused pane holds no kit selection.
- A dot file reads `row.hidden`, so the eye passes over it.
- The icon comes from the kit asset set through `icons.rs`: a folder for a
  directory, a link for a symlink, and a suffix rule for a file (code, image,
  music, video, archive, text). The window registers
  `gpui_kit_assets::AllAssets`, because the default set holds no `file-code`,
  `house`, `trash`, or `image` icon.

## 6. Tabs

- One `Tab` holds one pane tree and one focus (D-13). A new tab copies the
  directory of the active pane, as Yazi does.
- The tab bar sits above the panes and under the window header (R-56). A chip
  shows `index`, a dot when a task runs in the tab, and the title.
- The title follows the focused pane until the user renames the tab (R-43).
- One preview panel serves all tabs. A tab switch paints the preview of its
  focused pane (D-8, R-72).
- `t` opens a tab. `1` to `9` select a tab. `[` and `]` walk the list.
  `Ctrl+w c` closes the pane, and `Ctrl+w q` closes the tab. The chords come
  from section 9.1, so a remap changes this text not at all.
- Closing the last tab opens the home directory in a new tab. The window does
  not close without a command.
- Tabs stay in memory. An inactive tab keeps its listing and its cursor, and it
  blocks no memory for a preview texture (DR-4).
- The session file lives at `$XDG_STATE_HOME/bower/session.toml` (D-26). It
  holds one entry per tab: `title`, `active`, `root`, and one record per pane
  (R-44). The loader drops a pane whose directory no longer exists and falls
  back to the home directory. A failed read starts one tab and logs the
  reason.
- The first tab of a new process takes the path of the command line. With no
  path it takes the current directory (R-77, D-24). The other tabs come from
  the session file.
- A `bower <path>` call from a second process appends a tab and activates it
  (R-52).

## 7. Sidebar

`SidebarState` holds an ordered list of `Place { name, icon, location, kind }`.
`kind` is `Fixed` (Home, Trash, mount) or `Favorite` (R-7).

- `xdg-user-dir` gives the folder names. The app hides a missing folder.
- The mount list comes from `Storage::mounts`.
- A drag of a file onto a place row copies the file to that place after a
  confirm. `Shift` at the drop moves it instead (R-61, D-18).
- The sidebar writes a favorite to `config.toml` with `toml_edit`. Comments
  survive the write (D-11).

Favorites (R-7):

- `sidebar:cursor-down` and `sidebar:cursor-up` move the row cursor when the
  focus sits on the sidebar (D-32). `sidebar:goto` opens the row directory in
  the focused pane (R-8).
- `sidebar:favorite-add` takes the focused pane directory and asks for a name
  in a palette input row (R-70).
- `sidebar:favorite-remove` drops the row at the cursor. A fixed row refuses
  the command with a notification.
- `sidebar:favorite-rename` edits the name of the row at the cursor.
- `sidebar:favorite-move-up` and `sidebar:favorite-move-down` change the
  order inside `[favorites]`. A drag on a favorite row runs the same move
  (R-57 rule for the sidebar).
- The loader rejects a duplicate favorite path and keeps the first row.

## 8. Preview pipeline

The first release ships the `Meta` provider and a kind icon (D-14, R-58). The
enum and the registry carry the other bodies now, so a later provider adds no
change to the pane or to the panel.

```rust
// bower-preview
pub trait PreviewProvider: Send + Sync {
    fn priority(&self) -> u8;                   // lower wins
    fn matches(&self, entry: &Entry, at: &Location) -> bool;
    fn render(&self, req: PreviewRequest, cancel: CancelToken) -> PreviewBody;
}

pub struct PreviewRequest { pub at: Location, pub entry: Entry, pub generation: u64 }
pub struct MetaView { pub rows: Arc<[(String, String)]>, pub icon: IconId }
pub struct StyledLine { pub text: String, pub spans: Arc<[TextSpan]> }
pub struct TextSpan { pub start: usize, pub len: usize, pub style: TextStyle }
pub struct ImageSource { pub width: u32, pub height: u32, pub pixels: Arc<[u8]> }
pub struct ListRow { pub icon: IconId, pub name: String, pub meta: Option<String> }

pub enum PreviewBody {
    Meta(MetaView),
    Text(Arc<[StyledLine]>),                    // later release (R-18)
    Image(ImageSource),                        // later release (R-19)
    List(Arc<[ListRow]>),                      // later release (R-20, R-21)
    Message(String),                            // "no preview for this file"
}
```

`Text`, `Image`, and `List` carry no provider in the first release. The enum
and the four payload types land in W3. A later provider adds a body and no
change to the pane or to the panel (D-14).

- The registry sorts providers by priority. The first match wins.
- The text provider reads at most `text_max_bytes` and `text_max_lines`. It
  arrives in a later release (R-18).
- The highlighter is the `syntect` crate inside `bower-preview` (D-33).
  `tree-sitter` is a later option. No `gpui-component` crate enters the tree.
- The image provider decodes to a texture. It caps the size at
  `image_max_px` physical pixels, so a large scale costs more memory (N-6,
  DR-4). It arrives in a later release (R-19).
- The external provider runs the configured tool with a 5 s timeout. It
  arrives in a later release (R-22). It answers with an image for the panel, or
  it opens its own window beside the panel (R-79, D-25).
- Every request has a key: `(Location, generation, scroll)`. A new hover
  cancels the older request. Scroll keeps its own key (R-24, later release).
- Only the focused pane sends a hover request (R-72). A press in the other
  pane moves the focus. A click on an entry also moves the cursor, and the
  preview follows in the same frame.
- A provider failure returns `PreviewBody::Message`. It never panics the app
  (R-23, N-5).

### 8.1 Wave 3 interface lock

The crate holds four files. Each task writes its own file, so the module names
and the signatures land here before the wave starts.

```rust
// bower-preview/src/lib.rs
pub mod icon;       // W3-T2
pub mod meta;       // W3-T1
pub mod registry;   // W3-T3
pub mod types;      // W3-T1
pub use icon::{fallback_body, kind_icon};
pub use meta::MetaProvider;
pub use registry::{PreviewQueue, PreviewRegistry};
pub use types::{CancelToken, ImageSource, ListRow, MetaView, PreviewBody,
               PreviewKey, PreviewProvider, PreviewRequest, StyledLine,
               TextSpan, TextStyle};
pub use bower_shared::IconId;
```

- `types.rs` (W3-T1) holds the trait and the payload types of this section,
  plus `PreviewKey { at: Location, generation: u64, scroll: u32 }` and
  `CancelToken` with `new`, `cancel`, and `is_cancelled`.
- `meta.rs` (W3-T1) holds `MetaProvider`. Its `priority` is 0, and `matches` is
  true for every entry. It returns five rows in one fixed order: Name, Kind,
  Size, Changed, Permissions. A row with no value reads `unknown`. A symlink
  Kind row appends ` -> <target>`. The size uses
  `bower_shared::format::size_label` and the time uses `stamp_label`.
- `icon.rs` (W3-T2) holds `kind_icon(entry: &Entry) -> IconId`. The seven
  tokens are `dir`, `file`, `symlink`, `fifo`, `socket`, `char`, and `block`.
  A symlink with `link_to == None` reads `broken`. It also holds
  `fallback_body(reason: &str) -> PreviewBody`, which returns
  `PreviewBody::Message`.
- `registry.rs` (W3-T3) holds `PreviewRegistry::new(Vec<Box<dyn
  PreviewProvider>>)`, which sorts by priority and keeps the add order for a
  tie. It also holds `providers`, `provider_for(&Entry, &Location)`, and
  `render(&PreviewRequest, &CancelToken)`. `PreviewQueue` holds `request(key)
  -> bool`, `pending()`, and `accept(&PreviewKey) -> bool`. A result whose key
  is not the pending key is stale, and `accept` returns `false` for it.
- `bower-core/src/state.rs` (W3-T4) adds `PreviewState::toggle`, `collapse`,
  and `restore`. Each returns the new `collapsed` value, and a collapse keeps
  `width` (R-9). `AppState::hover(pane, index) -> Option<PreviewKey>` returns
  `None` when the pane lacks the focus. `AppState::press(pane, index) ->
  Option<PreviewKey>` moves the focus and the cursor, then returns the key
  (R-72).
- `bower-core/src/commands.rs` (W3-T5) holds `TogglePreview`, the command
  `preview:toggle` of section 9.1. `bower-ui/src/preview.rs` (W3-T5) holds
  `PreviewView` with `rows() -> Vec<(String, String)>` and
  `icon() -> IconId`.

File ownership of the wave:

| Task | Files |
| --- | --- |
| W3-T1 | `bower-preview/Cargo.toml`, `bower-preview/src/{lib,types,meta}.rs` |
| W3-T2 | `bower-preview/src/{lib,icon,meta}.rs` |
| W3-T3 | `bower-preview/src/{lib,registry}.rs` |
| W3-T4 | `bower-core/Cargo.toml`, `bower-core/src/state.rs` |
| W3-T5 | `bower-core/src/{lib,commands}.rs`, `bower-ui/src/{lib,preview,shell}.rs` |

## 9. Commands and keymap

- The registry is a `Vec<Box<dyn Command>>` built at start. A `HashMap` gives
  lookup by id.
- `Keymap` holds a `Trie<Chord, CommandId>` for each section. A chord sequence
  walks the trie. A node with a command id can also have children, so `g` and
  `gg` live together.
- The loader merges `keymap.toml` over `Command::default_keys`. A user entry
  replaces the default entry in the same section. The loader expands `<leader>`
  before the parse, and the conflict check runs on the expanded chord (R-76).
- Conflict detection compares the two maps. A new chord that shadows a default
  command raises a warning, not an error (R-47).
- The palette lists every command by title and by id. A fuzzy match on the
  title picks the command.
- A context menu builds from the same registry, filtered by `Group` and by the
  current selection.
- The `:` line takes a command id with arguments, so a user script and a mouse
  click reach the same code path (D-3, R-42).
- The registry holds one row for each command id in section 9.1. A test reads
  the table and the registry and fails on a missing row or a stray id (D-29).

### 9.1 Command registry

This table is the source of truth (D-29). Every command id is `area:verb`. A
requirement cites an id from this list. The default chord lives here and in
`keymap.toml`, and a remap changes no row (D-22).

| Command | Title | Group | Section | Default chord | Requirement |
| --- | --- | --- | --- | --- | --- |
| `pane:enter` | Enter | Navigate | mgr | `l`, `Enter` | R-4 |
| `pane:parent` | Parent | Navigate | mgr | `h` | R-4 |
| `pane:close` | Close pane | View | mgr | `Ctrl+w c` | R-16 |
| `pane:history-back` | Back | Navigate | mgr | `H` | R-10 |
| `pane:history-forward` | Forward | Navigate | mgr | `L` | R-10 |
| `cursor:down` | Down | Navigate | mgr | `j`, `Down` | R-3 |
| `cursor:up` | Up | Navigate | mgr | `k`, `Up` | R-3 |
| `cursor:top` | Top | Navigate | mgr | `gg` | R-3 |
| `cursor:bottom` | Bottom | Navigate | mgr | `G` | R-3 |
| `cursor:page-down` | Page down | Navigate | mgr | `Ctrl+d`, `PageDown` | R-3 |
| `cursor:page-up` | Page up | Navigate | mgr | `Ctrl+u`, `PageUp` | R-3 |
| `focus:next` | Next region | View | mgr | `Ctrl+w f` | R-13, D-32 |
| `focus:left` | Focus left | View | mgr | `Ctrl+w h`, `Ctrl+h` | R-13 |
| `focus:down` | Focus down | View | mgr | `Ctrl+w j`, `Ctrl+j` | R-13 |
| `focus:up` | Focus up | View | mgr | `Ctrl+w k`, `Ctrl+k` | R-13 |
| `focus:right` | Focus right | View | mgr | `Ctrl+w l`, `Ctrl+l` | R-13 |
| `view:split-v` | Split vertical | View | mgr | `Ctrl+w v` | R-11 |
| `view:split-h` | Split horizontal | View | mgr | `Ctrl+w s` | R-11 |
| `view:sort-name` | Sort by name | View | mgr | `,n` | R-32 |
| `view:sort-size` | Sort by size | View | mgr | `,s` | R-32 |
| `view:sort-mtime` | Sort by time | View | mgr | `,m` | R-32 |
| `view:sort-ext` | Sort by extension | View | mgr | `,e` | R-32 |
| `view:sort-reverse` | Reverse the order | View | mgr | `,r` | R-32 |
| `view:filter` | Filter | View | mgr | `f` | R-33 |
| `view:toggle-hidden` | Hidden files | View | mgr | `.`, `, h` | R-35 |
| `view:cycle-linemode` | Row columns | View | mgr | `,c` | R-35 |
| `sidebar:toggle` | Toggle sidebar | View | mgr | `Ctrl+b` | R-9 |
| `preview:toggle` | Toggle preview | View | mgr | `Ctrl+p` | R-9 |
| `sidebar:cursor-down` | Next place | Navigate | sidebar | `j` | R-6, R-7 |
| `sidebar:cursor-up` | Previous place | Navigate | sidebar | `k` | R-6, R-7 |
| `sidebar:goto` | Open the place | Navigate | sidebar | `l`, `Enter` | R-8 |
| `sidebar:favorite-add` | Add a favorite | File | mgr | `Ctrl+w a` | R-7 |
| `sidebar:favorite-remove` | Remove a favorite | File | sidebar | `d` | R-7 |
| `sidebar:favorite-rename` | Rename a favorite | File | sidebar | `r` | R-7 |
| `sidebar:favorite-move-up` | Move up | File | sidebar | `K` | R-7 |
| `sidebar:favorite-move-down` | Move down | File | sidebar | `J` | R-7 |
| `select:toggle` | Toggle a mark | Select | mgr | `Space` | R-25 |
| `select:visual` | Range select | Select | mgr | `v` | R-26 |
| `select:clear` | Clear the marks | Select | mgr | `Ctrl+Shift+Space` | R-26 |
| `paste:copy` | Copy to the other pane | File | mgr | `yc` | R-14 |
| `paste:move` | Move to the other pane | File | mgr | `ym` | R-14 |
| `file:copy` | Copy | File | mgr | `y` | R-27 |
| `file:move` | Move | File | mgr | `x` | R-27 |
| `file:trash` | Move to trash | File | mgr | `d` | R-27 |
| `file:delete` | Delete | File | mgr | `D` | R-27 |
| `file:rename` | Rename | File | mgr | `Ctrl+r` | R-29 |
| `file:create-dir` | New directory | File | mgr | `md` | R-28 |
| `file:create-file` | New file | File | mgr | `mf` | R-28 |
| `file:create-symlink` | New symlink | File | mgr | `ms` | R-28 |
| `file:create-hardlink` | New hard link | File | mgr | `mh` | R-28 |
| `file:open-with` | Open with | File | mgr | `<leader>o` | R-36 |
| `file:extract` | Extract | File | mgr | `Ctrl+e` | R-38 |
| `file:compress` | Compress | File | mgr | `Ctrl+Shift+e` | R-38 |
| `file:keymap-reset` | Reset one binding | App | keymap | `r` | R-48 |
| `file:keymap-reset-all` | Reset the keymap | App | keymap | `R` | R-48, D-31 |
| `find:current` | Find here | Navigate | mgr | `<leader>f` | R-73 |
| `find:recursive` | Find below | Navigate | mgr | `<leader>/` | R-34 |
| `task:list` | Task list | App | mgr | `?` | R-30 |
| `task:cancel` | Cancel a task | App | task | `d` | R-30 |
| `tab:new` | New tab | Tab | mgr | `t` | R-43 |
| `tab:close` | Close tab | Tab | tab | `q`, `Ctrl+w q` | R-43 |
| `tab:rename` | Rename tab | Tab | tab | `r`, `Ctrl+w r` | R-43 |
| `tab:swap` | Swap tabs | Tab | tab | `x`, `Ctrl+w x` | R-43 |
| `tab:next` | Next tab | Tab | tab | `]` | R-43 |
| `tab:prev` | Previous tab | Tab | tab | `[` | R-43 |
| `tab:select` | Select a tab | Tab | tab | `1` to `9` | R-43, R-56 |
| `drag:cancel` | Cancel the drag | File | drag | `Esc` | R-65 |
| `input:cancel` | Cancel the input | App | input | `Esc` | R-69 |
| `input:context-menu` | Context menu | App | mgr | `Ctrl+Shift+M` | R-40 |
| `app:palette` | Command palette | App | mgr | `Ctrl+Shift+P` | R-42 |
| `app:shell` | Shell command | App | mgr | `!` | R-37 |
| `app:terminal` | Terminal | App | mgr | `Ctrl+w t` | R-37 |
| `app:keymap-editor` | Keymap editor | App | mgr | `<leader>e` | R-47 |
| `app:open-config` | Open the config file | App | keymap | `o` | R-48 |
| `app:quit` | Quit | App | mgr | `q` | — |

A row with a dash in the last column is an app rule rather than a numbered
requirement. `tab:select` takes one argument, the index. `find:current` and
`find:recursive` take an optional pattern. A section column names the section
that holds the default chord. The `[tab]` section holds the single key chords.
The `[mgr]` section holds the `Ctrl+w` forms, the `Ctrl+h`, `Ctrl+j`, `Ctrl+k`,
and `Ctrl+l` focus forms, and the other chords that work from a pane.

## 10. Config load and hot reload

1. `bower` reads the three files: `config.toml`, `keymap.toml`, and
   `theme.toml`. A missing file gets a copy of the default.
   An existing file is never overwritten (R-45, R-46).
2. The loader builds `Config`. A parse error produces a `ConfigError` with a
   line number. The app starts with the built-in defaults and shows the error
   (R-49).
3. `notify` watches `~/.config/bower/` with a 200 ms debounce.
4. A change builds a new `Config`, validates it, then swaps the value inside
   `ArcSwap`. Views read the current value once per frame.
5. A keymap or theme change also rebuilds the `Keymap` or the gpui theme. A
   failed build keeps the old value.

## 11. Keymap editor

A full-window view. The left column lists sections. The right column lists
commands with the current chord (R-47).

- A row has `Record`, `Clear`, and `Reset` buttons.
- `Record` puts the row in capture mode. The next chord sequence sets the
  binding. `Esc` cancels.
- A conflicting binding shows a warning with the other command name.
- `Reset` runs `file:keymap-reset` for one row. A second button runs
  `file:keymap-reset-all`, which writes every `Command::default_keys` value
  into the file and asks for a confirm first (R-48, D-31).
- `Save` writes `keymap.toml` with `toml_edit` and then triggers the reload in
  section 10. `app:open-config` starts the user editor (R-48).
- The editor holds no state of its own. It reads `Keymap` and writes
  `keymap.toml` (D-11).

## 12. Desktop integration

- `org.bower.Bower.desktop` ships in the repository under `assets/`. An
  install target copies it to
  `$XDG_DATA_HOME/applications/org.bower.Bower.desktop`. The file declares
  `MimeType=inode/directory;`, `Exec=bower %U`, and `DBusActivatable=true`
  (R-51, D-26, D-39). The file name follows the reverse-DNS rule, because the
  validator refuses `DBusActivatable` otherwise.
- `bower <path>` parses one path. With no argument it opens the current
  directory in the first tab (R-77, D-24).
- A file path resolves to its parent directory. The pane puts the cursor on the
  file (R-77).
- A second process sends the path and exits. The running window adds a tab and
  activates it (R-52).
- One instance per user. The first process binds an abstract Unix socket
  `@bower-<uid>` and a lock file in `$XDG_RUNTIME_DIR`. A second process sends
  the path and exits. If the bind fails, the app starts a second window and
  says so.
- `zbus` registers `org.freedesktop.FileManager1` for `ShowItems` and
  `ShowItemProperties` (R-55 is COULD).
- The portal reaches the app through `org.freedesktop.Application`: `Open`
  takes the `%U` URIs and `Activate` takes no path (D-39). `bower.desktop` sets
  `DBusActivatable=true` with the id `org.bower.Bower`. The `portal` feature
  gates the module, and it is on by default. The `ashpd` crate stays out of
  the tree, because it is a portal client and not a service (R-53).
- Platform features: `gpui-kit` default features pull `x11`. The Linux build
  enables the `wayland` feature of `gpui_platform` and drops `x11` on a
  Wayland-only build. A startup check reports the backend in `--version`
  (R-54).
- `gpui-kit` forwards only `x11`, so `bower-ui` lists `gpui-pre-platform`
  directly with the `wayland` feature (W1-T7, `spike-scaling.md`). The pin
  stays at `gpui-kit` 0.12.0 (C-7).
- The repository carries `scripts/dev-link.sh`, which builds the release
  binary and links `~/.local/bin/bower` to `target/release/bower` (D-58). The
  script is an install aid. The app writes nothing outside C-5.
- The app writes in four places only (C-5, D-26): `~/.config/bower/`, the
  trash directory, `$XDG_DATA_HOME/applications/bower.desktop`, and
  `$XDG_STATE_HOME/bower/`. A view holds no other write path.
- The first release builds and runs on Linux only (N-9, D-15). A macOS port is
  a later change. It adds a native menu, a `.app` bundle, and a second CI
  runner. No code path uses a Linux-only call without a `cfg` guard.
- `bower --version` prints three lines: the version, the pinned `gpui-kit`
  minor version, and the window backend.

## 13. Errors and notification

- One error type `BowerError` with a `kind`, a message, and an optional
  `Location`. The `bower-shared` crate owns it.
- A recoverable error goes to the notification area with an action where the
  action is useful ("Retry", "Open log") (R-41).
- The worker boundary catches a panic in a worker thread. The event becomes a
  notification, and the worker restarts.
- A panic on the UI thread writes a log file in `$XDG_STATE_HOME/bower/crash.log`
  and exits. The next start reports the last crash (D-26).

## 14. Accessibility

- Each pane row reports the role `ListItem` with the name and the description.
  A marked row reports the state `selected` (R-25).
- Each region reports a label: "Sidebar", "Files pane 1", "Preview".
- The focus ring follows the `FocusId` value (D-32). The order is sidebar,
  pane one, pane two, and preview. A keyboard path reaches every control
  (N-7).
- `gpui-kit` already reports AccessKit roles. Bower adds the labels and the
  focus walk only.

## 15. Test strategy

| Layer | Test | Tool |
| --- | --- | --- |
| `bower-shared`, `bower-config` | Parse, defaults, round-trip, error line | `cargo test` |
| `bower-fs` | Sort, filter, walk, copy plan, conflict policy | `cargo test` on a `tempfile` tree |
| `bower-core` | Chord trie, conflict detection, the registry table against the command list, layout split and close, mark set, tab open and close, tab close of the last tab, drag plan, chord hint list, focus walk over three regions, history back and forward | `cargo test` |
| `bower-preview` | The kind icon, the metadata rows, the failure message. The content providers arrive with R-18 to R-22. | `cargo test` with fixtures |
| `bower-ui` | Pane list draws 100k rows, keymap editor records a chord, palette filters, sidebar favorite reorder | `gpui-testing-library` |
| Workspace | No `gpui` import outside `bower-ui` and `bower`. No `std::fs` in core or ui. Every `CommandId` holds one registry row. | `cargo metadata` test plus `clippy` |
| Performance | Cold start under 300 ms (N-1). Scroll at 120 frames per second on 100 000 entries (N-2). Cursor move inside one frame (N-4). Memory under 500 MB (N-6). | `criterion` for the io pool, a release-build run for the frame counters, `/proc/self/status` for the memory check |
| Localisation | Every message key resolves in `en-US`. No literal user text in a view. | `cargo test` over the Fluent files |
| Integration | Hot reload of the three config files, single instance, a second process that adds a tab | `cargo test` with a `tempfile` config root and a stub socket |
| Manual | Fractional scaling, drag from Nautilus, portal, real HiDPI screen | Manual checklist in `tasks.md` section 12 |

A fixture tree builder in `bower-fs::testing` creates 100 000 empty files in
one directory for the N-2 test. It runs only with the `stress` feature.

## 16. Risks

| ID | Risk | Mitigation |
| --- | --- | --- |
| DR-1 | `gpui-pre` 0.3 and `gpui-kit` 0.12 change API. | C-7 pins one minor version. All gpui calls sit behind `bower-ui/src/gpui_prelude.rs`. |
| DR-2 | Wayland fractional scaling is weak in gpui 0.2. | W1-T7 answered it. gpui reads `wp_fractional_scale_v1` and draws a 13 px row with no clipping at scale 1.6 (`spike-scaling.md`). |
| DR-3 | A 100 000 entry directory is slow to read and to sort. | `Arc<[Entry]>`, one allocation per listing, sort in the io pool, no per-row clone. |
| DR-4 | An image decode holds the texture memory. | Cap at `image_max_px` physical pixels, drop the texture on a cursor move, one texture per panel. It applies when R-19 lands (R-19, N-6). |
| DR-5 | The single-instance socket is blocked in a sandbox. | Fall back to a second window with a notification. |
| DR-6 | `x11` is a default feature, and a Wayland-only build fails. | CI builds both feature sets. |
| DR-7 | The external preview tool hangs. | 5 s timeout, then kill the child. |
| DR-8 | Many tabs hold many listings and many textures. | One texture per preview panel. An inactive tab keeps the listing only. A tab count of 32 is the cap. |
| DR-9 | A drop lands while another task writes the target directory. | The transfer plan reads the conflict policy. The task list reports each conflict (R-30). |
| DR-10 | A large trie fills the hint panel. | The panel shows ten rows and scrolls. It never grows past one third of the pane height. |
| DR-11 | A fuzzy search over 100 000 entries misses the frame budget. | The matcher runs in the io pool on a generation key. The pane draws the last good result, as it does for a listing (section 4). |
| DR-12 | An external preview window cannot follow a fast cursor. | One child per request, a kill on the next hover, and the `preview_delay` debounce (R-79, section 20). |
| DR-13 | The focus ring reaches the sidebar, and the pane keeps a hidden focus. | `FocusId` holds one value for the window, not one per region. A focus test walks the ring (D-32). |
| DR-14 | A second `[mgr]` table in `keymap.toml` makes the file invalid TOML. | The loader names the duplicate table and its line. Section 9.1 keeps one table per section. |
| DR-15 | A favorite drag and a tab drag share the tab bar gesture set. | D-21 separates the gestures by origin. A favorite drag starts on a sidebar row, so the tab bar never sees it. |

## 17. Drag and drop

One drag session lives in `bower-core`:
`DragSession { entries, origin, action }`. A drop builds a `TransferPlan` and
sends it to the task engine (D-5).

- The pane starts a drag on a left press plus a 4 px move over an entry
  (R-59). A press on a marked row drags the mark set. A press in the pane
  without focus gives it focus first (R-72).
- The `action` reads the modifier at the drop, not at the start (R-60, D-18).
  The default is `Copy`. `Shift` sets `Move`.
- The pane, the place row, and the tab chip each answer `DropZone { target,
  accepts }` during the drag (R-64).
- A drop on the directory of the source shows a rejected target. The app runs
  no task and says why (R-41).
- A move inside one device is a rename. A copy or a cross-device move uses the
  same chunked stream as the key path (R-14).
- The preview panel forwards its drop to the focused pane (R-63, D-20).
- The tab bar reads the origin (D-21). A drag from a tab chip reorders the
  tabs (R-57). A drag from a pane lands in the tab directory (R-62).
- A drag that leaves the window calls the gpui drag API with the entry list.
  The native protocol takes over and the session ends (R-66).
- `Esc` drops the session and cancels the highlight (R-65).

## 18. Key hint panel

- The chord trie holds the pending sequence. A node with children is a prefix
  (section 9).
- A timer of `hint_delay` ms starts when the sequence reaches a prefix with
  two or more children (R-67).
- The panel lists each child: key, section, and command title. The list
  scrolls above ten rows.
- The panel draws as an overlay near the bottom edge of the focused pane. It
  takes no focus and no click.
- A complete chord, `Esc`, or an unmatched key clears the sequence and closes
  the panel (R-69).
- The panel reads `Keymap` at draw time, so a hot reload shows a new chord at
  once (R-68, R-49). A `<leader>` entry appears expanded (D-23).
- A palette command with an argument opens an input row in the palette.
  `Enter` runs the command with the typed text (R-70).

## 19. Future: SSH backend

The design holds one seam for the remote work (NG-6, N-10, C-8).

- `Scheme` grows `Ssh { alias, base }`. `Location` does not change.
- `Storage` gets a second implementation over `russh`. The daemon on the
  server side is a later decision.
- The pane, the sort, the filter, the marks, and the preview code need no
  change. Only `bower-fs` grows a module.
- `watch` returns an unsupported error for the SSH backend, and the pane falls
  back to a 2 s poll.
- A copy between two schemes goes through a stream, not a rename.
- Test target: a `Storage` conformance suite runs against the local backend and
  against an SSH backend on localhost (N-10).

## 20. Future: external preview application

A separate preview program joins as one `PreviewProvider` (R-78, D-25). The
panel seam does not change.

- `ExternalProvider` reads `[preview.external]` from `config.toml`. A rule
  matches by MIME type or by extension (R-80).
- The provider starts the command with an argv list and the entry path. No
  shell parses the rule.
- Shape `Image`: the command prints an image to stdout or writes a file. The
  provider returns `PreviewBody::Image`, and the panel draws it as it draws a
  decoded image (R-19 seam).
- Shape `Window`: the command owns a window. Bower passes the panel rectangle
  and the entry path. The provider returns `PreviewBody::Message` with no text,
  and the panel stays empty.
- The child process stays attached to the request. A cursor move, a panel
  collapse, `Esc`, or a tab switch kills the child (DR-7, R-81).
- The external provider holds the lowest priority, so a text or an image
  provider wins for its own types.
- The app never uses the default handler of the entry. A preview is not an
  open (R-78).
- Test target: a fixture program in `bower-preview/tests/` prints a PNG for one
  shape and opens a stub window for the other. Both run under `cargo test`.

## 21. File operations

One request type serves the key path and the drop path. A request becomes a
`Plan`, and the task engine runs the plan (section 3.5).

| Command | Source of the item list | Confirm |
| --- | --- | --- |
| `file:copy`, `file:move` | the mark set, or the cursor entry | overwrite only |
| `file:trash` | the mark set, or the cursor entry | none |
| `file:delete` | the mark set, or the cursor entry | `confirm_delete` |
| `paste:copy`, `paste:move` | the mark set of the focused pane | overwrite only |
| `file:rename` | one entry, or the staged form for a mark set | none |
| `file:create-*` | one name from a palette input row | none |
| `file:extract`, `file:compress` | the cursor entry, or the mark set | overwrite only |

- A target directory comes from the focused pane. `paste:*` takes the
  directory of the other pane (R-14).
- A conflict asks once for the whole plan. The four answers are `Replace`,
  `KeepBoth`, `Skip`, and `Ask each` (R-27, DR-9). The answer fills
  `PlanItem::policy`.
- `file:copy` and `file:move` keep the mark set after the task. `file:trash`
  and `file:delete` drop the mark of each removed entry.
- A large plan reads `total_bytes` from one `stat` walk in the io pool. The
  task list shows a byte count when the walk ends (R-30).
- `file:rename` with a mark set opens a staged form. The form holds one row
  per entry with the old name, an editable new name, and the resulting path.
  A preview pane under the list shows the first three changed paths. `Enter`
  applies the whole form as one plan. `Esc` closes the form with no change
  (R-29).
- `file:rename` with one entry asks for the new name in a palette input row
  (R-70).
- `file:extract` reads the suffix and calls `ArchiveEngine::extract` (D-27).
  The target is a new directory beside the archive when
  `archive.extract_beside` is true. A failure leaves a partial directory and
  reports the entry that failed.
- `file:compress` writes `selection.<ext>` in the focused pane directory. It
  asks for the name in a palette input row.
- `file:open-with` reads `[opener]`. A rule matches on MIME type first and on
  suffix second. A rule with `open = "self"` runs `pane:enter` (R-36).
- `app:shell` opens a palette input row and runs `[shell].command` in the
  focused pane directory. `app:terminal` starts `[terminal].command` there
  (R-37). Neither command waits for the child.
- A finished task adds one row to the notification area. A failed task adds a
  row with a `Retry` action (R-41).

## 22. Search and filter

`find:current` reads `listing.entries` only (R-73, R-75). It runs no file
system call.

- The input row sits under the pin line. Each keystroke filters the loaded
  listing.
- The match runs on the io pool with a generation key. A stale result drops,
  and the pane keeps the last good list (DR-11).
- `nucleo-matcher` scores the name. A plain substring match wins over a fuzzy
  match, so a typed prefix stays in order (R-74).
- `view:filter` narrows the listing with a glob and keeps the sort order. The
  filter and the search stack. The search reads the filtered list.
- `find:recursive` builds an argv list and starts the engine from
  `[search].recursive_engine` (D-30). The default `auto` tries `fd`, then
  `rg`, then a `walkdir` walk inside `bower-fs`.
- The output streams into a result list in chunks of 512 rows. `Esc` cancels
  the child and keeps the rows that arrived.
- A recursive result row carries its full `Location`. `pane:enter` on a result
  directory jumps to it and clears the search.
- `[search].max_depth` caps the walk. The row count caps at 100 000, and the
  list reports the cap.

## 23. Text and localisation

- Every user string is a Fluent message (N-8). The files live in
  `assets/i18n/en-US/` with one file per area: `app.ftl`, `file.ftl`,
  `error.ftl`, and `keymap.ftl` (D-28).
- A message holds an id, and the code reads the id. A view holds no literal
  user text.
- `bower-core::i18n` loads the bundle at start and holds one `Arc`. A language
  comes from `LANG`, and a missing bundle falls back to `en-US`.
- A command title comes from the bundle, so the palette, the hint panel, and
  the context menu show one text.
- A test walks the source for a string literal that a view draws and fails on
  a hit.

## 24. Build, dependencies, licence, packaging

### 24.1 Toolchain and build

- Rust edition 2024, and one `rust-version` line in the workspace
  `Cargo.toml` (C-1).
- `rust-toolchain.toml` holds one pinned nightly channel (D-35). Every crate
  file, every CI job, and every local build read that one file, so the channel
  has one source. A stable channel returns when `gpui-kit` builds on stable.
- The pin is why `gpui-kit` compiles at all. `gpui-pre-macros` 0.3.15 calls
  `str::trim_prefix`, and `gpui-fast-macros` 0.1.20 calls the same function.
  `gpui-pre` 0.3.14 calls `std::hint::cold_path`. All three are unstable items,
  and the `spike-scaling.md` note records the builds that failed.
- One workspace, seven members (section 2), and one `Cargo.lock` in the
  repository.
- `[profile.release]` sets `lto = "thin"` and `codegen-units = 1` for N-1.

### 24.2 CI

| Job | Step |
| --- | --- |
| `fmt` | `cargo fmt --check` |
| `clippy` | `cargo clippy --workspace --all-targets -- -D warnings` |
| `test` | `cargo test --workspace` and `cargo test --workspace --features stress` |
| `build-wayland` | `cargo build --no-default-features --features wayland` (DR-6) |
| `build-x11` | `cargo build --features x11` (DR-6) |
| `deny` | `cargo deny check` for licence and advisory (C-6) |
| `layer` | `cargo test -p bower-core --test layer` runs the `cargo metadata` and `std::fs` checks (section 15) |

Every job reads `rust-toolchain.toml`, so CI runs the same nightly pin as a
local build (D-35). A job fails when it drifts to another channel.

A tag builds the release binary and the `assets/` payload. The first release
ships no package for a distribution, and one `install.sh` copies the binary to
`~/.local/bin/` and the desktop entry to `$XDG_DATA_HOME/applications/`
(C-3, C-9). The script asks before each write.

### 24.3 Dependency licence

The licence is MIT (C-6). A dependency must carry MIT, Apache-2.0, BSD-3, or
an equivalent permissive licence. `cargo deny` enforces the list. This table
records the expected licence. Wave 1 task W1-T8 runs `cargo deny` and corrects
a row that differs.

| Crate | Use | Expected licence |
| --- | --- | --- |
| `gpui-kit` 0.12, `gpui-pre` 0.3.15 | the window and the list views (C-2, C-7) | permissive, recorded by W1-T8 |
| `nucleo-matcher` | fuzzy search (R-74) | MPL-2.0, allowed as a library, not linked code |
| `syntect` | syntax highlight, later release (R-18, D-33) | MIT |
| `serde`, `toml`, `toml_edit` | config read and write (R-45, D-11) | MIT or Apache-2.0 |
| `notify` | config watch (R-49) | MIT or Apache-2.0 |
| `crossbeam-channel`, `flume` | job and event channels (section 4) | MIT or Apache-2.0 |
| `slotmap` | pane storage (section 3.4) | MIT or Apache-2.0 |
| `arc-swap` | live config (section 10) | MIT or Apache-2.0 |
| `walkdir` | the search fallback (D-30) | MIT or Unlicense |
| `trash` | the freedesktop trash call (D-6) | MIT |
| `zip`, `tar`, `flate2` | the archive engine (D-27) | MIT or Apache-2.0 |
| `zbus` | the D-Bus file manager and portal calls (R-53, R-55, D-39) | MIT |
| `fluent-bundle` | the text bundle (D-28) | Apache-2.0 or MIT |
| `tempfile` | the test trees (section 15) | MIT or Apache-2.0 |
| `criterion` | the io benchmark (section 15) | Apache-2.0 or MIT |
| `gpui-testing-library` | the view tests (section 15) | permissive, recorded by W1-T8 |
| `russh` | the later SSH backend (§19) | Apache-2.0 |

`deny.toml` holds the allow list. W1-T8 verified the `serde`, `toml`,
`toml_edit`, and `walkdir` rows with `cargo deny check`. The other rows are
expected values, and the wave that adds the crate corrects its row.

A crate under GPL, AGPL, or SSPL fails `cargo deny` and does not enter the
tree.

## 25. Overlay mounts

The mount of the three overlays closes D-3. The data layer of each panel
exists and no view draws it (R-82, R-83, R-84).

### Current state

- `crates/bower-ui/src/hints.rs` holds `rows`, `HintPanel`, and `MAX_ROWS`. No
  code builds a panel.
- `crates/bower-ui/src/palette.rs` holds `Palette`, `rows`, and `parse_line`.
  No view calls them after a start.
- `crates/bower-ui/src/tasks.rs` holds `TaskPanel` and `TaskRow`. No view
  draws a panel.
- `crates/bower-ui/src/input.rs` holds `InputRow`, `from_spec`, and
  `to_outcome`. No view draws a row.
- `Root::render` (`crates/bower-ui/src/root.rs:646`) draws the three regions
  and the prompt line. It appends no overlay.
- `AppState.tasks_open` exists (`crates/bower-core/src/state.rs:168`) and no
  view reads it. `app:palette` runs the catalog stub.

### Approach

1. `AppState` gains `palette_open`, `palette_query`, and `palette_cursor`, next
   to `tasks_open` (`crates/bower-core/src/state.rs`). A `:` line sets the
   query through the same fields, so a test reads the palette with no window.
2. `AppPalette` toggles `state.palette_open` and joins `app_commands()`
   (`crates/bower-core/src/commands.rs`). `TaskList` already toggles
   `state.tasks_open`.
3. `Root` gains `overlay: Overlay`, `hint: HintPanel`, `palette: Palette`,
   `task_panel: TaskPanel`, and `hint_start: Option<Instant>`
   (`crates/bower-ui/src/root.rs`).
4. `Root::rebuild_views` builds the three models from the state and from
   `tasks.snapshot()`. It refreshes the hint rows through `HintPanel::refresh`.
5. `Root::on_key` gives the key to the open overlay first. The overlay answers
   `true` for a key that it took, so the keymap never sees it (R-83).
6. `Root::render` wraps the three regions in a relative element and appends
   one absolute overlay element. The hint panel sits at the bottom of the pane
   column, the palette at the top centre, and the task list on the right.
7. The hint timer starts on `Step::Prefix` and reads `Window::on_next_frame`.
   Each frame adds the elapsed time to `HintPanel` (D-60, N-11).

### Data and interfaces

```rust
// crates/bower-ui/src/root.rs
pub enum Overlay {
    None,
    Palette,
    Tasks,
    Hints,
    Input,
}

// crates/bower-core/src/state.rs
pub struct AppState {
    // ...
    pub palette_open: bool,
    pub palette_query: String,
    pub palette_cursor: usize,
}

// crates/bower-core/src/command.rs
pub struct Answer {
    pub prompt: String,
    pub text: String,
}
```

### Edge cases and errors

- A prefix with one child opens no panel, because `is_open` needs two rows.
- `Esc` gives the overlay the key first. `Esc` with no overlay runs the
  keymap path and reaches `input:cancel` (R-69).
- A palette query with no match draws no row. `Enter` then runs no command.
- A task list with no task draws one line, and the panel keeps the focus.
- The overlay takes no focus, so the root element keeps its handle and every
  chord reaches one listener.

### Decisions

| ID | Decision | Reason |
| --- | --- | --- |
| D-62 | One absolute element per overlay, built from the plain data of its module. The app uses no kit modal or overlay widget. | The three models already hold plain data, and a kit modal brings its own focus and dismiss rules (R-82). One helper draws each panel. |
| D-63 | The palette and the task list read the state on each rebuild, and the hint panel reads the keymap on each open. | A command writes a flag, and `rebuild_views` paints it (D-59). The hint panel reads the live keymap at draw time (R-68). |

### Testing

| Requirement | How it is proven | Command or check |
| --- | --- | --- |
| R-82 | A unit test derives the overlay from each flag pair, and a view test checks one overlay element per open panel. | `cargo test -p bower-ui` |
| R-83 | A unit test gives `Esc` to an open palette and to a closed one. | `cargo test -p bower-ui` |
| R-84 | A unit test runs `Enter` on a palette row and on a `:` line. | `cargo test -p bower-ui` |
| N-11 | A unit test ticks the hint panel past `hint_delay` and reads `is_open`. | `cargo test -p bower-ui` |

### Risks

- An overlay that swallows every key blocks the app. The key path answers
  `false` for a key that it does not use, so the keymap still sees the chord.
- An overlay drawn inside the layout pushes the three regions. The overlay
  element sits in a relative parent with no size, so the regions keep their
  shares (R-82).

