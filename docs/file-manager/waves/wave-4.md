# file-manager: wave 4

Depends on: W3
Delivers: The register, `Space` selection, one trash command, the durable undo and redo journal, the history overlay, and system clipboard paste.
Shared interfaces: `Register`, `UndoState`, the `items` rule, and the journal transport from design "Register and paste" and "Add the undo journal".

- [x] W4-T1 Add the register and undo modules | files: `crates/bower-core/src/{register,undo,lib}.rs` | test: `cargo test -p bower-core register` | commit: `feat(core): add the register and undo plans`
  - Why: R-109, R-110, R-111, R-112, R-128, R-129, R-136, R-137
  - Context: design "Register and paste", `AppState`, `Plan`, and the `bower-fs` journal.
  - Steps:
    1. Add `Register { items, cut }` and the item-list read that prefers the mark set.
    2. Add `wl-copy` and `wl-paste` calls through `ProcessSpec`, with a stub-friendly program lookup and percent-encoded `text/uri-list` paths.
    3. Add the undo and redo plan builders. Read the last record, check the path fingerprint, and append the inverse.
    4. Add the history rows for the overlay: kind, path, time, state.
    5. Cover an empty register, a cut register, a system paste, a bad URI, and a failed fingerprint.
  - Done when: the register and undo unit tests pass and no child runs in a test.
  - Watch: A move clears a cut register only after the task reports done. A remote URI is skipped with one message.

- [x] W4-T2 Add the file commands and remove `file:delete` | files: `crates/bower-core/src/{commands,catalog,state,plan,task}.rs` | test: `cargo test -p bower-core` | commit: `feat(core): add the file operation commands`
  - Why: R-109, R-110, R-112, R-118, R-128 to R-130, R-133, R-136, R-141, R-142
  - Context: the command table, `submit_plan`, `Plan`, and the task engine. Design "Add the operations" and "Add the undo journal".
  - Steps:
    1. Add `file:yank`, `file:cut`, `file:paste`, and `clipboard:clear` with the default chords. Add `file:duplicate` with `,d`.
    2. Make `select:toggle` move the cursor down one row. Add `select:all`, `select:none`, `select:invert`, `select:glob`, and `select:same-ext`.
    3. Remove the `file:copy`, `file:move`, and `file:delete` catalog rows. Bind `y` to `file:yank`, `x` to `file:cut`, and `d` and `D` to `file:trash`. Keep `yc` and `ym` as the `paste:copy` and `paste:move` children of `y`.
    4. Add `file:undo`, `file:redo`, and `undo:history`. A new completed operation clears the redo entries (D-104).
    5. Record a replace backup, a metadata record, and a partial task record. Add the task labels.
    6. Test two marks, a cut paste, a trash, an undo, a redo, a partial task, and the removed id.
  - Done when: the command tests pass and `file:delete` is absent from the catalog.
  - Watch: `commands.rs` is the shared hot file. Do not add a second item-list path. The `D` chord moves in the same task.

- [x] W4-T3 Draw the undo history and the paste feedback | files: `crates/bower-ui/src/{root,undo,lib}.rs` | test: `cargo test -p bower-ui undo` | commit: `feat(ui): add the undo history overlay`
  - Why: R-129, R-136, R-143
  - Context: the overlay model in `root.rs`, the palette pattern, and design "Add the undo journal".
  - Steps:
    1. Add `undo.rs` with the history rows and the selected row action.
    2. Add `Overlay::History` to the overlay model and the key walk.
    3. `Enter` on a done row sends undo for that record and every later done record in order. Stop at the first failure. Cap the list at 20 rows. `Enter` on an undone row sends redo to that row.
    4. Draw one empty row when the journal is empty.
    5. Test the open, the cursor, the Enter action, and the empty row.
  - Done when: the history overlay opens, draws the rows, and sends the right action.
  - Watch: The overlay takes no layout space. The journal stays in `bower-fs`.

- [x] W4-T4 Match trash marks to the freedesktop trash | files: `crates/bower-fs/src/trash.rs` | test: `cargo test -p bower-fs trash` | commit: `feat(fs): match trash marks`
  - Why: R-115, R-130, D-127
  - Context: `trash.rs`, the `Storage` trash calls from W1-T2, and the sidebar Trash place.
  - Steps:
    1. List the trash items and match a marked path under `files/` to its item.
    2. Restore the matched items, and return an error for a mark with no match.
    3. Empty every item and answer the count.
    4. Cover a matched restore, an unknown mark, and an empty trash on a temp trash directory.
  - Done when: the three tests pass and an unknown mark changes no file.
  - Watch: The `.trashinfo` original path is the source of truth. Do not restore a path that the info file does not name.

## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| W4-T1 | The path fingerprint compares `size` and `mtime_ns` only | `Entry` holds no inode, and the record keeps the inode for a later check (AG-15) |
| W4-T1 | Added `Journal::set_state` to `crates/bower-fs/src/undo.rs` with an atomic rewrite | R-129 needs a durable `Undone` state, and an inverse record would show two rows |
| W4-T2 | `TaskEngine` owns the one `Mutex<Option<Journal>>`; commands reach it through `cx.tasks` | One writer, and a worker append never races a state rewrite |
| W4-T2 | Added 14 lines to `crates/bower/src/main.rs` to load the journal at start | R-128 requires an undo after a restart |
| W4-T2 | Deleted `FileCopy`, `FileMove`, and `FileDelete` and their `lib.rs` re-exports | R-130 and D-83 remove the commands, not only the catalog rows |
| W4-T2 | `select_commands()` joins `full_registry`, and `nav_commands` keeps its 23 rows | The Select group is a file operation group (A-27) |
| W4-T3 | Extended the file set to `menu.rs` and `palette.rs` test lists | The removed ids break six view tests, and the wave must stay green |
| W4-T3 | `Enter` on a history row sends one undo or redo command per row and stops at the first failure | R-129 wants every later done entry, and one failure ends the walk |
| W4-T3 | `AppState::finish_paste` runs from `refresh_overlays` | A command cannot wait for a task, and a cut register clears only after the task reports done |
