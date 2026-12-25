# fs-hardening: wave 2

Depends on: W1
Delivers: Safe recursive `Local::copy` with metadata preservation and self-copy guard, fixed `Local::stat` relative `link_to`, `CrossDevice`-only `move_item`, cross-device `backup_target`, unresolved-`Ask` guard, multi-source `Compress` batching, and elevated helper `EXDEV` fallbacks.
Shared interfaces: `ErrorKind::CrossDevice` and `archive::extract_with`/`compress_with` from W1.

- [x] W2-T1 Harden `Local::copy`, `Local::stat`, and `EXDEV` mapping | files: crates/bower-fs/src/local.rs, crates/bower-fs/tests/local_read.rs | test: cargo test -p bower-fs -- local | commit: fix(fs): recursive Local::copy, self-copy guard, EXDEV, and stat link_to
  - Why: R-1, R-2, R-3, R-9, N-2, AG-1, A-5
  - Context: Read `crates/bower-fs/src/local.rs` (L45-230, L285-380). `Local::stat` currently calls `link_of(&meta, &at.path, &at.path)` instead of passing `at.path.parent()`. `Local::copy` currently only opens a file with `File::open`/`File::create`. `fail` maps all non-NotFound/Denied errors to `ErrorKind::Io`.
  - Steps:
    1. In `local::fail`, map `std::io::ErrorKind::CrossesDevices` (and raw OS error `18` / `EXDEV`) to `ErrorKind::CrossDevice`.
    2. In `Local::stat`, pass `at.path.parent().unwrap_or(Path::new("/"))` as the `base` argument to `link_of(&meta, &at.path, base)`.
    3. In `Local::copy`, reject self-copy (`from == to` after normalizing/canonicalizing parent) and copy-of-dir-into-itself (`to` starts with canonical `from`) with `ErrorKind::Conflict` before opening any file.
    4. Inspect `fs::symlink_metadata(&from.path)` in `Local::copy`:
       - Symlink: `fs::read_link` + `std::os::unix::fs::symlink` at `to.path` (do not dereference).
       - Regular file: stream via `copy_chunked`, apply `set_permissions` and `set_times` (atime/mtime from metadata); on error or cancel, remove partial `to.path` before returning.
       - Directory: create `to.path` (tracking newly created root for cleanup on error/cancel), recursively copy all entries preserving symlinks, file perms/times, and applying dir perms/times on unwind (so read-only dirs still accept their children before chmod).
    5. Add tests in `crates/bower-fs/src/local.rs` or `crates/bower-fs/tests/local_read.rs` covering: recursive dir copy (nested dirs + files + symlinks), mode (`0o755`) and mtime preservation, self-copy rejection leaving source intact, dir-into-self rejection, cancel cleanup removing partial file, and `Local::stat` relative `link_to` resolving against parent dir.
  - Done when: `cargo test -p bower-fs` passes with all new `Local::copy` and `Local::stat` tests.
  - Watch: Apply directory permissions *after* populating children (unwind order), otherwise copying a `0o555` read-only directory will fail when creating files inside it.

- [x] W2-T2 Harden `backup_target`, `move_item`, `Ask` guard, and multi-source `Compress` | files: crates/bower-core/src/plan.rs, crates/bower-core/src/task.rs | test: cargo test -p bower-core -- plan task | commit: fix(core): EXDEV backup/move, Ask guard, and multi-source compress
  - Why: R-3, R-4, R-5, R-6, R-7, AG-2
  - Context: Read `crates/bower-core/src/plan.rs` (L180-245) and `crates/bower-core/src/task.rs` (L840-910, L1030-1215). `backup_target` calls `storage.rename` directly (fails on `EXDEV`). `move_item` falls back on any `ErrorKind::Io`. `run_item` executes `ConflictPolicy::Ask` without backup and runs `archive::compress` once per item onto the same target archive.
  - Steps:
    1. In `plan::backup_target`, if `storage.rename(&item.to, &backup)` returns `Err(e)` with `e.kind == ErrorKind::CrossDevice`, fall back to `storage.copy(&item.to, &backup, Progress::noop(), &CancelToken::new())?` followed by `storage.remove(&item.to)?`.
    2. In `task::move_item`, restrict the copy+remove fallback to `Err(error) if error.kind == ErrorKind::CrossDevice` (audit and update any fake-storage tests in `task.rs` that returned `ErrorKind::Io` to simulate cross-device rename).
    3. In `task::run_item` (or `run_plan_items`), reject any item with `item.policy == ConflictPolicy::Ask` with `ErrorKind::Conflict` so unresolved `Ask` items can never overwrite without backup.
    4. Wire `PlanKind::Extract` to `bower_fs::archive::extract_with(&item.from, &item.to, bower_fs::archive::ARCHIVE_EXTRACT_MAX_BYTES, sink, run.token)`.
    5. Handle `PlanKind::Compress` in `run_plan_items` as a single archive write when items share the same `to` archive path, collecting all `item.from` paths and calling `bower_fs::archive::compress_with(&archive, &sources, sink, run.token)` once so multi-file compression includes every source.
    6. Add unit tests in `plan.rs` and `task.rs` for: `backup_target` `CrossDevice` fallback, `move_item` rejecting non-`CrossDevice` `Io` error without deleting source, `TaskEngine` rejecting `ConflictPolicy::Ask`, and multi-file `PlanKind::Compress` containing all sources.
  - Done when: `cargo test -p bower-core` passes with all new plan and task tests.
  - Watch: Preserve journal recording for `PlanKind::Compress` (record the created archive target once) and verify `task.rs` undo/redo tests still pass.

- [ ] W2-T3 Add `EXDEV` mapping and fallback in elevated helper `prepare_target` and `trash_one` | files: crates/bower/src/main.rs | test: cargo test -p bower | commit: fix(bower): handle EXDEV in elevated backup and trash helpers
  - Why: R-5, D-1
  - Context: Read `crates/bower/src/main.rs` around `prepare_target` (L875-905), `trash_one` (L1005-1045), `bower_fs::extract`/`compress` calls (L1245-1292), and `io_error_at` (L1295-1305).
  - Steps:
    1. In `io_error_at`, map `std::io::ErrorKind::CrossesDevices` (and raw `EXDEV`) to `ErrorKind::CrossDevice`.
    2. Add a small helper `move_local_exdev(from: &Location, to: &Location) -> FsResult<()>` using `Local::new().rename`, falling back on `ErrorKind::CrossDevice` to `Local::new().copy(..., Progress::noop(), &CancelToken::new())` + `Local::new().remove(from)`.
    3. Use `move_local_exdev` in `prepare_target` (when moving target to undo backup) and `trash_one` (when moving entry into user trash `files/`), and ensure rollback in `trash_one` if writing `.trashinfo` fails.
    4. Add unit tests in `crates/bower/src/main.rs` verifying `io_error_at` maps `EXDEV` to `ErrorKind::CrossDevice` and `move_local_exdev` handles both same-device and fallback paths.
  - Done when: `cargo test -p bower` passes.
  - Watch: `trash_one` runs as root via `pkexec`; keep `chown_new_path` on the newly written `.trashinfo` and copied/moved trash entry if `owner` is `Some`.

## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| W2-T1 | Kept the `Storage::copy` trait signature | The five-argument method is the public storage contract. Codescan parameter-count reports it. |
| W2-T1 | Left the duplicate `check_cancel` helper in `local.rs` | The matching helper is in `router.rs`, outside this task file scope. |
| W2-T2 | Kept the existing `backup_target` and `move_item` signatures | These are the public plan and task helpers. Codescan parameter-count reports them after body edits. |
| W2-T2 | Placed the cross-device backup test in `task.rs` | The shared `FaultyRenameStorage` wrapper avoids a second full `Storage` test double in `plan.rs`. Codescan reports the moved test copy signatures in `task.rs`. |
