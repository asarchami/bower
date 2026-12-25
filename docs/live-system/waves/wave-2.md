# live-system: wave 2

Depends on: W1
Delivers: `RuntimeConfig`/`PaneDefaults` on `AppState`, `StatusInfo` disk space + `truncated`, `sidebar::load_into` preserving favorite files, `bower-fs::mime::detect_mime`, sidebar mount context-menu (`Mount`/`Unmount`/`Eject`) + `Dispatcher::set_bindings`, and `PickerRunner`/`PickerView` live `RefreshPlaces`.
Shared interfaces: `design.md` Data and interfaces (`PaneDefaults`, `RuntimeConfig`, `mime::detect_mime`, `PickerRequestMessage::RefreshPlaces`).

- [x] W2-T1 Add `RuntimeConfig`/`PaneDefaults` on `AppState`, `StatusInfo` disk space + `truncated`, `UndoState::load_with_limits`, and `sidebar::load_into` favorite-files fix | files: crates/bower-core/src/layout.rs, crates/bower-core/src/state.rs, crates/bower-core/src/sidebar.rs, crates/bower-core/src/undo.rs, crates/bower-core/src/lib.rs | test: cargo test -p bower-core -- layout state sidebar undo | commit: feat(core): add RuntimeConfig, StatusInfo disk space/truncated, and preserve favorite files on mount refresh
  - Why: R-2, R-4, R-6, R-7, AG-1, A-8
  - Context: Read `crates/bower-core/src/layout.rs` (L208-230), `crates/bower-core/src/state.rs` (L73-84, L180-260, L350-424), `crates/bower-core/src/sidebar.rs` (L319-341 `load_into`), and `crates/bower-core/src/undo.rs` (L43-55). Putting `RuntimeConfig` on `AppState` with `Default` matching `Config::default()` avoids modifying all 11 `CmdCtx` construction sites.
  - Steps:
    1. In `crates/bower-core/src/layout.rs`, add `#[derive(Clone, Copy, Debug, PartialEq, Eq)] pub struct PaneDefaults { pub show_hidden: bool, pub sort: SortKey, pub reverse: bool }` with `Default` (`false`, `SortKey::Name`, `false`), `pub fn sort_key_from(name: bower_config::SortName) -> SortKey`, and `Pane::with_defaults(id: PaneId, listing: Listing, defaults: PaneDefaults) -> Self` (applying `show_hidden`, `sort`, `reverse`, and resorting). Keep `Pane::new` delegating to `Pane::with_defaults(..., PaneDefaults::default())`.
    2. In `crates/bower-core/src/state.rs`:
       - Add `pub struct RuntimeConfig { pub pane_defaults: PaneDefaults, pub confirm_delete: bower_config::ConfirmDelete, pub elevation_enabled: bool, pub elevation_timeout_seconds: u64, pub extract_beside: bool, pub undo_limit: usize, pub undo_max_age_days: u64 }` with `Default` matching `bower_config::Config::default()` and `pub fn from_config(config: &bower_config::Config) -> Self`.
       - Add `pub config: RuntimeConfig` and `pub disk_space: HashMap<PaneId, bower_fs::DiskSpace>` (or `Option<DiskSpace>` per pane) on `AppState` (defaulting cleanly in `AppState::new`).
       - Extend `StatusInfo` with `pub free_space: Option<u64>`, `pub total_space: Option<u64>`, and `pub truncated: bool`; populate `truncated` from `pane.listing.truncated` and `free_space`/`total_space` from `self.disk_space.get(&pane.id)` in `AppState::status()`.
       - Add `AppState::load_undo_with_limits(&mut self, state_home: Option<PathBuf>, max_records: usize, max_age_days: u64) -> Result<()>`.
    3. In `crates/bower-core/src/undo.rs`, add `UndoState::load_with_limits(state_home: Option<PathBuf>, max_records: usize, max_age_days: u64) -> Result<Self>` calling `Journal::load_with_limits` (keeping `UndoState::load` delegating to defaults).
    4. In `crates/bower-core/src/sidebar.rs`, update `load_into` (`L319-341`) to call `sync_favorite_files(state)` before `state.clamp_cursor()` so `PlaceKind::FavoriteFile` and `PlaceKind::FavoriteFilesMore` survive mount refreshes (`AG-1`).
    5. Re-export `PaneDefaults`, `RuntimeConfig`, and `sort_key_from` from `crates/bower-core/src/lib.rs`, and add unit tests covering `Pane::with_defaults`, `RuntimeConfig::from_config`, `StatusInfo` `truncated`/`free_space`/`total_space`, and `sidebar::load_into` preserving favorite files.
  - Done when: `cargo test -p bower-core -- layout state sidebar undo` passes with all new tests green.
  - Watch: Keep `Pane::new` and `UndoState::load` signatures intact so existing callers and tests compile without breakage.

- [x] W2-T2 Add zero-crate MIME detection in `bower-fs::mime` | files: crates/bower-fs/src/mime.rs, crates/bower-fs/src/lib.rs | test: cargo test -p bower-fs -- mime | commit: feat(fs): add cached globs2 MIME detector with xdg-mime fallback
  - Why: R-9, N-3, A-5, C-2, C-3, D-3
  - Context: Read `crates/bower-fs/src/lib.rs`. `/usr/share/mime/globs2` follows the freedesktop format `<weight>:<mime-type>:<glob>[:flags]` (e.g. `50:text/rust:*.rs`, `50:application/pdf:*.pdf`, `50:application/x-compressed-tar:*.tar.gz`). Keeping this in `bower-fs` preserves `C-3` (`bower-core` has zero `std::fs` calls) and `C-2` (zero new crates).
  - Steps:
    1. Create `crates/bower-fs/src/mime.rs` with:
       - `pub fn parse_globs2(text: &str) -> GlobTable`: parses non-comment lines `weight:mime:pattern[:flags]`, storing suffix patterns (`*.ext` / `*.tar.gz`) and literal patterns sorted by `(weight DESC, pattern.len() DESC)`.
       - `GlobTable::lookup(&self, file_name: &str) -> Option<&str>`: matches longest/highest-weight glob (case-insensitive unless `:cs` flag).
       - Global `OnceLock<GlobTable>` loading `/usr/share/mime/globs2` once (falling back to empty table if absent).
       - `pub fn detect_mime(path: &Path, allow_subprocess_fallback: bool) -> Option<String>`: checks the cached `GlobTable` first (spawning zero child processes, `N-3`); if unmatched and `allow_subprocess_fallback` is true, runs `xdg-mime query filetype <path>` with a 1 s timeout and returns trimmed non-empty stdout.
    2. Export `pub mod mime;` from `crates/bower-fs/src/lib.rs`.
    3. Add unit tests in `mime.rs` covering `parse_globs2` weight precedence, multi-dot globs (`*.tar.gz` beating `*.gz`), case-insensitive vs `:cs` matching, and `detect_mime` returning a match from globs2 with `allow_subprocess_fallback = false`.
  - Done when: `cargo test -p bower-fs -- mime` passes cleanly.

- [x] W2-T3 Add `Mount`/`Unmount`/`Eject` to sidebar mount context menu and `Dispatcher::set_bindings` | files: crates/bower-ui/src/menu.rs, crates/bower-ui/src/root/tests/menu.rs, crates/bower-ui/src/dispatch.rs | test: cargo test -p bower-ui -- menu dispatch | commit: feat(ui): add Mount/Unmount/Eject rows to sidebar mount menu and Dispatcher::set_bindings
  - Why: R-3, R-5
  - Context: Read `crates/bower-ui/src/menu.rs` (L520-540, L595-610, L1070-1085, L1285-1315), `crates/bower-ui/src/root/tests/menu.rs` (L363-385), and `crates/bower-ui/src/dispatch.rs` (L20-50). Existing device commands `device:mount`, `device:unmount`, `device:eject` (`crates/bower-core/src/commands/operation_cmds.rs:395-472`) already read `cx.state.sidebar.current()` when `focus == FocusId::Sidebar`.
  - Steps:
    1. In `crates/bower-ui/src/menu.rs`:
       - Add a `"Device"` section (`&["device:mount", "device:unmount", "device:eject"]`) to `ids_for_target(MenuTarget::SidebarFixed)`.
       - Update `context_allows_row` for `MenuTarget::SidebarFixed`: when `context.is_mount_place` is true, allow `"sidebar:goto"`, `"device:mount"`, `"device:unmount"`, and `"device:eject"`; when `context.is_mount_place` is false, disallow `"device:*"` rows.
       - Update `every_target_uses_the_table_section_titles` (`L1075`) and `a_trash_fixed_row_adds_empty_trash_and_a_mount_row_keeps_open_only` (`L1285-1315`) to assert the new mount menu rows (`["sidebar:goto", "device:mount", "device:unmount", "device:eject"]`).
    2. Update `crates/bower-ui/src/root/tests/menu.rs` (`L363-385`) to assert right-clicking a sidebar mount row offers `["sidebar:goto", "device:mount", "device:unmount", "device:eject"]` and that non-mount fixed rows (Home/Trash) do NOT show `device:*`.
    3. In `crates/bower-ui/src/dispatch.rs`, add `pub fn set_bindings(&mut self, bindings: Bindings)` (resetting any in-progress key sequence cleanly) with a unit test verifying updated bindings take effect immediately.
  - Done when: `cargo test -p bower-ui -- menu dispatch` passes with mount context-menu pointer tests green.

- [x] W2-T4 Support live `PickerRequestMessage::RefreshPlaces` in `PickerRunner` and `PickerView` | files: crates/bower-ui/src/picker/run.rs, crates/bower-ui/src/picker/view.rs, crates/bower-ui/src/picker/model.rs | test: cargo test -p bower-ui -- picker | commit: feat(ui): support live RefreshPlaces updates in file picker
  - Why: R-2
  - Context: Read `crates/bower-ui/src/picker/run.rs` (L32-95, L134-185, L250-279), `crates/bower-ui/src/picker/model.rs` (L328-365), and `crates/bower-ui/src/picker/view.rs` (L250-275, L645-665). Currently `PickerRunner::open` discards the `PickerView` entity (`let (window, _view) = open_window(...)`).
  - Steps:
    1. In `crates/bower-ui/src/picker/model.rs`, add `pub fn update_places(&mut self, places: Vec<Place>)` that preserves `place_cursor` by matching the previously selected `place.at` if still present, else clamps to `places.len().saturating_sub(1)`.
    2. In `crates/bower-ui/src/picker/view.rs`, add `pub fn update_places(&mut self, places: Vec<Place>)` delegating to `self.model.update_places(places)` and clamping `self.places_first` and `self.hover` (clearing `PickerHover::Place(i)` if out of bounds).
    3. In `crates/bower-ui/src/picker/run.rs`:
       - Add `PickerRequestMessage::RefreshPlaces(Vec<Place>)`.
       - Store `view: Entity<PickerView>` inside `WindowEntry` when `open_window` returns `(window, view)`.
       - On `PickerRequestMessage::RefreshPlaces(places)`, update `self.config.places = places.clone()` and update every live `WindowEntry` via `entry.window.update(cx, ...)` -> `entry.view.update(cx, |view, cx| { view.update_places(places.clone()); cx.notify(); })`.
    4. Add unit tests in `picker/model.rs` / `picker/run.rs` verifying `update_places` preserves selection on hotplug add/remove and clamps cleanly when the selected mount disappears.
  - Done when: `cargo test -p bower-ui -- picker` passes cleanly.

## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| W2-T1 | Recorded `smells.parameter-count` on `sidebar::load_into` and `AppState::load_undo_with_limits`. | `load_into` keeps its existing five-parameter signature. `load_undo_with_limits` follows the wave contract with state home and two limits. |
| W2-T1 | Recorded two `duplication.block` findings in the new `sidebar.rs` test. | The test reuses the existing place-building pattern of nearby tests. |
| W2-T1 | Recorded `rust.panic` on the new tests in `state.rs` and `undo.rs`. | These are test-only panic-shaped calls that match the repository test style. |
| W2-T2 | Recorded `rust.panic` on `detect_mime_matches_from_globs2_without_subprocess_fallback` in `crates/bower-fs/src/mime.rs`. | This is a test-only panic-shaped call that matches the repository test style. |
| W2-T3 | Recorded `rust.panic` on the new menu and dispatch tests. | These are test-only panic-shaped calls that match the repository test style. |
| W2-T3 | Recorded `complexity.cyclomatic` and `smells.function-length` on `menu::ids_for_target`. | This is the existing dispatch table. The new Device section adds one entry to it. |
| W2-T3 | Recorded the `duplication.block` between the menu test and the root menu test. | Both tests check the same mount menu rows from the table and from the row path. |
| W2-T4 | Recorded `rust.panic` and `smells.function-length` on the new picker refresh test. | This is a test-only helper setup that matches the repository test style. |
| W2-T4 | Recorded the `duplication.block` between the picker test and the portal picker test. | Both tests construct the same picker request helper. |
