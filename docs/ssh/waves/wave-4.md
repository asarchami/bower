# ssh: wave 4

Depends on: W3
Delivers: SSH read and listing backend calls, SSH-safe task backup and cancel, and cross-tab register and remote plan routing.
Shared interfaces: `docs/ssh/design.md` sections 3 and 5, Data and interfaces, Decisions D-11, D-12, D-13, and D-14.

- [x] W4-T1 Add SSH listing, read, stat, ID lookup, and free space. | files: crates/bower-fs/src/ssh/{backend.rs,mod.rs} | test: `cargo test -p bower-fs ssh_read` | commit: `feat(fs): add ssh read backend`
  - Why: R-7, R-8, R-12, N-2, N-3, A-7, D-9
  - Context: Read the W2 fake server, W3 pool API, and `Storage` calls in `crates/bower-fs/src/storage.rs`.
  - Steps:
    1. Add `SshStorage` over the pool and map SFTP status codes to `BowerError`.
    2. Implement `read_dir`, `stat`, `read`, and `read_prefix` with negotiated chunk limits.
    3. Keep names as byte strings. Resolve a symlink target against its remote parent.
    4. Implement `lookup_ids` through `users-groups-by-id@openssh.com` and the session name cache.
    5. Implement free space through `statvfs@openssh.com`. Return `None` when absent.
    6. Implement `watch` with no events, `mounts` empty, and `trash` refusal.
    7. Test raw names, dot files, symlinks, range reads, limits, cache clear, checksum, folder size, and extensions.
  - Done when: The test command passes against the fake server. No UI code calls the backend directly.
  - Watch: Do not convert names with `to_string_lossy` except at display edges.

- [x] W4-T2 Skip SSH backup and cancel session tasks on close. | files: crates/bower-core/src/{task.rs,plan.rs,commands/tab_cmds.rs} | test: `cargo test -p bower-core ssh_task` | commit: `feat(core): skip ssh backup and cancel tab tasks`
  - Why: R-5, R-9, R-10, N-2, A-8, D-11
  - Context: Read `backup_of_item`, `journal_item`, `SubmitPlan`, `Entry`, and tab close commands.
  - Steps:
    1. Skip the undo backup when either plan path uses SSH. Add no journal record for such items.
    2. Store the session ids of a plan in its task entry. Add `cancel_session(session)`.
    3. Cancel tab tasks for every tab session before `close_ssh`. Test the call order.
    4. Pass the task cancel token into storage copy and stream calls.
    5. Test no backup file for a remote target, no journal record, cancel during copy, and close order.
  - Done when: The test command passes. A remote replace leaves no local backup and no orphan record.
  - Watch: Keep local backup and undo behavior unchanged.

- [x] W4-T3 Rebind cross-tab paste and route remote plans through workers. | files: crates/bower-core/src/{register.rs,commands/{file_cmds,common,nav_cmds}}.rs | test: `cargo test -p bower-core ssh_route` | commit: `feat(core): route remote paste and navigation`
  - Why: R-6, R-9, R-11, N-1, AG-1, AG-3, D-12, D-14
  - Context: Read `register::item_list`, paste and rename planning, `move_pane`, `read_pane`, and `IoSubmit`.
  - Steps:
    1. Add a helper that rebinds remote locations in a register to active tab sessions.
    2. Use it for paste, cut, and copy to the other pane. Never use another tab session.
    3. Submit SSH `move_pane`, `read_pane`, paste plans, and rename plans through `IoSubmit`.
    4. Keep local and archive paths synchronous. Reject an unsupported remote scheme.
    5. Test two-tab paste binding, no other-tab use, remote move submit, remote rename plan, and stale reply.
  - Done when: The test command passes. No remote command path calls `Storage` on the window thread.
  - Watch: Keep the system clipboard path local-only and unchanged.

## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| W4-T1 | Made the test-only `pool::attach_io` cursor helper `pub(crate)` | Backend tests live in a sibling module and need the fake server seam |
| W4-T2 | Added `PlanItem::touches_ssh`, `Plan::ssh_sessions`, and session task cancellation in the task engine | Remote plans need task tracking and cancel ordering before connection close |
| W4-T3 | Added `rebind_items` and `rebind_register` helpers and routed remote paste, move, rename, and navigation through `IoSubmit` | Cross-tab inputs must bind to the active tab session before planning |
| W4-T3 | Added the SSH route test module and translated the affected tests | The routing tests must cover bind, no foreign session use, stale replies, and local fallbacks |
