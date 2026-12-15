# quality-refactor: wave 4

Depends on: W3

Delivers: Wave 4 removes the 10 medium-tier findings from the post-W3 codescan pass. All tests and the final codescan gate stay green.

Shared interfaces: design "Current state" medium findings, "Approach" step 13, and "Decisions" D-142. Requirements R-147, R-148, and R-149.

- [x] W4-T1 Remove core medium findings | files: `crates/bower-core/src/commands/create_cmds.rs`, `crates/bower-core/src/commands/tests/create.rs`, `crates/bower-core/src/sidebar.rs`, `crates/bower-core/src/undo.rs`, `crates/bower-core/src/commands/tests/file.rs`, `crates/bower/src/main.rs` | test: `cargo test -p bower-core -p bower` | commit: `refactor(core): clear medium-tier helper findings`
  - Why: R-147, R-148, R-149, D-142
  - Context: Design "Current state" medium findings and "Approach" step 13. The medium findings are `apply_create` with 6 parameters, `boot_places` with 6 parameters, the 86-line undo test, and two duplicate blocks in `commands/tests/file.rs`.
  - Steps:
    1. Make `CreateSpec` public with doc comments on its fields. Change `apply_create` to take the storage and one `CreateSpec`. Update `commands/tests/create.rs` callers.
    2. Make `BootPlaces` public with doc comments on its fields. Change `boot_places` to take one `BootPlaces`. Update the sidebar tests and `crates/bower/src/main.rs`.
    3. Split the long undo test into setup and assertion helpers in `undo.rs`.
    4. Extract one shared test helper for the duplicate blocks at lines 567 and 646 in `commands/tests/file.rs`.
  - Done when: `cargo test -p bower-core -p bower` passes and the four medium findings in these files no longer appear in a fresh codescan.
  - Watch: Keep every test name and assertion. Keep create and boot behavior equal. Update every caller of the two public signatures.

- [x] W4-T2 Remove UI medium findings | files: `crates/bower-ui/src/root/list.rs`, `crates/bower-ui/src/root/tick.rs`, `crates/bower-ui/src/root/model.rs`, `crates/bower-ui/src/root/tests/lists.rs`, `crates/bower-ui/src/hints.rs`, `crates/bower-ui/src/pane.rs` | test: `cargo test -p bower-ui && cargo clippy -p bower-ui --all-targets -- -D warnings` | commit: `refactor(ui): clear medium-tier helper findings`
  - Why: R-147, R-148, R-149, D-142
  - Context: Design "Current state" medium findings and "Approach" step 13. The medium findings are the two `Root` impl blocks in `root/list.rs` and `root/tick.rs`, `hints::rows` with 6 parameters, and `RowSource::new` with 6 parameters.
  - Steps:
    1. Split the first `impl Root` in `root/list.rs` into smaller impl blocks or freed helper functions. Keep every method behavior equal.
    2. Split the `impl Root` in `root/tick.rs` into smaller impl blocks or freed helper functions. Keep task polling equal.
    3. Make `RowInput` public with doc comments on its fields. Change `RowSource::new` to take one `RowInput`. Update `root/model.rs`, `root/tests/lists.rs`, and the pane tests.
    4. Add a public `RowsInput` context with doc comments. Change `hints::rows` to take one `RowsInput`. Update its tests in `hints.rs`.
  - Done when: `cargo test -p bower-ui` and clippy pass, and the four medium findings in these files no longer appear in a fresh codescan.
  - Watch: Preserve list order, task polling, hint row order, and window behavior. Update every caller of the two public signatures.

- [ ] W4-T3 Remove fs medium finding | files: `crates/bower-fs/src/copy_stream.rs` | test: `cargo test -p bower-fs` | commit: `refactor(fs): clear medium-tier copy finding`
  - Why: R-148, R-149, D-142
  - Context: Design "Current state" medium findings and "Approach" step 13. The `move_chunked` function carries the medium parameter finding.
  - Steps:
    1. Add a public `MoveRequest` context with doc comments for the reader, writer, cancel token, progress sink, and remove closure.
    2. Change `move_chunked` to take one `MoveRequest`. Update the test callers in `copy_stream.rs`.
    3. Keep the copy loop, cancel check, and remove timing equal to the current code.
  - Done when: `cargo test -p bower-fs` passes and the `move_chunked` finding no longer appears in a fresh codescan.
  - Watch: A cancelled copy must return the cancel error and must not call `remove`.


## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| W4-T1 | Changed the public `apply_create` and `boot_places` signatures to take one context struct | D-142 allows the change because all workspace callers are updated and this clears the medium parameter findings |
| W4-T1 | Extracted shared helpers for the long undo test and the duplicate command test blocks | This keeps every test name and assertion while removing the medium findings |
| W4-T2 | Changed the public `RowSource::new` and `hints::rows` signatures to take one context struct | D-142 allows the change because all workspace callers are updated and this clears the medium parameter findings |
| W4-T2 | Split the two `Root` impl blocks into smaller blocks | Each block falls below the complexity threshold without behavior change |
| W4-T3 | Changed the public `move_chunked` signature to take one `MoveRequest` | D-142 allows the change because all callers are updated and the cancel and remove behavior stays equal |
