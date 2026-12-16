# search: wave 1

Depends on: none
Delivers: Whole-name wildcard matching and a cancellable raw file listing job.
Shared interfaces: `Data and interfaces` in [design.md](../design.md).

- [x] W1-T1 Add the wildcard name matcher and search perf gate
  - Files: crates/bower-core/src/{search.rs,lib.rs}, crates/bower-core/tests/search_perf.rs
  - Test: `cargo test -p bower-core search && cargo test --release -p bower-core --test search_perf`
  - Commit: `feat(core): add wildcard name matcher`
  - Why: R-203, R-204, N-43, C-37, D-195
  - Context: Read `crates/bower-core/src/search.rs`, `crates/bower-core/src/lib.rs`, and `Data and interfaces` in design.
  - Steps:
    1. Add `NameQuery`, `WildcardToken`, `compile_query`, `match_name`, and `WILDCARD_POINTS`.
    2. Use fuzzy scoring for plain queries and a linear greedy whole-name matcher for wildcards.
    3. Match both sides in lower case. Give wildcard matches score `100` and keep listing order.
    4. Update `search_entries` to compile once and score each entry through `match_name`.
    5. Export the new names from `lib.rs`.
    6. Add wildcard and ranking tests in `search.rs`.
    7. Add `crates/bower-core/tests/search_perf.rs` for 100,000 entries under 16 ms in release.
  - Done when: `cargo test -p bower-core search` passes and the release perf test prints under 16 ms.
  - Watch: Do not change `Glob` or `filter_rows`. Keep wildcard matching linear.

- [x] W1-T2 Add the raw file listing job to the find runner
  - Files: crates/bower-fs/src/{find.rs,lib.rs}
  - Test: `cargo test -p bower-fs find`
  - Commit: `feat(fs): stream raw file listings`
  - Why: R-209, R-210, N-41, C-38, D-206, A-89
  - Context: Read `crates/bower-fs/src/find.rs`, `crates/bower-fs/src/lib.rs`, `crates/bower-fs/src/walk.rs`, and `Data and interfaces` in design.
  - Steps:
    1. Add `FileListJob` and cloneable `ScanCancel`. Export both from `lib.rs`.
    2. Build raw `fd` args with `--type f --hidden --max-depth <depth> --print0`.
    3. Build raw `rg` args with `--files --hidden --max-depth <depth> --null`.
    4. Parse NUL tokens into `Location` values. The fallback walk keeps regular files only.
    5. Resolve engines through `choose` with an executable check and fall back to `Walk`.
    6. Return chunks of at most 512 rows. Kill the child at 100,000 rows or on cancel.
    7. Keep the existing pattern `argv`, `spawn`, `walk_rows`, and tests unchanged.
    8. Add tests for raw args, NUL paths, hidden files, links, depth, chunks, cap, and cancel.
  - Done when: `cargo test -p bower-fs find` passes and the existing find tests still pass.
  - Watch: Do not leave a child process after the row cap or cancel. Do not parse raw output at newlines.

## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| W1-T1 | Changed `NameQuery::Fuzzy` to `NameQuery::Fuzzy(String)` and stored the lower-case query at compile time. | `match_name` needs the query text, and lower-casing once avoids per-entry work in the 100k gate. |
