# file-manager: design

This feature changes bower in four linked groups. The window loses the preview
panel and gains an oxeye launcher. The file layer gains the operations of a
full manager. A read-only archive backend adds navigation inside a `zip`, a
`tar`, or a `tar.gz`. A persistent undo journal and a privileged path complete
the set. The groups share one command registry, one `Storage` seam, and one
overlay model, so they ship as one feature with ordered waves.

## Current state

- `crates/bower-ui/src/shell.rs` builds three regions from `ShellLayout`. The
  third region draws `PreviewView`. The layout has no status bar.
  `crates/bower-ui/src/root.rs` holds
  `Root.preview`, `preview_registry`, `refresh_preview`, `FocusId::Preview`,
  and `SELECT_ENTRY`. `crates/bower-config/src/config.rs` holds
  `General.ratio: [f32; 3]` and the `Preview` table.
- `crates/bower-core/src/state.rs` holds `PreviewState` and
  `AppState.preview`. `crates/bower-preview` holds `MetaProvider`, the icon
  map, and `PreviewRegistry`. `crates/bower-ui/src/pane.rs` reads
  `bower_preview::kind_icon`.
- `crates/bower-core/src/catalog.rs` holds the command table.
  `pane:enter` owns `l` and `Enter`. `crates/bower-core/src/commands.rs` holds
  the command types. `CmdCtx` carries `open_request: Option<ProcessSpec>`.
  `crates/bower-ui/src/root.rs` takes that request and starts the child.
- `crates/bower-ui/src/palette.rs::rows` builds the palette from the registry.
  `Command::in_palette` in `crates/bower-core/src/command.rs` hides the
  Navigate and Select groups.
- `select:toggle` owns `Space`, and `crates/bower-core/src/commands.rs::item_list`
  reads the mark set before the cursor entry. The mark set already drives
  copy, move, trash, and delete.
- `file:copy` and `file:move` copy or move the item list into the focused pane
  directory at once. `paste:copy` and `paste:move` use the other pane. There
  is no register.
- `crates/bower-fs/src/storage.rs` holds 17 calls. It has no mode, owner, time,
  trash-list, device, or checksum call. `Entry` has no `uid` or `gid`.
- `crates/bower-core/src/task.rs` runs plans on workers. A failed item ends the
  task with `TaskState::Failed(message)`.
- `crates/bower/src/main.rs` starts the window. `crates/bower/src/cli.rs` reads
  one path. `crates/bower/src/session.rs` writes tabs and panes.
- `crates/bower-fs/src/archive.rs` lists, extracts, and compresses an archive.
  It has no `Storage` implementation, so a pane cannot enter an archive.
- There is no undo. `file:delete` unlinks the item, and `file:trash` sends it to
  the freedesktop trash. The sidebar Trash place lists the trash directory.
- `crates/bower-ui/Cargo.toml` defaults to the `x11` feature. `.github/workflows/ci.yml`
  holds a `build-x11` job and a `libx11-dev` package line. `README.md` says
  the app runs on Wayland and X11.
- `~/.local/bin/oxeye --preview FILE` opens one Wayland layer-shell overlay.
  It has no IPC and accepts one file. The mode takes no frame slot and no
  session write.

## Approach

**Remove X11.** Change `crates/bower-ui/Cargo.toml` so `default = ["wayland"]`
and remove the `x11` feature. Delete the `build-x11` job and every
`libx11-dev` line in `.github/workflows/ci.yml`. Remove the X11 package and the
X11 build line from `README.md` (R-134, C-17).

**Replace the panel with a status bar.** Drop `RegionId::Preview` and
`FocusId::Preview`. Make `General.ratio` two parts. Delete `PreviewState`,
`PreviewView`, and `refresh_preview`. Add `RegionId::Status` as a fixed-height
bottom row and a `StatusView` in `crates/bower-ui/src/status.rs`.
`preview:toggle` leaves the registry (R-96, R-135).

**Delete the preview crate.** Delete `bower-preview` and move `kind_icon` to
`bower_shared::icon`. Keep the old `[preview]` keys as accepted, ignored fields
(C-18).

**Route the open and preview keys.** Add `preview:open` and put `pane:enter` on
`Enter` only. `preview:open` reads the cursor entry. A directory enters the
directory, and an archive file enters the archive.

Any other file builds a `ProcessSpec` with `SpawnMode::Wait` and stores it in
`open_request`. The UI starts the child, keeps the handle in `PreviewChild`,
and clears it on exit (R-97 to R-101). `pane:enter` on an archive file builds
an `Extract` plan and submits it to the task engine (R-98).

**Register and paste.** `AppState` gains `Register { items, cut }`.
`file:yank` and `file:cut` fill it. `file:paste` builds a plan into the focused
directory and clears a cut register on success. A small adapter calls `wl-copy`
and `wl-paste` when present (R-109, R-110, R-111).

**Add the operations.** Add the `Storage` calls for mode, owner, and times. Add
a `device` module over UDisks2. Add plans and commands for duplicate, chmod,
chown, touch, properties, checksum, folder size, execute, deletion, trash, and
selection. Long work uses `TaskEngine` (R-112 to R-120, R-126 to R-127,
R-130).

**Add the archive backend.** Add `Scheme::Archive { container }` to `Location`.
An `ArchiveStorage` implements `Storage` over `zip`, `tar`, and `tar.gz`. A
`StorageRouter` sends each `Location` to `Local`, `ArchiveStorage`, or the
elevated backend. A cross-scheme copy streams the entry bytes to the target
(R-121 to R-125).

**Add the undo journal.** Add `bower-fs/src/undo.rs` with one append-only
`journal.jsonl` under `$XDG_STATE_HOME/bower/undo/`. Each completed plan adds
one record with a fingerprint per path. `file:undo` and `file:redo` walk the
journal. `undo:history` draws the last 20 records. `file:delete` now calls the
trash, so its record is a trash record (R-128 to R-130).

**Cover the palette.** Every new command is a registry row with `Group::File`
or `Group::View`. Change `Command::in_palette` to hide `Group::Navigate` only.
Add `Command::available(&PaletteContext)`, and let `palette::rows` take that
context from the focused pane. A write command answers false inside an archive
(R-131, R-132).

**Keep the mark set as the item list.** `select:toggle` already owns `Space`.
Make the toggle move the cursor down one row. Every new entry command reads
`item_list`, so a marked set drives the operation (R-133).

**Add elevation.** Add a hidden `bower __elevated` mode before the UI starts.
It reads one length-framed request, runs it through `Local`, and writes frames
to stdout. `ElevatedStorage` implements `Storage` by starting
`pkexec <current-exe> __elevated` and passing one request. The task engine
holds a second storage for elevated plans (R-102, R-105 to R-107).

**Add root mode.** `Pane.root` is a live flag, not a session field. The UI uses
`ElevatedStorage` for `read_dir` and `stat` on that pane. A marker draws in the
pane header. `pane:elevate` and `pane:drop-elevation` toggle it, and a failed
authentication leaves the flag false (R-103, R-104, R-108).

## Components

| Component | Responsibility | New / changed | Serves |
| --- | --- | --- | --- |
| `crates/bower-ui/src/shell.rs` | Sidebar, main pane, and status bar | changed | R-96, R-135 |
| `crates/bower-ui/src/status.rs` | The one-line status bar | new | R-135 |
| `crates/bower-ui/src/root.rs` | Drop preview, add preview child, properties and checksum overlays | changed | R-96, R-99, R-114, R-117 |
| `crates/bower-ui/src/preview.rs` | Deleted | removed | R-96 |
| `crates/bower-preview/` | Deleted. `kind_icon` moves to `bower-shared` | removed | R-96 |
| `crates/bower-core/src/preview.rs` | `preview:open` and the route for a file, a directory, and an archive | new | R-97, R-100, R-101, R-121 |
| `crates/bower-core/src/register.rs` | Register and paste plan | new | R-109 to R-112 |
| `crates/bower-core/src/undo.rs` | Journal record, undo, redo, and the path check | new | R-128, R-129 |
| `crates/bower-ui/src/undo.rs` | The undo history overlay | new | R-129 |
| `crates/bower-core/src/commands.rs` | New commands and the changed `pane:enter` | changed | R-97 to R-130 |
| `crates/bower-core/src/catalog.rs` | New rows and default chords | changed | N-19, R-131 |
| `crates/bower-core/src/command.rs` | `in_palette` hides Navigate only, and `available` reads the place | changed | R-131, R-132 |
| `crates/bower-ui/src/palette.rs` | `rows` takes the palette context | changed | R-132 |
| `crates/bower-core/src/commands.rs` | `select:toggle` moves the cursor, and every command reads `item_list` | changed | R-133 |
| `crates/bower-fs/src/storage.rs` | Mode, owner, time, trash, and listing calls | changed | R-113, R-115 |
| `crates/bower-fs/src/device.rs` | UDisks2 mount, unmount, eject | new | R-116 |
| `crates/bower-fs/src/elevated.rs` | Request, reply, frames, `ElevatedStorage` | new | R-102 to R-108 |
| `crates/bower-fs/src/checksum.rs` | SHA-256 stream over an entry | new | R-117 |
| `crates/bower-fs/src/size.rs` | Directory size walk | new | R-126 |
| `crates/bower-fs/src/archive.rs` | Read-only `ArchiveStorage` over `zip`, `tar`, and `tar.gz` | changed | R-121 to R-125 |
| `crates/bower-fs/src/router.rs` | One `Storage` that sends each scheme to its backend | new | R-122, A-25 |
| `crates/bower-fs/src/undo.rs` | Append-only journal and the records | new | R-128, R-129 |
| `crates/bower-shared/src/location.rs` | `Scheme::Archive { container }` and its display | changed | R-121, R-125 |
| `crates/bower/src/main.rs` | `__elevated` route before the UI | changed | R-105 to R-107 |
| `crates/bower-config/src/config.rs` | Two-part ratio, preview table, elevation and operations tables | changed | R-96, R-100, R-102 |
| `crates/bower-shared/src/entry.rs` | `uid` and `gid` fields | changed | R-113, R-114 |
| `crates/bower-ui/Cargo.toml` | `wayland` default and no `x11` feature | changed | R-134 |
| `.github/workflows/ci.yml` | One build job and no X11 package | changed | R-134 |
| `README.md` | Wayland only, and no X11 package | changed | R-134 |

## Data and interfaces

```rust
// bower-shared/src/entry.rs — one new field pair
pub struct Entry {
    pub name: OsString,
    pub kind: Kind,
    pub size: u64,
    pub modified: Option<SystemTime>,
    pub perms: Option<Perms>,
    pub uid: u32,
    pub gid: u32,
    pub link_to: Option<Location>,
    pub hidden: bool,
}

// bower-fs/src/storage.rs — new calls, all on the seam (C-8 of initial)
fn set_perms(&self, at: &Location, mode: u32) -> Result<()>;
fn set_owner(&self, at: &Location, uid: u32, gid: u32) -> Result<()>;
fn set_times(&self, at: &Location, atime: Option<SystemTime>, mtime: Option<SystemTime>) -> Result<()>;
fn trash_items(&self) -> Result<Vec<TrashItem>>;
fn restore_trash(&self, items: &[Location]) -> Result<usize>;
fn empty_trash(&self) -> Result<usize>;

// bower-core/src/process.rs — the preview child is a waiting child
pub enum SpawnMode { Detached, Wait }
pub struct ProcessSpec { pub program: OsString, pub args: Vec<OsString>, pub cwd: PathBuf, pub mode: SpawnMode }

// bower-core/src/state.rs
pub struct Register { pub items: Vec<Location>, pub cut: bool }
pub struct AppState {
    // ... existing fields minus `preview`
    pub register: Register,
    pub dir_sizes: BTreeMap<Location, u64>,
    pub undo: UndoState,
}

// bower-fs/src/undo.rs — the journal is append-only; `state` moves a record
pub enum JournalKind { Trash, Move, Copy, Rename, Create, Extract, Compress }
pub enum JournalState { Done, Undone }
pub struct JournalRecord {
    pub id: u64,
    pub at: i64,
    pub kind: JournalKind,
    pub state: JournalState,
    pub elevated: bool,
    pub items: Vec<JournalItem>,
}
pub struct JournalItem {
    pub from: Vec<u8>,
    pub to: Option<Vec<u8>>,
    pub size: u64,
    pub mtime_ns: i128,
    pub inode: u64,
}

// bower-core/src/command.rs
pub struct PaletteContext { pub in_archive: bool, pub has_marks: bool }

// bower-core/src/state.rs — the status bar reads this, so it needs no file call
pub struct StatusInfo {
    pub name: String,
    pub kind: String,
    pub size: u64,
    pub mode: Option<String>,
    pub changed: Option<SystemTime>,
    pub marks: usize,
    pub items: usize,
    pub path: Location,
}
impl AppState {
    pub fn status(&self) -> Option<StatusInfo>;
}
pub trait Command {
    // ... existing methods
    fn available(&self, ctx: &PaletteContext) -> bool {
        self.is_ready() && (!ctx.in_archive || !self.writes())
    }
    fn writes(&self) -> bool { false }
}

// bower-shared/src/location.rs — one new scheme
pub enum Scheme {
    Local,
    Ssh { alias: String },
    Archive { container: PathBuf },
}

// bower-fs/src/archive.rs — read-only, one level
pub struct ArchiveStorage;
// read_dir, stat, read_prefix, and read are implemented.
// Every write call returns ErrorKind::NotSupported.

// bower-fs/src/router.rs
pub struct Router { local: Local, archive: ArchiveStorage, elevated: Option<ElevatedStorage> }
// `copy` and `rename` between two schemes stream through `read` and `write`.

// bower-fs/src/elevated.rs — the wire. Paths travel as bytes, so non-UTF-8 works.
pub struct Request { pub op: ElevatedOp, pub sources: Vec<Vec<u8>>, pub target: Option<Vec<u8>>, pub policy: u8 }
pub enum ElevatedOp { ReadDir, Stat, Copy, Move, Trash, Delete, CreateDir, CreateFile, Symlink, HardLink, SetPerms, SetOwner, SetTimes, RestoreTrash, EmptyTrash }
pub enum Reply {
    Listing { at: Vec<u8>, entries: Vec<WireEntry> },
    Entry(WireEntry),
    Progress { done: u64, total: Option<u64> },
    Done { count: u64 },
    Failed { kind: u8, message: String, item: Option<Vec<u8>> },
}
```

`postcard` frames the request and each reply. A frame is a `u32` length in
little-endian order, then that many bytes. The helper writes no other output.
The UI starts no elevated process. `pkexec` starts it with the current
executable path and `__elevated` as the one argument.

```toml
# ~/.config/bower/config.toml — new and changed keys
[general]
ratio = [0.22, 0.78]        # two parts; a three-part file drops the third

[preview]
program        = "oxeye"
enabled        = true
overlay_args   = ["--preview"]
archive_max_bytes = 268435456  # 256 MB, R-124, N-22
# old keys (collapsed, width, scroll_step, text_max_*) parse and do nothing

[elevation]
enabled         = true
timeout_seconds = 120        # one pkexec wait; 0 means no limit

[operations]
undo_limit        = 100      # A-23
undo_max_age_days = 30       # A-23
```

The default chords live in `crates/bower-config/src/defaults.rs` and in the
catalog rows:

```toml
# crates/bower-ui/Cargo.toml
[features]
default = ["wayland"]
wayland = ["gpui_platform/wayland"]
```

| Command | Default chord |
| --- | --- |
| `preview:open` | `l`, `Right` |
| `pane:enter` | `Enter` |
| `pane:elevate` | `Ctrl+w r` |
| `pane:drop-elevation` | `Ctrl+w R` |
| `file:yank` | `y` |
| `file:cut` | `x` |
| `file:paste` | `p` |
| `file:duplicate` | `,d` |
| `file:chmod` | `,p` |
| `file:chown` | `,o` |
| `file:touch` | `,t` |
| `file:properties` | `Ctrl+i` |
| `file:checksum` | `,h` |
| `file:folder-size` | `,z` |
| `file:execute` | `,R` |
| `select:all` | `Ctrl+a` |
| `select:none` | `Ctrl+n` |
| `select:invert` | `,v` |
| `select:glob` | `,g` |
| `select:same-ext` | `,x` |
| `file:copy-path` | `Ctrl+Shift+C` |
| `file:copy-name` | `,N` |
| `file:copy-uri` | `,L` |
| `pane:follow-link` | `,l` |
| `file:undo` | `u` |
| `file:redo` | `Ctrl+r` |
| `undo:history` | `,H` |
| `archive:browse` | `,b` |
| `file:delete` | `D` (trash, R-130) |
| `trash:browse` | `,T` |
| `trash:restore` | `,u` |
| `trash:empty` | `,E` |
| `device:mount` | `,M` |
| `device:unmount` | `,U` |
| `device:eject` | `,X` |

`file:copy`, `file:move`, and `preview:toggle` leave the registry. A user
`keymap.toml` entry that names one gives the loader's unknown-command warning,
and the default chord stands.

## Edge cases and errors

| Case | Behaviour | Serves |
| --- | --- | --- |
| `l` on a directory | Enter the directory, start no preview | R-97 |
| `l` on an archive file | Enter the archive root, start no preview | R-97, R-121 |
| `Enter` on an archive file | Build an `Extract` plan from the `[archive]` rule | R-98 |
| An open or a preview inside an archive | Extract one entry to the runtime temp, then start the program | R-124 |
| Oxeye is missing or not executable | Message in the notification area, no child | R-101 |
| Preview is open and a request arrives | Reject with a message, keep the open preview | R-99 |
| X11 session | Unsupported. The binary has no X11 backend and reports the platform error | R-134 |
| Bower exits with a preview open | Kill the child, then exit | AG-13 |
| Denied item in a plan | Stop the plan, keep the failed list, show one confirm row | R-102 |
| Retry accepted | Run the same plan through `ElevatedStorage` | R-102 |
| `pkexec` is missing | Message, no retry | C-15 |
| Authentication fails or times out | Message, root mode stays off, plan stays failed | R-104 |
| Root-mode listing of an unreadable directory | `ElevatedStorage::read_dir` returns the listing | R-104 |
| Root mode on a remote scheme | Reject, because the helper is local only | R-104 |
| Non-UTF-8 path in a request | Bytes cross the wire unchanged | R-106 |
| chmod value is not octal or symbolic | Reject with the accepted forms in the message | R-113 |
| chown value has no user or group | Reject before the plan runs | R-113 |
| Trash restore on another device | Reject with the crate's limit message | R-115 |
| UDisks2 is absent | `device:*` returns a message, and the helper path stays closed | R-116 |
| No `wl-copy` | The internal register works, and no system clipboard write runs | R-111 |
| `pane:parent` at the archive root | Go to the container file in its local folder | R-123 |
| Paste or a write inside an archive | Reject with `not supported`, and change nothing | R-122 |
| A damaged or encrypted archive | Message, empty listing, no crash | R-123 |
| An archive path with `..` or an absolute name | Reject the entry, keep the listing | AG-16 |
| An archive entry preview over 256 MB | Message, no extraction, no child | N-22 |
| A nested archive inside an archive | Show the file, and reject `archive:browse` on it | NG-15 |
| `find:recursive` inside an archive | Reject, because `fd` and `rg` read the local file system | R-122 |
| A write command in an archive pane | The palette draws no row for it | R-122, R-132 |
| Archive copy out to a local folder | Stream the entry bytes through the router | R-122, A-25 |
| Undo of a path that changed after the operation | Refuse the step, keep the journal, show a message | AG-15 |
| Undo after a restart | The journal loads, and the last `Done` record undoes | R-128 |
| Undo of a delete | Restore the item from the freedesktop trash | R-130 |
| Undo of `trash:empty` | Refuse, because the items are gone | NG-16 |
| A corrupt journal line | Skip the line, keep the other records, warn once | R-128 |
| Undo of an elevated operation | Run the inverse through `pkexec` and the helper | R-128 |
| Execute of a file without `+x` | Reject before any child starts | R-127 |
| Old `keymap.toml` with `file:copy` | Warn once, use the default for that chord | C-18 |
| Old `config.toml` with three ratios | Drop the third part, no error | C-18 |
| Root mode on restart | Off, because the session file has no field | R-108 |
| An empty pane | The bar shows the pane path, `0 items`, and `0 marked` | R-135 |
| A long entry name | The name column shortens with `…`, and the other fields stay | R-135 |
| A cursor on an archive entry | The bar names the archive file in the path field | R-125, R-135 |
| A root-mode pane | The bar shows the same fields, and the pane header holds the marker | R-103 |

## Decisions

| ID | Decision | Why | Rejected | Serves |
| --- | --- | --- | --- | --- |
| D-79 | Delete `bower-preview` and move `kind_icon` to `bower-shared` | The panel is gone, so the provider seam has no user | Keep an unused crate | R-96 |
| D-80 | `pane:enter` takes `Enter` only, and `preview:open` takes `l` and `Right` | The two actions need separate chords | A chord that checks the entry kind | R-97 |
| D-81 | One waiting child, kept by the UI | A layer surface covers bower, so bower cannot move the cursor during a preview | Kill on cursor move, as initial D-25 says | R-99 |
| D-82 | The app drops X11 and builds Wayland only | The user wants Wayland only, and the preview needs layer-shell | Keep an X11 build with no preview | R-134, C-17 |
| D-83 | The register replaces the immediate `file:copy` behaviour | A manager needs yank, cut, and paste, as Yazi and Neovim do | Keep the immediate copy | R-109 |
| D-84 | `postcard` frames the helper protocol | It handles `Vec<u8>` paths and needs no schema file | JSON, which fails on non-UTF-8 paths | R-106 |
| D-85 | One `pkexec` process per plan | One password for many items, and no long-lived root process | One process per item, or a root daemon | R-102, N-15 |
| D-86 | The helper is a hidden mode of the same binary | One binary stays (C-3 of initial), and no second artifact drifts | A separate `bower-helper` binary | N-17 |
| D-87 | The helper accepts a fixed operation list and no program | A root shell or a root program is a remote-code path | A generic `run` operation | R-107 |
| D-88 | Root mode uses the helper for `read_dir` and `stat` only | Reads are the browsing path, and writes use a plan | Elevate every pane call | R-104 |
| D-89 | The UDisks2 call is zbus, with the helper second | `zbus` is already a dependency, and UDisks2 holds mount policy | `udisksctl` text output | R-116 |
| D-90 | Archive navigation uses a read-only `ArchiveStorage` behind `Scheme::Archive` | One pane model and one `Storage` seam serve a local folder and an archive | A list overlay with extract only | R-121 to R-125 |
| D-91 | Undo is an append-only journal with redo, 100 entries, 30 days | A restart must not lose the last operation | An in-memory stack | R-128, R-129 |
| D-92 | chmod takes octal or symbolic text, chown takes `user:group` | One text row gives both forms without a new dialog | A bit grid or a separate dialog | R-113 |
| D-93 | The system clipboard uses `wl-copy` and `wl-paste` | No new protocol code, and the internal register always works | A Wayland data-source crate | R-111 |
| D-94 | Old preview keys stay in the `Preview` struct as ignored fields | `deny_unknown_fields` would reject an old file | A config version bump | C-18 |
| D-95 | `file:execute` is refused in the helper | A root program is the largest privilege risk | Allow it after a second confirm | R-127, R-107 |
| D-96 | `file:delete` calls the freedesktop trash | The sidebar Trash already shows the item, and undo restores it | A private vault | R-130 |
| D-97 | A cross-scheme copy streams through the router | The plan builder and the task engine need no scheme check | A separate archive copy plan | R-122, A-25 |
| D-98 | An archive preview extracts to `$XDG_RUNTIME_DIR/bower/preview/` | Oxeye needs a real path, and runtime storage is private | A memory file or a pipe | R-124 |
| D-99 | A journal record holds a size, an mtime, and an inode per path | Undo refuses a path that changed after the operation | A path-only record | AG-15 |
| D-100 | The journal appends and fsyncs one line per completed plan | A crash loses at most the last line | A rewrite of the whole file per step | R-128 |
| D-101 | The window process appends an elevated journal record after the helper reports done | The helper never writes the user journal, so root owns no user file | The helper writes the journal | R-128 |
| D-102 | An archive entry path is checked against the archive root | A `..` or an absolute name must not escape the archive | Trust the archive header | AG-16 |
| D-103 | `l` and `Right` enter an archive, and `Enter` extracts it | Browsing and extraction are separate actions, as the user asked | One key for both | R-97, R-98, R-121 |
| D-104 | `file:redo` clears on a new operation | A new action after undo gives a new timeline | A redo that survives a new operation | R-128 |
| D-105 | The palette reads the registry, and only Navigate stays hidden | One command table serves the keymap, the palette, and the context menu | A hand-written palette list | R-131 |
| D-106 | The palette hides a command that the focused place cannot run | An impossible row is noise | Show the row and reject on the run | R-132 |
| D-107 | `Command::available(&PaletteContext)` holds the rule | One method per command, and the default covers most | A match on command id in the palette | R-132 |
| D-108 | `Space` toggles and moves down | A run of files takes one key per file | Toggle only | R-133 |
| D-109 | Every entry command reads `item_list` | One rule for the keymap, the palette, and the context menu | A second mark-aware path per command | R-133, A-30 |
| D-110 | A status bar replaces the right panel | The list keeps its width, and oxeye is the preview | A panel plus a bar, or the panel alone | R-96, R-135, A-31 |

## Testing

| Requirement | How it is proven | Command or check |
| --- | --- | --- |
| R-96 | Shell tests draw two regions, and a state test has no `FocusId::Preview` | `cargo test -p bower-ui -p bower-core` |
| R-97, R-98 | A command test checks a file request, a directory enter, an archive enter, and an archive extract | `cargo test -p bower-core preview enter` |
| R-99 to R-101 | A stub program writes a file and exits. A test checks one child, the one argument, and a missing program | `cargo test -p bower-ui preview_child` |
| R-102 to R-107 | A fake `pkexec` on `PATH` logs its argv and returns a fixed reply. A test checks the frames, the refusal, and the retry | `cargo test -p bower-fs elevated` |
| R-108 | A session write and read leaves `Pane.root` false | `cargo test -p bower session` |
| R-109 to R-112 | Register and plan tests over the in-memory storage | `cargo test -p bower-core register` |
| R-113 to R-115 | Temp-dir tests for mode, owner, times, trash, and properties rows | `cargo test -p bower-fs -p bower-core metadata` |
| R-116 | A UDisks2 test with a mock zbus service, plus one manual mount | `cargo test -p bower-fs device` and a manual check |
| R-117, R-126 | Known bytes and a directory tree with a known total | `cargo test -p bower-fs checksum size` |
| R-121 to R-125 | A `zip`, a `tar`, and a `tar.gz` fixture open, list, copy out, and preview | `cargo test -p bower-fs archive` |
| R-128, R-129 | Undo and redo each journal kind on a temp tree, then a reload | `cargo test -p bower-core undo` |
| R-130 | `file:delete` leaves a trash record and undo restores the file | `cargo test -p bower-core delete` |
| R-131 | A registry test checks one palette row per new file operation, and a Select row draws | `cargo test -p bower-ui palette` |
| R-134 | The default build uses Wayland, and the `x11` feature is absent | `cargo build -p bower-ui` and `grep -c 'x11' .github/workflows/ci.yml` |
| R-135, N-24 | A status test reads name, size, marks, and path, and updates after a cursor move | `cargo test -p bower-ui status` |
| R-132 | A palette test hides a write row in an archive and shows it in a local pane | `cargo test -p bower-ui palette_context` |
| R-133 | A test marks two rows, runs a command, and reads two plan items | `cargo test -p bower-core marks` |
| R-118, R-119 | Mark-set tests and a stub `wl-copy` on `PATH` | `cargo test -p bower-core select` |
| R-120 | A link fixture | `cargo test -p bower-fs link` |
| R-122 | A write call on an archive location returns `not supported` | `cargo test -p bower-fs archive_write` |
| R-127 | A script with and without `+x`, with a stub spawn | `cargo test -p bower-core execute` |
| N-20 | A 10 000 entry archive opens under 500 ms | `cargo test -p bower-fs archive_perf` |
| N-21 | 100 records load, and one undo of 1 000 paths is under 500 ms | `cargo test -p bower-fs undo_perf` |
| N-22 | An entry over the cap gives a message and no temp file | `cargo test -p bower-core archive_preview` |
| N-14 | The overlay first frame under 400 ms | Manual: `oxeye --preview` on `people.csv` (oxeye N-1) |
| N-18 | A root-mode listing of 10 000 entries under 2 s | Manual: a generated 10 000 entry directory in a root pane |
| R-97 to R-101, live | One overlay on Hyprland, one close, one archive extract | Manual: `bower ~/Projects`, press `l` |
| R-102 to R-104, live | One pkexec prompt, one root-only listing, one retry | Manual: `sudo mkdir /root/bower-check`, then open it in a root pane |

## Risks

| Risk | Mitigation |
| --- | --- |
| Removing the panel touches shell, root, state, config, session, and many tests | Wave 2 lands alone. The old keys parse, so a config survives. |
| A modal overlay can hide bower with no close path | Oxeye draws a close button and closes on a scrim click. Bower kills the child on exit. |
| `pkexec` fails without a polkit agent | One message names the missing agent. No silent fallback. |
| One root-mode listing pays the polkit prompt each time | polkit caches one authentication for a short time. The pane keeps the flag. |
| A root helper enlarges the attack surface | Fixed operation list, no shell, no program, byte paths, and one request per process |
| Non-UTF-8 paths break a text protocol | `postcard` carries raw bytes (D-84) |
| A mount command can hang on a slow device | A timeout kills the helper, and the window stays live (N-16) |
| An undo entry points at a path that changed | Undo checks the current state and rejects with a message |
| The `wl-copy` helper is absent | The register still works. The feature does not fail. |
| The old `file:copy` behaviour changes | The notice names the new command, and the docs record the mapping |
| An archive with 100 000 entries holds a large name tree in memory | One parse builds the tree, and the listing is built on demand |
| A preview temp file outlives a crash | The runtime directory is cleaned on start and on logout |
| A journal line is half written after a crash | The line fails to parse, and the loader skips it with one warning |
| An elevated operation has no journal record after a crash | The record appends immediately after the helper reports done (D-101) |
| A trash restore crosses a mount | The `trash` crate refuses, and the message names the limit |
| A new command misses the palette | The registry test fails on the missing row |
| A palette row is stale after a directory change | The context comes from the live `AppState` on each draw (N-23) |
| An X11 user cannot start the app | The release note names Wayland only, and the platform error names the missing display |
| A marked item leaves the directory | The mark set keeps the `Location`, so the command still reaches it |

## Wave order

Dependencies: W1 to W2, W1 to W4, W1 to W5, W1 to W6, W2 to W7, W3 to W8,
and W5 to W8.

W1 lands the foundation. It holds the storage calls, the archive scheme, the
journal types, the wire types, and the config. It also holds the registry rows,
the palette filter, and the Wayland-only build. No later wave edits the same
foundation files.

W2 removes the panel and adds the status bar. It touches the shell, the root,
the state, and the session.

W3 adds the preview child. It needs the panel gone.

W4 adds the register, the selection, the cursor move, the trash path, and the
undo journal.

W5 adds the archive backend and the navigation.

W6 adds the metadata, properties, checksum, folder size, device, and execute
groups.

W7 adds elevation. It needs the root-mode marker from W2.

W8 is the hardening wave and the manual checks.

The wave files follow after the approval of this design and the requirements.
