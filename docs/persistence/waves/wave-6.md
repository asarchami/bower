# persistence: wave 6

Depends on: W5
Delivers: The binary adapter loads, migrates, saves, and boots both folder and file favorites.
Shared interfaces: `design.md` Favorite-file extension Data and interfaces.

- [x] W6-T1 Persist file favorites in the binary and boot both lists | files: crates/bower/src/favorites.rs, crates/bower/src/persist.rs, crates/bower/src/main.rs, crates/bower/src/lib.rs | test: `cargo test -p bower` | commit: `feat(bower): load and save file favorites`
  - Why: R-160, R-162, R-167, N-32, D-162
  - Context: Read `design.md` Favorite-file extension Approach steps 17 and 21. Read `crates/bower/src/favorites.rs`, `persist.rs`, and `main.rs` boot functions.
  - Steps:
    1. Change `favorites.rs` to use `bower_config::parse_favorites` / `favorites_text` and return both row lists from `load_or_migrate`. Keep the migration rule: legacy config rows go to folders and files stay empty. Keep shortening paths under home on save for both lists and use one atomic write.
    2. Change `DiskPersist::favorites` to take folder rows and file rows and call the new save function once. Keep the `Persist` trait unchanged in this wave so the crate compiles before W7; `main.rs::AppPersist` calls the new inherent method with both lists. In W7 the trait signature changes to match.
    3. In `main.rs::build_state`, append folder places as today and call `sidebar::set_favorite_files(&mut state.sidebar, &rows.files, &paths.home.path)`.
    4. Update tests for old file migration, round-trip of folders and files, duplicate handling, one-line errors, and home shortening. Remove tests that assert only one row list.
  - Done when: `cargo test -p bower` passes and a file with both arrays round-trips.

## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| W6-T1 | Changed the `Persist` trait and its callers in W6 instead of W7 | This avoids a temporary save that passes empty file rows and erases them. |
| W6-T1 | Added the missing `favorite_files` field to the UI sidebar test initializer | W5 added the field, and the UI test target needs the literal to compile. |
