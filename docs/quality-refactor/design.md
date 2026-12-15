# quality-refactor: design

This feature is an internal refactor. It moves large modules into focused submodules, extracts shared helpers, replaces long parameter lists with structs, and adds missing public docs. All user-visible behavior and all existing public paths stay the same.

## Current state

Codescan 0.5.0 reports a baseline on commit `f70b470`.

| Measure | Baseline | Target |
| --- | --- | --- |
| Composite score | 80.7 B-, FAIL | 90.0 PASS |
| Complexity | 92.7, 53 of 3014 functions above 10, max 271 | No high-tier findings |
| Code smells | 87.8, 80 smells | No high-tier findings |
| Documentation | 74.4, 513 of 862 public declarations (59.5%) | At least 85% |
| Duplication | 58.1, 2336 of 29829 lines (7.8%), 248 findings | No high-tier findings |
| Findings | 381: 53 complexity, 25 long function, 4 nesting, 51 parameters, 248 duplication | See N-25 and N-26 |

- `crates/bower-core/src/commands.rs` holds 9660 lines. Production code ends at line 5354, and the inline test module starts at line 5355. The file holds 121 public declarations and 25 documented declarations. It holds many duplicate test fixture blocks and some duplicate production blocks. Long helper lists include `paste_plan`, `apply_create`, `append_metadata`, `one_undo_step`, and test helpers such as `run_answered_on`. Other crates call `bower_core::commands::*` and the `lib.rs` re-exports.
- `crates/bower-ui/src/root.rs` holds 4950 lines. Production code ends at line 3015, and the inline test module starts at line 3016. The `Root` type and its main impl block span lines 456 to 2695. The file holds 27 public declarations and 26 documented declarations.
- Root hotspots are `Root` (complexity 271 across the impl block), `render` (178 lines, complexity 34), `main_column` (88 lines), `input_key` (78 lines, complexity 28), `on_key` (66 lines), and `key_name` (complexity 31). `root_mode_navigation` has complexity 22. The overlay builders around lines 1794 to 2129 repeat a panel frame block. Other crates name `Root`, `WindowHandles`, and `root::boot_rows`.
- `crates/bower-core/src/task.rs` holds `run_job` at lines 580 to 708 (125 lines, complexity 31). `submit_with_storage`, `run_trash_job`, `backup_of_item`, `run_item`, `record`, and `journal_item` carry long parameter lists.
- `crates/bower-fs/src/archive.rs` repeats the zip entry scan in `read_zip_entry` and `read_zip`, and the tar entry scan in `read_tar_entry` and `read_tar`. Test builders `sample` and `nested` repeat the zip, tar, and tar.gz writer blocks. `crates/bower-fs/src/elevated.rs` holds `exchange` at lines 355 to 495 (137 lines, complexity 32, nesting 7). `router.rs` and `copy_stream.rs` hold parameter-heavy helpers.
- `crates/bower/src/main.rs` holds `main` at lines 98 to 308 (180 lines, complexity 32). `copy_with_progress` at lines 587 to 628 nests 6 levels deep. `crates/bower-ui/src/pane.rs::new` takes 9 parameters. `hints.rs::rows` and `dropzone.rs::zone_answer` also carry long parameter lists.

## Approach

1. **Lock the contracts.** Keep all public module paths and re-exports in `bower-core/src/lib.rs`, `bower-core/src/commands.rs`, and `bower-ui/src/root.rs`. Keep the `Command` trait and every command id, chord, message, and outcome unchanged (R-145, R-146, C-26).
2. **Split the command module.** Replace `commands.rs` with the tree below. Move each command with its matching tests. Keep `preview.rs` helpers such as `cursor_entry`, `in_archive`, `move_pane`, `root_mode_pane`, `user_can_read`, and `extract_target` at `pub(crate)` visibility. Keep the `*_commands()` builder order equal to `catalog.rs` (R-145, R-147, A-44, A-45).

```text
crates/bower-core/src/commands/
  mod.rs            public exports, `*_commands()` builders
  common.rs         guards and shared helpers
  task_cmds.rs      task list and cancel
  file_cmds.rs      yank, cut, trash, rename, trash browse/restore/empty, paste, clipboard, duplicate
  undo_cmds.rs      undo, redo, history, metadata undo writers
  create_cmds.rs    create operations and open-with
  tab_cmds.rs       tab commands
  favorite_cmds.rs  favorite commands
  app_cmds.rs       palette, context menu, quit, shell, terminal
  sidebar_cmds.rs   sidebar commands
  view_cmds.rs      sort, filter, hidden, line mode
  nav_cmds.rs       cursor, pane, focus, split, swap, root commands
  select_cmds.rs    selection commands
  metadata_cmds.rs  chmod, chown, touch, metadata parsers
  operation_cmds.rs properties, checksum, folder size, copy path/name, follow link, execute, device
  test_support.rs   shared fixtures and `TestRun` context
  tests/            per-area test modules
```

3. **Split the root view.** Replace `root.rs` with the tree below. Child modules hold `impl Root` blocks and read parent fields through Rust module privacy. Keep the `Root` fields in `mod.rs` for phase one, because tests write private fields (R-146, R-147, A-45).

```text
crates/bower-ui/src/root/
  mod.rs          public types, `pub use`, `Root` fields, `new`, small accessors
  preview.rs      `PreviewChild`, preview worker, temp cleanup, slot locks
  model.rs        pure state helpers, pane headers, row source builder
  keys.rs         key entry, overlay dispatch, key maps, input edit handlers
  overlay.rs      `Overlay`, overlay elements, centered overlay layer helper
  list.rs         selection sync, list rebuild, pane list, view rebuild
  root_mode.rs    root probe, root read, retry confirm row, root navigation
  commands.rs     command run, outcome apply, process start, notice helpers
  render.rs       `Render` impl, main column, pane box, status, notification area
  tick.rs         task polling, pane reload, undo walk
  tests/          tests for lists, keys, overlays, history, preview, root mode, tasks
```

4. **Extract command and root helpers.** Add a private command metadata macro for the repeated `id`, `title`, `group`, and `default_keys` methods. Add `guarded` for the repeated `no_archive` early return. Add `device_action`, `apply_metadata_items`, `write_metadata`, and `enter_pane`. In `root/overlay.rs`, add `overlay_layer`. In `root/model.rs`, add one `row_source` helper for `boot_rows` and `pane_list` (R-147, A-44).
5. **Extract fs and task helpers.** In `archive.rs`, add `read_limited` and one `write_fixture` test helper. In `elevated.rs`, extract `spawn_helper`, `pump_frames`, `collect_replies`, and `finish_exchange`. In `router.rs`, add `CopyRoute` and `CopyEnds`. In `task.rs` and `undo.rs`, extract the shared enqueue and metadata iteration paths. Keep the original error precedence and timing (R-147, R-149).
6. **Reduce parameters and function length.** Add private request structs for `PasteCall`, `CreateSpec`, `JournalAppend`, `TestRun`, `TaskRun`, `ItemStep`, `CopyRoute`, `CopyEnds`, and `KeyPress`. Keep the public `apply_create` signature through a wrapper. Split `run_job`, `exchange`, `main`, `copy_with_progress`, `render`, `main_column`, `input_key`, `on_key`, `root_mode_navigation`, `key_name`, `parse_mode`, `parse_touch_time`, `follow_link`, `Journal::load`, and `main` service startup into named helpers. Keep the original error precedence, call order, and guard lifetimes. Keep public wrappers where a public signature exists (R-148, R-149).
7. **Remove cross-file duplicates.** Move `mtime_ns`, time wire conversion, and XDG state path helpers into one shared home when the layer rules allow it. Keep wire struct field order unchanged (R-147).
8. **Document public declarations.** Add doc comments to every public declaration in the moved and changed modules. Then run codescan and document the remaining public declarations worst-first until coverage reaches 85% (R-150, A-46).
9. **Run the gate.** Run the full test, clippy, and fmt commands. Run codescan and fix high-tier findings until N-25 and N-26 pass (N-25, N-26, N-27, N-28).

## Components

| Component | Responsibility | New / changed | Serves |
| --- | --- | --- | --- |
| `bower-core/src/commands/` | Focused command submodules and test support | changed | R-145, R-147, R-148, R-149, R-150 |
| `bower-ui/src/root/` | Focused root view submodules | changed | R-146, R-147, R-149, R-150 |
| `bower-core/src/task.rs`, `undo.rs` | Job context structs and split helpers | changed | R-148, R-149 |
| `bower-fs/src/archive.rs` | Shared entry read and fixture helpers | changed | R-147, R-149 |
| `bower-fs/src/elevated.rs` | Split helper exchange | changed | R-149 |
| `bower-fs/src/router.rs`, `copy_stream.rs` | Request structs for stream helpers | changed | R-148 |
| `bower/src/main.rs` | Split boot and copy helpers | changed | R-148, R-149 |
| `bower-ui/src/pane.rs`, `hints.rs`, `dropzone.rs` | Request/context structs | changed | R-148 |

## Data and interfaces

The refactor adds no file format, config key, CLI flag, or command id. Shared context types stay private to their module. Public signatures stay stable unless an internal caller is the only user.

```rust
// Example shape for private helper contexts.
struct PasteCall<'a> {
    kind: PlanKind,
    sources: &'a [Location],
    target: &'a Location,
    policy: ConflictPolicy,
}

struct TaskRun<'a> {
    shared: &'a Shared,
    id: TaskId,
    token: &'a CancelToken,
}

struct CopyRoute<'a> {
    source: &'a Location,
    target: &'a Location,
    watch: &'a Progress,
}

struct KeyPress<'a> {
    key: &'a str,
    ctrl: bool,
    shift: bool,
    alt: bool,
}
```

## Edge cases and errors

| Case | Behaviour | Serves |
| --- | --- | --- |
| A moved command keeps its old public path | `pub use` in `commands/mod.rs` keeps the path valid | R-145, C-26 |
| A moved root type keeps its old public path | `pub use` in `root/mod.rs` keeps the path valid | R-146, C-26 |
| A child module needs a parent field | The child module reads the private field through Rust module privacy | R-146 |
| A test moves with its command | The test keeps the same assertions and temp fixtures | N-28, AG-20 |
| A helper changes call order or borrow scope | Stop and keep the original call order | AG-18 |
| An exchange hits a timeout or nonzero exit | Keep error precedence: failure, timeout, missing status, exit status | R-149 |
| The pane list builds a new entity each key | Preserve the list entity identity and next-frame scheduling | N-27 |
| A codescan finding stays after a move | Record it and fix the next named helper without behavior change | N-25, N-26 |

## Decisions

| ID | Decision | Why | Rejected | Serves |
| --- | --- | --- | --- | --- |
| D-135 | Use module directories with a `mod.rs` re-export layer | Existing external paths stay valid, and each file gets one concern | One flat file per type with path changes | R-145, R-146, C-26 |
| D-136 | Move tests into matching per-area test modules | The move shrinks duplication without deletion of assertions | One monolith test file | R-147, N-28 |
| D-137 | Use private context structs for long parameter lists | Call sites become readable and borrow rules stay explicit | Tuple arguments or many bool flags | R-148 |
| D-138 | Split command work first, then root work, then fs and binary work | Core and UI splits touch separate crates, and later helpers depend on the new files | One broad change across every crate | A-42 |
| D-139 | Require a codescan score of 90.0 and zero high-tier findings | The baseline fails the default threshold, and this gate proves the refactor | A lower target with remaining high findings | N-25, N-26 |
| D-140 | Keep public wrappers when a long signature is public | Internal refactor does not need a public API break | Change every public helper signature | C-26 |
| D-141 | Keep shared helpers in the lowest legal crate | `bower-shared` holds pure helpers and keeps the layer rule | New crate or duplicated helpers | R-147, C-27 |

## Testing

| Requirement | How it is proven | Command or check |
| --- | --- | --- |
| R-145, R-146 | Workspace build and full test suite | `cargo test --workspace` |
| R-147, R-148, R-149 | Unit tests for extracted helpers and all existing tests | `cargo test --workspace` |
| R-150 | Codescan documentation component and coverage check | `codescan scan_project` with `format: "table"` |
| N-25, N-26 | Codescan composite verdict and finding tiers | `codescan scan_project` and `codescan list_findings` |
| N-27 | Lint, format, test, and portal test commands | `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --all -- --check`, `cargo test -p bower --features portal` |
| N-28 | Compare the test count and assertions before and after each wave | `cargo test --workspace` output |

## Risks

| Risk | Mitigation |
| --- | --- |
| Moving code breaks module privacy or imports | Keep child modules inside the parent tree and compile after each move. |
| Test fixture extraction changes setup or failure text | Keep the same fixtures and assertions in the shared support module. |
| Helper extraction changes borrow scope or guard lifetime | Move code first with no edits, then extract one helper at a time. |
| The pane list entity changes on each key press | Preserve entity identity and run `cargo test -p bower-ui --test perf`. |
| Root mode worker channels or generation checks change | Keep channels and generation checks, and run root-mode tests. |
| Codescan still groups all `Root` methods under one symbol | Split methods into child modules and free helpers, then rescan and adjust. |
| Documentation work expands without a limit | Document touched modules first, then close the remaining gap to 85%. |
| Score drops between waves | Run codescan after each wave and record the component scores. |

## Wave order

W1 -> W2 -> W3. W1 splits `commands/` and `root/` in parallel because they touch separate crates. W2 depends on W1 because the helper extraction edits moved files. W3 depends on W2 because the final docs and codescan gate need the final module layout.
