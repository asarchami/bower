# sidebar: wave 5

Depends on: W1, W2
Delivers: `Persist::sidebar` hook across all implementations, atomic `$XDG_DATA_HOME/bower/sidebar.toml` load/save in `DiskPersist`, and desktop boot wiring for `Videos`, `Music`, live external mounts, `SidebarPersist`, missing-path checks, and Trash non-empty state.
Shared interfaces: `docs/sidebar/design.md` (`Data and interfaces`)

- [x] W5-T1 Wire `Persist::sidebar`, `DiskPersist` `sidebar.toml` I/O, and desktop boot places/mounts/metadata | files: crates/bower-ui/src/root/mod.rs, crates/bower-ui/src/root/tests/persistence.rs, crates/bower-ui/src/root/tests/nav_ux.rs, crates/bower-ui/src/root/tests/mod.rs, crates/bower-ui/src/root/tests/modals.rs, crates/bower/src/persist.rs, crates/bower/src/lib.rs, crates/bower/src/main.rs | test: cargo test -p bower && cargo test -p bower-ui persistence | commit: feat(app): persist sidebar.toml and load live mounts, Videos, and Music on boot
  - Why: R-2, R-4, R-7, R-13, R-15, R-17, N-1, C-1, D-2
  - Context: Read `crates/bower-ui/src/root/mod.rs` (`Persist` trait lines 81–91 and `WindowHandles` line 140), `crates/bower/src/persist.rs`, `crates/bower/src/lib.rs` (`parse_user_dirs` lines 95–118 and test at 431–450), and `crates/bower/src/main.rs` (`run_desktop_window` lines 147–206, `AppPersist` line 700, `build_fixed_folders` line 870, `build_places` line 891).
  - Steps:
    1. Add `fn sidebar(&self, data: &bower_config::SidebarPersist);` to `Persist` in `crates/bower-ui/src/root/mod.rs` and update all 5 `impl Persist` sites (`main.rs:700`, `root/tests/persistence.rs:44`, `root/tests/nav_ux.rs:42`, `root/tests/mod.rs:52`, `root/tests/modals.rs:19`). Add `sidebar_order: SidebarPersist` field to `WindowHandles` (or `Root`) so `Root` retains the loaded `SidebarPersist` across mount refreshes.
    2. In `crates/bower/src/persist.rs`, add `sidebar_path` (`$XDG_DATA_HOME/bower/sidebar.toml`), `load_sidebar(path) -> (SidebarPersist, Option<String>)` (missing file returns default; malformed returns default + warning message), and `DiskPersist::sidebar(&self, data: &SidebarPersist)` using `atomic::write_atomic`.
    3. In `crates/bower/src/main.rs`:
       - Update `build_fixed_folders` to include `videos` and `music` from `dirs`.
       - Update `build_places` / `run_desktop_window` to read initial `storage.mounts()`, load `sidebar.toml` via `load_sidebar`, populate `SidebarState` (`places`, `device_free`, `missing_places` for absent local favorites, `trash_has_items` by checking if Trash dir has >=1 entry, `collapsed_sections`), and apply `SidebarPersist` order.
    4. In `crates/bower/src/lib.rs`, update `parse_user_dirs_reads_the_standard_entries_in_folder_order` (line 431) so `Music` and `Videos` are included in the expected output.
    5. Add unit tests for `load_sidebar` / `save_sidebar` (missing file, valid round-trip, malformed fallback).
  - Done when: `cargo test -p bower && cargo test -p bower-ui persistence` pass.
  - Watch: Do not break `picker_places` (`crates/bower/src/lib.rs:286-331`), which intentionally keeps `"Root"` and excludes `"Trash"` for the file picker.

## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| W5-T1 | Restored filtered external mounts into `Devices` at boot while keeping picker `Root`/no-Trash behavior. | The sidebar feature requires the Devices section; system mounts stay filtered. |
| W5-T1 | Left live mount refresh persistence for W6. | W5 owns boot and DiskPersist; W6 owns `Root` event refresh. |
| W5-T1 | Recorded `smells.function-length` on `new` in `crates/bower-ui/src/root/mod.rs:408`. | Existing test or implementation style extended by this task. |
| W5-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/tests/mod.rs:50`. | Existing test or implementation style extended by this task. |
| W5-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/tests/mod.rs:109`. | Existing test or implementation style extended by this task. |
| W5-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/tests/modals.rs:17`. | Existing test or implementation style extended by this task. |
| W5-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/tests/modals.rs:43`. | Existing test or implementation style extended by this task. |
| W5-T1 | Recorded `smells.function-length` on `run_desktop_window` in `crates/bower/src/main.rs:144`. | Existing test or implementation style extended by this task. |
| W5-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower/src/main.rs:195`. | Existing test or implementation style extended by this task. |
| W5-T1 | Recorded `smells.function-length` on `build_state` in `crates/bower/src/main.rs:759`. | Existing test or implementation style extended by this task. |
| W5-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower/src/main.rs:767`. | Existing test or implementation style extended by this task. |
| W5-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower/src/main.rs:794`. | Existing test or implementation style extended by this task. |
| W5-T1 | Recorded `smells.function-length` on `build_handles` in `crates/bower/src/main.rs:850`. | Existing test or implementation style extended by this task. |
| W5-T1 | Recorded `smells.parameter-count` on `build_sidebar` in `crates/bower/src/main.rs:955`. | Existing test or implementation style extended by this task. |
| W5-T1 | Recorded `smells.function-length` on `boot_sidebar_loads_videos_music_mounts_order_and_metadata` in `crates/bower/src/main.rs:2289`. | Existing test or implementation style extended by this task. |
| W5-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower/src/main.rs:2295`. | Existing test or implementation style extended by this task. |
| W5-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower/src/main.rs:2319`. | Existing test or implementation style extended by this task. |
| W5-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower/src/main.rs:2369`. | Existing test or implementation style extended by this task. |
| W5-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower/src/main.rs:2388`. | Existing test or implementation style extended by this task. |
| W5-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower/src/main.rs:2442`. | Existing test or implementation style extended by this task. |
