# sidebar: wave 2

Depends on: W1
Delivers: `PlaceKind::Device`, `SidebarSection`, `SidebarState` runtime metadata, `Videos`/`Music` user folders, external mount filtering, merged `Places` section, persistent ordering/reordering/collapse helpers, and compile-preserving `PlaceKind::Device` arms across the workspace.
Shared interfaces: `docs/sidebar/design.md` (`Data and interfaces`)

- [ ] W2-T1 Overhaul core sidebar state and model for `Places`, `Devices`, ordering, and collapse | files: crates/bower-core/src/state.rs, crates/bower-core/src/sidebar.rs, crates/bower-core/src/lib.rs, crates/bower-core/src/commands/sidebar_cmds.rs, crates/bower-core/src/commands/favorite_cmds.rs, crates/bower-core/src/commands/ssh_cmds.rs, crates/bower-ui/src/menu.rs, crates/bower-ui/src/root/list.rs, crates/bower-ui/src/root/root_mode.rs | test: cargo check --workspace && cargo test -p bower-core sidebar | commit: feat(core): add Device place kind, Videos/Music, mount filter, and section reorder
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
