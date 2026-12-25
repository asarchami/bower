# ssh: wave 5

Depends on: W4
Delivers: SSH write and metadata backend calls, plus the window worker that applies remote reads, lost state, reconnect, and confirmations.
Shared interfaces: `docs/ssh/design.md` sections 3 and 4, Data and interfaces, Decisions D-8, D-9, D-14, and D-15.

- [x] W5-T1 Add SSH write, create, remove, rename, copy, and metadata calls. | files: crates/bower-fs/src/ssh/{backend.rs,mod.rs} | test: `cargo test -p bower-fs ssh_write` | commit: `feat(fs): add ssh write backend`
  - Why: R-8, R-9, R-10, R-12, N-2, N-3, A-9, D-9
  - Context: Read `Storage` writes in `crates/bower-fs/src/storage.rs`, the SFTP extension table, and W4-T1 backend.
  - Steps:
    1. Add chunked `write_stream` with negotiated limits, cancel checks, and fsync before success.
    2. Add create file, create folder, recursive remove, and posix rename with safe overwrite fallback.
    3. Add same-session chunked `copy-data` copy and clear partial targets on failure.
    4. Add symlink, hard link extension, permissions, owner, and times with `lsetstat` for symlinks.
    5. Keep numeric owner changes only. Refuse a name with one clear message.
    6. Refuse `trash` on SSH and return an empty mount list. Test this beside the recursive remove.
    7. Test fsync order, cancel, partial cleanup, recursive delete, missing extensions, and time seconds.
  - Done when: The test command passes against the fake server. A failed write leaves no partial target.
  - Watch: Refuse overwrite when `posix-rename` is absent. KeepBoth and Skip still work.

- [x] W5-T2 Add the window SSH worker, lost state, Retry, and confirmations. | files: crates/bower-ui/src/root/ | test: `cargo test -p bower-ui ssh_connect` | commit: `feat(ui): add ssh worker and connection state`
  - Why: R-3, R-6, R-10, R-14, R-15, N-1, C-1, AG-3, D-14
  - Context: Read `root/mod.rs`, `root/root_mode.rs`, `root/commands.rs`, `root/overlay.rs`, and `root/tick.rs`.
  - Steps:
    1. Implement `IoSubmit` in Root with one slot, generation, and reply polling like root mode reads.
    2. Pass the adapter through `CmdCtx.io`. Apply a reply only for the matching tab, pane, session, and generation.
    3. Show Connecting, Connection lost, and a Retry button. Retry cancels session tasks and reconnects.
    4. Add the add-server input and exact permanent delete confirmation with OK and Cancel buttons.
    5. Update the palette context from the focused scheme class.
    6. Keep the old pane on failed connect. Refresh remote panes after a task ends.
    7. Test blocked backend, stale reply drop, idle drop, Retry, priority, failed connect, and confirm buttons.
  - Done when: The test command passes. The window draws while a remote read blocks.
  - Watch: Do not call SSH storage from a key or command handler. Avoid a second in-flight open per pane.

## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| W5-T1 | Kept owner names out of the backend and accepted numeric IDs only | Command parsing rejects remote owner names in W7-T1, and the backend only applies numeric IDs |
| W5-T2 | Implemented the root SSH worker in `root/ssh.rs` with generation and identity checks, plus Retry and confirmation UI | Remote reads and plans must stay off the UI thread and stale replies must not apply |
| W5-T2 | Updated root palette context from the focused scheme class after commands and kept the old pane on failed connect | Palette availability and failed connections must reflect the focused pane state |
