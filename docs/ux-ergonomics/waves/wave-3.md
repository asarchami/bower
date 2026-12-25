# ux-ergonomics: wave 3

Depends on: W2
Delivers: Core commands wired for sort toggles, `LineMode::All`, structured `Outcome::Conflict`, all 7 archive suffixes, and Trash `.trashinfo` metadata; `PaneView` & `StatusView` symlink `-> target`, broken styling, Trash metadata, and `LineMode::All` columns; and file-picker model/actions/keys parity (`size`/`modified`, `/` quick-filter, sort, New Folder in `Open { directory: true }`, context menu actions, preview toggle).
Shared interfaces: W2 (`Outcome::Conflict`, `ConflictPrompt`, `SortOptions`, `AppState.trash_meta`).

- [x] W3-T1 Wire sort toggles, `LineMode::All`, `Outcome::Conflict`, 7 archive suffixes, and Trash metadata in `bower-core` commands | files: crates/bower-core/src/commands/view_cmds.rs, crates/bower-core/src/commands/common.rs, crates/bower-core/src/commands/file_cmds.rs, crates/bower-core/src/commands/nav_cmds.rs, crates/bower-core/src/commands/tests/view.rs, crates/bower-core/src/commands/tests/file.rs, crates/bower-core/src/commands/tests/nav.rs, crates/bower-core/src/commands/tests/ssh_route.rs | test: cargo test -p bower-core -- commands | commit: feat(core): wire sort toggles, Outcome::Conflict, archive suffixes, and Trash metadata
  - Why: R-3, R-4, R-6, R-8, R-9, A-5, A-8, D-3
  - Context: Read `crates/bower-core/src/commands/{view_cmds,common,file_cmds,nav_cmds}.rs` and `tests/{view,file,nav,ssh_route}.rs`. Update `the_linemode_command_walks_four_values` (`view.rs:125-142`) to 5 values (`Name -> Permissions -> Size -> Time -> All -> Name`).
  - Steps:
    1. In `view_cmds.rs`, add `ToggleDirsFirst` (`view:toggle-dirs-first`), `ToggleNaturalSort` (`view:toggle-natural-sort`), and `ToggleCaseInsensitive` (`view:toggle-case-insensitive`), and extend `CycleLinemode` to include `LineMode::All` after `LineMode::Time`.
    2. In `common.rs`, `file_cmds.rs`, and `nav_cmds.rs`, build `ConflictPrompt` (populating `source_size`/`source_mtime` and `target_size`/`target_mtime` via `storage.stat` for local paths, `None` for remote) and return `Outcome::Conflict(prompt)` when a conflict needs resolution; parse `ConflictChoice` answers (`replace`/`keep-both`/`skip` + optional `:all` suffix) when re-invoked.
    3. In `file_cmds.rs`, extend `split_archive_suffix` (`L765-774`) to include `[".tar.zst", ".tzst", ".tar.xz", ".txz", ".tar.bz2", ".tbz2", ".tar.gz", ".tgz", ".7z", ".zip", ".tar"]`.
    4. In `file_cmds.rs` (`TrashBrowse::run`), also call `cx.storage.trash_items()` to populate `cx.state.trash_meta` (`path -> (original, deleted_at)`) and merge per-mount trash entries cleanly into the Trash pane listing (`R-9`).
    5. Update affected conflict/linemode tests and add unit tests for the 3 sort toggles, `ConflictPrompt` metadata fields, `split_archive_suffix` for `.tar.zst`/`.tar.xz`/`.tar.bz2`/`.7z`, and `TrashBrowse` populating `trash_meta`.
  - Done when: `cargo test -p bower-core -- commands` passes cleanly.

- [x] W3-T2 Render symlink `-> target`, broken styling, Trash metadata, and `LineMode::All` in `PaneView` and `StatusView` | files: crates/bower-ui/src/pane.rs, crates/bower-ui/src/status.rs | test: cargo test -p bower-ui -- pane status && cargo test -p bower-ui --test theme | commit: feat(ui): display symlink targets, broken styling, Trash metadata, and LineMode::All columns
  - Why: R-4, R-9, A-5
  - Context: Read `crates/bower-ui/src/pane.rs` (L174-185, L383-455), `crates/bower-ui/src/status.rs` (L24-115), and `crates/bower-ui/tests/theme.rs` (strict no-inline-style-literal scanner!).
  - Steps:
    1. In `crates/bower-ui/src/pane.rs`:
       - For `Kind::Symlink`, render ` -> <target>` after the filename when `entry.link_to` is `Some(target)` (and style broken symlinks `link_to.is_none()` with the theme's broken/warning token).
       - Implement `LineMode::All` in `RowSource::columns` / `row_columns` rendering aligned `permissions  size  modified` columns (using theme tokens and `const` column widths so `tests/theme.rs` passes).
       - When the pane is displaying Trash (`trash_meta` has an entry for `at`), show the original path / deletion date in the secondary metadata column.
    2. In `crates/bower-ui/src/status.rs` (and `StatusInfo` if needed — note `StatusInfo` already carries `name`/`kind`, check `AppState::status` or pass `link_to` / `trash_meta`): display `-> <target>` (or `(broken symlink)`) when the cursor entry is a symlink, and `from <original> · deleted <date>` when in Trash, appended conditionally so the 9-field baseline test stays green.
    3. Add unit tests in `pane.rs` and `status.rs` for symlink target display, broken symlink styling, `LineMode::All` columns, and Trash metadata formatting.
  - Done when: `cargo test -p bower-ui -- pane status` and `cargo test -p bower-ui --test theme` pass cleanly.
  - Watch: ZERO inline `px(<digit>)`, `rgb(...)`, or `"#..."` literals in `pane.rs` or `status.rs` — run `cargo test -p bower-ui --test theme` to prove compliance!

- [x] W3-T3 Upgrade file-picker model, actions, and keys (`size`/`modified`, `/` filter, sort, New Folder in dir mode, context menu, preview state) | files: crates/bower-ui/src/picker/model.rs, crates/bower-ui/src/picker/actions.rs, crates/bower-ui/src/picker/keys.rs | test: cargo test -p bower-ui -- picker::model picker::actions picker::keys | commit: feat(picker): add metadata, quick-filter, sort, dir-mode New Folder, context menu, and preview actions
  - Why: R-11, R-12, N-3
  - Context: Read `crates/bower-ui/src/picker/{model.rs:154-185,505-530,655-710,895-925}`, `actions.rs:630-650,920-945,2020-2035`, and `keys.rs:140-155,250-355,535-545,885-930`.
  - Steps:
    1. In `picker/model.rs`:
       - Add `pub size: u64` and `pub modified: Option<SystemTime>` to `PickerEntry` (copied from `bower_shared::Entry` in `build_entries`).
       - Add `PickerSortKey { Name, Size, Modified }`, `sort_key: PickerSortKey`, `sort_reverse: bool`, `quick_filter: String`, `quick_filter_open: bool`, `menu_open: bool`, `menu_cursor: usize`, `preview_open: bool`, and `preview_text: Option<String>` on `PickerModel`.
       - Add `pub fn allows_new_folder(&self) -> bool` returning `self.is_save_mode() || self.is_directory_mode()` (`Open { directory: true }`), and use it in `focus_order()` (`R-11`).
       - Update `build_entries` to filter by `quick_filter` (case-insensitive substring) and sort by `sort_key`/`sort_reverse` (dirs-first + natural name comparison).
    2. In `picker/actions.rs`:
       - Replace `!self.is_save_mode()` guards in `open_new_folder` / `new_folder` with `!self.allows_new_folder()`.
       - Add `PickerAction` variants: `OpenQuickFilter`, `CloseQuickFilter`, `SetQuickFilter(String)`, `SetSort(PickerSortKey)` (toggles reverse when already active), `OpenRowMenu { index: usize }`, `CloseMenu`, `TogglePreview`, `CopyFocusedPath`.
    3. In `picker/keys.rs`:
       - Bind `/` -> `OpenQuickFilter`, `Ctrl+Shift+N` -> `OpenNewFolder` when `model.allows_new_folder()`, `PointerGesture::Right` on `PickerTarget::Row { index }` -> `PickerAction::OpenRowMenu { index }`, and add `PickerTarget::{SortHeader(PickerSortKey), QuickFilterField, MenuRow(usize), PreviewToggle}`.
       - Update `new_folder_key_stays_inactive_outside_save_modes` (`keys.rs:539`) and `new_folder_is_ignored_outside_save_modes` (`actions.rs:2022`) to test `Open { directory: false }` stays inactive while `Open { directory: true }` enables New Folder; update `the_modal_has_no_right_click_menu_or_drop_action` (`keys.rs:889`) for row right-click opening the picker menu.
  - Done when: `cargo test -p bower-ui -- picker::model picker::actions picker::keys` passes cleanly.

## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| W3-T1 | Added the three sort toggle exports to `crates/bower-core/src/commands/mod.rs` and updated the view command list test. | The new command structs need registration in `view_commands()` to reach the registry. |
| W3-T1 | Added a `TrashListing` alias for the Trash listing return type. | Clippy rejects the inline nested tuple-map type. |
| W3-T1 | Recorded `smells.parameter-count` on `resolve_compress_archive` in `crates/bower-core/src/commands/file_cmds.rs:725`. | Existing test or implementation style extended by this task. |
| W3-T1 | Recorded `rust.panic` on `a_name_that_the_target_holds_asks_for_the_whole_plan` in `crates/bower-core/src/commands/tests/file.rs:537`. | Existing test or implementation style extended by this task. |
| W3-T1 | Recorded `smells.function-length` on `extract_prompts_on_an_existing_target_and_respects_skip_and_keep_both` in `crates/bower-core/src/commands/tests/file.rs:1185`. | Existing test or implementation style extended by this task. |
| W3-T1 | Recorded `rust.panic` on `extract_prompts_on_an_existing_target_and_respects_skip_and_keep_both` in `crates/bower-core/src/commands/tests/file.rs:1185`. | Existing test or implementation style extended by this task. |
| W3-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-core/src/commands/tests/file.rs:1192`. | Existing test or implementation style extended by this task. |
| W3-T1 | Recorded `rust.panic` on `compress_prompts_on_an_existing_archive_and_respects_skip_and_keep_both` in `crates/bower-core/src/commands/tests/file.rs:1251`. | Existing test or implementation style extended by this task. |
| W3-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-core/src/commands/tests/file.rs:1258`. | Existing test or implementation style extended by this task. |
| W3-T1 | Recorded `rust.panic` on `compress_custom_conflict_keeps_the_chosen_archive_name` in `crates/bower-core/src/commands/tests/file.rs:1314`. | Existing test or implementation style extended by this task. |
| W3-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-core/src/commands/tests/file.rs:1321`. | Existing test or implementation style extended by this task. |
| W3-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-core/src/commands/tests/file.rs:1407`. | Existing test or implementation style extended by this task. |
| W3-T1 | Recorded `smells.parameter-count` on `copy` in `crates/bower-core/src/commands/tests/file.rs:1434`. | Existing test or implementation style extended by this task. |
| W3-T1 | Recorded `rust.panic` on `entering_an_archive_prompts_when_the_extract_target_exists` in `crates/bower-core/src/commands/tests/nav.rs:261`. | Existing test or implementation style extended by this task. |
| W3-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-core/src/commands/tests/nav.rs:268`. | Existing test or implementation style extended by this task. |
| W3-T1 | Recorded `rust.panic` on `entering_an_existing_archive_target_replaces_on_answer` in `crates/bower-core/src/commands/tests/nav.rs:310`. | Existing test or implementation style extended by this task. |
| W3-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-core/src/commands/tests/nav.rs:320`. | Existing test or implementation style extended by this task. |
| W3-T1 | Recorded `rust.panic` on `ssh_route_remote_move_paste_prompts_before_submitting` in `crates/bower-core/src/commands/tests/ssh_route.rs:725`. | Existing test or implementation style extended by this task. |
| W3-T2 | Added `link_to`, `trash_original`, and `trash_deleted_at` to `StatusInfo` in `crates/bower-core/src/state.rs` and wired Trash metadata into `crates/bower-ui/src/root/model.rs`. | Production status and pane rows need the core fields to display symlink and Trash metadata. The listed task files alone could not supply them. |
| W3-T2 | Recorded `complexity.cyclomatic` on `columns` in `crates/bower-ui/src/pane.rs:194`. | Existing test or implementation style extended by this task. |
| W3-T2 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/pane.rs:931`. | Existing test or implementation style extended by this task. |
| W3-T2 | Recorded `rust.panic` on `a_symlink_row_shows_its_target_and_a_broken_marker` in `crates/bower-ui/src/pane.rs:1351`. | Existing test or implementation style extended by this task. |
| W3-T2 | Recorded `rust.panic` on `the_all_columns_align_permissions_size_and_modified` in `crates/bower-ui/src/pane.rs:1396`. | Existing test or implementation style extended by this task. |
| W3-T3 | `CopyFocusedPath` closes the picker menu in the model. | W4-T2 will copy the focused path to the clipboard when it wires the picker view. |
| W3-T3 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/picker/actions.rs:503`. | Existing test or implementation style extended by this task. |
| W3-T3 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/picker/actions.rs:517`. | Existing test or implementation style extended by this task. |
| W3-T3 | Recorded `complexity.cyclomatic` on `ctrl_action` in `crates/bower-ui/src/picker/keys.rs:113`. | Existing test or implementation style extended by this task. |
| W3-T3 | Recorded `complexity.cyclomatic` on `plain_action` in `crates/bower-ui/src/picker/keys.rs:148`. | Existing test or implementation style extended by this task. |
| W3-T3 | Recorded `complexity.cyclomatic` on `left_navigation` in `crates/bower-ui/src/picker/keys.rs:290`. | Existing test or implementation style extended by this task. |
| W3-T3 | Recorded `complexity.cyclomatic` on `menu_row_action` in `crates/bower-ui/src/picker/keys.rs:365`. | Existing test or implementation style extended by this task. |
| W3-T3 | Recorded `smells.function-length` on `every_key_maps_to_one_action` in `crates/bower-ui/src/picker/keys.rs:518`. | Existing test or implementation style extended by this task. |
| W3-T3 | Recorded `smells.function-length` on `sort_quick_filter_menu_and_preview_pointer_paths_map` in `crates/bower-ui/src/picker/keys.rs:996`. | Existing test or implementation style extended by this task. |
| W3-T3 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/picker/keys.rs:1039`. | Existing test or implementation style extended by this task. |
| W3-T3 | Recorded `smells.function-length` on `new` in `crates/bower-ui/src/picker/model.rs:500`. | Existing test or implementation style extended by this task. |
| W3-T3 | Recorded `smells.function-length` on `build_entries` in `crates/bower-ui/src/picker/model.rs:961`. | Existing test or implementation style extended by this task. |
