# ssh: wave 6

Depends on: W5
Delivers: Router transfers across schemes, pointer surfaces and menus, saved server boot loading, and remote session stripping.
Shared interfaces: `docs/ssh/design.md` sections 3 to 5, Data and interfaces, Decisions D-4, D-8, D-9, D-12, and D-15.

- [x] W6-T1 Route SSH through Router with bounded cancel-aware transfer. | files: crates/bower-fs/src/router.rs | test: `cargo test -p bower-fs transfer` | commit: `feat(fs): route ssh transfers through router`
  - Why: R-8, R-9, N-2, N-3, D-4, D-9, D-13
  - Context: Read `Router::backend`, `copy`, `rename`, `stream_copy`, `ElevatedRouter`, and W5-T1 backend.
  - Steps:
    1. Send each SSH location to its session backend and forward close and reconnect.
    2. Dispatch `write_stream` and `copy` with the cancel token through Router and ElevatedRouter.
    3. Use `copy-data` only for one session. Stream the same destination across two sessions.
    4. Keep cross-scheme directory copy, partial target cleanup, symlink refusal, and progress.
    5. Test local to SSH, SSH to local, SSH to SSH, two tabs on one host, cancel, and fallback.
  - Done when: The test command passes. Two tabs never reuse one session backend for `copy-data`.
  - Watch: Do not compare only the destination string for a direct rename or copy-data call.

- [x] W6-T2 Add remote badge, menu rows, palette rows, and tab marker. | files: crates/bower-ui/src/{sidebar,menu,palette,tabbar}.rs, crates/bower-ui/src/root/{list,keys,model,render}.rs | test: `cargo test -p bower-ui ssh_pointer && cargo test -p bower-ui menu` | commit: `feat(ui): add ssh pointer surfaces`
  - Why: R-4, R-6, R-11, R-14, R-15, D-12
  - Context: Read SidebarView, menu rows, palette rows, tab title, root click handlers, and the Mouse support table.
  - Steps:
    1. Draw the SSH badge on remote favorite and server rows. Add hover and focus style reuse.
    2. Add server menu rows: Connect, Reconnect, Remove, Add SSH server.
    3. Add palette rows for Add SSH server, Reconnect, and permanent Delete with scheme availability.
    4. Add the remote tab marker and lost pane Retry button pointer path.
    5. Keep remote pane menus to the allowed rows. Do not offer archive entry or search.
    6. Add pointer tests for palette rows, server row, favorite row, Retry, delete buttons, and hover.
  - Done when: The two test commands pass. Every new row has one pointer path and one hover state.
  - Watch: Keep local and archive menu rows unchanged.

- [x] W6-T3 Load saved servers at boot and save server and session changes. | files: crates/bower-ui/src/root/{mod,commands}.rs, crates/bower/src/{main,persist,favorites,session}.rs | test: `cargo test -p bower-ui persistence && cargo test -p bower session_ssh` | commit: `feat(app): persist ssh servers and local session`
  - Why: R-4, R-5, R-14, C-2, A-5
  - Context: Read `Persist`, `DiskPersist`, `main.rs` boot, `boot_places`, and `session.rs`.
  - Steps:
    1. Add `Persist::servers`. Save server rows after add and remove. Update test adapters.
    2. Load the server file at boot and pass rows into sidebar boot state.
    3. Removing a saved row leaves live connections and favorites intact.
    4. Strip remote pane paths to local home in `session::from_state`. Never restore SSH.
    5. Add persistence tests for server round trip, boot rows, remove behavior, and session fallback.
  - Done when: The two test commands pass. A restart creates no SSH connection.
  - Watch: Do not write a destination or session id into a remote live field in the session file.

## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| W6-T1 | Routed SSH backends by full session scheme and streamed same-host cross-session copies | Only one tab session can use `copy-data`, while another tab needs a stream |
| W6-T2 | Added `ssh:remove` with no default chord and updated command availability for SSH panes | No existing command removed one saved server row without touching a live connection |
| W6-T2 | Added the remote lost menu context and arrowed server rows to SSH hover/focus styles | Reconnect must appear only for a lost session and every new row needs hover feedback |
| W6-T3 | Persisted server rows on command changes through `Persist::servers` and left `bower/src/favorites.rs` unchanged | Remote favorite strings already store the destination and path without shortening |
| W6-T3 | Wrote remote live panes as local home in session state and never restored SSH | The session file must contain no live connection or session id |
