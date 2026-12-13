# file-manager: design

This feature changes bower in three linked groups. The window loses the preview
panel and gains an oxeye launcher. The file layer gains the operations of a
full manager. A new privileged path serves a denied operation and a root-mode
pane. The three groups share one command registry, one `Storage` seam, and one
overlay model, so they ship as one feature with ordered waves.

## Current state

- `crates/bower-ui/src/shell.rs` builds three regions from `ShellLayout`. The
  third region draws `PreviewView`. `crates/bower-ui/src/root.rs` holds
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
- `file:copy` and `file:move` copy or move the item list into the focused pane
  directory at once. `paste:copy` and `paste:move` use the other pane. There
  is no register.
- `crates/bower-fs/src/storage.rs` holds 17 calls. It has no mode, owner, time,
  trash-list, device, or checksum call. `Entry` has no `uid` or `gid`.
- `crates/bower-core/src/task.rs` runs plans on workers. A failed item ends the
  task with `TaskState::Failed(message)`.
- `crates/bower/src/main.rs` starts the window. `crates/bower/src/cli.rs` reads
  one path. `crates/bower/src/session.rs` writes tabs and panes.
- `~/.local/bin/oxeye --preview FILE` opens one Wayland layer-shell overlay.
  It has no IPC and accepts one file. The mode takes no frame slot and no
  session write.

## Approach

**Remove the panel from the window.** Drop `RegionId::Preview` and
`FocusId::Preview`. Make `General.ratio` two parts. Delete `PreviewState`,
`PreviewView`, and `refresh_preview`. `preview:toggle` leaves the registry.

**Delete the preview crate.** Delete `bower-preview` and move `kind_icon` to
`bower_shared::icon`. Keep the old `[preview]` keys as accepted, ignored fields
(C-18).

**Launch oxeye.** Add `preview:open` and put `pane:enter` on `Enter` only.
`preview:open` reads the cursor entry. A directory calls `pane:enter`. A file
builds a `ProcessSpec` with `SpawnMode::Wait` and stores it in `open_request`.
The UI starts the child, keeps the handle in `PreviewChild`, and clears it on
exit (R-97 to R-101).

**Register and paste.** `AppState` gains `Register { items, cut }`.
`file:yank` and `file:cut` fill it. `file:paste` builds a plan into the focused
directory and clears a cut register on success. A small adapter calls `wl-copy`
and `wl-paste` when present (R-109, R-110, R-111).

**Add the operations.** Add the `Storage` calls for mode, owner, and times. Add
a `device` module over UDisks2. Add plans and commands for duplicate, chmod,
chown, touch, properties, checksum, folder size, execute, archive list, undo,
trash, and selection. Long work uses `TaskEngine` (R-112 to R-124).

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
| `crates/bower-ui/src/shell.rs` | Two regions only | changed | R-96 |
| `crates/bower-ui/src/root.rs` | Drop preview, add preview child, properties and checksum overlays | changed | R-96, R-99, R-114, R-117 |
| `crates/bower-ui/src/preview.rs` | Deleted | removed | R-96 |
| `crates/bower-preview/` | Deleted. `kind_icon` moves to `bower-shared` | removed | R-96 |
| `crates/bower-core/src/preview.rs` | `preview:open` and the launch rule | new | R-97, R-100, R-101 |
| `crates/bower-core/src/register.rs` | Register, paste plan, undo stack | new | R-109 to R-112, R-122 |
| `crates/bower-core/src/commands.rs` | New commands and the changed `pane:enter` | changed | R-97 to R-124 |
| `crates/bower-core/src/catalog.rs` | New rows and default chords | changed | N-19 |
| `crates/bower-fs/src/storage.rs` | Mode, owner, time, trash, and listing calls | changed | R-113, R-115 |
| `crates/bower-fs/src/device.rs` | UDisks2 mount, unmount, eject | new | R-116 |
| `crates/bower-fs/src/elevated.rs` | Request, reply, frames, `ElevatedStorage` | new | R-102 to R-108 |
| `crates/bower-fs/src/checksum.rs` | SHA-256 stream over an entry | new | R-117 |
| `crates/bower-fs/src/size.rs` | Directory size walk | new | R-123 |
| `crates/bower/src/main.rs` | `__elevated` route before the UI | changed | R-105 to R-107 |
| `crates/bower-config/src/config.rs` | Two-part ratio, preview table, elevation and operations tables | changed | R-96, R-100, R-102 |
| `crates/bower-shared/src/entry.rs` | `uid` and `gid` fields | changed | R-113, R-114 |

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
    pub undo: VecDeque<UndoEntry>,
}

// bower-core/src/register.rs
pub enum UndoEntry {
    Rename { from: Location, to: Location },
    Move { pairs: Vec<(Location, Location)> },
    Copy { created: Vec<Location> },
    Create { at: Location },
    Trash { items: Vec<Location> },
}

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
window_args    = []          # X11
# old keys (collapsed, width, scroll_step, text_max_*) parse and do nothing

[elevation]
enabled         = true
timeout_seconds = 120        # one pkexec wait; 0 means no limit

[operations]
undo_limit = 50
```

The default chords live in `crates/bower-config/src/defaults.rs` and in the
catalog rows:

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
| `archive:browse` | `,b` |
| `file:undo` | `u` |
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
| Oxeye is missing or not executable | Message in the notification area, no child | R-101 |
| Preview is open and a request arrives | Reject with a message, keep the open preview | R-99 |
| X11 session | Start `program` with the path only, no `--preview` | R-101 |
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
| Undo of a permanent delete | Reject, because no item exists to restore | R-122 |
| Execute of a file without `+x` | Reject before any child starts | R-124 |
| Old `keymap.toml` with `file:copy` | Warn once, use the default for that chord | C-18 |
| Old `config.toml` with three ratios | Drop the third part, no error | C-18 |
| Root mode on restart | Off, because the session file has no field | R-108 |

## Decisions

| ID | Decision | Why | Rejected | Serves |
| --- | --- | --- | --- | --- |
| D-79 | Delete `bower-preview` and move `kind_icon` to `bower-shared` | The panel is gone, so the provider seam has no user | Keep an unused crate | R-96 |
| D-80 | `pane:enter` takes `Enter` only, and `preview:open` takes `l` and `Right` | The two actions need separate chords | A chord that checks the entry kind | R-97 |
| D-81 | One waiting child, kept by the UI | A layer surface covers bower, so bower cannot move the cursor during a preview | Kill on cursor move, as initial D-25 says | R-99 |
| D-82 | X11 starts a normal oxeye window | Layer-shell is Wayland only, and an X11 session must not lose preview | Refuse preview on X11 | R-101 |
| D-83 | The register replaces the immediate `file:copy` behaviour | A manager needs yank, cut, and paste, as Yazi and Neovim do | Keep the immediate copy | R-109 |
| D-84 | `postcard` frames the helper protocol | It handles `Vec<u8>` paths and needs no schema file | JSON, which fails on non-UTF-8 paths | R-106 |
| D-85 | One `pkexec` process per plan | One password for many items, and no long-lived root process | One process per item, or a root daemon | R-102, N-15 |
| D-86 | The helper is a hidden mode of the same binary | One binary stays (C-3 of initial), and no second artifact drifts | A separate `bower-helper` binary | N-17 |
| D-87 | The helper accepts a fixed operation list and no program | A root shell or a root program is a remote-code path | A generic `run` operation | R-107 |
| D-88 | Root mode uses the helper for `read_dir` and `stat` only | Reads are the browsing path, and writes use a plan | Elevate every pane call | R-104 |
| D-89 | The UDisks2 call is zbus, with the helper second | `zbus` is already a dependency, and UDisks2 holds mount policy | `udisksctl` text output | R-116 |
| D-90 | Archive browse is a list overlay | Full navigation needs a second storage backend | An archive `Storage` in this feature | R-121 |
| D-91 | Undo is in memory, 50 entries, session only | A disk journal is a separate feature | A persistent journal | R-122 |
| D-92 | chmod takes octal or symbolic text, chown takes `user:group` | One text row gives both forms without a new dialog | A bit grid or a separate dialog | R-113 |
| D-93 | The system clipboard uses `wl-copy` and `wl-paste` | No new protocol code, and the internal register always works | A Wayland data-source crate | R-111 |
| D-94 | Old preview keys stay in the `Preview` struct as ignored fields | `deny_unknown_fields` would reject an old file | A config version bump | C-18 |
| D-95 | `file:execute` is refused in the helper | A root program is the largest privilege risk | Allow it after a second confirm | R-124, R-107 |

## Testing

| Requirement | How it is proven | Command or check |
| --- | --- | --- |
| R-96 | Shell tests draw two regions, and a state test has no `FocusId::Preview` | `cargo test -p bower-ui -p bower-core` |
| R-97, R-98 | A command test checks a file request and a directory enter, with no child | `cargo test -p bower-core preview` |
| R-99 to R-101 | A stub program writes a file and exits. A test checks one child, the X11 args, and a missing program | `cargo test -p bower-ui preview_child` |
| R-102 to R-107 | A fake `pkexec` on `PATH` logs its argv and returns a fixed reply. A test checks the frames, the refusal, and the retry | `cargo test -p bower-fs elevated` |
| R-108 | A session write and read leaves `Pane.root` false | `cargo test -p bower session` |
| R-109 to R-112 | Register and plan tests over the in-memory storage | `cargo test -p bower-core register` |
| R-113 to R-115 | Temp-dir tests for mode, owner, times, trash, and properties rows | `cargo test -p bower-fs -p bower-core metadata` |
| R-116 | A UDisks2 test with a mock zbus service, plus one manual mount | `cargo test -p bower-fs device` and a manual check |
| R-117, R-123 | Known bytes and a directory tree with a known total | `cargo test -p bower-fs checksum size` |
| R-118, R-119 | Mark-set tests and a stub `wl-copy` on `PATH` | `cargo test -p bower-core select` |
| R-120, R-121 | A link fixture and an archive fixture | `cargo test -p bower-fs -p bower-core link archive` |
| R-122 | Undo each journal entry on a temp tree | `cargo test -p bower-core undo` |
| R-124 | A script with and without `+x`, with a stub spawn | `cargo test -p bower-core execute` |
| N-14 | The overlay first frame under 400 ms | Manual: `oxeye --preview` on `people.csv` (oxeye N-1) |
| N-18 | A root-mode listing of 10 000 entries under 2 s | Manual: a generated 10 000 entry directory in a root pane |
| R-97 to R-101, live | One overlay on Hyprland, one close, one X11 start | Manual: `bower ~/Projects`, press `l` |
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

## Wave order

`W1 -> W2 -> W3`. `W1 -> W4`. `W1 -> W5`. `W1 -> W6`. `W2 -> W7`. `W3 -> W8`.

W1 lands the storage calls, the wire types, the config, and the registry rows,
so no later wave edits the same foundation files. W2 removes the panel, which
touches the shell, the root, the state, and the session. W3 adds the preview
child, which needs the panel gone. W4 to W6 add the operation groups on the W1
seam. W7 adds elevation, which needs the root-mode marker from W2. W8 is the
hardening wave and the manual checks.

The wave files follow after the approval of this design and the requirements.
