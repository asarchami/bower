# favorites: tasks

**Progress:** 2/2 tasks

- [x] T1 Unify favorite add and fix folder favorite order
  - Files: crates/bower-core/src/{commands/favorite_cmds.rs,sidebar.rs,catalog.rs}, crates/bower-core/src/commands/tests/favorite.rs, crates/bower-ui/src/{palette.rs,hints.rs,root/tests/persistence.rs}
  - Test: `cargo test -p bower-core favorite && cargo test -p bower-ui palette && cargo test -p bower-ui hints && cargo test -p bower-ui persistence`
  - Commit: `feat(favorites): unify add favorite command`
  - Why: R-220, R-221, R-222, A-98, D-216, D-217
  - Context: Read `FavoriteAdd`, `FavoriteFileAdd`, `sidebar::add_favorite`, catalog rows, palette tests, and preference prompt flags.
  - Steps:
    1. Change `FavoriteFileAdd` title to `Add to Favorites` and route directories to folder favorites with the directory prompt.
    2. Change `FavoriteAdd` title to `Add current directory to Favorites` and hide it from the palette.
    3. Update catalog titles.
    4. Insert a new folder favorite before the first visible file favorite place.
    5. Update command, catalog, palette, hints, and persistence tests.
  - Done when: The four test commands pass. The palette lists one add item and folder favorites show under `Favorites` immediately.
  - Watch: Keep the command ids and chords. Keep existing duplicate messages per list.

- [x] T2 Add favorite drop targets to sidebar
  - Files: crates/bower-ui/src/{sidebar.rs,root/{drag.rs,render.rs},root/tests/{drag.rs,persistence.rs}}
  - Test: `cargo test -p bower-ui drag && cargo test -p bower-ui sidebar && cargo test -p bower-ui`
  - Commit: `feat(favorites): add favorite drop targets`
  - Why: R-223, R-224, N-45, C-41, C-42, A-99, A-100, D-218, D-219
  - Context: Read `drag.rs`, `dropzone.rs`, `sidebar.rs::element_with`, and root sidebar render.
  - Steps:
    1. Add the heading drop hook and heading highlight to `SidebarView`.
    2. Add `DragTarget::SidebarFavorites` and `drag_sidebar_heading`.
    3. Treat file favorite and more rows as favorite drops.
    4. Add one drop helper that stats entries, adds matching favorites, and saves once.
    5. Render the heading pointer path and drop mark in root render.
    6. Update drag tests and add heading, mixed-kind, duplicate, and persistence checks.
  - Done when: The three test commands pass. Dropping files or directories on a favorites heading or file row adds the matching favorite, and folder rows still copy.
  - Watch: Keep fixed and folder favorite row copy drops. Do not use direct file system calls.

## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| T1 | Kept the separate `prompt_add_dir` and `prompt_add_file` flags for the unified command. | Each destination keeps its existing prompt setting and message. |
| T1 | Inserted a new folder favorite before the first visible file favorite place. | This keeps the existing place vector order and fixes the heading without a rebuild. |
| T2 | Both sidebar headings and the file favorite/more rows take a favorite drop. | The user can drop on any visible part of the favorites area. |
| T2 | The drop helper reads the item kind through `storage.stat` and saves once for all added rows. | It uses the storage seam and avoids one write per item. |
| T2 | A drop with all duplicate items shows one error notice and saves nothing. | The user gets feedback and no duplicate write occurs. |
