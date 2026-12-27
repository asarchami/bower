# main-panel: wave 2

Depends on: W1
Delivers: `FocusId::Breadcrumb(PaneId)`, per-pane `view_mode`/`details_columns`/`columns_trail`/`breadcrumb_cursor`, `auto_hide_single_tab` runtime config, wrapping `C-h`/`C-l`, `C-k`/`C-j` breadcrumb focus, new view-mode/column/tab-hide commands, and compile-preserving workspace updates for `FocusId` and `PaneDefaults`.
Shared interfaces: `docs/main-panel/design.md` (`Data and interfaces`)

- [x] W2-T1 Add `FocusId::Breadcrumb`, per-pane view modes/columns, wrapping region focus, and view commands | files: crates/bower-core/src/focus.rs, crates/bower-core/src/layout.rs, crates/bower-core/src/state.rs, crates/bower-core/src/tabs.rs, crates/bower-core/src/lib.rs, crates/bower-core/src/commands/nav_cmds.rs, crates/bower-core/src/commands/view_cmds.rs, crates/bower-core/src/commands/mod.rs, crates/bower-core/src/catalog.rs, crates/bower-core/tests/registry.rs, crates/bower-core/src/commands/tests/view.rs, crates/bower-ui/src/accessibility.rs, crates/bower-ui/src/root/keys.rs, crates/bower-ui/src/root/events.rs, crates/bower-ui/src/root/search.rs, crates/bower-ui/src/root/tests/events.rs, crates/bower/src/session.rs, crates/bower/src/main.rs, crates/bower-core/src/commands/tests/nav.rs | test: cargo check --workspace && cargo test -p bower-core | commit: feat(core): add Breadcrumb focus, per-pane view modes, wrapping C-h/C-l, and view commands
  - Why: R-2, R-3, R-4, R-10, R-11, R-12, R-13, A-5, A-6, D-1, D-2
  - Context: Read `crates/bower-core/src/focus.rs`, `layout.rs` (`PaneDefaults` L182–203, `Pane` L216–270, `Tab::split` L369–393), `state.rs` (`RuntimeConfig` L145–190, `AppState` L263–341), `commands/nav_cmds.rs` (L616–755), `commands/view_cmds.rs`, `commands/tests/view.rs` (L22–49), and `tests/registry.rs` (`ADDED_IDS` L36–84).
  - Steps:
    1. Add `FocusId::Breadcrumb(PaneId)` in `focus.rs`. Update all 4 exhaustive match sites so the workspace compiles: `tabs.rs:78`, `bower-ui/src/accessibility.rs:87`, `bower-ui/src/root/keys.rs:420` and `:490`.
    2. In `layout.rs`, add `pub struct ColumnSlice { pub at: Location, pub listing: Listing, pub cursor: usize }`, add `view_mode: ViewMode` and `details_columns: Vec<DetailsColumn>` to `PaneDefaults` and `Pane`, and add `columns_trail: Vec<ColumnSlice>` and `breadcrumb_cursor: usize` to `Pane` (update all 8 `PaneDefaults` literals: `state.rs:172,658,686`, `layout.rs:629,660`, `tabs.rs:270`, `bower/src/session.rs:395`, `bower-ui/src/root/tests/events.rs:117`).
    3. In `state.rs`, add `auto_hide_single_tab: bool` to `RuntimeConfig` (from `config.general.auto_hide_single_tab`) and `AppState`. Update `AppState::focus_order()` to omit `FocusId::Sidebar` when `self.sidebar.collapsed` is true.
    4. In `nav_cmds.rs`:
       - Update `FocusLeft` / `FocusRight` (`step_region`) to wrap cleanly across `focus_order()` (`A-5`), and if currently on `FocusId::Breadcrumb(pane_id)`, step horizontally from that pane.
       - Update `FocusUp` (`C-k`): from a bottom split pane move to top pane; from top/unsplit `FocusId::Pane(id)` set `FocusId::Breadcrumb(id)` (`A-6`).
       - Update `FocusDown` (`C-j`): from `FocusId::Breadcrumb(id)` return to `FocusId::Pane(id)`.
    5. In `view_cmds.rs`, add `ViewModeIcons` (`"view:mode-icons"`), `ViewModeDetails` (`"view:mode-details"`), `ViewModeColumns` (`"view:mode-columns"`), `ViewToggleColumn` (or `view:toggle-auto-hide-tabs` + `Pane::toggle_details_column` helper), register in `commands/mod.rs` (`view_commands()`), `catalog.rs` (`ROWS`), `tests/registry.rs` (`ADDED_IDS`), and update `commands/tests/view.rs`.
    6. Add unit tests for wrapping `C-h`/`C-l` (including collapsed sidebar), `C-k`/`C-j` breadcrumb focus, per-pane view modes, and `details_columns` toggles.
  - Done when: `cargo check --workspace && cargo test -p bower-core` pass.
  - Watch: `tests/registry.rs` checks exact parity with `docs/initial/design.md` + `ADDED_IDS`; `commands/tests/view.rs` checks exact `view_commands()` count and `default_keys()`.

## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| W2-T1 | Kept one `view:toggle-column` command that defaults to the `Size` column, plus `Pane::toggle_details_column` | Registry parity expects one catalog id; the view settings popover calls the pane helper for each column |
| W2-T1 | Recorded pre-existing codescan findings in touched files: `tabs.rs` `duplicate` panic-shaped call, `root/search.rs` `apply_open_reply` length/params, `main.rs` `build_state` length | These functions changed only to clone `PaneDefaults`; the findings exist on the base commit and stay outside this task |
