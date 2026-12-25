# fs-hardening: wave 1

Depends on: none
Delivers: `ErrorKind::CrossDevice` wired across shared/elevated/SSH error mappers, hardened cancellable archive extract/compress with zip-bomb and symlink guards, and bounded-timeout `process::run_feed`/`run_read`.
Shared interfaces: `design.md` Data and interfaces (`ErrorKind::CrossDevice`, `ARCHIVE_EXTRACT_MAX_BYTES`, `archive::extract_with`, `archive::compress_with`, `CLIPBOARD_TIMEOUT`, `process::run_feed_timeout`, `process::run_read_timeout`).

- [x] W1-T1 Add `ErrorKind::CrossDevice` and update exhaustive error mappers | files: crates/bower-shared/src/error.rs, crates/bower-fs/src/elevated.rs, crates/bower-fs/src/ssh/backend.rs | test: cargo test -p bower-shared -p bower-fs -- error | commit: feat(shared): add ErrorKind::CrossDevice for EXDEV mapping
  - Why: R-3, R-5, D-1
  - Context: Read `crates/bower-shared/src/error.rs` (L11-45, L102-113), `crates/bower-fs/src/elevated.rs` (L271-295: `error_kind_to_u8` and `error_kind_from_u8`), and `crates/bower-fs/src/ssh/backend.rs` (L1468-1490: `bower_to_io`, `io_to_bower`).
  - Steps:
    1. Add `CrossDevice` variant to `ErrorKind` in `crates/bower-shared/src/error.rs` with label `"cross-device"` and map `std::io::ErrorKind::CrossesDevices` (plus raw `libc::EXDEV` / `18` fallback if needed) in `From<std::io::Error> for BowerError`.
    2. Update `error_kind_to_u8` and `error_kind_from_u8` in `crates/bower-fs/src/elevated.rs` with a new wire tag for `ErrorKind::CrossDevice` so elevated helper errors round-trip without downgrading to `Io`.
    3. Update `bower_to_io` and `io_to_bower` in `crates/bower-fs/src/ssh/backend.rs` to handle `ErrorKind::CrossDevice` and `io::ErrorKind::CrossesDevices`.
    4. Add unit tests verifying `CrossDevice` display label, `From<io::Error>` mapping, and elevated `error_kind_to_u8`/`error_kind_from_u8` round-trip.
  - Done when: `cargo test -p bower-shared -p bower-fs` compiles cleanly and passes with `CrossDevice` round-trip tests.
  - Watch: `error_kind_from_u8` has a wildcard `_ => ErrorKind::Io` arm that will not fail to compile if missed — update both `to_u8` and `from_u8` together.

- [x] W1-T2 Harden `archive::extract_with` and `archive::compress_with` | files: crates/bower-fs/src/archive.rs | test: cargo test -p bower-fs -- archive | commit: fix(fs): harden archive extract and compress with guards and cancel
  - Why: R-6, R-7, R-8, N-2, AG-4, A-2, D-2
  - Context: Read `crates/bower-fs/src/archive.rs` (L50-340), `crates/bower-fs/src/walk.rs` (L1-43), and `crates/bower-fs/src/copy_stream.rs` (`copy_chunked`). Keep existing `extract(archive, target)` and `compress(archive, sources)` public wrappers calling the new `*_with` functions with `ARCHIVE_EXTRACT_MAX_BYTES`, `Progress::noop()`, and `&CancelToken::new()`.
  - Steps:
    1. Export `ARCHIVE_EXTRACT_MAX_BYTES: u64 = 4 * 1024 * 1024 * 1024`, `extract_with(archive, target, max_bytes, progress, cancel)`, and `compress_with(archive, sources, progress, cancel)`.
    2. In `collect`, walk directories with `WalkOptions { max_depth: usize::MAX, max_rows: usize::MAX }` and record symlinks (using `symlink_metadata` instead of `path.is_dir()`) so deep trees and symlinks are not silently dropped.
    3. In `extract_entry` / `extract_zip` / `extract_tar`, check every ancestor component under `target` is not a pre-existing symlink before creating/opening, track cumulative uncompressed bytes against `max_bytes`, stream file bytes through a chunked reader checking `cancel` and reporting `progress`, and restore Unix mode bits masked to `mode & 0o0777` (strip setuid/setgid).
    4. In `extract_tar`, handle `EntryType::Symlink` by validating the resolved target stays inside `target` (reject escaping links with `ErrorKind::Denied`) instead of writing an empty regular file; reject `EntryType::Link` (hardlink) escaping `target`.
    5. On error or cancel during `extract_with` or `compress_with`, remove any partially created output file/archive before returning.
    6. Add tests in `archive.rs` for: depth > 8 compression, Unix executable bit restoration, tar symlink inside vs escaping target, pre-existing intermediate symlink rejection, zip-bomb `max_bytes` abort + cleanup, and cancel mid-extract/compress cleanup.
  - Done when: All new and existing archive tests pass and `collect` no longer uses `WalkOptions::default()`.
  - Watch: Do not delete a pre-existing target directory on extract error; only remove files/directories created by the failed extraction (or the newly created archive file on failed compress).

- [x] W1-T3 Add bounded timeout and child kill to `process::run_feed` and `run_read` | files: crates/bower-core/src/process.rs | test: cargo test -p bower-core -- process | commit: fix(core): enforce timeout and child kill on clipboard process calls
  - Why: R-12, N-3, A-4, D-5, C-2
  - Context: Read `crates/bower-core/src/process.rs` (L55-158) and `crates/bower-core/src/register.rs` (L205-235). `run_feed` and `run_read` are called on the UI thread for `wl-copy`/`wl-paste`.
  - Steps:
    1. Export `pub const CLIPBOARD_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(2);`, `run_feed_timeout`, and `run_read_timeout`.
    2. Implement `run_feed_timeout`: write stdin on a helper thread (or drop stdin after write) and wait for `child.try_wait()` in a short polling loop (e.g. 10 ms sleep) until `timeout` expires; on timeout, `child.kill()`, `child.wait()` (reap), and return `io::Error::new(io::ErrorKind::TimedOut, ...)`.
    3. Implement `run_read_timeout`: drain `child.stdout` on a worker thread sending `Vec<u8>` over an `mpsc` channel, wait with `recv_timeout(timeout)` and `try_wait`; on timeout, `child.kill()`, `child.wait()`, and return `io::ErrorKind::TimedOut`.
    4. Delegate `run_feed` and `run_read` to `*_timeout(..., CLIPBOARD_TIMEOUT)`.
    5. Add unit tests using `sh -c 'sleep 10'` with a 100 ms timeout proving both `run_feed_timeout` and `run_read_timeout` return `TimedOut` well under 1 s and leave no hanging child.
  - Done when: `cargo test -p bower-core -- process` passes including the timeout tests.
  - Watch: Preserve `io::ErrorKind::NotFound` when the program binary does not exist, because `register.rs` treats `NotFound` as a soft fallback to the internal register.

## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| W1-T2 | Kept the five-argument `extract_with` and four-argument `compress_with` signatures | Design Data and interfaces and the W2 callers require these public signatures. Codescan parameter-count reports them. |
