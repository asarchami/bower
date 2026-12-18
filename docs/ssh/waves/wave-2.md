# ssh: wave 2

Depends on: W1
Delivers: SFTP v3 framing and extension probes with a fake server, plus tab-local session allocation and the async command seam.
Shared interfaces: `docs/ssh/design.md` sections 1, 2, and 3, Data and interfaces, Decisions D-2, D-13, and D-14.

- [x] W2-T1 Build the SFTP v3 protocol, extension probe, and fake server. | files: crates/bower-fs/src/ssh/{mod,protocol,extensions}.rs, crates/bower-fs/src/lib.rs | test: `cargo test -p bower-fs ssh_protocol` | commit: `feat(fs): add sftp protocol and extension probe`
  - Why: R-2, R-7, R-8, R-9, R-12, R-13, N-2, N-3, A-9, D-1, D-9
  - Context: Read the OpenSSH PROTOCOL extension list, `docs/ssh/design.md` section 2, and current `bower-fs` test fixtures.
  - Steps:
    1. Add SFTP v3 packet framing, string and attribute encoding, request ids, status, handle, and name decoding.
    2. Parse the version packet extension name and version pairs into an `Extensions` table.
    3. Decode `limits@openssh.com` and cap read, write, packet, and handle counts. Use 32 KiB and one handle when absent.
    4. Add an in-process fake SFTP server over pipe pairs for protocol tests.
    5. Test packet round trip, malformed packets, extension version checks, limits, home fallback probe, and status errors.
  - Done when: The test command passes. The fake server uses no `sshd` or network.
  - Watch: Keep SFTP paths as byte strings. Do not decode names as UTF-8 on the wire.

- [x] W2-T2 Add the global session counter, tab map, and async command seam. | files: crates/bower-core/src/{state,layout,tabs,ssh,io,command}.rs | test: `cargo test -p bower-core ssh_session && cargo test -p bower-core io_submit` | commit: `feat(core): add ssh session state and io seam`
  - Why: R-1, R-4, R-5, R-6, R-9, R-11, R-12, R-15, N-1, A-6, Q-1, D-2, D-13, D-14
  - Context: Read `AppState`, `Tab`, `tabs::duplicate`, `CmdCtx`, and `docs/ssh/design.md` sections 1 and 3.
  - Steps:
    1. Add `next_ssh_session` to `AppState` with a monotonic allocator in `ssh.rs`.
    2. Add the tab session map with destination and `SshState`. Add bind and canonical rebind helpers.
    3. Split clones the session. `tabs::duplicate` allocates a new session for a remote location.
    4. Add `IoSubmit`, `IoJob`, and `IoReply` with tab, pane, session, and generation fields. Add `CmdCtx.io`.
    5. Add an inline test submit that runs a job and returns the reply.
    6. Test unique ids across tabs, reuse guard, split sharing, duplicate isolation, bind reuse, and stale drop.
  - Done when: The two test commands pass. Two tabs never share a nonzero session id.
  - Watch: Zero stays reserved for `UNBOUND`. Do not derive a session id from a tab or pane id.

## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| W2-T2 | Updated constructors in core tests and UI dispatch for `CmdCtx.io` and session state | Earlier task files must compile with the new seam |
| W2-T2 | Kept `IoReply` variants and added tab, pane, session, and generation tags to each | The stale drop gate must apply to listings, plans, and errors |
