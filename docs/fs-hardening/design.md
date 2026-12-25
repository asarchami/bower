# fs-hardening: design

This feature hardens existing filesystem, archive, symlink, opener, and clipboard-process code across `bower-shared`, `bower-fs`, `bower-core`, and `bower`. It adds no new UI overlay or crate dependency; it fixes unsafe defaults, adds cancellation/cleanup/EXDEV guards, and closes broken command paths.

## Current state

- `crates/bower-shared/src/error.rs`: `ErrorKind` has `NotFound`, `Denied`, `NotSupported`, `Io`, `Conflict`, `Parse`, `Cancelled` — no distinct `CrossDevice` (`EXDEV`) variant. Exhaustive `match` blocks exist in `error.rs:32-40`, `crates/bower-fs/src/elevated.rs:271-281` (`error_kind_to_u8`; inverse `error_kind_from_u8` at L284-295), and `crates/bower-fs/src/ssh/backend.rs:1468-1477` (`bower_to_io`).
- `crates/bower-fs/src/local.rs`:
  - `Local::stat` (L55-61) passes `&at.path` as base to `link_of`, producing `/dir/link/target` for relative symlinks.
  - `Local::copy` (L150-161) only opens a file (`File::open` + `File::create`), failing on directories (`EISDIR`), truncating on `from == to`, dropping mode/times, and leaving partial files on cancel.
  - `fail` (L215-221) maps `EXDEV` to generic `ErrorKind::Io`.
- `crates/bower-fs/src/archive.rs`:
  - `extract` / `compress` (L62-88) take no `CancelToken` or `Progress`.
  - `extract_entry` (L155-166) has no symlink-component check, no uncompressed byte cap, and drops Unix perms.
  - `extract_tar` (L180-194) treats symlinks/hardlinks as regular files.
  - `collect` (L261-303) calls `walk(source, WalkOptions::default())` where `WalkOptions::default().max_depth == 8` (`crates/bower-fs/src/walk.rs:14-19`), silently dropping deeper files.
- `crates/bower-core/src/plan.rs`: `backup_target` (L185-209) calls `storage.rename` into `$XDG_STATE_HOME/bower/undo/backup/<id>/`, failing with `EXDEV` across mounts.
- `crates/bower-core/src/task.rs`: `move_item` (L1201-1214) falls back to copy+remove on *any* `ErrorKind::Io`. `needs_backup` (L1049) ignores `ConflictPolicy::Ask`. `PlanKind::Compress` (L1167-1172) runs `archive::compress` once per `PlanItem` onto the same target archive, overwriting it so only the last marked item survives.
- `crates/bower-core/src/commands/common.rs` & `crates/bower-ui/src/root/drag.rs`: `conflict_policy_of` (`common.rs:293`) and duplicate `conflict_policy` (`root/drag.rs:832`) return `ConflictPolicy::Ask` for `"ask each"`, letting unresolved `Ask` items reach `TaskEngine`. `submit_remote_paste` (`common.rs:384-413`) passes `ConflictPolicy::Ask` directly to background `build_plan`.
- `crates/bower-core/src/commands/file_cmds.rs`, `nav_cmds.rs`, & `operation_cmds.rs`:
  - `extract_items`, `extract_archive`, `compress_items` hardcode `ConflictPolicy::Replace` with no existence check.
  - `enter_pane` (`nav_cmds.rs:334-336`) routes all `Kind::Symlink` to `move_pane`, failing with `ENOTDIR` on file symlinks.
  - `open_entry` (`nav_cmds.rs:212-223`) rejects any path containing `'`.
  - `relative_link_target` (`operation_cmds.rs:313-325`) explicitly works around the `Local::stat` relative `link_to` bug and must be updated when `Local::stat` is fixed.
- `crates/bower-core/src/commands/create_cmds.rs`: `FileOpenWith::run` (L222-236) ignores `cx.answer` and always returns `Outcome::NeedsInput`. `opener_action` (L243-253) substitutes unquoted `{path}`.
- `crates/bower-core/src/process.rs`: `run_feed` / `run_read` (L74-109) call `child.wait()` / `.output()` with no timeout.
- `crates/bower/src/main.rs`: elevated `prepare_target` (L883-893) and `trash_one` (L1020-1035) use `rename` into backup/home trash, failing on `EXDEV`; `io_error_at` (L1295-1301) maps `EXDEV` to `ErrorKind::Io`.

## Approach

1. **Cross-device error kind** (`bower-shared/src/error.rs`, `bower-fs/src/local.rs`): Add `ErrorKind::CrossDevice` and map `io::ErrorKind::CrossesDevices` (raw `libc::EXDEV` / `ErrorKind::CrossesDevices`) in `local::fail`.
2. **Safe `Local::copy` & `move_item`** (`bower-fs/src/local.rs`, `bower-core/src/task.rs`):
   - Canonicalize parent paths to reject `from == to` and `to` inside `from` (`R-2`).
   - Inspect `fs::symlink_metadata(&from.path)`:
     - Symlink: read link target and recreate via `std::os::unix::fs::symlink` (`R-1`, `A-5`).
     - Regular file: stream via `copy_chunked`, apply `set_permissions` + `set_times`; on error/cancel remove the partial target file (`R-1`).
     - Directory: create target dir, walk recursively (unbounded depth), copy each child with cancel/progress checks, apply dir perms/times on unwind; on error/cancel remove the newly created target subtree (`R-1`).
   - Restrict `move_item` fallback in `task.rs` to `ErrorKind::CrossDevice` (`R-3`).
3. **Conflict & cross-device backup safety** (`bower-core/src/plan.rs`, `task.rs`, `commands/common.rs`, `bower/src/main.rs`):
   - Reject `ConflictPolicy::Ask` in `TaskEngine::run_item` as a defensive guard (`R-4`).
   - Remove `"ask each"` from `conflict_policy_of` (`A-3`); accept `replace`, `keep both`, `skip`.
   - For remote paste (`submit_remote_paste`), pass `ConflictPolicy::KeepBoth` for `Copy` and check conflicts / resolve policy before submission for `Move` (`R-4`).
   - In `backup_target`, if `storage.rename` returns `ErrorKind::CrossDevice`, fall back to `storage.copy` + `storage.remove` (`R-5`). Apply the same `EXDEV` copy+remove fallback in elevated `trash_one` (`bower/src/main.rs`).
4. **Archive safety & cancellation** (`bower-fs/src/archive.rs`, `bower-core/src/task.rs`, `commands/file_cmds.rs`, `nav_cmds.rs`):
   - Add `extract_with(archive, target, max_bytes, progress, cancel)` and `compress_with(archive, sources, progress, cancel)` (keep `extract`/`compress` wrappers for compatibility) (`R-6`, `R-7`).
   - In `collect`, walk with `WalkOptions { max_depth: usize::MAX, .. }` and preserve symlinks (`R-6`).
   - In `extract_entry` / `extract_tar` / `extract_zip`:
     - Verify no ancestor component under `target` is a pre-existing symlink before creating/opening (`R-7`, `AG-4`).
     - Enforce cumulative uncompressed byte budget (`ARCHIVE_EXTRACT_MAX_BYTES = 4 GiB`, `A-2`); track bytes via `copy_chunked` with `cancel` and `progress`.
     - Restore Unix mode bits (masked to `0o7777` without setuid/setgid `0o0777` for safety) on extracted files/dirs.
     - For tar symlinks, validate resolved link target stays within `target` before creating; reject escaping links (`R-7`, `AG-4`).
     - On error or cancel, remove newly created partial file/archive (`R-8`).
   - In `TaskEngine`, execute `PlanKind::Compress` as one combined `archive::compress_with(&archive, &all_sources, ...)` call across all items sharing the target archive so multi-file compression includes every source (`R-6`).
   - In `extract_items`, `extract_archive`, and `compress_items`, check target existence and prompt (`replace`/`keep both`/`skip`) when it exists (`R-8`, `A-6`).
5. **Symlinks, `file:open-with`, and single-quote opener** (`bower-fs/src/local.rs`, `bower-core/src/commands/nav_cmds.rs`, `operation_cmds.rs`, `create_cmds.rs`):
   - In `Local::stat`, pass `at.path.parent().unwrap_or(Path::new("/"))` to `link_of` (`R-9`), and update `relative_link_target` in `operation_cmds.rs` so `pane:follow-link` works with the corrected parent-relative `link_to` (no longer stripping `&link.path`).
   - In `enter_pane`, for `Kind::Symlink`, resolve the symlink chain via `cx.storage.stat` following `entry.link_to` (bounded to 16 hops to detect loops — requires zero changes to `Storage` trait or test fakes): enter if target is `Kind::Dir`, open as file if target is `Kind::File`, reject with `"broken symlink"` if missing or looped (`R-9`, `D-3`).
   - In `open_entry` (`nav_cmds.rs`), replace `shell_path` with proper POSIX single-quote escaping (`'a'\''b'`) and remove the `if path.contains('\'')` rejection (`R-11`, `AG-3`).
   - In `FileOpenWith::run` (`create_cmds.rs`), read `cx.ask("Open with", "")?`, split/validate the program token, and set `cx.state.open_request` using `ProcessSpec { program: "sh", args: ["-c", "<cmd> \"$1\"", "sh", path], .. }` (or direct `program` + `[path]` when no shell args) so `path` is never shell-interpolated (`R-10`, `AG-3`). Quote `{path}` in `opener_action` with the same POSIX helper.
6. **Non-blocking clipboard process timeout** (`bower-core/src/process.rs`):
   - Add `run_feed_timeout` and `run_read_timeout` (default `Duration::from_secs(2)`, `A-4`) using a bounded poll loop (`try_wait` + reader thread with channel `recv_timeout`), killing and reaping the child on timeout and returning `io::ErrorKind::TimedOut` (`R-12`, `N-3`).

## Components

| Component | Responsibility | New / changed | Serves |
| --- | --- | --- | --- |
| `crates/bower-shared/src/error.rs` | Add `ErrorKind::CrossDevice` | changed | R-3, R-5 |
| `crates/bower-fs/src/local.rs` | Recursive/metadata/symlink `copy`, self-copy guard, `stat` base fix, `EXDEV` mapping | changed | R-1, R-2, R-3, R-9 |
| `crates/bower-fs/src/archive.rs` | Unbounded `collect`, `extract_with`/`compress_with`, zip-bomb cap, symlink check, perms, cancel | changed | R-6, R-7, R-8 |
| `crates/bower-core/src/plan.rs` | `EXDEV` fallback in `backup_target` | changed | R-5 |
| `crates/bower-core/src/task.rs` | `CrossDevice`-only fallback in `move_item`, reject unresolved `Ask`, wire `archive::*_with` | changed | R-3, R-4, R-6, R-7 |
| `crates/bower-core/src/commands/common.rs` | Remove `"ask each"`, resolve remote conflict policy | changed | R-4 |
| `crates/bower-core/src/commands/file_cmds.rs` | Target conflict check in `extract_items` / `compress_items` | changed | R-8 |
| `crates/bower-core/src/commands/nav_cmds.rs` | Symlink-to-file `enter_pane`, POSIX `shell_path`, extract conflict check | changed | R-8, R-9, R-11 |
| `crates/bower-core/src/commands/create_cmds.rs` | Wire `cx.ask` in `FileOpenWith`, safe `ProcessSpec`, quote `opener_action` | changed | R-10 |
| `crates/bower-core/src/process.rs` | 2 s timeout + child kill in `run_feed` / `run_read` | changed | R-12 |
| `crates/bower/src/main.rs` | `EXDEV` fallback in elevated `trash_one` | changed | R-5 |

## Data and interfaces

Shared across waves (land in W1):

```rust
// crates/bower-shared/src/error.rs
pub enum ErrorKind {
    NotFound,
    Denied,
    Io,
    CrossDevice, // NEW: maps OS EXDEV
    Cancelled,
    NotSupported,
}

// crates/bower-fs/src/archive.rs
pub const ARCHIVE_EXTRACT_MAX_BYTES: u64 = 4 * 1024 * 1024 * 1024;

pub fn extract_with(
    archive: &Location,
    target: &Location,
    max_bytes: u64,
    progress: Progress,
    cancel: &CancelToken,
) -> Result<usize>;

pub fn compress_with(
    archive: &Location,
    sources: &[Location],
    progress: Progress,
    cancel: &CancelToken,
) -> Result<usize>;

// crates/bower-core/src/process.rs
pub const CLIPBOARD_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(2);
pub fn run_feed_timeout(program: &str, args: &[&str], input: &[u8], timeout: Duration) -> io::Result<()>;
pub fn run_read_timeout(program: &str, args: &[&str], timeout: Duration) -> io::Result<Vec<u8>>;
```

## Edge cases and errors

| Case | Behaviour | Serves |
| --- | --- | --- |
| `Local::copy(a, a)` or `Local::copy(dir, dir/sub)` | Rejected before any write; source untouched | R-2, AG-1 |
| Broken symlink pressed with `Enter` | Rejected with clear `"broken symlink"` message; pane stays put | R-9 |
| Tar archive contains `../escape` or symlink pointing outside target | Rejected with `ErrorKind::Denied`; no file written outside target | R-7, AG-4 |
| Pre-existing symlink inside extraction target directory | Rejected with `ErrorKind::Denied` before opening | R-7, AG-4 |
| Zip bomb exceeds `max_bytes` | Aborts mid-stream, removes partial output, returns `ErrorKind::Denied` | R-7 |
| Cancel during multi-file directory copy or archive extract | Stops at next 64 KiB chunk, removes partial target, returns `ErrorKind::Cancelled` | R-1, R-7, N-2 |
| Filename with `'`, `"`, `$()`, spaces in `open_entry` or `file:open-with` | Safely escaped / passed as `$1`; never executed by shell | R-10, R-11, AG-3 |
| `wl-paste` hangs with no clipboard owner response | Child killed after 2 s, returns `TimedOut`, UI stays responsive | R-12, N-3 |

## Mouse support

This feature introduces no new UI surface or overlay (per `NG-1`). Existing pointer surfaces retain their current bindings and gain the hardened behaviour automatically:

| Surface | Left | Right | Double | Wheel | Drag |
| --- | --- | --- | --- | --- | --- |
| Pane row (symlink-to-file) | Focus + select (unchanged) | Context menu (unchanged) | Calls `pane:enter` → now opens target file instead of failing `ENOTDIR` (R-9) | Scroll (unchanged) | Internal drag (unchanged) |
| Pane context menu (`Open with`) | Calls `file:open-with` → now launches entered command instead of looping (R-10) | — | — | — | — |

## Decisions

| ID | Decision | Why | Rejected | Serves |
| --- | --- | --- | --- | --- |
| D-1 | Add `ErrorKind::CrossDevice` instead of matching raw errno strings | Type-safe, works across `Local`, `Elevated`, and tests without string parsing | Inspecting `error.message.contains("Invalid cross-device")` (locale-dependent, fragile) | R-3, R-5 |
| D-2 | Strip setuid/setgid bits (`mode & 0o0777`) when restoring archive permissions | Preserves executable bits (`+x`) without introducing privilege-escalation hazards from untrusted archives | Restoring raw `0o7777` mode bits | R-7 |
| D-3 | Use `Storage::stat` on resolved target (or `local::is_dir_following`) for symlink `Enter` | Keeps `bower-core` free of direct `std::fs` calls (C-3) | Calling `std::fs::metadata` directly in `nav_cmds.rs` | R-9, C-3 |
| D-4 | Pass path as positional `$1` in `file:open-with` (`sh -c '<cmd> "$1"' sh <path>`) | Supports user flags like `code --wait` while preventing filename shell injection | Raw string substitution `{path}` | R-10, AG-3 |
| D-5 | Bounded `try_wait` + reader thread with `recv_timeout` for `run_feed`/`run_read` | Zero new dependencies (C-2), guarantees child is killed and reaped on timeout | Adding `wait-timeout` crate | R-12, C-2 |

## Testing

| Requirement | How it is proven | Command or check |
| --- | --- | --- |
| R-1, R-2, R-9 | Unit/integration tests in `bower-fs` (`local.rs`): dir copy, perms/times, symlink copy, self-copy, subdir-copy, cancel cleanup, relative `stat` `link_to` | `cargo test -p bower-fs` |
| R-6, R-7 | Unit/integration tests in `bower-fs` (`archive.rs`): depth > 8 compress, perms restore, tar symlink escape, pre-existing symlink, zip-bomb cap, cancel cleanup | `cargo test -p bower-fs -- archive` |
| R-3, R-4, R-5, R-8, R-9, R-10, R-11 | Unit tests in `bower-core`: `EXDEV`-only fallback, unresolved `Ask` rejected, `backup_target` EXDEV fallback, symlink-to-file `Enter`, `file:open-with` answer dispatch, `O'Reilly.pdf` open, extract/compress conflict | `cargo test -p bower-core` |
| R-12, N-3 | Unit test in `bower-core` (`process.rs`) with `sleep 10` mock child and 100 ms timeout | `cargo test -p bower-core -- process` |
| R-5 (elevated) | Unit test in `bower` for `trash_one` cross-device helper | `cargo test -p bower` |
| Pointer parity (R-9, R-10) | Existing pointer dispatch tests + symlink double-click & `Open with` submit test in `bower-ui` | `cargo test -p bower-ui` |
| N-1 | Full workspace gate | `cargo test --workspace && cargo clippy --workspace --all-targets -- -D warnings && cargo fmt --all -- --check` |

## Risks

| Risk | Mitigation |
| --- | --- |
| Existing tests expect `Local::copy` or `move_item` to trigger fallback on generic `ErrorKind::Io` | Audit all `move_item` / `Storage` fake tests in `bower-core` and update mock `rename` to return `ErrorKind::CrossDevice` where cross-device move is tested. |
| Directory copy cleanup on cancel could delete pre-existing destination files if merging | Only remove files/dirs created by this copy (or reject/backup existing target before starting, per `R-4`). |
| `FileOpenWith` with `{path}` placeholder vs implicit `"$1"` | If user input contains `{path}`, substitute POSIX-quoted path; otherwise append `"$1"` with positional arg. |

## Wave order

W1 → W2 → W3 → W4.
- **W1** lands shared interfaces with zero file overlap: `ErrorKind::CrossDevice` (plus exhaustive matches in `elevated.rs` and `ssh/backend.rs`), `archive::extract_with`/`compress_with`, and `process` timeouts.
- **W2** builds on W1 to harden `Local::copy`/`stat` (`local.rs`), `plan.rs` + `task.rs` (EXDEV backup/move, unresolved `Ask` guard, multi-source `Compress`), and elevated `prepare_target`/`trash_one` (`bower/src/main.rs`).
- **W3** builds on W2 to fix `commands/common.rs`, `file_cmds.rs`, `nav_cmds.rs` + `operation_cmds.rs`, and `create_cmds.rs` in parallel with disjoint files.
- **W4** removes the duplicate `"ask each"` parser in `bower-ui/src/root/drag.rs`, adds pointer parity tests for symlink double-click and `Open with`, and runs the full workspace verification gate (`N-1`).
