# persistence: wave 1

Depends on: none
Delivers: The shared data path, atomic file write, favorites data schema, and sidebar expansion helper.
Shared interfaces: `design.md` Data and interfaces.

- [x] W1-T1 Add `data_home` to `bower_shared::paths` | files: crates/bower-shared/src/paths.rs | test: `cargo test -p bower-shared paths` | commit: `feat(shared): add data home path helper`
  - Why: R-153, C-29
  - Context: Read `crates/bower-shared/src/paths.rs` and the private `data_home` in `crates/bower/src/main.rs`.
  - Steps:
    1. Add `pub fn data_home(option: Option<PathBuf>) -> PathBuf` with the same rule as `state_home`. The fallback is `$HOME/.local/share`.
    2. Add tests for an explicit path, an XDG value, and the home fallback.
  - Done when: The helper returns `<base>` and tests prove all three resolution cases.

- [x] W1-T2 Add the atomic text write helper | files: crates/bower/src/atomic.rs, crates/bower/src/lib.rs | test: `cargo test -p bower atomic` | commit: `feat(bower): add atomic text write`
  - Why: R-152, R-155, N-30, D-153
  - Context: Read `crates/bower/src/session.rs::save` and `crates/bower/src/lib.rs`.
  - Steps:
    1. Add `crates/bower/src/atomic.rs` and export the module in `lib.rs`.
    2. Add `pub fn write_atomic(path: &Path, text: &str) -> io::Result<()>`. Create the parent directory. Use a sibling temp path with the process id and `create_new`. Write, `sync_all`, rename, and remove the temp file on failure.
    3. Add tests for a new file, replacement of an old file, and an old file that stays when the parent is a file or the write fails.
  - Done when: The tests show a whole file after replace and one preserved old file after a failed write.

- [x] W1-T3 Replace config favorite edits with the data file schema | files: crates/bower-config/src/favorites.rs, crates/bower-config/src/lib.rs, crates/bower-config/src/defaults.rs, crates/bower-config/src/config.rs, crates/bower-config/tests | test: `cargo test -p bower-config` | commit: `refactor(config): move favorites out of config schema`
  - Why: R-153, R-154, R-156, D-145, D-152
  - Context: Read `crates/bower-config/src/favorites.rs`, `crates/bower-config/src/config.rs` around `Favorites`, and `crates/bower-config/src/defaults.rs` around `[favorites]`.
  - Steps:
    1. Add `parse_rows(text, path) -> Result<Vec<FavoriteRow>, ConfigError>` for a top-level `items` array. Add `rows_text(rows) -> Result<String, ConfigError>`.
    2. Remove the old `add_row`, `remove_row`, `rename_row`, and `move_row` helpers and their exports. Update tests to cover parse, format, malformed text, duplicate rows, and comments if the formatter keeps them.
    3. Keep `Config.favorites` as a legacy field that still parses old files. Mark its doc comment as legacy and migration only.
    4. Drop the `[favorites]` table from `defaults::CONFIG_TEXT`. Update default config tests.
  - Done when: Old config text with `[favorites]` still loads, new default config has no favorites table, and the new data schema round-trips.

- [x] W1-T4 Add `favorite_places` to the sidebar core | files: crates/bower-core/src/sidebar.rs, crates/bower-core/src/lib.rs | test: `cargo test -p bower-core favorite_places` | commit: `feat(core): expand stored favorite rows`
  - Why: R-154, R-157, D-148
  - Context: Read `crates/bower-core/src/sidebar.rs` around `add_favorite`, `load_into`, and `favorite_rows`.
  - Steps:
    1. Add `pub fn favorite_places(rows: &[(String, String)], home: &Path) -> Vec<Place>`. Expand `~` and `~/...` from `home`. Keep other paths as they are.
    2. Keep a row when its path is missing. Drop a duplicate location after the first row.
    3. Re-export the function in `bower-core/src/lib.rs` and add tests for expansion, missing paths, and duplicates.
  - Done when: The tests show expansion, retained missing rows, and first-row duplicate handling.
