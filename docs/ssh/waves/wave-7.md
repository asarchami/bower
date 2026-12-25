# ssh: wave 7

Depends on: W6
Delivers: Remote owner display and numeric chown, user documentation, a live ignored test, and full verification.
Shared interfaces: `docs/ssh/design.md` sections 3 to 5, Manual checks M-1 to M-9, and Decisions D-9 and D-10.

- [x] W7-T1 Add remote owner names and numeric chown. | files: crates/bower-core/src/commands/metadata_cmds.rs, crates/bower-ui/src/{properties,root/keys}.rs | test: `cargo test -p bower-core remote_owner && cargo test -p bower-ui remote_owner` | commit: `feat(meta): add remote owner lookup`
  - Why: R-8, R-12, R-15, D-9, D-10
  - Context: Read `parse_owner_spec`, `change_owner`, `PropertyNames`, `PropertiesPanel`, and the key path that opens properties.
  - Steps:
    1. Add a strict remote `number:number` parser. A name rejects with the numeric message.
    2. Submit SSH `lookup_ids` through `IoSubmit` when properties open. Fill `PropertyNames` from the reply.
    3. Show numeric IDs until names arrive or when the extension is absent.
    4. Clear the view cache on reconnect and show numeric IDs again until a fresh reply.
    5. Test name display, numeric fallback, failed lookup, strict chown parse, and reconnect clear.
  - Done when: The two test commands pass. Remote chown accepts no local account name.
  - Watch: Keep local chown name lookup unchanged.

- [x] W7-T2 Add live SSH tests, README notes, and run the full gate. | files: README.md, crates/bower-fs/tests/ssh_live.rs | test: `cargo test --workspace && cargo clippy --workspace --all-targets -- -D warnings` | commit: `docs(ssh): document ssh feature and live test`
  - Why: R-1 to R-15, N-1 to N-4, M-1 to M-9
  - Context: Read root `README.md`, `docs/ssh/design.md` Testing and Manual checks, and existing ignored tests.
  - Steps:
    1. Document Add SSH server, saved servers, favorites, tab scope, reconnect, permanent delete, and limits.
    2. Add an ignored live test gated by `BOWER_SSH_TEST_DESTINATION`. Store no real destination or secret.
    3. Cover connect, list, read, write, rename, copy, delete, and reconnect in the live test.
    4. Run the full workspace tests and clippy. Fix every failure.
    5. Leave M-1 to M-9 for a live window run. Do not mark a manual row closed from a unit test.
  - Done when: The full test and clippy command passes. The README holds no personal host or secret.
  - Watch: The live test skips without the environment variable. Do not use a hardcoded target.

## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| W7-T1 | Added an `Owners` IO reply and root session cache, and triggered lookup during panel rebuild | The properties view needs off-thread ID lookup results and reconnect clears cache by session |
| W7-T1 | Extended `root/tests/ssh_connect.rs` with owner lookup integration checks | The UI integration seam already lives in that test module |
| W7-T2 | Removed `file:delete` from the removed-command list in `defaults.rs` and documented the command id | SSH reintroduced the command, so the old removed-command expectation was stale |
| W7-T2 | Fixed only pre-existing clippy lints across `bower-config`, `bower-core`, `bower-portal`, `bower-ui`, and `bower` | The required full clippy gate with `-D warnings` failed on those existing lints |
| W7-T2 | Left the live test ignored and skipped without `BOWER_SSH_TEST_DESTINATION`; M-1 to M-9 stay open | No real host or secret is available in the repository |
