# persistence: wave 7

Depends on: W6
Delivers: The sidebar draws folder and file sections, opens file favorites and the more row, and saves both lists.
Shared interfaces: `design.md` Favorite-file extension Data and interfaces.

- [ ] W7-T1 Add the sidebar file section and update the persist hook | files: crates/bower-ui/src/sidebar.rs, crates/bower-ui/src/root/mod.rs, crates/bower-ui/src/root/list.rs, crates/bower-ui/src/root/commands.rs, crates/bower-ui/src/root/keys.rs, crates/bower-ui/src/root/render.rs, crates/bower-ui/src/root/tests, crates/bower/src/persist.rs, crates/bower/src/main.rs | test: `cargo test -p bower-ui` and `cargo test -p bower` | commit: `feat(ui): draw and open favorite files`
  - Why: R-162, R-163, R-164, R-166, R-167, AG-24, D-162
  - Context: Read `design.md` Favorite-file extension Approach steps 18 and 19. Read `crates/bower-ui/src/sidebar.rs`, `root/list.rs::open_place`, `root/commands.rs::apply_outcome`, `root/keys.rs::menu_context`, and `root/mod.rs::Persist`.
  - Steps:
    1. Change `Persist::favorites` to `fn favorites(&self, folders: &[(String, String)], files: &[(String, String)])`. Update `DiskPersist`, `AppPersist`, the root call, and every recording/no-op test hook. Call it after `file:favorite-add` and after each handled `sidebar:favorite-*` command, passing `favorite_rows` and `favorite_file_rows`.
    2. Extend `SidebarRow` with `file_favorite: bool` (or a kind field) without breaking existing public fields. Set `favorite = true` for both favorite kinds. `headings` returns `★ Favorites` before the first `Favorite` row and `★ Favorite files` before the first `FavoriteFile` row. Add glyphs for `"file"` and `"more"`.
    3. `drop_on` returns `None` for `FavoriteFile` and `FavoriteFilesMore` rows. `menu_context::is_favorite` includes `FavoriteFile`.
    4. In `root/list.rs::open_place`, handle `FavoriteFile` by reading the parent folder and setting the cursor to the file name. Handle `FavoriteFilesMore` by setting `favorite_files_open = true`, `favorite_files_cursor = 0`, and clearing the other overlay flags. Keep directory behavior.
    5. Add tests for two headings, five-row display, more-row text, drop rejection, persist calls with both row lists, file open, and more-row open. Use a temp file parent and `Local` storage where a read runs.
  - Done when: Sidebar tests and root persistence tests pass, including both row lists in the save hook.
