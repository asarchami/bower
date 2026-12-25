# ssh: wave 3

Depends on: W2
Delivers: One OpenSSH worker per session with close and reconnect, remote sidebar rows and favorite binding, and the SSH and delete commands.
Shared interfaces: `docs/ssh/design.md` sections 1 to 4, Data and interfaces, Decisions D-8 to D-15.

- [x] W3-T1 Build the OpenSSH worker pool, exit watcher, and reconnect. | files: crates/bower-fs/src/ssh/{mod,client,pool}.rs | test: `cargo test -p bower-fs ssh_pool` | commit: `feat(fs): add ssh connection pool`
  - Why: R-2, R-3, R-5, R-13, R-15, N-1, N-2, C-3, Q-4, D-7, D-8, D-9
  - Context: Read `docs/ssh/design.md` sections 2 and 3, and the W2 protocol and extension API.
  - Steps:
    1. Spawn the exact OpenSSH argv with `-s <destination> sftp`, a bounded stderr tail, and child kill on drop.
    2. Add one owner I/O thread per session with a priority queue, request id routing, and a chunk yield.
    3. Add an exit watcher that sets Disconnected. Close kills the child. Reconnect clears the old child.
    4. Probe each advertised extension version. Store limits and the session owner-name cache.
    5. Test argv order and safety flags, missing binary, auth failure, idle exit, close, reconnect, and priority.
  - Done when: The test command passes. Split panes share one child and two tabs get two children.
  - Watch: Pass the destination as one argv item. Do not run a shell.

- [x] W3-T2 Add saved server and remote favorite rows to the sidebar core. | files: crates/bower-core/src/{sidebar,state,commands/sidebar_cmds}.rs | test: `cargo test -p bower-core ssh_sidebar` | commit: `feat(core): add remote sidebar rows`
  - Why: R-4, R-11, R-14, A-5, A-9, D-12
  - Context: Read `crates/bower-core/src/sidebar.rs`, `sidebar:goto`, `PlaceKind`, and `docs/ssh/design.md` section 5.
  - Steps:
    1. Add `PlaceKind::Server` before favorites and include it in section stepping and cursor order.
    2. Parse `ssh://<destination><path>` favorite strings to unbound locations. Local text keeps its current rule.
    3. Dedupe folder and file favorites by canonical destination and path. Keep stored rows unbound.
    4. Bind a remote row to the active tab in `sidebar:goto`. Submit the read through `IoSubmit`.
    5. Add tests for server order, canonical dedupe, file favorite parent bind, and no other-tab bind.
  - Done when: The test command passes. A stored favorite never holds a live session id.
  - Watch: Keep the local `~` expansion and favorite string format unchanged.

- [x] W3-T3 Add the SSH, reconnect, and permanent delete commands. | files: crates/bower-core/src/{command.rs,catalog.rs,commands/{mod,ssh_cmds,file_cmds,common}.rs} | test: `cargo test -p bower-core ssh_command && cargo test -p bower-core file_delete` | commit: `feat(core): add ssh and remote delete commands`
  - Why: R-1, R-4, R-10, R-14, R-15, A-8, NG-1, NG-2, Q-3, D-5, D-15
  - Context: Read `commands/file_cmds.rs`, `commands/common.rs`, `Command::available`, catalog rows, and `docs/ssh/design.md` section 4.
  - Steps:
    1. Add `ssh:add` with one destination prompt, validation, saved row dedupe, and connect submit.
    2. Add `ssh:reconnect` for a lost session. Reject a ready session.
    3. Add `file:delete` with no default chord and remote-only availability. Use `PlanKind::Delete`.
    4. Refuse a mixed-scheme mark set for trash and delete. Keep local `d` and `D` on trash.
    5. Change `PaletteContext` to a scheme class. Hide remote-inapplicable rows from palette and menu.
    6. Test prompt text, host and no-undo wording, mixed marks, ready reconnect, and availability.
  - Done when: The two test commands pass. The command never deletes a local file under a remote prompt.
  - Watch: Do not give `file:delete` a default chord. Keep the `d` and `D` bindings local.

## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| W3-T2 | Made minimal exhaustive-match updates in `favorite_cmds.rs`, `bower-ui/src/menu.rs`, and `bower-ui/src/root/list.rs` | Adding `PlaceKind::Server` requires every match to compile |
| W3-T3 | Replaced `PaletteContext` with a scheme class and updated affected test literals | Scheme availability must distinguish local, archive, and SSH panes |
| W3-T3 | Included the `bower-ui` palette, model, and test literal updates | The scheme class change requires callers and tests to compile and reflect SSH availability |
| W3-T3 | Applied the late wording and rustfmt cleanup from the same task | The command tests and style stay consistent with the committed task |
