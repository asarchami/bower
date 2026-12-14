# file-manager: wave 7

Depends on: W6
Delivers: `pkexec` elevation, the hidden helper mode, one retry for the failed items, root mode on a pane, and the root-mode limits.
Shared interfaces: the `Request` and `Reply` frames, `ElevatedStorage`, `pane:elevate`, and the failed-item list from design "Add elevation" and "Add root mode".

- [x] W7-T1 Build the elevated storage | files: `crates/bower-fs/src/{elevated,lib}.rs`, `crates/bower-fs/Cargo.toml` | test: `cargo test -p bower-fs elevated` | commit: `feat(fs): add the elevated storage`
  - Why: R-105 to R-108, R-139, D-84, D-85, D-87, D-121, D-125, D-127, D-128
  - Context: design "Add elevation", the `Request`, `ElevatedOp`, `Reply`, and `WireEntry` types, and D-126.
  - Steps:
    1. Add the frame writer and reader with `postcard` and the `u32` length.
    2. Add `ElevatedStorage`. Start `pkexec <current-exe> __elevated` and pass one request. Kill on the timeout. Add the elevated branch to `Router`.
    3. Add `Probe`, and the `trash_dir`, `backup`, and `owner` fields to the request.
    4. Add a fake `pkexec` on `PATH` that logs its argv and returns a fixed reply.
    5. Test a listing, a probe, a timeout, a refusal, a trash path, and the byte paths.
  - Done when: the fake driver passes and no password or config reaches the helper.
  - Watch: The helper writes the user trash and chowns new entries. It never writes the journal.

- [x] W7-T2 Add the hidden helper mode | files: `crates/bower/src/{main,cli}.rs` | test: `cargo test -p bower elevated` | commit: `feat(bin): add the hidden elevated mode`
  - Why: R-105, R-106, R-107, N-17, C-15
  - Context: `main` and `cli::parse`, design "Add elevation".
  - Steps:
    1. Match `__elevated` before the normal `cli::parse`.
    2. Read one request from stdin, run the fixed operation list through `Local`, and write progress and done frames.
    3. Open no window, read no config, and write no state file.
    4. Refuse `file:execute` and an unknown op with a failed frame and exit 1.
    5. Construct `Router` with `Some(ElevatedStorage)` in the normal start.
    6. Test a read directory, a refused op, and a malformed frame.
  - Done when: the helper tests pass and a normal start still opens the window.
  - Watch: The mode runs before any UI init. It must not claim the instance socket.

- [x] W7-T3 Retry only the failed items | files: `crates/bower-core/src/{plan,task}.rs` | test: `cargo test -p bower-core retry` | commit: `feat(core): retry the failed items`
  - Why: R-102, R-142, N-15, D-85, D-111, D-124
  - Context: the task worker, `TaskState::Failed`, and the journal partial record.
  - Steps:
    1. Keep the failed and unstarted items when an item returns `ErrorKind::Denied`.
    2. Stop the plan, mark the task failed, and record the completed items.
    3. Add a retry entry point that submits only the kept items with the elevated storage.
    4. Test one denied item, a retry of two remaining items, and a partial journal record.
  - Done when: a retry runs only the remaining items, and the completed items are one journal record.
  - Watch: A full retry would duplicate the earlier items. Do not re-plan from the original sources.

- [x] W7-T4 Add the root-mode pane and the retry row | files: `crates/bower-ui/src/{root,pane}.rs`, `crates/bower-core/src/{commands,catalog}.rs`, `crates/bower/src/session.rs` | test: `cargo test -p bower-ui root_mode && cargo test -p bower session` | commit: `feat(ui): add the root-mode pane`
  - Why: R-103, R-104, R-108, R-139, N-16, AG-12, D-119, D-121
  - Context: `Pane`, the pane header, the focus walk, and the confirm row, design "Add root mode".
  - Steps:
    1. Add the live `Pane.root` flag. Do not add it to the session.
    2. Add `pane:elevate` and `pane:drop-elevation` to `commands.rs` and the catalog with `Ctrl+w r` and `Ctrl+w R`. `pane:elevate` sends a `Probe`. A zero exit sets the flag. `pane:drop-elevation` clears it. Reject an archive or remote pane.
    3. Draw the marker in the pane header and read a root-mode directory on a worker.
    4. Show one retry confirm row after a failed task. A yes sends the failed items.
    5. Refuse a preview, checksum, folder size, shell, terminal, or execute on a root-only entry.
    6. Add a session test that a stored pane has no root field.
    7. Test the flag, a failed probe, the marker, the retry row, an archive reject, and the session round trip.
  - Done when: the root-mode tests pass and a restart starts with every flag false.
  - Watch: The polkit cache can expire. A later read may prompt again, and the pane stays in root mode.

## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| W7-T1 | Extended `Request` with `mode`, `atime`, `mtime`, `data` and added `ElevatedOp::Write` | The design list is the minimum, and step 3 needs the fields; no field carries a secret (AG-10) |
| W7-T1 | Root mode uses the `use_elevated` flag plus the `ElevatedRouter` wrapper | The base router keeps one shape, and only `read_dir` and `stat` elevate (D-88) |
| W7-T3 | `TaskEngine::retry_failed` takes `elevated: &Arc<dyn Storage>` | The retry path has no compile dependency on the elevated crate work |
| W7-T4 | Added `crates/bower-core/src/layout.rs` and `preview.rs` to the file set | `Pane.root` lives in `layout.rs`, and the root-only preview refusal lives in `preview.rs` |
| W7-T4 | Added `tests/registry.rs` and the palette count to the file set | The two new catalog rows force the test constants, and the wave must stay green |
| W7-T4 | `pane:elevate` takes `Ctrl+w r`; `tab:rename` keeps `r` only | The privilege action needs the design chord, and `tab:rename` keeps another chord |
| W7-T2 | The helper refuses a non-absolute path with `ErrorKind::Denied` | The helper works on real paths only, and a relative path has no meaning as root |
