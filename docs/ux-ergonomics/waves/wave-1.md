# ux-ergonomics: wave 1

Depends on: none
Delivers: `SortOptions` (natural, dirs-first, case-insensitive), 4 new archive formats (`.tar.zst`/`.tzst`, `.tar.xz`/`.txz`, `.tar.bz2`/`.tbz2`, `.7z`), `.trashinfo` `DeletionDate=` + per-mount `.Trash-$uid` discovery, NUL-delimited `find` + `rg` `ContentSearchJob`, and `[general]` sort keys + `LineMode::All` in `bower-config`.
Shared interfaces: `design.md` Data and interfaces (`SortOptions`, `TrashItem.deleted_at`, `ArchiveFormat`, `ContentSearchJob`, `LineMode::All`).

- [x] W1-T1 Implement `SortOptions` (natural, dirs-first, case-insensitive) in `bower-fs::sort` | files: crates/bower-fs/src/sort.rs, crates/bower-fs/src/lib.rs | test: cargo test -p bower-fs -- sort | commit: feat(fs): add natural, dirs-first, and case-insensitive sort options
  - Why: R-3, A-1
  - Context: Read `crates/bower-fs/src/sort.rs` (L14-158) and `crates/bower-fs/src/lib.rs` (L42). Existing test `name_sort_is_case_sensitive` asserts `sort_entries` uses case-sensitive raw byte order, and `reverse_keeps_equal_rows_in_order` asserts stable sorting.
  - Steps:
    1. Add `#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)] pub struct SortOptions { pub dirs_first: bool, pub natural: bool, pub case_insensitive: bool }` and `pub fn sort_entries_with(entries: &mut [Entry], key: SortKey, reverse: bool, options: SortOptions)` in `crates/bower-fs/src/sort.rs`.
    2. Keep `pub fn sort_entries(entries: &mut [Entry], key: SortKey, reverse: bool)` delegating to `sort_entries_with(entries, key, reverse, SortOptions::default())` so existing tests stay green.
    3. Implement natural numeric-run comparison (`file2` < `file10`, comparing digit runs by numeric value then length/lex tie-break), case-insensitive ASCII/UTF-8 lowercase comparison, and `dirs_first` grouping (directories before non-directories regardless of `reverse` on the primary key).
    4. Re-export `SortOptions` and `sort_entries_with` from `crates/bower-fs/src/lib.rs`.
    5. Add unit tests covering natural sort (`file1`, `file2`, `file10`, `v1.2`, `v1.10`), dirs-first (normal and reversed), case-insensitive sort, and stable equal-row ordering.
  - Done when: `cargo test -p bower-fs -- sort` passes with all existing and new sort tests green.
  - Watch: Preserve `sort_entries` default (`dirs_first: false, natural: false, case_insensitive: false`) so `name_sort_is_case_sensitive` does not break.

- [x] W1-T2 Add `.tar.zst`, `.tar.xz`, `.tar.bz2`, and `.7z` support in `bower-fs::archive` | files: Cargo.toml, Cargo.lock, deny.toml, crates/bower-fs/Cargo.toml, crates/bower-fs/src/archive.rs, crates/bower-fs/tests/archive.rs | test: cargo test -p bower-fs -- archive && cargo deny check | commit: feat(fs): support tar.zst, tar.xz, tar.bz2, and 7z archive formats
  - Why: R-8, Q-2, A-4, AG-3
  - Context: Read `Cargo.toml` (L35-55), `deny.toml` (L1-25), `crates/bower-fs/Cargo.toml` (L14-25), `crates/bower-fs/src/archive.rs` (L29-190, L900-985, L1220-1230), and `crates/bower-fs/tests/archive.rs` (L80-130). All 7 `ArchiveFormat` match sites in `archive.rs` and `tests/archive.rs` must handle the new variants.
  - Steps:
    1. Add `zstd`, `bzip2`, `xz2`, and `sevenz-rust2` to `[workspace.dependencies]` in `Cargo.toml` and to `crates/bower-fs/Cargo.toml`. Run `cargo deny check` immediately and ensure all transitive licenses comply with `deny.toml` (`AG-3`).
    2. Extend `ArchiveFormat` with `TarZst`, `TarXz`, `TarBz2`, and `SevenZ`; extend `format_of` for `.tar.zst`/`.tzst`, `.tar.xz`/`.txz`, `.tar.bz2`/`.tbz2`, and `.7z`.
    3. Wire `TarZst`/`TarXz`/`TarBz2` through `tar_reader`, `list`, `extract_with` (preserving zip-bomb `max_bytes`, symlink/traversal guards, cancel, and progress), `Compressor::write`, `ArchiveStorage::tree`, and `read_entry`.
    4. Wire `SevenZ` through `sevenz-rust2` for `list`, `extract_with` (enforcing `max_bytes`, path-escape/symlink checks, cancel, progress, partial-output cleanup), `Compressor::write`, `ArchiveStorage::tree`, and `read_entry`.
    5. Extend `archive.rs` unit tests and `crates/bower-fs/tests/archive.rs` fixtures to round-trip compress, list, browse, and extract all 4 new formats plus corrupt-archive parse error handling.
  - Done when: `cargo test -p bower-fs -- archive` and `cargo deny check` pass cleanly.
  - Watch: Maintain every security guard from `fs-hardening` (`max_bytes` zip-bomb cap, no `..` traversal, no pre-existing intermediate symlink escape, partial cleanup on cancel/error) on all 4 new formats.

- [x] W1-T3 Parse `DeletionDate=` from `.trashinfo` and discover per-mount `.Trash-$uid` entries | files: crates/bower-fs/src/storage.rs, crates/bower-fs/src/trash.rs, crates/bower-fs/src/local.rs | test: cargo test -p bower-fs -- trash local | commit: feat(fs): parse .trashinfo DeletionDate and discover per-mount Trash directories
  - Why: R-9
  - Context: Read `crates/bower-fs/src/storage.rs` (L131-138 `TrashItem`), `crates/bower-fs/src/trash.rs` (L84-125, L213-245), and `crates/bower-fs/src/local.rs` (L149-174, L597-628 `visible_trash_item`). `TrashItem` has only 2 struct literals (`local.rs:607`, `trash.rs:106`).
  - Steps:
    1. Add `pub deleted_at: Option<SystemTime>` to `TrashItem` in `crates/bower-fs/src/storage.rs`.
    2. In `crates/bower-fs/src/trash.rs`, replace `original_of` / `parse_original` with a single-read `parse_trashinfo(text: &str) -> (Option<Location>, Option<SystemTime>)` that parses both `Path=` (percent-decoded) and `DeletionDate=` (`YYYY-MM-DDTHH:MM:SS`, optional `Z`/offset -> `SystemTime`).
    3. Add per-mount trash root discovery `trash_roots(mounts: &[Mount], xdg_trash: &Path, uid: u32) -> Vec<PathBuf>` checking `<mount>/.Trash-{uid}` and `<mount>/.Trash/{uid}` alongside `xdg_trash` (skipping missing/unreadable dirs), and use it in `Local::trash_items` (also mapping `trash::TrashItem.time_deleted` into `deleted_at`).
    4. Add unit tests in `trash.rs` covering `parse_trashinfo` (`Path=` + `DeletionDate=`), malformed dates returning `None`, and `trash_roots` discovering per-mount `.Trash-{uid}` alongside `$XDG_DATA_HOME/Trash`.
  - Done when: `cargo test -p bower-fs -- trash local` passes cleanly.

- [x] W1-T4 Unify NUL-delimited `find` helpers and add `rg` `ContentSearchJob` | files: crates/bower-fs/src/find.rs | test: cargo test -p bower-fs -- find | commit: feat(fs): unify NUL-delimited find and add ripgrep ContentSearchJob
  - Why: R-10, N-2, A-6
  - Context: Read `crates/bower-fs/src/find.rs` (L131-175, L252-330, L367-590). `FileListJob` already uses `raw_argv` (`--print0`/`--null`) and `parse_raw`; legacy `argv`/`parse_line` still use line mode.
  - Steps:
    1. Update `argv` (`find.rs:131-149`) to include `--print0` (`fd`) and `--null` (`rg`) and update `argv_names_the_depth_and_the_pattern` / `parse_line_maps_relative_and_absolute` tests to match NUL-delimited semantics.
    2. Add `#[derive(Clone, Debug, PartialEq, Eq)] pub struct ContentMatch { pub path: PathBuf, pub line: u32, pub column: u32, pub snippet: String }` and `pub struct ContentSearchJob` running `rg --vimgrep --null --no-heading --color never --max-count 200 -- <query> <root>` on a background thread with `ScanCancel` and `mpsc::Receiver<Vec<ContentMatch>>`.
    3. Add pure `pub fn parse_rg_vimgrep_null(bytes: &[u8], root: &Path) -> Vec<ContentMatch>` parsing `<path>\0<line>:<col>:<text>\n` safely (preserving colons/spaces in paths and snippets).
    4. Add unit tests for `parse_rg_vimgrep_null` (paths with colons/spaces, multi-line snippets, malformed lines) and `ContentSearchJob` returning `Err(NotFound)` / clean error if `rg` is missing.
  - Done when: `cargo test -p bower-fs -- find` passes cleanly.

- [x] W1-T5 Add `[general]` sort flags and `LineMode::All` in `bower-config` | files: crates/bower-config/src/config.rs, crates/bower-config/src/defaults.rs | test: cargo test -p bower-config | commit: feat(config): add dirs_first, natural_sort, case_insensitive, and LineMode::All
  - Why: R-3, R-4, A-1, A-5
  - Context: Read `crates/bower-config/src/config.rs` (L58-68 `LineMode`, L101-140 `General`, L492-495) and `crates/bower-config/src/defaults.rs` (L13-70 `CONFIG_TEXT`). `the_default_text_parses_to_the_default_value` and `write_defaults.rs` assert `CONFIG_TEXT` parses to `Config::default()`.
  - Steps:
    1. Add `All` variant to `LineMode` (`#[serde(rename_all = "lowercase")]`) in `crates/bower-config/src/config.rs`.
    2. Add `pub dirs_first: bool`, `pub natural_sort: bool`, and `pub case_insensitive: bool` to `General` with defaults `true`, `true`, `true` (`A-1`).
    3. Update `defaults::CONFIG_TEXT` in `crates/bower-config/src/defaults.rs` to document and set `dirs_first = true`, `natural_sort = true`, `case_insensitive = true`, and mention `"all"` in the `linemode` comment.
    4. Add unit tests verifying `linemode = "all"` and the three sort booleans parse and round-trip with `Config::default()`.
  - Done when: `cargo test -p bower-config` passes (including `the_default_text_parses_to_the_default_value` and `write_defaults`).
  - Watch: `bower-ui/src/pane.rs` and `bower-core/src/commands/view_cmds.rs` have exhaustive `match` on `LineMode` — those compile updates land in W2/W3 (run `cargo test -p bower-config` for W1-T5).

## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| W1-T1 | Recorded `smells.parameter-count` on `compare_with` in `crates/bower-fs/src/sort.rs:55`. | Existing test or implementation style extended by this task. |
| W1-T1 | Recorded `complexity.cyclomatic` on `compare_natural` in `crates/bower-fs/src/sort.rs:120`. | Existing test or implementation style extended by this task. |
| W1-T2 | Recorded `complexity.cyclomatic` on `format_of` in `crates/bower-fs/src/archive.rs:50`. | Existing test or implementation style extended by this task. |
| W1-T2 | Recorded `smells.parameter-count` on `extract_with` in `crates/bower-fs/src/archive.rs:107`. | Existing test or implementation style extended by this task. |
| W1-T2 | Recorded `complexity.cyclomatic` on `write` in `crates/bower-fs/src/archive.rs:207`. | Existing test or implementation style extended by this task. |
| W1-T2 | Recorded `complexity.cyclomatic` on `tar` in `crates/bower-fs/src/archive.rs:280`. | Existing test or implementation style extended by this task. |
| W1-T2 | Recorded `smells.function-length` on `append_sevenz_entry` in `crates/bower-fs/src/archive.rs:335`. | Existing test or implementation style extended by this task. |
| W1-T2 | Recorded `duplication.block` on `duplicate` in `crates/bower-fs/src/archive.rs:356`. | Existing test or implementation style extended by this task. |
| W1-T2 | Recorded `duplication.block` on `duplicate` in `crates/bower-fs/src/archive.rs:370`. | Existing test or implementation style extended by this task. |
| W1-T2 | Recorded `duplication.block` on `duplicate` in `crates/bower-fs/src/archive.rs:1624`. | Existing test or implementation style extended by this task. |
| W1-T2 | Recorded `rust.panic` on `encode_tar` in `crates/bower-fs/src/archive.rs:1648`. | Existing test or implementation style extended by this task. |
| W1-T2 | Recorded `rust.panic` on `raw_tar_bytes` in `crates/bower-fs/src/archive.rs:1678`. | Existing test or implementation style extended by this task. |
| W1-T2 | Recorded `rust.panic` on `each_format_extracts_its_two_files` in `crates/bower-fs/src/archive.rs:1809`. | Existing test or implementation style extended by this task. |
| W1-T2 | Recorded `rust.panic` on `list_answers_both_names_for_each_format` in `crates/bower-fs/src/archive.rs:1819`. | Existing test or implementation style extended by this task. |
| W1-T2 | Recorded `rust.panic` on `compress_writes_an_archive_that_extracts_again` in `crates/bower-fs/src/archive.rs:1833`. | Existing test or implementation style extended by this task. |
| W1-T2 | Recorded `rust.panic` on `a_bad_archive_reports_a_parse_error` in `crates/bower-fs/src/archive.rs:1862`. | Existing test or implementation style extended by this task. |
| W1-T2 | Recorded `duplication.block` on `duplicate` in `crates/bower-fs/src/archive.rs:1863`. | Existing test or implementation style extended by this task. |
| W1-T2 | Recorded `complexity.cyclomatic` on `an_entry_name_that_leaves_the_target_is_denied` in `crates/bower-fs/src/archive.rs:1887`. | Existing test or implementation style extended by this task. |
| W1-T2 | Recorded `smells.function-length` on `an_entry_name_that_leaves_the_target_is_denied` in `crates/bower-fs/src/archive.rs:1887`. | Existing test or implementation style extended by this task. |
| W1-T2 | Recorded `rust.panic` on `an_entry_name_that_leaves_the_target_is_denied` in `crates/bower-fs/src/archive.rs:1887`. | Existing test or implementation style extended by this task. |
| W1-T2 | Recorded `rust.panic` on `the_backend_lists_one_level_of_each_format` in `crates/bower-fs/src/archive.rs:1978`. | Existing test or implementation style extended by this task. |
| W1-T2 | Recorded `rust.panic` on `the_backend_reads_one_entry_and_its_range` in `crates/bower-fs/src/archive.rs:2006`. | Existing test or implementation style extended by this task. |
| W1-T2 | Recorded `rust.panic` on `a_damaged_container_gives_a_parse_error` in `crates/bower-fs/src/archive.rs:2056`. | Existing test or implementation style extended by this task. |
| W1-T2 | Recorded `duplication.block` on `duplicate` in `crates/bower-fs/src/archive.rs:2057`. | Existing test or implementation style extended by this task. |
| W1-T2 | Recorded `rust.panic` on `compress_keeps_a_tree_deeper_than_eight_levels` in `crates/bower-fs/src/archive.rs:2210`. | Existing test or implementation style extended by this task. |
| W1-T2 | Recorded `rust.panic` on `compress_and_extract_restore_the_executable_bit` in `crates/bower-fs/src/archive.rs:2249`. | Existing test or implementation style extended by this task. |
| W1-T2 | Recorded `rust.panic` on `a_preexisting_symlink_in_the_target_is_denied` in `crates/bower-fs/src/archive.rs:2331`. | Existing test or implementation style extended by this task. |
| W1-T2 | Recorded `rust.panic` on `an_archive_over_max_bytes_aborts_and_removes_partial_files` in `crates/bower-fs/src/archive.rs:2361`. | Existing test or implementation style extended by this task. |
| W1-T2 | Recorded `rust.panic` on `a_cancel_mid_extract_removes_the_partial_file` in `crates/bower-fs/src/archive.rs:2388`. | Existing test or implementation style extended by this task. |
| W1-T2 | Recorded `rust.panic` on `a_cancel_mid_compress_removes_the_archive` in `crates/bower-fs/src/archive.rs:2421`. | Existing test or implementation style extended by this task. |
| W1-T2 | Recorded `duplication.block` on `duplicate` in `crates/bower-fs/tests/archive.rs:19`. | Existing test or implementation style extended by this task. |
| W1-T2 | Recorded `smells.function-length` on `build_fixture` in `crates/bower-fs/tests/archive.rs:104`. | Existing test or implementation style extended by this task. |
| W1-T2 | Recorded `rust.panic` on `build_fixture` in `crates/bower-fs/tests/archive.rs:104`. | Existing test or implementation style extended by this task. |
| W1-T2 | Recorded `smells.function-length` on `archive_fixtures_open_list_read_and_copy_out` in `crates/bower-fs/tests/archive.rs:208`. | Existing test or implementation style extended by this task. |
| W1-T2 | Recorded `rust.panic` on `archive_fixtures_open_list_read_and_copy_out` in `crates/bower-fs/tests/archive.rs:208`. | Existing test or implementation style extended by this task. |
| W1-T2 | Recorded `rust.panic` on `archive_write_calls_keep_the_container` in `crates/bower-fs/tests/archive.rs:269`. | Existing test or implementation style extended by this task. |
| W1-T2 | Recorded `rust.panic` on `archive_round_trips_compress_list_and_extract_every_format` in `crates/bower-fs/tests/archive.rs:299`. | Existing test or implementation style extended by this task. |
| W1-T2 | Recorded `rust.panic` on `archive_damaged_container_gives_a_parse_error` in `crates/bower-fs/tests/archive.rs:361`. | Existing test or implementation style extended by this task. |
| W1-T2 | Recorded `duplication.block` on `duplicate` in `crates/bower-fs/tests/archive.rs:363`. | Existing test or implementation style extended by this task. |
| W1-T3 | Recorded `duplication.block` on `duplicate` in `crates/bower-fs/src/local.rs:619`. | Existing test or implementation style extended by this task. |
| W1-T3 | Recorded `complexity.cyclomatic` on `parse_time` in `crates/bower-fs/src/trash.rs:371`. | Existing test or implementation style extended by this task. |
| W1-T3 | Recorded `rust.panic` on `list_at_reads_the_deletion_date_of_each_item` in `crates/bower-fs/src/trash.rs:830`. | Existing test or implementation style extended by this task. |
| W1-T3 | Recorded `rust.panic` on `trash_roots_discovers_per_mount_folders` in `crates/bower-fs/src/trash.rs:844`. | Existing test or implementation style extended by this task. |
| W1-T4 | Recorded `duplication.block` on `duplicate` in `crates/bower-fs/src/find.rs:143`. | Existing test or implementation style extended by this task. |
| W1-T4 | Recorded `duplication.block` on `duplicate` in `crates/bower-fs/src/find.rs:480`. | Existing test or implementation style extended by this task. |
| W1-T4 | Recorded `smells.parameter-count` on `run_content_search` in `crates/bower-fs/src/find.rs:521`. | Existing test or implementation style extended by this task. |
| W1-T4 | Recorded `rust.panic` on `content_search_job_reports_a_missing_program` in `crates/bower-fs/src/find.rs:917`. | Existing test or implementation style extended by this task. |
| W1-T4 | Recorded `rust.panic` on `content_search_job_sends_ripgrep_matches` in `crates/bower-fs/src/find.rs:929`. | Existing test or implementation style extended by this task. |
| W1-T5 | Recorded `rust.panic` on `linemode_all_parses_and_round_trips` in `crates/bower-config/src/config.rs:509`. | Existing test or implementation style extended by this task. |
| W1-T5 | Recorded `rust.panic` on `the_sort_flags_default_to_true_and_parse` in `crates/bower-config/src/config.rs:519`. | Existing test or implementation style extended by this task. |
| W1-T5 | Recorded `rust.panic` on `the_default_config_general_table_holds_the_sort_flags` in `crates/bower-config/src/defaults.rs:568`. | Existing test or implementation style extended by this task. |
