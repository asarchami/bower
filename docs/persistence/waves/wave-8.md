# persistence: wave 8

Depends on: W7
Delivers: The full favorite-file overlay lists all rows, supports keys and clicks, and reveals a file in its parent.
Shared interfaces: `design.md` Favorite-file extension Approach step 20 and Data and interfaces.

- [x] W8-T1 Add the favorite-file overlay | files: crates/bower-ui/src/favorite_files.rs, crates/bower-ui/src/lib.rs, crates/bower-ui/src/root/mod.rs, crates/bower-ui/src/root/overlay.rs, crates/bower-ui/src/root/keys.rs, crates/bower-ui/src/root/render.rs, crates/bower-ui/src/root/tests | test: `cargo test -p bower-ui favorite_files` | commit: `feat(ui): add favorite-file list overlay`
  - Why: R-164, R-165, D-160, D-161
  - Context: Read `design.md` Favorite-file extension Approach step 20 and Data and interfaces. Read `crates/bower-ui/src/undo.rs` for a plain panel model and `root/overlay.rs` for centered overlays.
  - Steps:
    1. Add `crates/bower-ui/src/favorite_files.rs` with `FavoriteFilesPanel { rows, cursor, first }`. Build rows from `SidebarState.favorite_files` with the display name and parent path. Use a ten-row window, `window()`, `lines()`, `down`, `up`, `follow`, and an empty row when the list is empty. Export the module in `lib.rs`.
    2. Add `Overlay::FavoriteFiles` after Palette in `derive_overlay` when `state.favorite_files_open` is true. Add a `favorite_files: FavoriteFilesPanel` field to `Root` and refresh it in `refresh_overlays`, syncing `state.favorite_files_cursor`.
    3. Add `favorite_files_key` in `root/keys.rs`: Up and Down move, Esc clears `favorite_files_open`, and Enter calls `open_favorite_file(cursor)`. Add `open_favorite_file` in `root/list.rs` or `root/overlay.rs`: read the parent folder through storage, move the focused pane there, set the cursor to the file name, close the overlay, and set focus to the pane. Report a missing parent or missing parent path without a panic.
    4. Add `favorite_files_element(&self, cx)` in `root/overlay.rs` and route it from `overlay_element_of`. Render the same centered panel width as the palette, with a header count, a cursor highlight, and a click listener on each row that calls `open_favorite_file`.
    5. Add tests for panel window movement, empty row, key close and open, click open, missing parent rejection, and overlay derivation priority.
  - Done when: `cargo test -p bower-ui favorite_files` passes and the full list works by keys and pointer.
