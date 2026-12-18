# ssh: design

The feature adds one remote file backend, tab-owned SSH connections, and the commands and sidebar rows that use them. It builds on the existing `Storage` seam, `Location` scheme, command registry, task engine, favorites, and pointer surfaces. No new GUI framework or SSH library enters the tree.

## Current state

- `crates/bower-shared/src/location.rs`: `Scheme::Ssh { alias }` exists as a placeholder. `Display` writes `ssh://<alias><path>`. No parser reads a saved remote path.
- `crates/bower-fs/src/router.rs`: `Router::backend` rejects `Scheme::Ssh` with `NotSupported`. Cross-scheme `stream_copy` uses `read_to_end`, so one large file uses memory equal to its size.
- `crates/bower-fs/src/storage.rs`: the synchronous `Storage` trait has directory, read, write, copy, rename, metadata, trash, mount, and watch calls. It has no streaming writer or connection close.
- `crates/bower-core/src/layout.rs`: `Pane.at` holds a `Location`. `Tab::split` clones the focused location. `tabs::duplicate` builds a new tab at that location.
- `crates/bower-core/src/command.rs`: `CmdCtx.storage` and `TaskEngine` use one app-wide storage handle. `Outcome::NeedsInput` already supplies one text prompt.
- `crates/bower-core/src/sidebar.rs` and `bower-config/src/favorites.rs`: favorites store a name and a path string. The parser treats every path as local. `sidebar::drop_on` rejects non-local places. `Place` has no remote marker.
- `crates/bower/src/session.rs`: the session stores text paths and restores every path as local.
- `crates/bower-ui/src/root`: the window holds the one storage handle. Existing worker slots and generations handle slow reads. The palette and context menu use the same registry and availability rules.

## Approach

### 1. Add the destination command and saved list

Add `ssh:add` to the command registry with `Outcome::NeedsInput` for one destination prompt. Validate one token in `bower-shared`: no empty text, no whitespace, no control byte, no leading `-`, and no second argument. Save the destination in `$XDG_DATA_HOME/bower/servers.toml` through a binary crate adapter, as each server is added. The sidebar gets a Remote servers section. A saved row connects the active tab to that destination. The `ssh:add` command is also a row in the sidebar context menu.

### 2. Scope one connection to one tab

Add `SshSession(u64)` and change the scheme to `Scheme::Ssh { destination: String, session: SshSession }`. `SshSession(0)` is the unbound form of a saved favorite. A live pane always holds a nonzero session. Each `Tab` owns `ssh: SshSessions`, a map from session to destination and state. `Tab::split` clones the location, so both panes share the same session. `tabs::duplicate` allocates a new session for a remote location.

A sidebar remote row or favorite checks the active tab map for the destination. It reuses or allocates one session. `Display` and favorite persistence omit the session id. `Location` equality still includes the session, so a live location cannot collide with another tab.

### 3. Use system OpenSSH for each connection

Add `bower-fs/src/ssh/` with `protocol.rs`, `client.rs`, `backend.rs`, and `pool.rs`. The pool starts one child for each live session: `ssh -T -o BatchMode=yes -o StrictHostKeyChecking=yes -o ConnectTimeout=10 -- <destination> -s sftp`. The destination is one argv item. No shell runs. The worker speaks SFTP version 3 over the child pipes and returns `realpath(".")` as the remote home.

Capture a bounded stderr tail for an error message. A failed child removes the worker, so a later call retries the connection. Closing a tab calls `Storage::close_ssh` for each session in that tab. Process drop also kills the child.

### 4. Implement the backend and optional extensions

`SshStorage` implements every `Storage` call for an SSH location. Listing uses `opendir`, `readdir`, and `lstat`. Reads use ranged SFTP reads. Writes stream through a remote file handle. Metadata uses `stat`, `lstat`, `readlink`, and `setstat`.

Directory create and remove use SFTP calls. Rename uses `posix-rename@openssh.com` when present and a checked remove-and-rename fallback otherwise. Hard links use `hardlink@openssh.com`. Free space uses `statvfs@openssh.com` and gives `None` when absent.

`trash` returns a clear refusal. `mounts` is empty and refused for device actions. `watch` returns a handle with no events. Undo returns no record for an SSH location, as it does with the current placeholder.

### 5. Keep network work off the window thread

The SSH pool and every `SshStorage` call run on worker threads. A command that opens a server validates the destination, allocates the session, and marks the pane as connecting. It starts a worker through the existing slot and generation pattern. A successful reply sets the pane to the remote home and submits the first `read_dir`. A failed reply shows one notice and leaves the old pane.

Directory changes and splits use the same worker path. A pane header shows the destination or a connecting state. No UI function calls an SSH method directly.

### 6. Make transfer bounded

Add `Storage::write_stream` with a default that reads the input and calls `write`, so existing test backends keep their behavior. `Local` and `SshStorage` override it with a chunked writer. `Router::stream_copy` reads 64 KiB chunks from `Storage::read` and sends them to `write_stream`.

The copy reports progress, checks cancellation, and handles directories through `read_dir` and `create_dir`. This path serves remote-to-local, local-to-remote, and remote-to-remote transfers. Same-host remote copy also streams through handles. The existing plan conflict rules choose the target before the copy starts.

### 7. Add remote delete and availability rules

Keep `file:trash` mapped to `d` and `D` for local files. It refuses a remote entry with a message that names the permanent Delete command. Add `file:delete` with no default chord. It is available on a remote pane, shows a confirmation with the host and the word "permanent", and submits `PlanKind::Delete`. Remove the row from local and archive palettes.

Expand `PaletteContext` from an archive flag to the focused scheme class. Hide remote-inapplicable rows from both palette and context menu: trash, compress, extract, open-with, terminal, shell, root elevation, mount, and device actions.

### 8. Persist remote favorites without connections

Accept `ssh://<destination><path>` in the folder and file favorite strings. Parse it to an unbound `Location`. Store a live favorite with the unbound form. The sidebar row keeps its normal icon and adds a small SSH badge or label from the scheme.

Opening the row binds it to the active tab session before the read. Existing local strings keep their current expansion and format. Saved servers use a separate file and do not enter the favorites arrays.

### 9. Keep sessions local

`session::from_state` writes a remote pane as the local home fallback and records no session id. `session::to_state` never constructs an SSH location. The existing home fallback covers tabs and splits. Closing a tab cancels tasks whose plans hold that tab sessions before it calls `close_ssh`. Other tabs keep their own sessions.

## Components

| Component | Responsibility | New / changed | Serves |
| --- | --- | --- | --- |
| `crates/bower-shared/src/location.rs` | Session id, SSH scheme, canonical parse and display | changed | R-5, R-9, R-11, R-14 |
| `crates/bower-fs/src/ssh/` | OpenSSH child, SFTP v3 client, backend, pool | new | R-3, R-7 to R-9, R-13, N-1, N-2 |
| `crates/bower-fs/src/storage.rs` | Streaming write and session close calls | changed | R-5, R-9, N-2 |
| `crates/bower-fs/src/router.rs` | SSH routing and bounded cross-scheme copy | changed | R-8, R-9, N-2 |
| `crates/bower-core/src/layout.rs` | Per-tab session map and split inheritance | changed | R-5, R-6 |
| `crates/bower-core/src/ssh.rs` | Destination validation, session allocation, bind helper | new | R-1, R-4, R-5, R-12 |
| `crates/bower-core/src/commands/ssh_cmds.rs` | Add, connect, delete, and remote availability commands | new | R-1, R-4, R-10, R-15 |
| `crates/bower-core/src/sidebar.rs` | Remote favorites, saved server rows, canonical rows | changed | R-4, R-11, R-12 |
| `crates/bower-config/src/favorites.rs` | Optional remote path strings and server file schema | changed | R-4, R-11, C-3 |
| `crates/bower/src/favorites.rs` | Server list file load and save | changed | R-4, C-3 |
| `crates/bower/src/session.rs` | Local fallback for remote panes | changed | R-14 |
| `crates/bower-ui/src/sidebar.rs` | Remote badge, hover, and saved server rows | changed | R-4, R-11, R-15 |
| `crates/bower-ui/src/root/` | Connect worker, status header, delete confirmation, palette context | changed | R-3, R-6, R-10, R-15, N-1 |
| `crates/bower-ui/src/palette.rs`, `menu.rs` | Scheme-aware availability and Add SSH server row | changed | R-15 |
| `crates/bower-ui/src/tabbar.rs` | Remote tab title and marker | changed | R-6, R-11 |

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
    /// Stored form without a tab session id.
    pub fn canonical(&self) -> String;
    /// Parse ssh://<destination><path> as session UNBOUND.
    pub fn parse_stored(text: &str) -> Self;
}

// bower-fs
pub trait Storage {
    fn write_stream(
        &self,
        at: &Location,
        reader: &mut dyn Read,
        len: Option<u64>,
        watch: Progress,
    ) -> Result<()> { /* default read + write */ }
    fn close_ssh(&self, _session: SshSession) {}
}

// bower-core
pub struct SshEntry {
    pub destination: String,
    pub state: SshState, // Connecting | Ready | Failed
}
```

`servers.toml` holds `servers = [{ destination = "<user>@<host>" }]`. Favorites keep their existing TOML arrays. A remote row uses the same `name` and `path` fields with `path = "ssh://<destination>/<path>"`. No credential field exists. A saved server row starts at the remote home. Palette availability changes from `PaletteContext { in_archive }` to a scheme class: Local, Archive, or Ssh.

## Edge cases and errors

| Case | Behaviour | Serves |
| --- | --- | --- |
| Empty, multi-token, or option-like destination | Reject before spawn with one input error. | R-1, AG-3 |
| No `ssh` binary or SFTP start failure | Show one error. Keep the pane and tab state. Remove the failed worker. | R-3, N-4 |
| Unknown host key | OpenSSH fails in batch mode. The notice names the destination and tells the user to verify it with `ssh` once. | R-13 |
| Authentication failure | Show the stderr tail with the destination. Ask for no password. | R-13, N-4 |
| Connection drops during a read or task | Pending calls fail. A later call starts a new child for the same session. | R-5, N-1 |
| Tab closes during a transfer | Cancel that tab tasks, then close its sessions. Other tabs stay live. | R-5, AG-2 |
| Split from a remote pane | Clone the destination, path, and session. Both panes share one child. | R-5, R-6 |
| New tab from a remote pane | Allocate a new session and destination entry. Connect again. | R-5, R-12, A-6 |
| Remote favorite from an inactive tab | Bind in the active tab only. A fresh tab gets a new session. | R-12, AG-2 |
| Remote delete | Require the permanent confirmation. Submit `PlanKind::Delete`. | R-10 |
| Remote trash or undo | Refuse with a message. Keep the entry. | R-10, A-8 |
| Missing SFTP extension | Return a clear unsupported error. Free space answers `None`. | A-9 |
| Session save after remote navigation | Write the local home for that pane. Do not write a session id. | R-14 |
| Closed or stale session in a task | Fail the item. Do not route it to another tab. | R-5, AG-2 |

## Decisions

| ID | Decision | Why | Rejected | Serves |
| --- | --- | --- | --- | --- |
| D-1 | System OpenSSH child with SFTP v3 | It honors config, agent, and proxy settings without a parser. It fits the synchronous storage seam. | Pure Rust SSH client reads config or needs more prompts. Shell commands per operation risk quoting errors. | R-2, R-13 |
| D-2 | Runtime session id in the SSH scheme | The unchanged storage and task seams can find the tab connection. Splits share equality. | Passing a tab context through every storage call changes many call sites. | R-5, R-6, AG-2 |
| D-3 | Unbound stored SSH locations | Favorites and sessions never hold a live child id. | Storing a session id couples files to one process. | R-11, R-12, R-14 |
| D-4 | `write_stream` plus chunked router copy | Large files stay bounded and progress stays observable. | `read_to_end` uses memory equal to file size. | R-9, N-2 |
| D-5 | Separate `file:delete` command | Local `d` and `D` keep trash safety. Remote delete is explicit. | Reuse trash for permanent delete hides the semantic change. | R-10 |
| D-6 | No remote poll | The feature needs no extra traffic. Operations and navigation refresh the pane. | A watch loop adds connections and wakeups for an unrequested behavior. | A-7 |
| D-7 | Worker-owned connection | SFTP calls can block on network latency. | Direct calls freeze the window. | N-1, AG-4 |

## Mouse support

| Surface | Left | Right | Double | Wheel | Drag |
| --- | --- | --- | --- | --- | --- |
| Palette Add SSH server row | Run the command | No row menu. The palette has no context menu surface. | Same as left | Scroll palette rows | None |
| Destination input row | Focus field or press OK/Cancel | Existing text context menu | Select field text | None | Select text only |
| Sidebar Remote servers row | Open server in the focused pane | Menu: Connect, Remove saved server, Add SSH server | Same as left | Scroll sidebar | None. A server row is not a drop target. |
| Remote favorite row | Open and bind to the tab session | Existing favorite menu rows | Same as left | Scroll sidebar | None. Copy uses the register and Paste command. |
| Sidebar Add SSH server menu row | Run the command | No nested menu | Same as left | Scroll menu | None |
| Remote pane row | Select, open folder, or enter archive | Existing file menu plus permanent Delete for remote | Open folder or file | Scroll pane | None. Copy uses Copy and Paste. |
| Remote pane header badge | No action | No action | No action | None | None |

Each clickable row uses the existing hover tint and focus style. Pointer tests cover the palette row, saved server row, remote favorite row, and delete confirmation buttons.

## Manual checks

| ID | Check |
| --- | --- |
| M-1 | Add a server through the palette with an entry from the local SSH config. It opens at the remote home. |
| M-2 | Split the remote pane. Both panes browse the host without a second authentication event. |
| M-3 | Copy a local file to the remote pane and back. Compare the content and progress. |
| M-4 | Add a remote folder to favorites. Check the SSH badge, reopen it in the same tab, and open it in a new tab. |
| M-5 | Point a test config at an unknown host key. Check the refusal and the verification message. |
| M-6 | Use only the pointer for Add SSH server, saved server open, remote favorite open, and remote delete confirmation. Check each hover state. |

## Testing

| Requirement | How it is proven | Command or check |
| --- | --- | --- |
| R-1, R-4, R-15 | Command prompt, validation, persistence, sidebar and pointer unit tests | `cargo test -p bower-core -p bower-ui ssh` |
| R-5, R-6, R-12 | Session id allocation, split reuse, duplicate isolation, favorite bind tests | `cargo test -p bower-core ssh_session` |
| R-7, R-8 | A fake SFTP server fixture exercises every storage call and error mapping | `cargo test -p bower-fs ssh_backend` |
| R-9, N-2 | Router transfer tests with local, archive, and fake SSH endpoints plus a chunk-count assertion | `cargo test -p bower-fs transfer` |
| R-10 | Command confirmation and availability tests | `cargo test -p bower-core file_delete` |
| R-11 | Favorite round-trip and sidebar badge tests | `cargo test -p bower-config -p bower-ui remote_favorite` |
| R-13 | Spawn argument test for batch and strict host key options | `cargo test -p bower-fs ssh_args` |
| R-14 | Session round-trip keeps no remote location or session id | `cargo test -p bower session_ssh` |
| N-1 | UI worker test with a blocked fake backend shows the window state update path | `cargo test -p bower-ui ssh_connect` |
| R-2, R-13 | Manual live OpenSSH check with a developer config entry | M-1, M-5 |
| R-15 | Pointer tests and live window checks | `cargo test -p bower-ui ssh_pointer`, M-6 |
| Live SSH path | Ignored integration test, enabled only by an environment destination. No value is stored in the repository. | `BOWER_SSH_TEST_DESTINATION=<test-destination> cargo test -p bower-fs -- --ignored live_ssh` |

## Risks

| Risk | Mitigation |
| --- | --- |
| SFTP server lacks an extension | Probe once per connection. Return a clear error or `None` for optional data. |
| Connection hangs on network or key prompt | Use `BatchMode`, `StrictHostKeyChecking=yes`, `ConnectTimeout`, no TTY, and child kill on drop. |
| Tab close leaves a child or task alive | Cancel tab tasks, close all tab sessions, and test the close path with a blocked worker. |
| Large copy uses excess memory | Stream 64 KiB chunks through `write_stream` and assert the chunk path in tests. |
| Secrets enter logs or files | Store only the destination. Do not log command environment or key data. |
| Remote string breaks old favorites | Keep local parsing unchanged and cover local, archive, and SSH round trips. |
| Cross-tab routing leaks a connection | Include the session in location equality and test duplicate and favorite bind paths. |
