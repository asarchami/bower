# sidebar: wave 6

Depends on: W3, W4, W5
Delivers: Live mount refresh populating `Devices` & metadata, persistence after reorder/collapse commands, `Root` sidebar action helpers (`toggle_sidebar_section`, `middle_click_sidebar`, `eject_sidebar_device`, `reorder_sidebar`), row-relative `,,` menu anchor, `SidebarDevice` menu context, and active-location / remote-session sync to `SidebarView`.
Shared interfaces: `docs/sidebar/design.md` (`Approach` step 4, `Mouse support`)

- [x] W6-T1 Wire `Root` mount refresh, persistence triggers, `,,` menu anchor, and sidebar action helpers | files: crates/bower-ui/src/root/events.rs, crates/bower-ui/src/root/keys.rs, crates/bower-ui/src/root/commands.rs, crates/bower-ui/src/root/list.rs, crates/bower-ui/src/root/root_mode.rs | test: cargo test -p bower-ui | commit: feat(ui): wire live mounts, sidebar persistence, new-tab, and row-relative menu anchor
  - Why: R-4, R-7, R-10, R-11, R-12, R-13, R-15, R-16, R-17, N-1, C-2
  - Context: Read `crates/bower-ui/src/root/events.rs` (`poll_mount_refresh` lines 440–490), `keys.rs` (`menu_context` lines 351–416, `keyboard_menu_target` 419–439, `keyboard_menu_anchor` 442–447), `commands.rs` (`save_changed_servers` / `apply_outcome` lines 80–125), `list.rs` (`right_click_sidebar`, `open_place`), and `root_mode.rs` (`sidebar_navigation`).
  - Steps:
    1. In `events.rs`, update `poll_mount_refresh` to pass the received `mounts` and `self.sidebar_order` into `bower_core::sidebar::load_into`, and refresh `missing_places` and `trash_has_items`.
    2. In `commands.rs`, persist `sidebar.toml` (via `self.persist.sidebar(&persist_snapshot(&self.state.sidebar))`), `favorites.toml`, and `servers.toml` after `sidebar:favorite-move-up`, `sidebar:favorite-move-down`, `sidebar:toggle-section`, `sidebar:favorite-*`, or `ssh:*` changes.
    3. In `list.rs` (or `commands.rs`), add `Root` helper methods used by both keyboard and pointer handlers:
       - `pub fn toggle_sidebar_section(&mut self, section: SidebarSection)` (calls `toggle_section`, persists `sidebar.toml`, marks `stale`).
       - `pub fn middle_click_sidebar(&mut self, index: usize)` (selects row and dispatches `sidebar:open-in-new-tab`).
       - `pub fn eject_sidebar_device(&mut self, index: usize, eject: bool)` (selects row and dispatches `device:eject` if `eject` else `device:unmount`).
       - `pub fn reorder_sidebar(&mut self, from: usize, to: usize) -> bool` (calls `move_in_section`, updates `self.sidebar_order`, persists `sidebar.toml` / `favorites.toml` / `servers.toml`).
    4. In `keys.rs`:
       - Update `menu_context` for `MenuTarget::SidebarDevice` (`is_mount_place = true`) and `MenuTarget::SidebarFixed` (`is_trash_place` check).
       - Update `keyboard_menu_anchor` when `FocusId::Sidebar` to compute `y` from the cursor's visible row index × sidebar row height (clamped inside window bounds) instead of hardcoded `(24.0, 96.0)`.
    5. In `root_mode.rs` (where `self.sidebar` is synced from `self.state`), sync `self.sidebar.active_location` from the active pane's `at`, sync `self.sidebar.connected_destinations` from the active tab's `ssh_sessions` with `SshState::Ready`, and call `self.sidebar.scroll_to_cursor()` when sidebar cursor changes.
    6. Add unit tests covering live mount refresh into `Devices`, `reorder_sidebar` persistence, `toggle_sidebar_section` persistence, `middle_click_sidebar` new tab, `eject_sidebar_device`, and `keyboard_menu_anchor` row positioning.
  - Done when: `cargo test -p bower-ui` passes.

## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| W6-T1 | Updated `crates/bower-ui/src/picker/keys.rs` test expectation for merged Places sections. | W2 merged Fixed and Favorite into one section; the old focus-step test expected two boundaries. |
| W6-T1 | Updated `crates/bower-ui/src/root/tests/events.rs` mount-refresh expectations and added W6 tests. | The live mount refresh now populates Devices and metadata, so the old hidden-mount assertion was stale. |
| W6-T1 | Recorded `complexity.cyclomatic` on `apply_outcome` in `crates/bower-ui/src/root/commands.rs:119`. | Existing test or implementation style extended by this task. |
| W6-T1 | Recorded `smells.function-length` on `apply_outcome` in `crates/bower-ui/src/root/commands.rs:119`. | Existing test or implementation style extended by this task. |
| W6-T1 | Recorded `smells.function-length` on `start_mount_refresh` in `crates/bower-ui/src/root/events.rs:410`. | Existing test or implementation style extended by this task. |
| W6-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/events.rs:421`. | Existing test or implementation style extended by this task. |
| W6-T1 | Recorded `complexity.cyclomatic` on `menu_context` in `crates/bower-ui/src/root/keys.rs:343`. | Existing test or implementation style extended by this task. |
| W6-T1 | Recorded `smells.function-length` on `menu_context` in `crates/bower-ui/src/root/keys.rs:343`. | Existing test or implementation style extended by this task. |
| W6-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/list.rs:55`. | Existing test or implementation style extended by this task. |
| W6-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/tests/events.rs:461`. | Existing test or implementation style extended by this task. |
| W6-T1 | Recorded `rust.panic` on `device_record_handles` in `crates/bower-ui/src/root/tests/events.rs:519`. | Existing test or implementation style extended by this task. |
| W6-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/tests/events.rs:577`. | Existing test or implementation style extended by this task. |
