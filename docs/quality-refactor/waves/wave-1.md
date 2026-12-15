# quality-refactor: wave 1

Depends on: none
Delivers: Command and root modules split with stable public paths, and shared pure helpers ready for call-site updates.
Shared interfaces: design "Approach" steps 1 to 3, the module trees, and "Data and interfaces". Decisions D-135, D-136, D-141.

- [x] W1-T1 Split `commands.rs` into submodules | files: `crates/bower-core/src/commands.rs`, `crates/bower-core/src/commands/**` | test: `cargo test -p bower-core --lib` | commit: `refactor(core): split command module`
  - Why: R-145, R-147, R-149, D-135, D-136
  - Context: `crates/bower-core/src/commands.rs`, design "Approach" step 2 and "Current state". Read the public exports in `crates/bower-core/src/lib.rs`, the callers in `catalog.rs`, `preview.rs`, and `tests/registry.rs`.
  - Steps:
    1. Convert `commands.rs` to `commands/mod.rs` with the module tree in design "Approach" step 2.
    2. Move each command and its matching tests into the named submodule.
    3. Re-export all public and `pub(crate)` items that `preview.rs`, `catalog.rs`, and tests call.
    4. Keep every `*_commands()` builder order equal to `catalog.rs`.
  - Done when: `commands.rs` no longer exists, `cargo test -p bower-core --lib` passes, and `cargo test -p bower-core --test registry --test archive` passes.
  - Watch: `preview.rs` calls `cursor_entry`, `in_archive`, `move_pane`, `root_mode_pane`, `user_can_read`, and `extract_target`. Keep those returns and visibility.

- [x] W1-T2 Split `root.rs` into submodules | files: `crates/bower-ui/src/root.rs`, `crates/bower-ui/src/root/**` | test: `cargo test -p bower-ui && cargo check -p bower` | commit: `refactor(ui): split root view module`
  - Why: R-146, R-147, R-149, D-135, D-136
  - Context: `crates/bower-ui/src/root.rs`, design "Approach" step 3 and "Current state". Read the external users in `crates/bower/src/main.rs` and `crates/bower-ui/tests/perf.rs`.
  - Steps:
    1. Convert `root.rs` to `root/mod.rs` with the module tree in design "Approach" step 3.
    2. Keep the `Root` fields in `mod.rs` for this wave, because tests write private fields.
    3. Move the public items and re-export them from `root/mod.rs`.
    4. Set `pub(super)` on child methods that the parent module calls.
    5. Split the tests into `root/tests/` by concern with no assertion loss.
  - Done when: `root.rs` no longer exists, `cargo test -p bower-ui` passes, `cargo check -p bower` passes, and `cargo test -p bower-ui --test perf` passes.
  - Watch: Preserve list entity identity, next-frame scheduling, focus order, notice text, and `BOWER_KEY_LOG` output. Keep root mode channels and generation checks.

- [x] W1-T3 Add shared time and path helpers | files: `crates/bower-shared/src/{lib,paths,time}.rs`, `crates/bower-fs/src/{lib,wire}.rs` | test: `cargo test -p bower-shared -p bower-fs` | commit: `refactor(shared): add shared time and path helpers`
  - Why: R-147, D-141, C-27
  - Context: Design "Approach" steps 5 and 6. Read `mtime_ns` in `crates/bower-core/src/{task,undo}.rs`, `wire_to_time` in `crates/bower-fs/src/elevated.rs`, `wire_time` in `crates/bower/src/main.rs`, and the XDG state helpers in `main.rs`, `undo.rs`, `crash.rs`, and `session.rs`.
  - Steps:
    1. Add `bower_shared::time::mtime_ns` with the same signature and behavior.
    2. Add one XDG state directory helper to `bower_shared::paths`.
    3. Add one fallible time wire conversion to `bower_fs::wire` and export it from the crate root.
    4. Add unit tests for the three helpers.
    5. Do not update other call sites in this wave.
  - Done when: `cargo test -p bower-shared -p bower-fs` passes and the layer test passes.
  - Watch: `bower-shared` holds no file system call. Keep wire value order unchanged and add no dependency.

## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| W1-T1 | Kept test-only re-exports under `#[cfg(test)]` and kept `extract_target` crate-visible with `#[allow(unused_imports)]` | Preserves test and preview access without widening the public API |
| W1-T1 | Added `commands/test_support.rs` in this task | Moving the command tests needs the shared fixture module at once |
| W1-T3 | Named the helpers `bower_shared::time::mtime_ns`, `bower_shared::paths::state_home`, and `bower_fs::wire::wire_to_time` | The names match their call sites and keep the pure helpers in the lowest crate |
