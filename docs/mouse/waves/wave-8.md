# mouse: wave 8

Depends on: W7
Delivers: Updated command titles, menu row order, ready Decompress and Compress commands, and multi-selection menu filtering.
Shared interfaces: `MenuContext`, `menu::ids_for_target`, `commands::file_commands`, `task.rs` Compress path.

- [x] W8-T1 Add command titles and archive commands | files: crates/bower-core/src/{commands,catalog.rs,task.rs,undo.rs} | test: `cargo test -p bower-core` | commit: `feat(core): add decompress and compress commands`
  - Why: R-193, R-195, D-188, D-191
  - Context: Read `crates/bower-core/src/commands/file_cmds.rs`, `nav_cmds.rs`, `catalog.rs`, `task.rs` around `PlanKind::Compress`, and `undo.rs` locations.
  - Steps:
    1. Change titles: `pane:enter` to `Open`, `file:yank` to `Copy`, and `file:extract` to `Decompress`.
    2. Add `FileExtract` and `FileCompress` commands with chords `Ctrl+e` and `Ctrl+Shift+e`. Both reject inside an archive.
    3. `FileExtract` builds one Extract plan for the cursor archive or marked archives. Each archive extracts beside itself.
    4. `FileCompress` asks `Archive name` with default `selection.zip` in the focused directory. The answer builds one Compress plan from the item list.
    5. Make task execution compress all plan items with one target into one archive call. Deduplicate destination locations for undo.
    6. Add command, plan, multi-source archive, undo, and archive-rejection tests.
  - Done when: Core tests pass and the full registry uses the ready commands with the new titles.

- [x] W8-T2 Update menu order and multi-selection | files: crates/bower-ui/src/{menu.rs,root/keys.rs,palette.rs,root/tests} | test: `cargo test -p bower-ui menu` and `cargo test -p bower-ui root` | commit: `feat(ui): update context menu order and multi-selection`
  - Why: R-193, R-194, R-196, D-189, D-190
  - Context: Read `crates/bower-ui/src/menu.rs`, `root/keys.rs::menu_context`, and menu tests.
  - Steps:
    1. Add `multi_selection: bool` to `MenuContext` and set it when more than one entry is marked.
    2. Update pane menu tables with the new Open order, folder Open only, and Compress in Edit. Keep Decompress on archive rows.
    3. Hide `pane:enter`, `file:open-with`, and `preview:open` for pane row menus when `multi_selection` is true.
    4. Update all `MenuContext` literals and add menu tests for titles, order, folder no Preview, Decompress and Compress rows, and multi-selection hiding and keeping Compress.
  - Done when: Menu and root tests pass with no unavailable row and the new titles.

## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| W8-T1 | Prompt `Archive name` with default `selection.zip` | The initial design asks for one archive name in the focused directory |
| W8-T2 | Folder menus keep `Open` only and no `Open with` | The user asked to remove Preview and folder rows never had Open with |
| W8-T2 | Decompress stays on archive rows; Compress spans item rows | Extract acts on archives and compress acts on any item list |
