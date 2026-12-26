# ux-ergonomics: wave 2

Depends on: W1
Delivers: `bower-core` shared contracts (`Outcome::Conflict`, `ConflictPrompt`/`ConflictChoice`, `SortOptions` on `Pane`/`RuntimeConfig`, `FrecencyStore`, `editor_rename` planner, `DragCancel` + new commands in `full_registry`, `find:current` enabled on SSH), updated `icons`/`rename`/`palette`/`menu` modules, and atomic frecency persistence in `bower`.
Shared interfaces: `design.md` Data and interfaces (`ConflictPrompt`, `ConflictChoice`, `Outcome::Conflict`, `FrecencyStore`, `editor_rename::plan_editor_rename`).

- [x] W2-T1 Add `Outcome::Conflict`, `SortOptions` wiring, `FrecencyStore`, `editor_rename`, `DragCancel`, and `find:current` SSH in `bower-core` | files: crates/bower-core/src/plan.rs, crates/bower-core/src/command.rs, crates/bower-core/src/layout.rs, crates/bower-core/src/state.rs, crates/bower-core/src/catalog.rs, crates/bower-core/src/frecency.rs, crates/bower-core/src/editor_rename.rs, crates/bower-core/src/lib.rs, crates/bower-core/src/commands/view_cmds.rs, crates/bower-core/tests/registry.rs, crates/bower-core/src/commands/tests/ssh_command.rs, crates/bower-core/src/commands/tests/file_delete.rs, crates/bower-ui/src/pane.rs, crates/bower-ui/src/root/commands.rs | test: cargo test -p bower-core -- layout state frecency editor_rename ssh_command file_delete && cargo test -p bower-core --test registry | commit: feat(core): add ConflictPrompt, SortOptions, FrecencyStore, editor_rename, DragCancel, and SSH find:current
  - Why: R-1, R-2, R-3, R-6, R-7, R-10, R-13, A-2, A-3, A-7, A-8, AG-1
  - Context: Read `crates/bower-core/src/{plan,command,layout,state,catalog,drag,lib}.rs`, `crates/bower-core/tests/registry.rs` (L34-73 `ADDED_IDS`), `crates/bower-core/src/commands/tests/{ssh_command.rs:289,file_delete.rs:308}`, `crates/bower-ui/src/pane.rs:176-181`, and `crates/bower-ui/src/root/commands.rs`. Adding `Outcome::Conflict(ConflictPrompt)` keeps `InputSpec` 3-field struct unchanged (`A-8`).
  - Steps:
    1. In `crates/bower-core/src/plan.rs`, add `ConflictPrompt` (`source`, `target`, `source_size`, `source_mtime`, `target_size`, `target_mtime`, `remaining`) and `ConflictChoice { pub policy: ConflictPolicy, pub apply_all: bool }`.
    2. In `crates/bower-core/src/command.rs`, add `Outcome::Conflict(ConflictPrompt)` and remove `"find:current"` from `remote_inapplicable` (`L369`). Add a temporary `Outcome::Conflict(_) => {}` arm in `crates/bower-ui/src/root/commands.rs` and `LineMode::All => None` arm in `crates/bower-ui/src/pane.rs` (filled in W3/W5) so the full workspace compiles cleanly.
    3. In `crates/bower-core/src/layout.rs` and `state.rs`: add `sort_options: SortOptions` to `Pane`, `PaneDefaults`, and `RuntimeConfig::from_config`, update `Pane::resort()` to call `bower_fs::sort_entries_with(..., self.sort_options)`, and add `pub trash_meta: HashMap<Location, (Option<Location>, Option<SystemTime>)>` on `AppState` for Trash pane enrichment (`R-9`).
    4. Create `crates/bower-core/src/frecency.rs` with pure `FrecencyRow { pub path: PathBuf, pub score: f64, pub last_visit: u64 }` and `FrecencyStore` (`record_visit`, `ranked(now, query)`, 200-entry cap, 30-day half-life decay, zero `std::fs`, `A-2`, `C-2`).
    5. Create `crates/bower-core/src/editor_rename.rs` with pure `plan_editor_rename(sources: &[Location], edited_names: &[String], exists: impl Fn(&Location) -> bool) -> Result<Plan>` (enforcing exact 1-to-1 line count, rejecting empty/slash/duplicate/colliding targets, and emitting two-phase temp renames for cycles like `a -> b, b -> a`, `A-3`, `AG-1`) plus `editor_launch_spec(editor: &str, terminal_template: &str, manifest_path: &Path, on_path: impl Fn(&str) -> bool) -> Result<ProcessSpec>` classifying GUI editors (`code`, `zed`, `subl`, `kate`, `gedit`, `gnome-text-editor`, `gvim`, `neovide`, `emacsclient`) vs terminal editors wrapped in `resolve_terminal` (`A-7`).
    6. Register `DragCancel` (`drag:cancel`) in `full_registry()` (`crates/bower-core/src/catalog.rs`, `lib.rs`) and add catalog rows + `ADDED_IDS` in `tests/registry.rs` for `pane:goto`, `nav:frecency`, `view:toggle-dirs-first`, `view:toggle-natural-sort`, `view:toggle-case-insensitive`, `file:bulk-rename`, `file:editor-rename`, and `find:content`. Update `ssh_command.rs:289` and `file_delete.rs:308` to reflect `find:current` being allowed on SSH.
    7. Add unit tests for `FrecencyStore` (decay, cap, ranking), `plan_editor_rename` (1-to-1 mismatch, collision, duplicate, swap cycle), `editor_launch_spec` (GUI vs terminal), and `DragCancel` in `full_registry()`.
  - Done when: `cargo test -p bower-core -- layout state frecency editor_rename ssh_command file_delete` and `cargo test -p bower-core --test registry` pass cleanly.
  - Watch: Keep `RuntimeConfig::default()` equal to `RuntimeConfig::from_config(&Config::default())` (`state.rs:588`).

- [x] W2-T2 Fix broken symlink icon, add `RenameForm` regex/template/counter transforms, and update `palette`/`menu` tests | files: crates/bower-ui/src/icons.rs, crates/bower-ui/src/rename.rs, crates/bower-ui/src/palette.rs, crates/bower-ui/src/menu.rs | test: cargo test -p bower-ui -- icons rename palette menu | commit: feat(ui): fix broken symlink icon, add RenameForm transforms, and update menu/palette
  - Why: R-3, R-4, R-7, R-8, R-10, R-13
  - Context: Read `crates/bower-ui/src/icons.rs` (L28-55), `crates/bower-ui/src/rename.rs` (L15-130), `crates/bower-ui/src/palette.rs` (L605-617, L783-805), and `crates/bower-ui/src/menu.rs` (L1780-1814). Remember `tests/theme.rs` bans raw style literals in `crates/bower-ui/src/*.rs`.
  - Steps:
    1. In `crates/bower-ui/src/icons.rs`: update `entry_icon` (`L28-35`) so `Kind::Symlink if entry.link_to.is_none() => IconName::FileX` (matching `kind_icon("broken")`), and add `"bz2" | "tgz" | "tbz2" | "txz" | "tzst"` to archive `suffix_icon` (`L48`).
    2. In `crates/bower-ui/src/rename.rs`: add transform modes to `RenameForm` — `apply_replace(find, replace, use_regex)` (substring or regex-style capture/replacement without adding a new regex crate, or simple wildcard/pattern + numbered template `{n}`, `{n:03}`, `{name}`, `{ext}`, `{stem}` counter expansion) with live preview and collision validation (`has_collisions() -> bool`). Add unit tests for template counters, find/replace, and collision detection.
    3. In `crates/bower-ui/src/palette.rs`: update `the_palette_hides_a_command_that_is_not_ready` (`L605-617`, `"drag:cancel"` is now ready!) and `ssh_pointer_palette_rows_follow_scheme_availability` (`L800`, `"find:current"` is now available on SSH).
    4. In `crates/bower-ui/src/menu.rs`: add `"view:toggle-dirs-first"`, `"view:toggle-natural-sort"`, and `"view:toggle-case-insensitive"` to the Sort section of `PaneFile`/`PaneEmpty`, and update `ssh_pointer_remote_pane_menu_keeps_only_allowed_rows` (`L1803`) for `"find:current"`.
  - Done when: `cargo test -p bower-ui -- icons rename palette menu` passes cleanly.

- [x] W2-T3 Add atomic TOML frecency persistence in `bower` | files: crates/bower/src/frecency.rs, crates/bower/src/persist.rs, crates/bower/src/lib.rs | test: cargo test -p bower --lib frecency persist | commit: feat(bower): add atomic frecency.toml persistence
  - Why: R-2, A-2, C-2, D-5
  - Context: Read `crates/bower/src/persist.rs` (L19-55), `crates/bower/src/atomic.rs`, and `crates/bower/src/lib.rs`. `DiskPersist` uses `atomic::write_atomic` for crash-safe persistence.
  - Steps:
    1. Create `crates/bower/src/frecency.rs` with `pub fn load(path: &Path) -> Vec<bower_core::frecency::FrecencyRow>` and `pub fn save(path: &Path, rows: &[bower_core::frecency::FrecencyRow]) -> io::Result<()>` using TOML serialization + `atomic::write_atomic`, plus `pub fn frecency_path(state_home: Option<&Path>, home: &Path) -> PathBuf` (`$XDG_STATE_HOME/bower/frecency.toml`).
    2. Add `pub frecency_path: PathBuf` and `pub fn frecency(&self, rows: &[bower_core::frecency::FrecencyRow])` to `DiskPersist` in `crates/bower/src/persist.rs`.
    3. Export `pub mod frecency;` from `crates/bower/src/lib.rs` and add unit tests covering round-trip save/load, missing file -> empty vec, and malformed file -> empty vec without panicking.
  - Done when: `cargo test -p bower --lib frecency persist` passes cleanly.

## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| W2-T1 | Updated struct literals in `crates/bower-core/src/tabs.rs`, `crates/bower-ui/src/root/tests/events.rs`, and `crates/bower/src/session.rs` outside the listed files. | Rust requires every `PaneDefaults` literal to set the new `sort_options` field. Risk is low and the changes are one-line field defaults. |
| W2-T1 | Added `#![allow(clippy::result_large_err)]` in `crates/bower-core/src/lib.rs`. | The specified `Outcome::Conflict(ConflictPrompt)` payload exceeds the Clippy large-error threshold. |
| W2-T1 | Left the `DiskPersist` literal in `crates/bower/src/main.rs` for W4-T1. | W2-T3 adds `frecency_path` to `DiskPersist`, and W4-T1 owns `main.rs`. |
| W2-T1 | Recorded `rust.panic` on `file_delete_hides_the_remote_inapplicable_rows` in `crates/bower-core/src/commands/tests/file_delete.rs:298`. | Existing test or implementation style extended by this task. |
| W2-T1 | Recorded `rust.panic` on `ssh_command_remote_only_rows_are_hidden_on_ssh` in `crates/bower-core/src/commands/tests/ssh_command.rs:277`. | Existing test or implementation style extended by this task. |
| W2-T1 | Recorded `complexity.cyclomatic` on `plan_editor_rename` in `crates/bower-core/src/editor_rename.rs:23`. | Existing test or implementation style extended by this task. |
| W2-T1 | Recorded `smells.function-length` on `plan_editor_rename` in `crates/bower-core/src/editor_rename.rs:23`. | Existing test or implementation style extended by this task. |
| W2-T1 | Recorded `smells.function-length` on `editor_launch_spec` in `crates/bower-core/src/editor_rename.rs:187`. | Existing test or implementation style extended by this task. |
| W2-T1 | Recorded `smells.parameter-count` on `editor_launch_spec` in `crates/bower-core/src/editor_rename.rs:187`. | Existing test or implementation style extended by this task. |
| W2-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-core/src/editor_rename.rs:287`. | Existing test or implementation style extended by this task. |
| W2-T1 | Recorded `rust.panic` on `a_simple_rename_is_one_move_item` in `crates/bower-core/src/editor_rename.rs:359`. | Existing test or implementation style extended by this task. |
| W2-T1 | Recorded `rust.panic` on `an_unchanged_name_adds_no_move` in `crates/bower-core/src/editor_rename.rs:370`. | Existing test or implementation style extended by this task. |
| W2-T1 | Recorded `rust.panic` on `a_swap_uses_a_two_phase_temp_rename` in `crates/bower-core/src/editor_rename.rs:378`. | Existing test or implementation style extended by this task. |
| W2-T1 | Recorded `rust.panic` on `a_chain_moves_the_free_target_first` in `crates/bower-core/src/editor_rename.rs:396`. | Existing test or implementation style extended by this task. |
| W2-T1 | Recorded `rust.panic` on `a_gui_editor_starts_directly_with_a_wait_flag` in `crates/bower-core/src/editor_rename.rs:411`. | Existing test or implementation style extended by this task. |
| W2-T1 | Recorded `rust.panic` on `every_known_gui_editor_starts_directly` in `crates/bower-core/src/editor_rename.rs:427`. | Existing test or implementation style extended by this task. |
| W2-T1 | Recorded `rust.panic` on `a_terminal_editor_is_wrapped_in_the_terminal` in `crates/bower-core/src/editor_rename.rs:451`. | Existing test or implementation style extended by this task. |
| W2-T1 | Recorded `rust.panic` on `a_terminal_editor_uses_the_first_terminal_on_path` in `crates/bower-core/src/editor_rename.rs:465`. | Existing test or implementation style extended by this task. |
| W2-T1 | Recorded `rust.panic` on `runtime_config_reads_the_fields_from_one_config` in `crates/bower-core/src/state.rs:624`. | Existing test or implementation style extended by this task. |
| W2-T1 | Recorded `rust.panic` on `a_duplicate_inherits_the_pane_defaults` in `crates/bower-core/src/tabs.rs:223`. | Existing test or implementation style extended by this task. |
| W2-T1 | Recorded `rust.panic` on `drag_cancel_is_registered_and_ready_in_the_full_registry` in `crates/bower-core/tests/registry.rs:275`. | Existing test or implementation style extended by this task. |
| W2-T1 | Recorded `smells.function-length` on `apply_outcome` in `crates/bower-ui/src/root/commands.rs:93`. | Existing test or implementation style extended by this task. |
| W2-T1 | Recorded `rust.panic` on `session_restore_applies_the_pane_defaults` in `crates/bower/src/session.rs:379`. | Existing test or implementation style extended by this task. |
| W2-T2 | Added the three sort toggles to `PaneEmpty` only. | `PaneFile` has no Sort section, and `docs/mouse/design.md` assigns Sort to `PaneEmpty`. |
| W2-T2 | Recorded `complexity.cyclomatic` on `ids_for_target` in `crates/bower-ui/src/menu.rs:300`. | Existing test or implementation style extended by this task. |
| W2-T2 | Recorded `smells.function-length` on `ids_for_target` in `crates/bower-ui/src/menu.rs:300`. | Existing test or implementation style extended by this task. |
| W2-T2 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/menu.rs:500`. | Existing test or implementation style extended by this task. |
| W2-T2 | Recorded `smells.function-length` on `every_target_builds_the_expected_entries` in `crates/bower-ui/src/menu.rs:1106`. | Existing test or implementation style extended by this task. |
| W2-T2 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/menu.rs:1173`. | Existing test or implementation style extended by this task. |
| W2-T2 | Recorded `smells.parameter-count` on `template_key` in `crates/bower-ui/src/rename.rs:216`. | Existing test or implementation style extended by this task. |
| W2-T2 | Recorded `smells.parameter-count` on `match_tokens` in `crates/bower-ui/src/rename.rs:397`. | Existing test or implementation style extended by this task. |
| W2-T2 | Recorded `smells.parameter-count` on `match_token` in `crates/bower-ui/src/rename.rs:414`. | Existing test or implementation style extended by this task. |
| W2-T2 | Recorded `smells.parameter-count` on `match_atom` in `crates/bower-ui/src/rename.rs:445`. | Existing test or implementation style extended by this task. |
| W2-T2 | Recorded `smells.parameter-count` on `match_group` in `crates/bower-ui/src/rename.rs:495`. | Existing test or implementation style extended by this task. |
| W2-T2 | Recorded `complexity.cyclomatic` on `expand_replacement` in `crates/bower-ui/src/rename.rs:513`. | Existing test or implementation style extended by this task. |
| W2-T2 | Recorded `smells.parameter-count` on `expand_replacement` in `crates/bower-ui/src/rename.rs:513`. | Existing test or implementation style extended by this task. |
| W2-T2 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/rename.rs:715`. | Existing test or implementation style extended by this task. |
| W2-T3 | Used `cargo test -p bower --lib -- frecency persist` for the two test filters. | `cargo test` accepts one positional filter before `--`. |
| W2-T3 | Left `crates/bower/src/main.rs` `DiskPersist` wiring for W4-T1. | `main.rs` is owned by W4-T1 and supplies the new `frecency_path` field. |
| W2-T3 | Recorded `duplication.block` on `duplicate` in `crates/bower/src/frecency.rs:110`. | Existing test or implementation style extended by this task. |
| W2-T3 | Recorded `duplication.block` on `duplicate` in `crates/bower/src/frecency.rs:135`. | Existing test or implementation style extended by this task. |
| W2-T3 | Recorded `rust.panic` on `entry_names` in `crates/bower/src/frecency.rs:135`. | Existing test or implementation style extended by this task. |
| W2-T3 | Recorded `rust.panic` on `set_mode` in `crates/bower/src/frecency.rs:151`. | Existing test or implementation style extended by this task. |
| W2-T3 | Recorded `rust.panic` on `probe_stderr` in `crates/bower/src/frecency.rs:156`. | Existing test or implementation style extended by this task. |
| W2-T3 | Recorded `duplication.block` on `duplicate` in `crates/bower/src/frecency.rs:164`. | Existing test or implementation style extended by this task. |
| W2-T3 | Recorded `rust.panic` on `probe_error_report` in `crates/bower/src/frecency.rs:171`. | Existing test or implementation style extended by this task. |
| W2-T3 | Recorded `rust.panic` on `a_missing_file_gives_an_empty_list_and_writes_no_file` in `crates/bower/src/frecency.rs:206`. | Existing test or implementation style extended by this task. |
| W2-T3 | Recorded `rust.panic` on `a_save_then_a_load_round_trips_the_frecency_rows` in `crates/bower/src/frecency.rs:214`. | Existing test or implementation style extended by this task. |
| W2-T3 | Recorded `rust.panic` on `an_empty_row_list_round_trips` in `crates/bower/src/frecency.rs:232`. | Existing test or implementation style extended by this task. |
| W2-T3 | Recorded `rust.panic` on `a_malformed_file_gives_an_empty_list_without_panic` in `crates/bower/src/frecency.rs:244`. | Existing test or implementation style extended by this task. |
| W2-T3 | Recorded `rust.panic` on `a_failed_save_keeps_the_old_file_and_no_temp_file` in `crates/bower/src/frecency.rs:259`. | Existing test or implementation style extended by this task. |
| W2-T3 | Recorded `rust.panic` on `a_frecency_save_writes_rows_once_and_loads_back` in `crates/bower/src/persist.rs:321`. | Existing test or implementation style extended by this task. |
