# mouse: wave 1

Depends on: none
Delivers: Core shortcut lookup, notice dismissal, menu target model, drag state model, and drop duplicate flag.
Shared interfaces: `design.md` Data and interfaces.

- [x] W1-T1 Add live command shortcut lookup | files: crates/bower-core/src/keymap.rs, crates/bower-core/src/chord.rs | test: `cargo test -p bower-core keymap` | commit: `feat(core): add command shortcut lookup`
  - Why: R-181, A-70, C-36
  - Context: Read `crates/bower-core/src/keymap.rs` around `Bindings` and `crates/bower-core/src/chord.rs` around `Trie`.
  - Steps:
    1. Add a `Trie` helper that gives the first sequence bound to a command id, searched in stable chord order.
    2. Add `Bindings::shortcut_for(&self, id: CommandId) -> Option<String>`, returning the first live chord text across sections. Prefer `Mgr`, then `Sidebar`, then the remaining sections.
    3. Add tests for a default chord, a remapped chord, a command with several chords, and a missing command.
  - Done when: The shortcut text follows the live bindings and the keymap tests pass.

- [x] W1-T2 Add notice dismissal by index | files: crates/bower-core/src/notifier.rs | test: `cargo test -p bower-core notifier` | commit: `feat(core): dismiss notices by index`
  - Why: R-180, D-171
  - Context: Read `crates/bower-core/src/notifier.rs` around `Notice` and `Notifier`.
  - Steps:
    1. Add `Notifier::dismiss(&self, index: usize)` that removes one entry under the existing lock. An out-of-range index changes nothing.
    2. Add tests for a middle removal, an out-of-range index, and an empty list.
  - Done when: A valid index removes only that notice and the notifier tests pass.

- [x] W1-T3 Add the menu target, context, entry, and window model | files: crates/bower-ui/src/menu.rs | test: `cargo test -p bower-ui menu` | commit: `feat(ui): add menu targets and entries`
  - Why: R-181, R-182, R-192, N-36, N-39, D-173, D-182, D-183, D-184
  - Context: Read `docs/mouse/design.md` sections "Context menus by location", "Data and interfaces", and "Decisions". Read `crates/bower-ui/src/menu.rs`.
  - Steps:
    1. Add `MenuTarget { PaneFile, PaneFolder, PaneArchive, PaneExecutable, PaneEmpty, SidebarFixed, SidebarFolder, SidebarFile, SidebarMore, TabChip(usize), TabBar }`, `MenuEntry { Row(MenuRow), Separator }`, and `MenuPanel { rows, cursor, first }` with ten-row `window()` and `follow()`.
    2. Extend `MenuContext` with `cursor_kind: bower_shared::Kind`, `is_archive`, `is_executable`, `is_trash_place`, and `is_mount_place`. Keep the existing booleans.
    3. Add `MenuRow.shortcut: Option<String>`. Add `ids_for_target(target) -> Vec<MenuSection>` with the exact section lists from the design table.
    4. Add `rows_for_target(registry, target, context, place) -> Vec<MenuEntry>` that drops missing ids, applies `can_run` and `Command::available`, inserts one separator between sections, and keeps no empty section. Extend `can_run` so `pane:close` and `pane:swap` need a second pane and `view:split-v` and `view:split-h` need one pane.
    5. Make `MenuPanel` count separators as rows and skip them for cursor moves and hover. Keep a wrapper for the current menu code until W6 replaces it, or update its callers in this file only.
    6. Add tests for every target, archive hiding, executable row, Trash row, mount row, one-pane and two-pane rows, separator skip and count, and `MenuPanel` follow at both ends.
  - Done when: Every target table builds the expected entries and the panel follows the cursor in a ten-row window.

- [x] W1-T4 Add the plain drag state model | files: crates/bower-ui/src/drag_ui.rs, crates/bower-ui/src/lib.rs | test: `cargo test -p bower-ui drag_ui` | commit: `feat(ui): add drag state model`
  - Why: R-186 to R-191, N-38, D-177, D-178, D-180, D-185, D-186
  - Context: Read `docs/mouse/design.md` Approach steps 11 to 14 and Data and interfaces. Read `crates/bower-core/src/drag.rs`.
  - Steps:
    1. Add `SPRING_LOAD_DELAY = Duration::from_millis(600)`, `DragMods { shift, ctrl }`, `DragHover`, and `DragUi` with the fields from the design. Keep the module plain data with no gpui context and no file calls.
    2. Add start, moved, modifier, hover, spring-due, nested-open, cancel, and drop-target helpers. Define `effective_action` with Ctrl over Shift and `duplicate` when Ctrl is held and the target equals the press directory.
    3. Add tests for threshold start, marked-set entries, Ctrl-without-move, Ctrl-with-move, Shift move, Ctrl over Shift, 600 ms due, nested hover keeping the original directory, move-off reset, and cancel.
  - Done when: The drag state tests pass with no window and no file call.

- [x] W1-T5 Add the duplicate flag to drop answers | files: crates/bower-ui/src/dropzone.rs | test: `cargo test -p bower-ui dropzone` | commit: `feat(ui): mark duplicate drop answers`
  - Why: R-189, R-190, D-179, D-185
  - Context: Read `crates/bower-ui/src/dropzone.rs` around `ZoneAnswer` and `plan_for`.
  - Steps:
    1. Add `pub duplicate: bool` to `ZoneAnswer`, default false in `zone_answer`.
    2. Add a helper that sets `duplicate` when Ctrl is held and the target equals the drag-start directory. Keep `accepts` false for the normal no-Ctrl source-directory drop.
    3. Add tests for plain copy, Shift move, Ctrl copy to another directory, Ctrl duplicate on the source directory, and no Ctrl source rejection.
  - Done when: The duplicate answer is explicit and the dropzone tests pass.

## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| W1-T3 | Updated the `MenuContext` literals in `root/keys.rs` and `palette.rs` with default new fields | The new required fields break those two literals without this small caller update |
