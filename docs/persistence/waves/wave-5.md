# persistence: wave 5

Depends on: none
Delivers: The favorites data schema holds files, and the core sidebar and commands manage file favorites.
Shared interfaces: `design.md` Favorite-file extension Data and interfaces.

- [x] W5-T1 Add the `files` array to the favorites schema | files: crates/bower-config/src/favorites.rs, crates/bower-config/src/lib.rs, crates/bower-config/tests | test: `cargo test -p bower-config favorites` | commit: `feat(config): add file rows to favorites schema`
  - Why: R-160, N-32, C-32, D-158
  - Context: Read `design.md` Favorite-file extension Approach step 12 and Data and interfaces. Read `crates/bower-config/src/favorites.rs`.
  - Steps:
    1. Add `FavoritesData { folders: Vec<FavoriteRow>, files: Vec<FavoriteRow> }` and `parse_favorites` / `favorites_text`. Keep `parse_rows` and `rows_text` as folder-only wrappers so old callers and tests still work.
    2. `FavoritesFile` gets a `files` field with `#[serde(default)]`. Deduplicate each array by path separately.
    3. Format both arrays in stable order, with `items` first and `files` second. Keep comments out of the generated text, as the current formatter does.
    4. Add tests for old text without `files`, new text with both arrays, duplicate paths in each array, malformed text, and an empty file.
    5. Re-export `FavoritesData`, `parse_favorites`, and `favorites_text` in `crates/bower-config/src/lib.rs`.
  - Done when: Old text loads with empty files, round-trip preserves both arrays, and the crate tests pass.

- [ ] W5-T2 Add the core file-favorite model and commands | files: crates/bower-core/src/state.rs, crates/bower-core/src/sidebar.rs, crates/bower-core/src/lib.rs, crates/bower-core/src/commands/favorite_cmds.rs, crates/bower-core/src/commands/sidebar_cmds.rs, crates/bower-core/src/commands/mod.rs, crates/bower-core/src/catalog.rs, crates/bower-core/src/commands/tests | test: `cargo test -p bower-core favorite` and `cargo test -p bower-core sidebar` | commit: `feat(core): add favorite files and list commands`
  - Why: R-161 to R-167, A-56, A-58, A-59, A-61, D-159, D-163
  - Context: Read `design.md` Favorite-file extension Approach steps 13 to 16 and Data and interfaces. Read `crates/bower-core/src/state.rs`, `sidebar.rs`, `commands/favorite_cmds.rs`, and `commands/sidebar_cmds.rs`.
  - Steps:
    1. Add `PlaceKind::{FavoriteFile, FavoriteFilesMore}`, `SIDEBAR_FILE_ROWS = 5`, `SidebarState.favorite_files: Vec<Place>`, and `AppState.{favorite_files_open, favorite_files_cursor}` with defaults and `AppState::new` setup. Use `IconId::new("file")` for file places and `IconId::new("more")` for the more row.
    2. Add the sidebar functions in the Data and interfaces block. `sync_favorite_files` removes old `FavoriteFile` and `FavoriteFilesMore` places, then appends the first five entries of `favorite_files` and, when more than five exist, one row named `… <n> more` with `kind = FavoriteFilesMore` and `at = Location::new_local("")`. Deduplicate and expand `~` in `favorite_file_places` the same way as folder rows.
    3. Add `FavoriteFileAdd` (`file:favorite-add`, title `Add file favorite`, group `File`, default key `Ctrl+w A`). It reads `cursor_entry`, rejects a directory, asks `Favorite file name` with the file name as initial text, and adds the file row. Reject a duplicate path with a clear message. Register it in `sidebar_commands`, add a catalog row, and keep catalog-registry tests green.
    4. Change `favorite_at_cursor` and the remove, rename, move-up, and move-down commands to select a folder or file favorite by `PlaceKind`. File changes call the file functions. The more row rejects all five commands with the existing style of reason.
    5. Change `SidebarGoto` for `FavoriteFile`: read the parent folder, move the pane, and set the cursor to the file name. For `FavoriteFilesMore`, set `favorite_files_open = true`, `favorite_files_cursor = 0`, and clear the other overlay flags. Keep Fixed and Favorite behavior.
    6. Add tests for expansion, five-row cap, more row text, add duplicate, remove/rename/move on file rows, more-row rejection, goto file, goto more, and catalog row.
  - Done when: Core tests prove the seven requirements and the catalog holds the new command.
