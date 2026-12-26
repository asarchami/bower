# ssh: design

The feature adds one remote file backend, tab-owned SSH connections, and the commands and sidebar rows that use them. It builds on the existing `Storage` seam, `Location` scheme, command registry, task engine, favorites, and pointer surfaces. No new GUI framework or SSH library enters the tree.

## Current state

- `crates/bower-shared/src/location.rs`: `Scheme::Ssh { alias }` is a placeholder. `Display` writes `ssh://<alias><path>`. No parser reads a saved remote path.
- `crates/bower-fs/src/router.rs`: `Router::backend` rejects `Scheme::Ssh`. Cross-scheme `stream_copy` uses `read_to_end` and buffers a whole file.
- `crates/bower-fs/src/storage.rs`: the synchronous trait has no streaming writer, session close, or reconnect call.
- `crates/bower-core/src/layout.rs`: `Tab::split` clones the focused location. `tabs::duplicate` builds a new tab at that location.
- `crates/bower-core/src/command.rs`: `CmdCtx.storage` and `TaskEngine` use one app-wide handle. `Outcome::NeedsInput` supplies one text prompt.
- `crates/bower-core/src/commands/metadata_cmds.rs` and `crates/bower-ui/src/properties.rs`: owner names come from the local account map. That map is wrong for a remote host.
- `crates/bower-core/src/sidebar.rs`, `bower-config/src/favorites.rs`, and `bower/src/session.rs`: favorite and session paths stay local text. `Place` has no remote marker. `session` restores every path as local.
- `crates/bower-ui/src/root`: worker slots and generations handle slow reads. The palette and context menu share registry and availability rules.

## Approach

### 1. Add the command, saved list, and tab scope

Add `ssh:add` with `Outcome::NeedsInput` for one destination prompt. Validate one token in `bower-shared`: no empty text, no whitespace, no control byte, no leading `-`, no slash, and no second argument. Save it in `$XDG_DATA_HOME/bower/servers.toml` through a binary crate adapter. The boot loads the saved rows into the sidebar. A duplicate destination reuses its row. Saved server rows form a separate `SSH` section with one heading before the favorites. The sidebar Remote servers menu offers Connect, Reconnect, Remove saved server, and Add SSH server.

Remove drops only the saved row. It keeps live connections and favorites.

Add `SshSession(u64)` and `Scheme::Ssh { destination, session }`. `UNBOUND` is session 0 for saved favorites. A live pane holds a nonzero session. One counter in `AppState` (`bower-core/src/ssh.rs`) assigns each nonzero id. It never reuses an id.

Each `Tab` owns a session map and can hold several destinations. `Tab::split` clones the location and shares the session. `tabs::duplicate` allocates a new session for a remote location.

Opening a saved row or favorite reuses the active tab session for that destination, or allocates one. `Display` and favorite storage omit the session id. `Location` equality includes it, so live locations cannot collide across tabs.

Favorite duplicate checks use canonical destination and path. Remote marks stay in their tab session. Paste rebinds remote sources to the active tab before it builds a plan. Remote rows use Paste, not drag-and-drop. No operation uses another tab session.

A child-exit watcher sets Disconnected when the SSH process ends.

`ssh:reconnect` cancels running tasks for that session and starts a new child for the same id. Marks and pane paths stay valid. Reconnect rejects a ready session with one notice.

### 2. Use system OpenSSH and its extensions

Add `bower-fs/src/ssh/` with `protocol.rs`, `extensions.rs`, `client.rs`, `backend.rs`, and `pool.rs`. Each live session starts one child:

```text
ssh -T -x -a -o BatchMode=yes -o StrictHostKeyChecking=yes -o ConnectTimeout=10 \
  -o ClearAllForwardings=yes -o PermitLocalCommand=no -o ControlMaster=no \
  -o ControlPath=none -o ServerAliveInterval=15 -o ServerAliveCountMax=3 \
  -s <destination> sftp
```

The destination is one argv item before the `sftp` subsystem name. No shell runs. The flags disable TTY, X11, agent forwarding, port forwarding, local commands, and config connection sharing. The worker captures a bounded stderr tail for errors. Closing a tab calls `Storage::close_ssh` for each session. Process drop also kills the child.

The worker reads the version packet and checks each advertised extension name and version before use.

| Extension | Use | Fallback |
| --- | --- | --- |
| `limits@openssh.com` | Cap packet, read, write, and open-handle counts | 32 KiB chunks and one handle per call |
| `home-directory` | Find the remote home | Probed `expand-path@openssh.com` of `~`, `realpath(".")`, then `/` |
| `copy-data` | Copy a same-session file without network transfer | Chunked read and write through the client |
| `fsync@openssh.com` | Flush a written file before success | Close the handle |
| `lsetstat@openssh.com` | Set symlink mode, owner, and times | Refuse symlink metadata change |
| `users-groups-by-id@openssh.com` | Show owner and group names | Show numeric IDs |
| `posix-rename@openssh.com` | Rename with overwrite | Refuse overwrite. KeepBoth and Skip still work. |
| `hardlink@openssh.com` | Create a hard link | Clear unsupported error |
| `statvfs@openssh.com` | Report free space | Return `None` |

### 3. Implement the backend and bounded transfer

`SshStorage` implements every `Storage` call. Listing uses `opendir`, `readdir`, and `lstat`. Names use raw SFTP bytes, so Unix byte names round trip without UTF-8 conversion. Reads use ranged reads capped by negotiated limits. Writes use a handle and finish with `fsync` when offered.

A file write success waits for that flush. Directory remove walks children first and does not follow symlinks. A symlink target resolves against its remote parent. Remote times use whole seconds.

Remote chown needs exactly `number:number`. The server maps IDs to names for display, not names to IDs. A per-session name cache holds the ID-name result and clears on reconnect. A remote properties row uses names when available and numeric IDs otherwise.

SSH calls from commands run on workers through `IoSubmit` in `bower-core/src/io.rs`. A command that needs a remote read, stat, or plan submits an `IoJob` and returns Handled. Root polls `IoReply` with the existing slot and generation pattern and applies it.

A command marks the pane Connecting before submit. A successful reply sets the remote home and submits `read_dir`. A failed reply shows one notice and keeps the old pane. The pane header shows the destination, Connection lost, or Connecting. The lost state has a Retry button.

`SshStorage` checks the pool before the first call of a session. A session with no child starts `ssh` through `pool.connect`. On a fresh connection whose request path is `/`, the backend probes the remote home through `probe_home`, lists that home, and returns the listing at the home location. Every listing reply carries `listing.at`, so the view moves the pane to the remote home. Other operations connect the missing session before their request. A failed connection returns one error and installs no session.

Add `Storage::write_stream` with a fallback that reads the input and calls `write`. `Local`, `SshStorage`, `Router`, and `ElevatedRouter` override or dispatch it with a chunked writer. `Router::stream_copy` reads chunks and sends them to `write_stream`. It reports progress, checks `CancelToken` for each chunk, and walks directories with `read_dir` and `create_dir`.

One owner I/O thread per session holds a priority queue and routes responses by request id. It yields between chunks so navigation runs first. A same-session copy uses chunked `copy-data`. The same destination in another session streams between the two tab connections. A same-session move uses rename.

Cross-host and cross-scheme transfers stream. A failed item removes its new partial target. A plan item that touches SSH skips the undo backup and journal record.

### 4. Add remote delete and availability rules

Keep `file:trash` on `d` and `D` for local files. It refuses a remote entry and names the permanent Delete command. Add `file:delete` with no default chord. It is available on a remote pane and submits `PlanKind::Delete`. Hide it from local and archive palettes. Non-empty folder delete uses recursive backend remove.

The confirmation names the count and host and says: `Permanently delete? Undo is not available.` A mark set with mixed schemes makes trash and delete reject with one notice.

Expand `PaletteContext` from an archive flag to a scheme class. Hide remote-inapplicable rows from the palette and context menu: trash, compress, extract, open-with, terminal, shell, search, preview, root elevation, mount, and device actions.

Error notices draw their text with `SelectableText`. A drag selects the text and Ctrl+C copies it. A mouse click that moves more than two pixels keeps the row, so a selection does not dismiss the notice. A plain click still dismisses the notice. `Notifier::push` writes each error notice to stderr as `bower error: <text>`. Info and task notices write no terminal line.

### 5. Persist favorites and keep sessions local

Accept `ssh://<destination><path>` in favorite strings and parse it to an unbound `Location`. Stored sidebar rows stay unbound. Dedupe compares canonical destination and path. The row keeps its icon and adds an SSH badge.

`sidebar:goto` binds the row to the active tab session before any read. File favorites use the same rule. Existing local strings keep their format.

A remote favorite needs UTF-8 text. A non-UTF-8 remote name stays usable in panes and copies. Favorite add refuses it with a clear message. Local favorite strings keep their current lossy behavior. Saved servers use a separate file and do not enter favorites.

Extend the `Persist` hook with saved server rows. `main.rs` loads the server file at boot. The sidebar uses a `PlaceKind::Server` row before favorites and keeps section stepping intact. The sidebar draws an `SSH` heading before the first server row and keeps the SSH section in the section step order. The SSH heading takes no favorite drop.

`session::from_state` writes a remote pane as local home and records no session id. `session::to_state` never constructs SSH. Closing a tab cancels tasks for its sessions before `close_ssh`. Other tabs keep their sessions.

## Components

| Component | Responsibility | New / changed | Serves |
| --- | --- | --- | --- |
| `crates/bower-shared/src/location.rs` | Session id, scheme, canonical parse and display | changed | R-5, R-9, R-11, R-2 |
| `crates/bower-fs/src/ssh/` | OpenSSH child, SFTP client, extensions, backend, pool | new | R-1 to R-3, R-7 to R-11, R-15, N-1 to N-3 |
| `crates/bower-fs/src/storage.rs`, `router.rs` | Cancel token, streaming write, reconnect, SSH routing, bounded copy | changed | R-5, R-8, R-9, R-15, N-2 |
| `crates/bower-core/src/layout.rs`, `ssh.rs`, `state.rs`, `io.rs` | Tab session map, global session counter, validation, bind, async submit | changed / new | R-1, R-4 to R-6, R-11, N-1 |
| `crates/bower-core/src/commands/ssh_cmds.rs`, `metadata_cmds.rs` | Add, reconnect, delete, availability, numeric owner | new / changed | R-1, R-10, R-12, R-14, R-15 |
| `crates/bower-core/src/sidebar.rs` | Remote favorites, saved servers, reconnect, canonical rows | changed | R-4, R-11, R-15 |
| `crates/bower-config/src/favorites.rs`, `bower/src/favorites.rs`, `main.rs`, `persist.rs`, `session.rs` | Remote strings, server file, boot load, Persist hook, local session fallback | changed | R-4, R-5, R-11, C-2 |
| `crates/bower-ui/src/sidebar.rs`, `properties.rs` | Remote badge, hover, saved rows, owner names | changed | R-4, R-11, R-12, R-14 |
| `crates/bower-ui/src/root/` | `IoSubmit` adapter, stale reply gate, lost state, Retry, reconnect, confirmation | changed | R-3, R-6, R-10, R-14, R-15, N-1 |
| `crates/bower-ui/src/palette.rs`, `menu.rs`, `tabbar.rs` | Availability, Add, Reconnect, remote tab marker | changed | R-6, R-11, R-14, R-15 |
| `crates/bower-core/src/notifier.rs` | Error terminal line | changed | R-16, N-4 |
| `crates/bower-ui/src/notification.rs` | Selectable error rows and drag-safe dismiss | changed | R-16 |
| `crates/bower-ui/src/sidebar.rs` | SSH section heading | changed | R-4 |

## Data and interfaces

```rust
// bower-shared
pub struct SshSession(pub u64);
pub const UNBOUND: SshSession = SshSession(0);
pub enum Scheme {
    Local,
    Ssh { destination: String, session: SshSession },
    Archive { container: PathBuf },
}
impl Location {
    pub fn canonical(&self) -> Option<String>; // None for SSH non-UTF-8
    pub fn parse_stored(text: &str) -> Self; // session UNBOUND
}

// bower-fs
pub trait Storage {
    fn copy(&self, from: &Location, to: &Location,
        watch: Progress, cancel: &CancelToken) -> Result<()>;
    fn write_stream(&self, at: &Location, reader: &mut dyn Read,
        len: Option<u64>, watch: Progress, cancel: &CancelToken) -> Result<()> { /* default */ }
    fn lookup_ids(&self, at: &Location, uids: &[u32], gids: &[u32])
        -> Result<OwnerNames> { Ok(OwnerNames::default()) }
    fn close_ssh(&self, _session: SshSession) {}
    fn reconnect_ssh(&self, _session: SshSession) {}
}

// bower-core
pub enum SshState { Connecting, Ready, Disconnected, Failed(String) }
pub struct AppState { pub next_ssh_session: u64 /* other fields */ }
pub trait IoSubmit: Send + Sync { fn submit(&self, job: IoJob); }
pub struct IoJob {
    pub session: SshSession,
    pub generation: u64,
    pub work: Box<dyn FnOnce() -> IoReply + Send>,
}
pub enum IoReply {
    Listing { tab: TabId, pane: PaneId, at: Location,
        listing: Listing, generation: u64 },
    Plan(Plan),
    Error { tab: TabId, pane: PaneId, message: String, generation: u64 },
}
```

`servers.toml` holds `servers = [{ destination = "<user>@<host>" }]`. Favorites keep the `name` and `path` fields. A remote path is `ssh://<destination>/<path>`. No credential field exists. A saved server starts at the remote home.

Saved server rows use `PlaceKind::Server` before favorites. Palette availability uses a scheme class: Local, Archive, or Ssh. `CmdCtx` gains `io: &dyn IoSubmit`. Tests use an inline fake that runs the job and applies the reply.

## Edge cases and errors

| Case | Behaviour | Serves |
| --- | --- | --- |
| Empty, multi-token, or option-like destination | Reject before spawn with one input error. | R-1, AG-2 |
| Duplicate saved destination, remove saved row | Select the existing row. Remove drops only the saved row and keeps live connections and favorites. | R-4 |
| Two tabs use one destination | Assign different session ids. Stream between sessions. Use `copy-data` only inside one session. | R-5, R-9, AG-1 |
| No `ssh` binary or SFTP start failure | Show one error. Keep pane and tab state. Remove the worker. | R-3, N-4 |
| Unknown or changed host key | Batch OpenSSH fails. The notice gives the destination and verification step. | R-13 |
| Authentication failure | Show the stderr tail with the destination. Ask for no password. | R-3, R-13, N-4 |
| Connection drops during a read or task | A child-exit watcher marks Disconnected. Pending calls fail. Reconnect cancels session tasks and keeps marks and paths. | R-15, N-1 |
| Tab closes during a transfer | Cancel tab tasks, then close its sessions. Other tabs stay live. | R-5, AG-1 |
| Split or new tab from remote | Split shares the session. New tab allocates a new session and reconnects. | R-5, R-6, R-11, A-6 |
| Two hosts in one tab | Keep one map entry and one child for each destination. | R-5 |
| Favorite from another tab | Bind in the active tab only. A fresh tab gets a new session. | R-11, AG-1 |
| Lower packet or handle limits | Cap chunks and active handles at the reported values. | N-2 |
| Missing optional extension | Use the fallback row in the extension table. | A-9 |
| Non-empty folder delete | Walk children first. Delete files, symlinks, then folders. | R-10 |
| Delete or trash with mixed marks | Reject the whole set. Do not delete a local file under a remote prompt. | R-10 |
| Remote chown with a name | Reject with a numeric `number:number` message. | R-12 |
| Non-UTF-8 name in a favorite | Refuse remote favorite add. Keep the entry usable. Keep local favorite strings as today. | R-8, R-11, C-2 |
| Stale remote read or plan reply | Match tab, pane, session, and generation. Drop a stale reply with one notice. | R-15, N-1 |
| Failed transfer, symlink copy, SSH undo | Remove the new partial target. Refuse a cross-scheme symlink. Skip undo backup and record for an SSH item. | R-9, R-10, N-2 |
| Cancel during transfer | CancelToken fails each chunk, removes the partial target, and marks the task cancelled. | R-5, N-2 |
| Remote trash or undo | Refuse with a message. Keep the entry. | R-10, A-8 |
| Save after remote navigation, stale task | Write local home. Fail stale task items. Paste rebinds remote sources to the active tab. Remote rows use Paste, not drag. | R-5, R-9, AG-1 |
| Owner name lookup after reconnect | Clear the session name cache. Show numeric IDs until a new lookup returns. | R-12, R-15 |

## Decisions

| ID | Decision | Why | Rejected | Serves |
| --- | --- | --- | --- | --- |
| D-1 | System OpenSSH child with SFTP v3 | It honors config, agent, and proxy without a parser and fits the synchronous seam. | Pure Rust reads config or needs prompts. Shell commands risk quoting errors. | R-2, R-13 |
| D-2 | Runtime session id in the SSH scheme | Storage and task seams find the tab connection. Splits share equality. | A tab context through every storage call changes many call sites. | R-5, R-6, AG-1 |
| D-3 | Unbound stored SSH locations | Favorites and sessions hold no live child id. | A stored session id couples files to one process. | R-11, R-5 |
| D-4 | `write_stream` plus chunked copy | Large files stay bounded and progress stays observable. | `read_to_end` uses memory equal to file size. | R-9, N-2 |
| D-5 | Separate `file:delete` command | Local `d` and `D` keep trash safety. Remote delete is explicit. | Reusing trash for permanent delete hides the change. | R-10 |
| D-6 | No remote poll | No extra traffic. Operations and navigation refresh the pane. | A watch loop adds traffic for an unrequested behavior. | A-7 |
| D-7 | Worker-owned connection | SFTP calls can block on network latency. | Direct calls freeze the window. | N-1, AG-3 |
| D-8 | Security flags and no connection sharing | A file pane needs no TTY, forwardings, local command, or shared master. | Inherit every config option and allow side channels. | R-2, R-5, AG-1 |
| D-9 | Use OpenSSH extensions when advertised | Limits, copy-data, fsync, and ID lookup match server capacity. | Fixed chunks and full-file copies ignore limits and waste bandwidth. | R-9, R-12, N-2, N-3 |
| D-10 | Numeric remote chown | OpenSSH maps IDs to names, not names to IDs. | Local lookup gives wrong IDs on the remote host. | R-12 |
| D-11 | No SSH undo backup | The journal cannot restore an SSH path. A cross-scheme backup would move a target with no record. | A local backup of a remote target adds transfer and no undo value. | R-10, A-8 |
| D-12 | Canonical rebind for favorites, marks, and register | Live session ids stay tab-local while stored identities stay canonical. | Session-keyed favorite duplicates and cross-tab paste share another tab child. | R-9, R-11, AG-1 |
| D-13 | Global session counter and same-session optimizations | Unique ids stop two tabs from colliding. Copy-data needs one connection. | Per-tab ids collide. Destination-only equality shares another tab child. | R-5, R-9, AG-1 |
| D-14 | `IoSubmit` command seam | Commands stay UI-free while every SSH read and plan runs on a worker. | Direct SSH storage calls freeze the window. | N-1, AG-3 |
| D-15 | Refuse mixed-scheme marks for trash and delete | A remote prompt must never delete a local marked file. | Filtering silently deletes fewer items than the user marked. | R-10 |

## Mouse support

| Surface | Left | Right | Double | Wheel | Drag |
| --- | --- | --- | --- | --- | --- |
| Palette Add SSH server or Reconnect row | Run the command | No row menu in the palette | Same as left | Scroll rows | None |
| Error notice row | Plain click dismisses. Drag selects text | No row menu | Select word | Scroll the window | Select error text and keep the row |
| Palette permanent Delete row | Run the command | No row menu | Same as left | Scroll rows | None |
| Destination input row | Focus field or press OK/Cancel | Existing text menu | Select field text | None | Select text only |
| Sidebar Remote servers row | Open in focused pane | Connect, Reconnect, Remove, Add SSH server | Same as left | Scroll sidebar | None. Not a drop target. |
| Remote favorite row | Open and bind to the tab session | Existing favorite menu rows | Same as left | Scroll sidebar | None. Copy uses Paste. |
| Sidebar Add SSH server menu row | Run the command | No nested menu | Same as left | Scroll menu | None |
| Remote pane row | Select or open folder | File menu, permanent Delete, Reconnect when lost | Open folder or file | Scroll pane | None. Copy uses Paste. |
| Delete confirmation OK/Cancel buttons | Confirm or cancel | No menu | Same as left | None | None |
| Lost pane Retry button | Reconnect the same session | No menu | Same as left | None | None |

Each clickable row uses the existing hover tint and focus style. Pointer tests cover the palette rows, server row, favorite row, Retry button, and delete buttons.

## Manual checks

| ID | Check |
| --- | --- |
| M-1 | Add a server through the palette with a local SSH config entry. It opens at the remote home. |
| M-2 | Split the remote pane. Both panes browse without a second authentication event. |
| M-3 | Copy a local file to the remote pane and back. Compare content and progress. |
| M-4 | Add a remote folder to favorites. Check the badge, reopen in the same tab, and open in a new tab. |
| M-5 | Point a test config at an unknown host key. Check the refusal and verification message. |
| M-6 | Use only the pointer for Add, server open, favorite open, Retry, and delete. Check hover states. |
| M-7 | Drop the connection, then reconnect from Retry. Check that remote marks and pane paths remain. |
| M-8 | Open properties and change owner on a remote file. Check names or IDs and the numeric rule. |
| M-9 | Copy a remote file in one tab, switch tabs, and paste. Check that the active tab opens a separate connection. |
| M-10 | Open a saved server from the sidebar SSH section. Check the heading, the remote home, and no missing-session error. |
| M-11 | Cause an SSH error. Drag over the notice, press Ctrl+C, and paste. Check the terminal shows one `bower error:` line. |

## Testing

| Requirement | How it is proven | Command or check |
| --- | --- | --- |
| R-1, R-4, R-14 | Prompt, validation, duplicate, remove, persistence, sidebar, pointer tests | `cargo test -p bower-core -p bower-ui ssh` |
| R-2, R-13 | Spawn argument order, safety flags, host key refusal | `cargo test -p bower-fs ssh_args` |
| R-3, R-12 | Home fallbacks, name lookup, numeric chown, properties tests | `cargo test -p bower-core -p bower-ui remote_meta` |
| R-5, R-6, R-15 | Split reuse, duplicate isolation, multi-host, reconnect, session round trip | `cargo test -p bower-core ssh_session` |
| R-7, R-8 | Fake SFTP server covers each call, extension fallback, recursive delete, raw names | `cargo test -p bower-fs ssh_backend` |
| R-9, N-2, N-3 | Limits, copy-data, fsync order, chunk count, cancel, partial cleanup, two-tab stream | `cargo test -p bower-fs transfer` |
| R-10 | Prompt text, availability, mixed marks, recursive delete | `cargo test -p bower-core file_delete` |
| R-11, D-12 | Favorite round trip, canonical duplicate, cross-tab register bind, SSH badge | `cargo test -p bower-config -p bower-core -p bower-ui remote_bind` |
| R-4, R-16, A-11, A-12 | SSH heading, error copy, drag-safe dismiss, terminal line | `cargo test -p bower-core notifier` and `cargo test -p bower-ui notification` |
| N-1 | Failed connect, stale reply, idle drop, blocked backend, priority request during transfer | `cargo test -p bower-ui ssh_connect` |
| Live and manual | Ignored live test uses an environment destination only. M-1 to M-11 use a live window. | `BOWER_SSH_TEST_DESTINATION=<test-destination> cargo test -p bower-fs -- --ignored live_ssh` |

## Risks

| Risk | Mitigation |
| --- | --- |
| Server omits an extension | Probe once. Use the fallback or clear error. |
| Config enables forwarding or a remote command | Command-line flags override TTY, X11, agent, forwarding, local command, and sharing. |
| Connection hangs on network or key prompt | Batch mode, strict host key, timeout, no TTY, keepalive, kill on drop. |
| Close leaves a child or task alive | Cancel tab tasks, close tab sessions, test with a blocked worker. |
| Memory use or blocked browsing during copy | Cap chunks by limits, pipeline requests, prioritize navigation. |
| Partial target, secret leak, owner mismatch | Remove partial target, store only destination, use numeric chown. |
