# main-panel: wave 2

Depends on: W1
Delivers: `FocusId::Breadcrumb(PaneId)`, per-pane detail columns, `auto_hide_single_tab` runtime config, wrapping `C-h`/`C-l`, `C-k`/`C-j` breadcrumb focus, and compile-preserving workspace updates for `FocusId` and `PaneDefaults`.
Shared interfaces: `docs/main-panel/design.md` (`Data and interfaces`)

- [x] W2-T1 Add `FocusId::Breadcrumb`, per-pane detail columns, wrapping region focus, and view commands | files: crates/bower-core/src/focus.rs, crates/bower-core/src/layout.rs, crates/bower-core/src/state.rs, crates/bower-core/src/tabs.rs, crates/bower-core/src/lib.rs, crates/bower-core/src/commands/nav_cmds.rs, crates/bower-core/src/commands/view_cmds.rs, crates/bower-core/src/commands/mod.rs, crates/bower-core/src/catalog.rs, crates/bower-core/tests/registry.rs, crates/bower-core/src/commands/tests/view.rs, crates/bower-ui/src/accessibility.rs, crates/bower-ui/src/root/keys.rs, crates/bower-ui/src/root/events.rs, crates/bower-ui/src/root/search.rs, crates/bower-ui/src/root/tests/events.rs, crates/bower/src/session.rs, crates/bower/src/main.rs, crates/bower-core/src/commands/tests/nav.rs | test: cargo check --workspace && cargo test -p bower-core | commit: feat(core): add Breadcrumb focus, detail columns, wrapping C-h/C-l, and view commands
  - Why: R-3, R-10, R-11, R-12, R-13, A-5, A-6
  - Steps:
    1. Add `FocusId::Breadcrumb(PaneId)` in `focus.rs` and update exhaustive match sites.
    2. Add `details_columns` to `PaneDefaults` and `Pane`, and add `breadcrumb_cursor: usize` to `Pane`.
    3. Add `auto_hide_single_tab: bool` to `RuntimeConfig` and `AppState`, and omit `FocusId::Sidebar` from `focus_order()` when collapsed.
    4. Wrap `FocusLeft`/`FocusRight` across `focus_order()`, route `FocusUp` to breadcrumb focus, and route `FocusDown` back to the pane.
    5. Add detail column toggle and auto-hide commands, and add unit tests.
  - Done when: `cargo check --workspace && cargo test -p bower-core` pass.
