# persistence: design

This feature wires the session and favorite stores into the running app. It
also moves favorites from `config.toml` to the XDG data directory. The change
adds a persistence seam in `bower-ui`, a file adapter in the `bower` crate, and
a favorites schema module in `bower-config`.

## Current state

- `crates/bower/src/session.rs` holds `load`, `save`, `from_state`, and
  `to_state`. The main binary never calls them. `save` writes directly with
  `std::fs::write`, so a failed write can truncate the file.
- `crates/bower/src/main.rs` builds the sidebar from `sidebar::boot_places`.
  It ignores `config.favorites`, and `build_state` always builds one tab from
  the command-line path.
- `crates/bower-core/src/commands/favorite_cmds.rs` edits `SidebarState` in
  memory. It does not call the edit helpers in `crates/bower-config/src/favorites.rs`.
- `crates/bower-config/src/config.rs` holds `Config.favorites` and the default
  `[favorites]` table in `defaults.rs`. The helpers in `favorites.rs` edit
  `[favorites].items` inside `config.toml`.
- `crates/bower-core/src/sidebar.rs` builds fixed and mount rows. It does not
  expand `~` and has no path from stored rows to `Place` rows.
- `crates/bower-shared/src/paths.rs` resolves the state home. `main.rs` has a
  private `data_home` helper for the trash path.
- `crates/bower-ui/src/root/render.rs::prepare_frame` calls `cx.quit()` when
  `state.quit_requested` is true. A window close through the compositor never
  reaches that branch.
- `README.md` lists five write locations. `$XDG_DATA_HOME/bower/` is absent.

## Approach

1. Add `bower_shared::paths::data_home`, matching `state_home` (`$XDG_DATA_HOME`,
   then `~/.local/share`). Add `favorites_path` in the binary crate:
   `<data_home>/bower/favorites.toml` (D-143).
2. Add `crates/bower/src/atomic.rs` with `write_atomic(path, text)`. It creates
   the parent directory, writes a sibling temporary file, calls `sync_all`, and
   renames it over the target. A failure removes the temporary file and keeps
   the old target (R-152, N-30).
3. Change `session::save` to use `write_atomic`. Keep the TOML shape and path
   from `session_path` (R-152, C-29).
4. Add a `Persist` trait to `bower-ui::root` with `session(&AppState)` and
   `favorites(&[(String, String)])`. `WindowHandles` carries
   `Arc<dyn Persist>`. Tests use a no-op or recording implementation (N-31).
5. Implement `DiskPersist` in `crates/bower/src/persist.rs`. It holds the
   session path, the favorites path, and the home path. It writes once and
   prints one line on error. `Root` calls `favorites` after a handled
   `sidebar:favorite-*` command (R-155). `Root` calls `session` before
   `cx.quit()` and in `Drop` when no save happened yet (R-152, D-149).
6. Add the favorites data schema in `bower-config/src/favorites.rs`. The file
   holds a top-level `items` array of `{ name, path }` rows (D-145). Add
   `load_rows(path)` and `rows_text(rows)`. `Config.favorites` stays as a legacy
   field with default rows for migration, and the default `config.toml` text
   drops `[favorites]` (R-153, R-156, D-147).
7. At boot, `main` loads the data file. If the file is absent, it takes
   `config.favorites.items`, writes the data file, and keeps those rows. A bad
   data file logs one line and uses no favorites (R-154, N-29, D-147).
8. Add `sidebar::favorite_places(rows, home)` in `bower-core`. It expands `~`
   and `~/`, keeps missing paths, and drops duplicate locations (R-157, D-148).
   `main` extends the boot sidebar with those places.
9. On save, `DiskPersist` shortens a path under home to `~/...` before it
   writes the data file. This makes the data file portable across machines with
   the same home layout (R-157).
10. Wire boot and CLI paths. When `config.session.restore` is true and the
    session loads, `build_state` starts from `session::to_state`. An explicit
    command-line path replaces the first tab path and keeps the other restored
    tabs. With no explicit path, the restored session is used as is. A missing
    or bad session gives one tab at the command-line path or cwd (R-151, N-29,
    D-146).
11. Update `README.md` with the data directory and the full write location list
    (R-158).

## Components

| Component | Responsibility | New / changed | Serves |
| --- | --- | --- | --- |
| `crates/bower-shared/src/paths.rs` | Resolve data and state homes | changed | R-153, C-29 |
| `crates/bower/src/atomic.rs` | Atomic text write | new | R-152, R-155, N-30 |
| `crates/bower-config/src/favorites.rs` | Parse and format favorites data file | changed | R-153, R-154, R-156 |
| `crates/bower/src/favorites.rs` | Favorites path, load, migrate, save | new | R-153 to R-157 |
| `crates/bower/src/persist.rs` | `Persist` adapter for session and favorites | new | R-152, R-155 |
| `crates/bower-core/src/sidebar.rs` | Expand stored favorite rows into places | changed | R-154, R-157 |
| `crates/bower-ui/src/root/mod.rs` | `Persist` trait and `WindowHandles` field | changed | R-152, R-155 |
| `crates/bower-ui/src/root/render.rs` | Save session before quit and on drop | changed | R-152 |
| `crates/bower-ui/src/root/commands.rs` | Save favorites after favorite commands | changed | R-155 |
| `crates/bower/src/main.rs` | Load session and favorites at boot | changed | R-151 to R-154 |
| `README.md` | Write location and config docs | changed | R-158 |

## Data and interfaces

```rust
// crates/bower-ui/src/root/mod.rs
pub trait Persist: Send + Sync {
    fn session(&self, state: &AppState);
    fn favorites(&self, rows: &[(String, String)]);
}
// WindowHandles gains: pub persist: Arc<dyn Persist>

// crates/bower-core/src/sidebar.rs
pub fn favorite_places(rows: &[(String, String)], home: &Path) -> Vec<Place>;

// crates/bower/src/session.rs
pub fn save(state: &AppState, path: &Path) -> io::Result<()>; // now atomic

// crates/bower/src/favorites.rs
pub fn favorites_path(data_home: Option<PathBuf>) -> PathBuf;
pub fn load_or_migrate(path: &Path, legacy: &[Favorite]) -> Vec<(String, String)>;
pub fn save_rows(path: &Path, rows: &[(String, String)], home: &Path) -> io::Result<()>;

// crates/bower-config/src/favorites.rs
pub fn load_rows(path: &Path) -> Result<Vec<FavoriteRow>, ConfigError>;
pub fn rows_text(rows: &[FavoriteRow]) -> Result<String, ConfigError>;
```

`$XDG_DATA_HOME/bower/favorites.toml`:

```toml
items = [
  { name = "Home", path = "~" },
  { name = "Work", path = "~/work" },
]
```

`session.toml` keeps the existing schema: `tabs` with `title`, `active`,
`root`, `axis`, `ratio`, and `panes` with `path` and `cursor`.

## Edge cases and errors

| Case | Behaviour | Serves |
| --- | --- | --- |
| Session file absent | Start one tab at the CLI path or cwd | R-151 |
| Session file malformed | Log one line, start one tab | N-29 |
| Stored session directory missing | Fall back to home for that pane | R-151 |
| Favorites file absent, old config table present | Import rows, write data file | R-154 |
| Favorites file absent, no old table | Use the default Home and Downloads rows | R-153 |
| Favorites file malformed | Log one line, show no favorite rows | N-29 |
| Favorite path missing on disk | Keep the row, `sidebar:goto` reports the read error | R-157 |
| Duplicate favorite path in file | Keep the first row | R-154 |
| Write fails | Keep old file, print one line | N-30 |
| Quit after a failed save | App still exits | R-152 |
| Favorite command rejected | Do not write the file | R-155 |

## Decisions

| ID | Decision | Why | Rejected | Serves |
| --- | --- | --- | --- | --- |
| D-143 | Data path is `$XDG_DATA_HOME/bower/favorites.toml` | Matches the XDG data category and the user choice | Keep it in config or state | R-153 |
| D-144 | Session stays in `$XDG_STATE_HOME/bower/session.toml` | Tabs and cursors are local window state | Move it to data | R-152 |
| D-145 | Store favorites as a TOML `items` array | Easy to read and extends to file rows later | JSON or SQLite | R-153 |
| D-146 | Restored tabs load first, then an explicit CLI path replaces tab one | Keeps the command-line contract and the session | Ignore the session when a path is given | R-151 |
| D-147 | Import old config rows only when the data file is absent | Runs once and never overwrites live data | Copy rows on every boot | R-154, R-156 |
| D-148 | Keep missing favorite rows | The user can repair or remove them | Drop them at boot | R-157 |
| D-149 | Save the session on quit and on window drop | Covers keyboard quit and compositor close | Save after every command | R-152 |
| D-150 | Persistence sits behind a `Persist` trait in `bower-ui` | Keeps file calls out of core and UI | Put `std::fs` in the command handlers | N-31 |

## Testing

| Requirement | How it is proven | Command or check |
| --- | --- | --- |
| R-151 | Unit test for restore and CLI override in `main` helpers | `cargo test -p bower session` |
| R-152 | Unit test for atomic save and root quit hook | `cargo test -p bower atomic` and `cargo test -p bower-ui persistence` |
| R-153, R-154, R-156 | Unit tests for load, migration, malformed file, duplicate row | `cargo test -p bower favorites` |
| R-155 | UI test with a recording `Persist` after a favorite command | `cargo test -p bower-ui persistence` |
| R-157 | Core test for `~` expansion and missing path | `cargo test -p bower-core favorite_places` |
| R-158 | Read `README.md` and run docs check | `rg -n "XDG_DATA_HOME|favorites.toml" README.md` |
| N-29, N-30 | Failure-path unit tests | `cargo test --workspace` |
| N-31 | Workspace lint and dependency rule check | `cargo clippy --workspace --all-targets -- -D warnings` |

Manual check: start `bower`, open two tabs and a split, change the cursor, add
a favorite, quit, and start again. The tabs, split, cursor, and favorite return.
Then edit `~/.local/share/bower/favorites.toml` with a bad line, start again,
and confirm the app opens with one log line and no favorite rows.

## Risks

| Risk | Mitigation |
| --- | --- |
| Old config files fail to parse after `[favorites]` removal | Keep the legacy field in `Config` and cover it with a test |
| A crash during save loses the last state | Atomic replace keeps the previous file |
| A stale favorites path duplicates a fixed sidebar row | Keep both only when the user added an explicit row; dedupe within favorites |
| Boot changes break the current CLI path contract | Test explicit path replacement and no-session start |
| Session save on `Drop` double-writes after quit | Track one `session_saved` flag in `Root` |
