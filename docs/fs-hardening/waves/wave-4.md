# fs-hardening: wave 4

Depends on: W3
Delivers: Duplicate `"ask each"` parser removed from `bower-ui`, pointer parity tests for symlink-to-file double-click and `Open with` menu submit, and full workspace verification gate passing.
Shared interfaces: W1–W3 complete.

- [x] W4-T1 Sync `bower-ui` drag conflict parser and add pointer parity tests | files: crates/bower-ui/src/root/drag.rs, crates/bower-ui/src/root/tests/menu.rs | test: cargo test -p bower-ui | commit: test(ui): sync drag conflict policy and add symlink/open-with pointer tests
  - Why: R-4, R-9, R-10, A-3
  - Context: Read `crates/bower-ui/src/root/drag.rs` (L825-840), `crates/bower-ui/src/root/list.rs` (L345-355), and `crates/bower-ui/src/root/tests/menu.rs` (L300-345). `drag.rs::conflict_policy` duplicates `common.rs::conflict_policy_of` and still accepts `"ask each"`.
  - Steps:
    1. Remove the `"ask each" | "ask-each"` arm from `conflict_policy` in `crates/bower-ui/src/root/drag.rs` (update any unit test expecting `Some(ConflictPolicy::Ask)` to expect `None`).
    2. Add a pointer test in `crates/bower-ui/src/root/tests/` verifying double-clicking a symlink-to-file row dispatches `pane:enter` and populates `open_request` instead of failing `ENOTDIR`.
    3. Add a pointer test verifying clicking `Open with` in the pane context menu opens the input prompt and submitting a program name populates `open_request` and closes the prompt (no infinite loop).
  - Done when: `cargo test -p bower-ui` passes with the new pointer tests.
  - Watch: Do not spawn real external processes in UI tests; inspect `state.open_request` or test harness hooks.

- [x] W4-T2 Run full workspace verification gate and mark `fs-hardening` done | files: docs/fs-hardening/requirements.md, docs/fs-hardening/tasks.md, docs/README.md | test: cargo test --workspace && cargo clippy --workspace --all-targets -- -D warnings && cargo fmt --all -- --check && cargo deny check | commit: docs(fs-hardening): mark feature done after full gate
  - Why: N-1, C-1
  - Context: Read `docs/fs-hardening/requirements.md`, `docs/fs-hardening/tasks.md`, and `docs/README.md`.
  - Steps:
    1. Run `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --all -- --check`, and `cargo deny check`. Fix any warnings or formatting drift before proceeding.
    2. Verify every task in `waves/wave-{1,2,3,4}.md` is checked `[x]` and update wave counts in `docs/fs-hardening/tasks.md`.
    3. Update status from `planned` to `done` in `docs/fs-hardening/requirements.md` and `docs/README.md`.
  - Done when: All four verification commands exit 0 and every checklist item in `docs/fs-hardening/` is checked.
  - Watch: Only flip status to `done` after all commands pass in the current session.

## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| W4-T1 | Set `Ask` to `Replace` only for a drop with no existing target | `plan_for` builds an `Ask` plan, and the W2 task engine guard rejects unresolved `Ask`. A free target needs no conflict question. |
| W4-T1 | Added the pointer tests to `crates/bower-ui/src/root/tests/menu.rs` | The pane context menu tests live in that file. A spy command records `open_request` so no child process starts. |
| W4-T1 | Kept the existing `Root` complexity | `Root` held cyclomatic complexity 84 before this task. The task adds a helper outside the impl block. |
