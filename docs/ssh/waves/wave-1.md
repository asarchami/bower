# ssh: wave 1

Depends on: none
Delivers: Shared SSH location and session types, storage cancel and async contracts, and the saved server file format.
Shared interfaces: `docs/ssh/design.md` sections Data and interfaces, Decisions D-2, D-4, and D-13.

- [x] W1-T1 Add the SSH session location model and destination validation. | files: crates/bower-shared/src/{location,uri}.rs | test: `cargo test -p bower-shared location && cargo test -p bower-shared uri` | commit: `feat(shared): add ssh session location`
  - Why: R-1, R-5, R-9, R-11, R-12, R-14, AG-2, D-2, D-13
  - Context: Read `docs/ssh/design.md` sections Data and interfaces, section 1 of Approach, and current `Location` tests.
  - Steps:
    1. Add `SshSession(u64)` and `UNBOUND = SshSession(0)`.
    2. Change `Scheme::Ssh` to hold `destination: String` and `session: SshSession`.
    3. Omit the session id from `Display`. Add `canonical() -> Option<String>` and `parse_stored`.
    4. Keep local and archive strings byte-identical. Return `None` only for an SSH path with non-UTF-8 bytes.
    5. Add `validate_ssh_destination` for non-empty text with no whitespace, control byte, leading `-`, or slash.
    6. Add tests for display, equality, hash, canonical round trip, validation, and non-UTF-8 paths.
  - Done when: The two test commands pass. Local and archive display strings stay unchanged.
  - Watch: Do not include the session id in `Display`, favorites text, or `canonical`.

- [x] W1-T2 Extend the storage contract for SSH. | files: crates/bower-shared/src/{entry,lib}.rs, crates/bower-fs/src/{storage,local,archive,elevated,router}.rs, crates/bower-core/src/{task,preview,commands/test_support}.rs, crates/bower-ui/src/{picker/actions,root/tests/mod}.rs, crates/bower-ui/tests/perf.rs | test: `cargo test -p bower-fs storage && cargo test --workspace --no-run` | commit: `feat(fs): extend storage contract for ssh`
  - Why: R-5, R-9, R-12, N-1, N-2, D-4, D-7, D-13
  - Context: Read `Storage` in `crates/bower-fs/src/storage.rs`, every `impl Storage`, and `docs/ssh/design.md` Data and interfaces.
  - Steps:
    1. Add `OwnerNames` with user and group maps. Export it from `bower-shared`.
    2. Add `CancelToken` to `Storage::copy`. Update every implementation and test fake.
    3. Add `write_stream` with a chunked cancel-aware default. Override or dispatch it in `Local`, `Router`, and `ElevatedRouter`.
    4. Add default `lookup_ids`, `close_ssh`, and `reconnect_ssh` methods.
    5. Make `Local::copy` use the passed token instead of a new one.
    6. Add a chunk-count test through `Router::write_stream` and a cancel test for `Local::copy`.
  - Done when: The test command passes and all storage implementations compile.
  - Watch: Keep archive read-only behavior and every test fake signature valid.

- [x] W1-T3 Add the saved server file format and atomic adapter. | files: crates/bower-config/src/{lib,servers}.rs, crates/bower/src/{lib,servers}.rs | test: `cargo test -p bower-config servers && cargo test -p bower servers` | commit: `feat(config): add ssh server store`
  - Why: R-4, C-2, A-5, Q-2
  - Context: Read `crates/bower-config/src/favorites.rs`, `crates/bower/src/favorites.rs`, and `docs/ssh/design.md` Data and interfaces.
  - Steps:
    1. Add the `servers.toml` schema with a `servers` array of destination records.
    2. Add `servers_path(data_home)` under `$XDG_DATA_HOME/bower/servers.toml`.
    3. Parse, dedupe, add, and remove destination rows. Missing files give an empty list. Bad files report one error.
    4. Add binary load and atomic save helpers. A failed save keeps the old file.
    5. Add tests for empty, duplicate, remove, bad file, missing file, and atomic save failure.
  - Done when: The two test commands pass. No credential field exists in the schema.
  - Watch: Do not store a key, password, passphrase, or connection state.

## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| W1-T2 | Updated stale `Scheme::Ssh` literals and copy call sites in portal, register, UI tests, and `main.rs` | The new session field and cancel parameter must compile across the workspace |
