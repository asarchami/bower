# sidebar: wave 2

Depends on: W1
Delivers: `PlaceKind::Device`, `SidebarSection`, `SidebarState` runtime metadata, `Videos`/`Music` user folders, external mount filtering, merged `Places` section, persistent ordering/reordering/collapse helpers, and compile-preserving `PlaceKind::Device` arms across the workspace.
Shared interfaces: `docs/sidebar/design.md` (`Data and interfaces`)

- [x] W2-T1 Overhaul core sidebar state and model for `Places`, `Devices`, ordering, and collapse | files: crates/bower-core/src/state.rs, crates/bower-core/src/sidebar.rs, crates/bower-core/src/lib.rs, crates/bower-core/src/commands/sidebar_cmds.rs, crates/bower-core/src/commands/favorite_cmds.rs, crates/bower-core/src/commands/ssh_cmds.rs, crates/bower-ui/src/menu.rs, crates/bower-ui/src/root/list.rs, crates/bower-ui/src/root/root_mode.rs | test: cargo check --workspace && cargo test -p bower-core sidebar | commit: feat(core): add Device place kind, Videos/Music, mount filter, and section reorder
  - Why: R-1, R-2, R-3, R-4, R-7, R-13, R-15, R-17, C-1, D-1, D-3, D-7
  - Context: Read `crates/bower-core/src/state.rs` (lines 25–75), `crates/bower-core/src/sidebar.rs`, and `docs/sidebar/design.md` (`Approach` step 1, `Data and interfaces`). Keep `Place { name, icon, at, kind }` fields unchanged (D-7).
  - Steps:
    1. In `crates/bower-core/src/state.rs`, add `PlaceKind::Device` and `SidebarSection { Places, Devices, Remote, FavoriteFiles }` (with `from_key`/`as_key` helpers for `"places"`, `"devices"`, `"remote"`, `"favorite_files"`). Add `device_free: HashMap<Location, u64>`, `missing_places: HashSet<Location>`, `trash_has_items: bool`, and `collapsed_sections: BTreeSet<SidebarSection>` to `SidebarState` (all `Default`).
    2. In `crates/bower-core/src/sidebar.rs`:
       - Add `videos: Option<Location>` and `music: Option<Location>` to `FixedFolders`, and `("Videos", "VIDEOS")` / `("Music", "MUSIC")` to `USER_FOLDERS`; update `boot_places_from` and `fixed_places` (with icons `"videos"`, `"music"`).
       - Add `filter_device_mounts(mounts: &[Mount]) -> Vec<Mount>` excluding system mount paths (`/`, `/boot`, `/boot/*`, `/home`, `/var`, `/usr`, `/nix`, `/opt`, `/srv`, `/tmp`, `/etc`, `/snap/*`, `/efi`). Emit `PlaceKind::Device` from `mount_places`.
       - Update `section_of(kind: PlaceKind) -> SidebarSection` / `section_rank`: `Fixed | Favorite => Places (0)`, `Device => Devices (1)`, `Server => Remote (2)`, `FavoriteFile | FavoriteFilesMore => FavoriteFiles (3)`.
       - Update `add_favorite` to insert at the end of `Places` (before first `Device`/`Server`/`FavoriteFile`/`FavoriteFilesMore`). Update `ssh_cmds.rs` (`remember_server`) to insert `Server` at the end of `Remote` (before `FavoriteFile`/`FavoriteFilesMore`).
       - Add `place_order_key(place: &Place) -> String`, `apply_order(places: &mut Vec<Place>, order: &bower_config::SidebarPersist)`, `persist_snapshot(state: &SidebarState) -> bower_config::SidebarPersist`, `move_in_section(state: &mut SidebarState, from: usize, to: usize) -> bool`, `toggle_section(state: &mut SidebarState, section: SidebarSection) -> bool`, and `visible_indices(state: &SidebarState) -> Vec<usize>`.
       - Update `load_into` to accept `mounts: &[Mount]` and `order: &bower_config::SidebarPersist`, populating `device_free` from filtered mounts, rebuilding `Places` + `Devices` + `Remote` + `FavoriteFiles`, and applying `order` + `collapsed`.
    3. Export `SidebarSection` and the new `sidebar::*` helpers in `crates/bower-core/src/lib.rs`.
    4. Add compile-preserving `PlaceKind::Device` match arms in `crates/bower-core/src/commands/sidebar_cmds.rs`, `favorite_cmds.rs`, `crates/bower-ui/src/menu.rs`, `crates/bower-ui/src/root/list.rs`, and `crates/bower-ui/src/root/root_mode.rs`.
    5. Update existing `bower-core::sidebar` unit tests and add tests for Videos/Music, `filter_device_mounts`, merged `Places`, `apply_order`, `move_in_section` (including cross-section rejection), and `toggle_section`.
  - Done when: `cargo check --workspace` succeeds and `cargo test -p bower-core sidebar` passes.
  - Watch: Do not change `Local::mounts` (`D-3`). Keep `Place` struct fields unchanged (`D-7`). Check all call sites of `load_into` and `FixedFolders` across `crates/bower` and `crates/bower-ui`.

## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| W2-T1 | Updated `crates/bower-core/src/commands/tests/sidebar_cmds.rs` after supervisor approval. | The existing section-jump test expected the old `Fixed` then `Favorite` ranks; `Places` now merges both. |
| W2-T1 | Added compile-preserving `PlaceKind::Device` and `load_into` updates in `crates/bower-ui/src/root/{events,list,root_mode}.rs` and `crates/bower/src/main.rs`. | `cargo check --workspace` needs every match and caller to compile before W4/W6 wire the UI. |
| W2-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-core/src/commands/favorite_cmds.rs:261`. | Existing test or implementation style extended by this task. |
| W2-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-core/src/commands/favorite_cmds.rs:299`. | Existing test or implementation style extended by this task. |
| W2-T1 | Recorded `smells.parameter-count` on `load_into` in `crates/bower-core/src/sidebar.rs:370`. | Existing test or implementation style extended by this task. |
| W2-T1 | Recorded `rust.panic` on `follow_visible_cursor` in `crates/bower-core/src/sidebar.rs:499`. | Existing test or implementation style extended by this task. |
| W2-T1 | Recorded `complexity.cyclomatic` on `move_in_section` in `crates/bower-core/src/sidebar.rs:519`. | Existing test or implementation style extended by this task. |
| W2-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-core/src/sidebar.rs:844`. | Existing test or implementation style extended by this task. |
| W2-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-core/src/sidebar.rs:883`. | Existing test or implementation style extended by this task. |
| W2-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-core/src/sidebar.rs:984`. | Existing test or implementation style extended by this task. |
| W2-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-core/src/sidebar.rs:993`. | Existing test or implementation style extended by this task. |
| W2-T1 | Recorded `smells.function-length` on `load_into_builds_filtered_devices_and_applies_order_and_collapse` in `crates/bower-core/src/sidebar.rs:1019`. | Existing test or implementation style extended by this task. |
| W2-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-core/src/sidebar.rs:1053`. | Existing test or implementation style extended by this task. |
| W2-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-core/src/sidebar.rs:1099`. | Existing test or implementation style extended by this task. |
| W2-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-core/src/sidebar.rs:1163`. | Existing test or implementation style extended by this task. |
| W2-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-core/src/sidebar.rs:1533`. | Existing test or implementation style extended by this task. |
| W2-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-core/src/sidebar.rs:1595`. | Existing test or implementation style extended by this task. |
| W2-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-core/src/sidebar.rs:1605`. | Existing test or implementation style extended by this task. |
| W2-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-core/src/sidebar.rs:1637`. | Existing test or implementation style extended by this task. |
| W2-T1 | Recorded `smells.function-length` on `ssh_sidebar_server_rows_keep_cursor_and_section_order_after_places` in `crates/bower-core/src/sidebar.rs:1765`. | Existing test or implementation style extended by this task. |
| W2-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-core/src/sidebar.rs:1776`. | Existing test or implementation style extended by this task. |
| W2-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-core/src/sidebar.rs:1809`. | Existing test or implementation style extended by this task. |
| W2-T1 | Recorded `complexity.cyclomatic` on `sidebar_navigation` in `crates/bower-ui/src/root/root_mode.rs:679`. | Existing test or implementation style extended by this task. |
