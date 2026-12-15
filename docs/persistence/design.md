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
   the parent directory, writes a sibling temporary file with `create_new`, calls
   `sync_all`, and renames it over the target. The temporary name includes the
   process id. A failure removes the temporary file and keeps the old target
   (R-152, N-30, D-153).
3. Change `session::save` to use `write_atomic`. Keep the TOML shape and path
   from `session_path` (R-152, C-29).
4. Add a `Persist` trait to `bower-ui::root` with `session(&AppState)` and
   `favorites(&[(String, String)])`. `WindowHandles` carries
   `Arc<dyn Persist>`. Tests use a no-op or recording implementation (N-31).
5. Implement `DiskPersist` in `crates/bower/src/persist.rs`. It holds the
   session path, the favorites path, and the home path. It writes once and
   prints one line on error. `Root` calls `favorites` after a handled
   `sidebar:favorite-*` command (R-155). `Root` calls `session` before
   `cx.quit()` and in `Drop` when no save happened yet (R-152, D-149). When
   `restore` is false, `Root` saves no session (D-151).
6. Replace the config-document helpers in `bower-config/src/favorites.rs` with
   the favorites data schema. The file holds a top-level `items` array of
   `{ name, path }` rows (D-145). Add `parse_rows(text, path)` and
   `rows_text(rows)`, and drop the `add_row`, `remove_row`, `rename_row`, and
   `move_row` helpers that nothing calls (D-152). `Config.favorites` stays as a
   legacy field with default rows for migration, and the default `config.toml`
   text drops `[favorites]` (R-153, R-156, D-147).
7. At boot, `main` loads the data file. If the file is absent, it takes
   `config.favorites.items`, writes the data file, and keeps those rows. A failed
   migration write keeps the imported rows in memory and prints one line. A bad
   data file logs one line and uses no favorites. Migration does not edit
   `config.toml`. The old table stays in place and stays ignored (R-154, R-156,
   N-29, D-147, D-154).
8. Add `sidebar::favorite_places(rows, home)` in `bower-core`. It expands `~`
   and `~/`, keeps missing paths, and drops duplicate locations (R-157, D-148).
   `main` extends the boot sidebar with those places.
9. On save, `DiskPersist` shortens a path under home to `~/...` before it
   writes the data file. This makes the data file portable across machines with
   the same home layout (R-157).
10. Wire boot and CLI paths. When `config.session.restore` is true and the
    session loads, `build_state` starts from `session::to_state`. Read each
    restored pane directory through the storage seam, set the listing and full
    rows, then resort and clamp the stored cursor (D-155). An explicit
    command-line path replaces the first tab with one pane at that directory,
    makes it the active tab, and keeps the other restored tabs. An explicit file
    path also sets the cursor to that file name (R-159). With no explicit path, the restored session is used
    as is. A missing or bad session gives one tab at the command-line path or
    cwd. When `restore` is false, skip both the load and the save (R-151, R-152,
    N-29, D-146, D-151).
11. Update `README.md` with the data directory and the full write location list
    (R-158).

## Components

| Component | Responsibility | New / changed | Serves |
| --- | --- | --- | --- |
| `crates/bower-shared/src/paths.rs` | Resolve data and state homes | changed | R-153, C-29 |
| `crates/bower/src/atomic.rs` | Atomic text write | new | R-152, R-155, N-30 |
| `crates/bower-config/src/favorites.rs` | Replace config row edits with data file parse and format | changed | R-153, R-154, R-156 |
| `crates/bower/src/favorites.rs` | Favorites path, load, migrate, save | new | R-153 to R-157 |
| `crates/bower/src/persist.rs` | `Persist` adapter for session and favorites | new | R-152, R-155 |
| `crates/bower-core/src/sidebar.rs` | Expand stored favorite rows into places | changed | R-154, R-157 |
| `crates/bower-ui/src/root/mod.rs` | `Persist` trait and `WindowHandles` fields | changed | R-151, R-152, R-155 |
| `crates/bower-ui/src/root/render.rs` | Save session before quit and on drop | changed | R-152 |
| `crates/bower-ui/src/root/commands.rs` | Save favorites after favorite commands | changed | R-155 |
| `crates/bower/src/main.rs` | Load, hydrate, and override boot state plus the `Persist` adapter | changed | R-151 to R-154, R-159, D-155, D-156 |
| `README.md` | Write location and config docs | changed | R-158 |

## Data and interfaces

```rust
// crates/bower-ui/src/root/mod.rs
pub trait Persist: Send + Sync {
    fn session(&self, state: &AppState);
    fn favorites(&self, rows: &[(String, String)]);
}
// WindowHandles gains: pub persist: Arc<dyn Persist>
// WindowHandles gains: pub session_restore: bool

// crates/bower-core/src/sidebar.rs
pub fn favorite_places(rows: &[(String, String)], home: &Path) -> Vec<Place>;

// crates/bower/src/session.rs
pub fn save(state: &AppState, path: &Path) -> io::Result<()>; // now atomic

// crates/bower/src/favorites.rs
pub fn favorites_path(data_home: Option<PathBuf>) -> PathBuf;
pub fn load_or_migrate(path: &Path, legacy: &[Favorite]) -> Vec<(String, String)>; // logs write fault
pub fn save_rows(path: &Path, rows: &[(String, String)], home: &Path) -> io::Result<()>;

// crates/bower-config/src/favorites.rs
pub fn parse_rows(text: &str, path: &Path) -> Result<Vec<FavoriteRow>, ConfigError>;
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
| Restored pane starts with an empty listing | Boot reads the directory and sets the listing before the first frame | R-151, D-155 |
| Favorites file absent, old config table present | Import rows, write data file | R-154 |
| Favorites file absent, no old table | Use the default Home and Downloads rows | R-153 |
| Favorites file malformed | Log one line, show no favorite rows | N-29 |
| Migration write fails | Keep imported rows in memory, print one line | R-154, N-30 |
| Old config keeps `[favorites]` | Ignore the table and leave the file text as is | R-156, A-54 |
| `[session].restore` is false | Skip session load and save | R-151, R-152 |
| Favorite path missing on disk | Keep the row, `sidebar:goto` reports the read error | R-157 |
| Duplicate favorite path in file | Keep the first row | R-154 |
| Write fails | Keep old file, print one line | N-30 |
| Quit after a failed save | App still exits | R-152 |
| Favorite command rejected | Do not write the file | R-155 |
| Two instances write at once | Each atomic write keeps one whole file; the last writer wins | N-30 |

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
| D-151 | `[session].restore = false` skips load and save | The setting means the app keeps no session state | Load only and overwrite the old session on exit | R-151, R-152 |
| D-152 | Remove the old config favorite edit helpers | No caller remains after the move to the data file | Keep unused public helpers | R-153, R-156 |
| D-153 | Use a sibling temporary file with `create_new` | Keeps the rename on one file system and blocks a stale temp file | A fixed temp name in a shared directory | N-30 |
| D-154 | Migration never rewrites a user config | Editing config at boot is surprising | Remove `[favorites]` from old files on first start | R-156, A-54 |
| D-155 | Hydrate every restored pane at boot | `to_state` creates empty listings, and the first frame draws state directly | Let the first frame read directories | R-151 |
| D-156 | Put the `Persist` wrapper in `main.rs` | Keeps the W2 file adapter free of view code and gives one thin adapter | Implement the UI trait inside `persist.rs` | N-31 |
| D-157 | A CLI path activates the first tab | A later session restore can leave another tab active, which hides the requested path | Keep the restored active tab | R-159 |

## Testing

| Requirement | How it is proven | Command or check |
| --- | --- | --- |
| R-151, R-159 | Unit test for restore, hydration, CLI override, and file cursor in `main` helpers | `cargo test -p bower` and `cargo test -p bower session` |
| R-152 | Unit test for atomic save and root quit hook | `cargo test -p bower atomic` and `cargo test -p bower-ui persistence` |
| R-153, R-154, R-156 | Unit tests for load, migration, malformed file, duplicate row | `cargo test -p bower favorites` |
| R-155 | UI test with a recording `Persist` after a favorite command | `cargo test -p bower-ui persistence` |
| R-157 | Core test for `~` expansion and missing path | `cargo test -p bower-core favorite_places` |
| R-158 | Read `README.md` and run docs check | `rg -n "XDG_DATA_HOME|favorites.toml" README.md` |
| N-29, N-30 | Failure-path unit tests | `cargo test --workspace` |
| NG-28 | Confirm no data-file watcher is added | Review `crates/bower-config/src/reload.rs` diff |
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
| Two live windows overwrite each other | Atomic writes prevent corruption and the last writer wins |

## Favorite-file extension

This extension adds file favorites to the same store and sidebar. It keeps the
existing folder rows and the existing favorite keys. The full list opens in a
centered overlay, so no virtual file location enters the storage layer.

### Current state for the extension

- `crates/bower-config/src/favorites.rs` parses one top-level `items` array.
  `parse_rows` and `rows_text` serve folder rows only.
- `crates/bower-core/src/state.rs` has `PlaceKind::{Fixed, Favorite}` and no
  file favorite data. `SidebarState` holds one flat `places` list.
- `crates/bower-core/src/commands/favorite_cmds.rs` handles folder rows only.
  `crates/bower-core/src/commands/sidebar_cmds.rs::SidebarGoto` calls `read_dir`
  on every place path.
- `crates/bower-ui/src/sidebar.rs` draws one `★ Favorites` heading and a flat
  row list. `crates/bower-ui/src/root/list.rs::open_place` opens a directory.
- `crates/bower-ui/src/root/mod.rs::Persist` saves one favorite row list.
- `crates/bower/src/favorites.rs` loads and saves the `items` array.
- `crates/bower/src/main.rs` appends folder favorite places at boot.

### Approach for the extension

12. Extend `bower-config/src/favorites.rs` with `FavoritesData` and
    `parse_favorites` / `favorites_text`. `items` stays the folder array and
    `files` is the file array. A missing `files` array parses as empty (R-160,
    C-32, D-158).
13. Extend `bower-core/src/state.rs` with `PlaceKind::{FavoriteFile,
    FavoriteFilesMore}`, `SidebarState.favorite_files: Vec<Place>`,
    `AppState.favorite_files_open`, and `AppState.favorite_files_cursor`
    (R-162, R-164).
14. Add `sidebar::favorite_file_places`, `set_favorite_files`,
    `sync_favorite_files`, `favorite_file_rows`, `add_favorite_file`,
    `remove_favorite_file`, `rename_favorite_file`, and `move_favorite_file`.
    `sync_favorite_files` rebuilds the visible tail of `places` with at most
    `SIDEBAR_FILE_ROWS = 5` rows and one `… N more` row (R-162, R-166, A-56).
15. Add `FavoriteFileAdd` for `file:favorite-add` with the default chord
    `Ctrl+w A`. It reads `cursor_entry`, rejects a directory with one message,
    asks for the file name, and calls `add_favorite_file` (R-161, A-58, A-61).
16. Change the favorite commands to pick a folder or file target at the
    sidebar cursor. The more row rejects them. `sidebar:goto` handles a file
    favorite by reading its parent directory, moving the pane, and setting the
    cursor to the file name. It handles the more row by opening the overlay
    (R-163, R-164, R-166, A-59).
17. Extend `bower/src/favorites.rs` to load and save both arrays. Legacy config
    import fills folders and leaves files empty. `DiskPersist` saves both row
    lists (R-160, R-167).
18. Change the `Persist` trait to
    `favorites(&self, folders: &[(String, String)], files: &[(String, String)])`.
    `Root::apply_outcome` calls it for `file:favorite-add` too (R-167).
19. Draw the second heading `★ Favorite files` in `SidebarView`. Add row kinds
    to `SidebarRow`, add glyphs for `file` and `more`, and make `drop_on` reject
    file and more rows (R-162, AG-24).
20. Add `crates/bower-ui/src/favorite_files.rs` with `FavoriteFilesPanel`.
    Add `Overlay::FavoriteFiles`, root keys for Up, Down, Enter, and Esc, and a
    click handler on each row. `open_favorite_file` reads the parent through
    the storage seam and sets the cursor to the file (R-164, R-165, A-57).
21. Wire boot: `main` sets both favorite lists on the sidebar. Keep the
    existing folder order and append file rows with the second section
    (R-160, R-162).

### Data and interfaces for the extension

```rust
// crates/bower-config/src/favorites.rs
pub struct FavoritesData {
    pub folders: Vec<FavoriteRow>,
    pub files: Vec<FavoriteRow>,
}
pub fn parse_favorites(text: &str, path: &Path) -> Result<FavoritesData, ConfigError>;
pub fn favorites_text(data: &FavoritesData) -> Result<String, ConfigError>;

// crates/bower-core/src/state.rs
pub enum PlaceKind { Fixed, Favorite, FavoriteFile, FavoriteFilesMore }
pub const SIDEBAR_FILE_ROWS: usize = 5;
// SidebarState adds: pub favorite_files: Vec<Place>
// AppState adds: pub favorite_files_open: bool, pub favorite_files_cursor: usize

// crates/bower-core/src/sidebar.rs
pub fn favorite_file_places(rows: &[(String, String)], home: &Path) -> Vec<Place>;
pub fn set_favorite_files(state: &mut SidebarState, rows: &[(String, String)], home: &Path);
pub fn sync_favorite_files(state: &mut SidebarState);
pub fn favorite_file_rows(state: &SidebarState) -> Vec<(String, String)>;
pub fn add_favorite_file(state: &mut SidebarState, name: &str, at: &Location) -> bool;
pub fn remove_favorite_file(state: &mut SidebarState, index: usize) -> Option<Place>;
pub fn rename_favorite_file(state: &mut SidebarState, index: usize, name: &str) -> bool;
pub fn move_favorite_file(state: &mut SidebarState, from: usize, to: usize) -> bool;

// crates/bower-ui/src/root/mod.rs
pub trait Persist: Send + Sync {
    fn session(&self, state: &AppState);
    fn favorites(&self, folders: &[(String, String)], files: &[(String, String)]);
}
```

`favorites.toml`:

```toml
items = [
  { name = "Home", path = "~" },
]
files = [
  { name = "notes.txt", path = "~/notes.txt" },
]
```

### Edge cases for the extension

| Case | Behaviour | Serves |
| --- | --- | --- |
| Old favorites file has no `files` array | Load with no file favorites, keep folders | R-160, N-32 |
| Cursor entry is a directory | Reject `file:favorite-add` | R-161, NG-31 |
| File favorite path repeats | Reject the add and keep the old row | R-161 |
| File favorite path no longer exists | Keep the row and report the parent error on open | R-163 |
| File count is five or fewer | Show no `… N more` row | R-162 |
| File count is six | Show five rows and `… 1 more` | R-162 |
| Cursor sits on the more row | Favorite remove, rename, and move reject it | R-166 |
| Full list is empty | Show one empty row, and Enter does nothing | R-165 |
| File path has no parent | Reject open with one message | R-163 |
| Overlay open, then Esc | Close only the overlay | R-165 |

### Decisions for the extension

| ID | Decision | Why | Rejected | Serves |
| --- | --- | --- | --- | --- |
| D-158 | Put file rows in a top-level `files` array | Old files stay valid and folder rows keep their shape | One mixed array with a kind field | R-160 |
| D-159 | Show five file rows in the sidebar | Keeps the sidebar compact while the overlay holds all rows | Show every file row in the sidebar | R-162 |
| D-160 | Open the favorite-file list as a centered overlay | No virtual location enters `Storage`, and file actions stay safe | Virtual folder pane or expand the sidebar forever | R-164, R-165 |
| D-161 | Reveal the file in its parent folder on Enter | Matches a command-line file path and keeps navigation predictable | Open the file with the default app | R-163, R-165 |
| D-162 | Pass folder and file rows through one `Persist::favorites` call | Saves both arrays in one atomic write | Two saves per change | R-167 |
| D-163 | Keep the full file row list in `SidebarState.favorite_files` | The visible places list holds only the first five rows and the more row | Keep every file row in `places` and hide extras | R-162, R-166 |

### Testing for the extension

| Requirement | How it is proven | Command or check |
| --- | --- | --- |
| R-160, N-32 | Schema parse and round-trip tests with old and new text | `cargo test -p bower-config favorites` |
| R-161, R-162, R-163, R-164, R-166 | Core command and sidebar tests | `cargo test -p bower-core favorite` and `cargo test -p bower-core sidebar` |
| R-165 | UI panel, key, and open-row tests | `cargo test -p bower-ui favorite_files` |
| R-167 | Binary persistence tests and UI hook tests | `cargo test -p bower favorites` and `cargo test -p bower-ui persistence` |
| N-33 | Full gate and dependency diff | `cargo test --workspace` and `cargo clippy --workspace --all-targets -- -D warnings` |

## Favorite prompt extension

`[favorites]` gains two settings: `prompt_add_dir` and `prompt_add_file`. Both
default to false. A false value hides the input row and adds with the default
name. A true value keeps the current prompt.

### Approach

22. Extend `Favorites` in `bower-config/src/config.rs` with the two boolean
    fields, both default false. Add the `[favorites]` table with both keys to
    `defaults::CONFIG_TEXT`. Old files with `items` and no prompt keys load with
    false (R-168, D-164).
23. Add `favorite_prompt_dir` and `favorite_prompt_file` to `CmdCtx`,
    `WindowHandles`, and `Root`. Fill them from `config.favorites` in `main.rs`
    (R-168).
24. In `FavoriteAdd`, skip `cx.ask` when `favorite_prompt_dir` is false and use
    `focused_dir_name`. In `FavoriteFileAdd`, skip `cx.ask` when
    `favorite_prompt_file` is false and use the file name. Keep duplicate reject
    and the persist hook (R-169, R-170, D-165).
25. Fix boot to call `write_defaults` on `config_dir()` and read
    `config.toml`, `keymap.toml`, and `theme.toml` with `from_path`. The old
    boot passed the built-in text and never read the user file, so the new
    settings had no effect (R-171, D-166).

### Data and interfaces

```rust
// crates/bower-config/src/config.rs
pub struct Favorites {
    pub items: Vec<Favorite>,       // legacy migration rows
    pub prompt_add_dir: bool,       // default false
    pub prompt_add_file: bool,      // default false
}
// crates/bower-core/src/command.rs
// CmdCtx adds: pub favorite_prompt_dir: bool, pub favorite_prompt_file: bool
// crates/bower-ui/src/root/mod.rs
// WindowHandles adds the same two bools
```

### Decisions

| ID | Decision | Why | Rejected | Serves |
| --- | --- | --- | --- | --- |
| D-164 | Put both settings in `[favorites]` | They control favorite commands and belong with that area | Put them in `[general]` | R-168 |
| D-165 | False hides the name prompt and adds immediately | The user asked for hidden by default | Keep the prompt and add a skip key | R-169, R-170 |
| D-166 | Read config and keymap files at boot | The manual check showed boot ignored user config files | Keep built-in text only | R-171 |

### Testing

| Requirement | How it is proven | Command or check |
| --- | --- | --- |
| R-168 | Config load tests for old and new text plus defaults | `cargo test -p bower-config favorites` |
| R-169, R-170 | Command tests with both flag values and no input row on false | `cargo test -p bower-core favorite` |
| R-169, R-170 | Root test proves the persist hook runs with no input row | `cargo test -p bower-ui persistence` |

## Favorite remove confirmation

`sidebar:favorite-remove` gains the `Delete` key and a yes/no confirm row.
The command resolves the favorite at the sidebar cursor first. A fixed row or
the more row still rejects with no prompt. For a favorite, the command calls
`cx.confirm("Remove favorite <name>? [y/N]", false)`. A yes answer removes the
row. A no answer returns `Handled` with no change. The confirm row uses the
same input row as trash delete (R-130).

### Approach

26. Change the default keys of `FavoriteRemove` and its catalog row to
    `["d", "Delete"]` (R-172).
27. In `FavoriteRemove::run`, move the target lookup before a `cx.confirm`
    call. Build the prompt from the favorite name. On false, return
    `Handled` before any remove call. On true, remove as today (R-172).

### Decisions

| ID | Decision | Why | Rejected | Serves |
| --- | --- | --- | --- | --- |
| D-167 | Use the existing `cx.confirm` row with default no | It matches trash delete and keeps the code small | A new dialog model | R-172 |

### Testing

| Requirement | How it is proven | Command or check |
| --- | --- | --- |
| R-172 | Command tests for prompt, yes, no, fixed row, Delete key, and catalog row | `cargo test -p bower-core favorite` |
| R-172 | UI persistence test for yes and no answers | `cargo test -p bower-ui persistence` |

## Wave order

W1 -> W2 -> W3 -> W4. W1 fixes the shared path, write, schema, and sidebar interfaces. W2 builds the file adapter and the UI seal on those interfaces. W3 wires boot and docs. W4 runs the full verification gate.

The favorite-file extension follows as W5 -> W6 -> W7 -> W8 -> W9. W5 adds the data schema and core model. W6 carries the data through the binary. W7 wires the sidebar and persistence hook. W8 adds the full-list overlay. W9 runs the full gate and the manual check.

The prompt extension follows as W10 -> W11. W10 adds the settings and command behavior. W11 runs the gate and the manual check.

The remove confirmation extension is W12. W12-T1 adds the confirm and keys. W12-T2 runs the gate and the manual check.
