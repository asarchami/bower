# quality-refactor: wave 2

Depends on: W1

Delivers: Production helpers extracted, duplicated blocks removed, long parameter lists replaced, and high-tier complexity and smell findings reduced.

Shared interfaces: design "Approach" steps 4 to 10, "Data and interfaces", and "Edge cases and errors". Decisions D-136, D-137, D-140, D-141.

- [x] W2-T1 Extract command helpers and contexts | files: `crates/bower-core/src/commands/{mod,common,task_cmds,file_cmds,undo_cmds,create_cmds,tab_cmds,favorite_cmds,app_cmds,sidebar_cmds,view_cmds,nav_cmds,select_cmds,metadata_cmds,operation_cmds}.rs` | test: `cargo test -p bower-core --lib` | commit: `refactor(core): extract command helpers and contexts`
  - Why: R-147, R-148, R-149, D-137, D-140
  - Context: Design "Approach" steps 4, 6, and 8. Read the moved command modules from W1-T1 and the command helper names in W1-T1 context.
  - Steps:
    1. Add a private command metadata macro for the repeated `id`, `title`, `group`, and `default_keys` methods. Keep the explicit `archive_ok` differences.
    2. Add `guarded` for the repeated `no_archive` early return.
    3. Add `device_action`, `apply_metadata_items`, `write_metadata`, and `enter_pane`. Keep labels, error text, and write order.
    4. Add `PasteCall`, `CreateSpec`, and `JournalAppend`. Keep the public `apply_create` signature through a wrapper.
    5. Split `FileRename::run`, `one_undo_step`, `parse_mode`, `parse_touch_time`, and `follow_link` into named helpers.
  - Done when: `cargo test -p bower-core --lib` passes, `cargo test -p bower-core --test registry` passes, and no named duplicate guard block remains.
  - Watch: Preserve registry order, guard precedence before input or plan submission, partial journal records, and rejection text.

- [x] W2-T2 Share command test fixtures | files: `crates/bower-core/src/commands/test_support.rs`, `crates/bower-core/src/commands/tests/**` | test: `cargo test -p bower-core --lib` | commit: `test(core): share command test fixtures`
  - Why: R-147, N-28, A-44, D-136
  - Context: Design "Approach" step 10 and the test helpers at `run_command`, `run_with_rules`, `run_clipboard`, and `run_answered_on` in the moved command tests.
  - Steps:
    1. Add `commands/test_support.rs` with one state, storage, task, and clipboard fixture set.
    2. Add a `TestRun` context with `run`, `with_rules`, and `with_answer` methods.
    3. Replace the duplicated test setup blocks with those helpers.
    4. Keep every test name, assertion, and failure message.
  - Done when: `cargo test -p bower-core --lib` passes and the test count is equal to or higher than the W1 count.
  - Watch: Do not delete or skip a test. Do not change a test outcome.

- [x] W2-T3 Extract root render and key helpers | files: `crates/bower-ui/src/root/{mod,model,keys,overlay,list,render,commands,root_mode}.rs`, `crates/bower-ui/src/input.rs` | test: `cargo test -p bower-ui` | commit: `refactor(ui): extract root render and key helpers`
  - Why: R-147, R-148, R-149, D-137, D-140
  - Context: Design "Approach" steps 4, 7, and 8. Read the moved root modules from W1-T2 and the hotspots in design "Current state".
  - Steps:
    1. Add `row_source` in `root/model.rs` and use it in `boot_rows` and `pane_list`.
    2. Add `overlay_layer` in `root/overlay.rs` for the centered overlay frame.
    3. Add `key_of_event` and move the text edit branch from `input_key` into `input.rs` as a pure helper.
    4. Split `on_key`, `input_key`, `render`, `main_column`, `rebuild_list`, and `root_mode_navigation` into named helpers.
    5. Move method groups into child module impl blocks to lower the `Root` impl finding.
    6. Add `notify_error` and `notify_info` for the repeated notice literals. Keep message text exact.
  - Done when: `cargo test -p bower-ui` passes, `cargo test -p bower-ui --test perf` passes, and every removed helper block has one shared replacement.
  - Watch: Preserve list entity identity, next-frame scheduling, focus order, notice text, and `BOWER_KEY_LOG` output. Keep root mode generation checks and channels.

- [x] W2-T4 Share root test fixtures | files: `crates/bower-ui/src/root/tests/**` | test: `cargo test -p bower-ui` | commit: `test(ui): share root test fixtures`
  - Why: R-147, N-28, A-44, D-136
  - Context: Design "Approach" step 10 and the duplicate `entered_state` and confirm setup blocks in the root tests.
  - Steps:
    1. Add one helper for the entered root and `sub` setup.
    2. Add one helper for the repeated confirm row setup.
    3. Replace the duplicate test blocks with those helpers.
    4. Keep every test name and assertion.
  - Done when: `cargo test -p bower-ui` passes and the test count is equal to or higher than the W1 count.
  - Watch: Do not delete or skip a test. Do not change a test outcome.

- [x] W2-T5 Split task jobs and undo metadata | files: `crates/bower-core/src/{task,undo}.rs` | test: `cargo test -p bower-core --lib` | commit: `refactor(core): split task jobs and undo metadata`
  - Why: R-147, R-148, R-149, D-137, D-141
  - Context: Design "Approach" steps 5, 6, 8, and 10, the `task.rs` hotspots in "Current state", and the shared `mtime_ns` helper from W1-T3.
  - Steps:
    1. Add `TaskRun<'a>` and `ItemStep<'a>` and replace the repeated task context parameters.
    2. Add one private enqueue helper for `submit_blocking` and `submit_with_storage`.
    3. Split `run_job`, `run_blocking_job`, `run_trash_job`, and `redo_action` into helpers. Keep notice and failure state equal.
    4. Use the shared `mtime_ns` helper and remove the local copy.
    5. Extract generic metadata iterators for the mode, owner, and time changes in `undo.rs`.
    6. Extract task test fixture helpers for the blocks shared with command tests.
  - Done when: `cargo test -p bower-core --lib` passes and no local `mtime_ns` copy remains in `bower-core`.
  - Watch: Preserve `clear_results`, `record`, token cloning, queue order, the copy placeholder view, partial journal records, and notice text.

- [x] W2-T6 Split archive, elevation, and storage helpers | files: `crates/bower-fs/src/{archive,elevated,local,router,copy_stream,undo}.rs` | test: `cargo test -p bower-fs` | commit: `refactor(fs): split archive and storage helpers`
  - Why: R-147, R-148, R-149, D-137, D-141
  - Context: Design "Approach" steps 5 to 9, the fs hotspots in "Current state", and the shared wire helper from W1-T3.
  - Steps:
    1. Add `read_limited` for the bounded entry read and one `write_fixture` test helper.
    2. Split `exchange` into `spawn_helper`, `pump_frames`, `collect_replies`, `finish_exchange`, and `Deadline`.
    3. Add `CopyRoute`, `CopyEnds`, `TarRead`, and `MoveChunked` for the long parameter helpers.
    4. Extract `require_local_for_elevated` for the repeated local-only check.
    5. Move `Local` trait work, `ElevatedStorage` trait work, and `Journal` helpers into named functions.
    6. Use the shared time wire and XDG state helpers at the fs call sites.
  - Done when: `cargo test -p bower-fs` passes and no duplicate scan or exchange block remains.
  - Watch: Preserve error precedence as failure, timeout, missing status, then exit status. Kill and wait on every timeout path. Keep archive entry order, parse text, and wire field order.

- [x] W2-T7 Split startup, request, and restore helpers | files: `crates/bower/src/{main,crash,session}.rs`, `crates/bower/tests/{file_manager,portal}.rs` | test: `cargo test -p bower && cargo test -p bower --features portal` | commit: `refactor(bin): split startup and request helpers`
  - Why: R-147, R-148, R-149, D-141
  - Context: Design "Approach" steps 5 to 10, the `main.rs` hotspots in "Current state", and the shared helpers from W1-T1 and W1-T3.
  - Steps:
    1. Add `elevated_exit`, `print_meta`, `boot_storage`, `bind_or_forward`, `load_settings`, `build_state`, and `run_window`.
    2. Add `start_service` for the file manager and portal startup paths. Keep both log messages.
    3. Split `run_request` into dispatch helpers and split `copy_with_progress` into `spawn_copy`, `drain_replies`, and `join_copy`.
    4. Add `RestoreTab` for `restore_tab` and use the shared time wire and XDG state helpers.
    5. Share the startup fixture between `file_manager.rs` and `portal.rs`.
  - Done when: `cargo test -p bower` passes and `cargo test -p bower --features portal` passes.
  - Watch: Keep `bound` and both request receivers alive in `main`. Preserve first write error, last progress count, and frame writes before join.

- [ ] W2-T8 Group UI component inputs and split list delegate | files: `crates/bower-ui/src/{pane,hints,dropzone}.rs` | test: `cargo test -p bower-ui` | commit: `refactor(ui): group pane and row inputs`
  - Why: R-148, R-149, D-137, D-140
  - Context: Design "Approach" steps 6 to 8 and the long parameter findings in `pane.rs`, `hints.rs::rows`, and `dropzone.rs::zone_answer`.
  - Steps:
    1. Add private context structs for `RowSource::new`, `PaneView::new`, and `PaneDelegate::new`.
    2. Add a private context struct for `hints.rs::rows`.
    3. Add a private request struct for `dropzone.rs::zone_answer`.
    4. Split `ListDelegate` and `render_item` helpers in `pane.rs`.
    5. Keep public wrappers where a public signature exists.
  - Done when: `cargo test -p bower-ui` passes and these functions take at most four inputs.
  - Watch: Preserve render text, row order, drop zone results, and public paths.

- [ ] W2-T9 Refactor core supporting modules and preview tests | files: `crates/bower-core/src/{layout,sidebar,preview,plan}.rs`, `crates/bower-core/tests/archive.rs` | test: `cargo test -p bower-core` | commit: `refactor(core): split layout and sidebar helpers`
  - Why: R-147, R-148, R-149, D-137, D-141
  - Context: Design "Approach" steps 5 to 10 and the supporting hotspots in "Current state".
  - Steps:
    1. Split `Node` methods into named helpers in `layout.rs`.
    2. Add a `BootPlaces` context for `boot_places` and extract the repeated sidebar row block.
    3. Share the archive test setup between `preview.rs` and `tests/archive.rs`. Add one context for the archive `run` helper.
    4. Add a `PreviewRun` context for `run_with_preview` and replace duplicate preview test blocks.
    5. Remove the duplicate plan block and keep all assertions.
  - Done when: `cargo test -p bower-core` passes, `preview.rs` and `tests/archive.rs` share one archive fixture, and `Node` has no high-tier complexity finding.
  - Watch: Keep layout split and remove behavior equal. Keep archive entry order and all test names.

- [ ] W2-T10 Refactor config loaders and theme | files: `crates/bower-config/src/{lib,config,theme,keymap}.rs` | test: `cargo test -p bower-config` | commit: `refactor(config): share loader helpers and split theme`
  - Why: R-147, R-149, D-141
  - Context: Design "Approach" steps 5, 6, and 9 and the duplicate loader blocks in `config.rs`, `theme.rs`, and `keymap.rs`.
  - Steps:
    1. Add one read-or-default helper and use it in the three `from_path` functions.
    2. Add one parse helper for the three `from_text` functions.
    3. Split `Theme::validate` and `Theme::color` into smaller helpers.
    4. Keep every config error text and default value.
  - Done when: `cargo test -p bower-config` passes and the three duplicate loader blocks no longer remain.
  - Watch: Keep missing-file defaults and error messages unchanged. Keep old config keys accepted.

- [ ] W2-T11 Unify cross-crate UI and URI helpers | files: `crates/bower-shared/src/{lib,uri}.rs`, `crates/bower-core/src/{keymap,register}.rs`, `crates/bower-ui/src/{keymap_editor,native_drag,menu,tasks,dispatch}.rs` | test: `cargo test -p bower-shared -p bower-core -p bower-ui` | commit: `refactor(shared): share URI and UI helpers`
  - Why: R-147, R-149, D-141
  - Context: Design "Approach" steps 6, 9, and 10 and the duplicate blocks in keymap, register, and UI modules.
  - Steps:
    1. Add one URI percent decode helper in `bower-shared` and use it in `register.rs` and `native_drag.rs`.
    2. Replace the duplicated keymap test command with a real command or one shared fixture.
    3. Move `Section` name maps into table-driven helpers.
    4. Extract the repeated menu, task, and dispatch blocks into local helpers.
    5. Keep every test assertion and UI text.
  - Done when: `cargo test -p bower-shared -p bower-core -p bower-ui` passes and the duplicate decode and keymap fixture blocks no longer remain.
  - Watch: Keep URI decode errors equal. Keep layer rules: `bower-shared` holds no file system call.


## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| W2-T1 | Kept the public `apply_create` and `opener_action` signatures through wrappers | D-140 keeps the public paths stable |
| W2-T2 | Kept one shared command test fixture module in `commands/test_support.rs` | The command tests need one fixture set with no assertion loss |
| W2-T5 | Kept the public `submit_step_with_storage` signature and used the shared `mtime_ns` helper | D-140 keeps the public path, and D-141 shares the pure helper |
| W2-T6 | Kept the public `copy_chunked` and `move_chunked` wrappers and added `forward_frames` | D-140 keeps the public paths, and the extra helper lowers the exchange complexity |
| W2-T7 | Added `crates/bower/tests/common/mod.rs` for the shared startup fixture | Integration test crates need one common module file |
| W2-T8 | Kept the public `RowSource::new`, `PaneView::new`, and `hints::rows` wrappers | D-140 keeps the public signatures, and W3 handles the remaining `PaneView::new` finding |
| W2-T9 | Kept the public `Node::split`, `boot_places`, and `backup_target` wrappers | D-140 keeps the public paths stable |
| W2-T11 | Used real commands in keymap editor tests and added one shared URI decode helper | This removes the duplicate test command without a cross-crate test module |
