# sidebar: wave 8

Depends on: W7
Delivers: Fixes from `feature-verify` — blocks reordering `PlaceKind::FavoriteFilesMore`, preserves unplugged `Devices` order in `sidebar.toml`, removes `follow_visible_cursor` panic call, and lowers cyclomatic complexity on new sidebar functions.
Shared interfaces: `docs/sidebar/design.md` (`Data and interfaces`, `Edge cases and errors`)

- [x] W8-T1 Guard `FavoriteFilesMore` in `move_in_section`, preserve unplugged devices in `persist_snapshot`, and clean up `sidebar.rs` findings | files: crates/bower-core/src/sidebar.rs, crates/bower-core/src/lib.rs, crates/bower-ui/src/root/commands.rs, crates/bower-ui/src/root/list.rs | test: cargo test -p bower-core sidebar && cargo test -p bower-ui persistence && cargo clippy --workspace --all-targets -- -D warnings | commit: fix(sidebar): guard FavoriteFilesMore reorder and preserve unplugged device order
  - Why: R-4, R-7, N-1, design edge cases, codescan (`panic_call`, `complexity`)
  - Context: Read `crates/bower-core/src/sidebar.rs` (`persist_snapshot` lines 463–482, `follow_visible_cursor` lines 496–514, `move_in_section` lines 519–571), `crates/bower-ui/src/root/commands.rs` (`persist_sidebar`), and `crates/bower-ui/src/root/list.rs` (`toggle_sidebar_section`, `reorder_sidebar`).
  - Steps:
    1. In `crates/bower-core/src/sidebar.rs`, reject `PlaceKind::FavoriteFilesMore` at the top of `move_in_section` (return `false` if either `from` or `to` is `PlaceKind::FavoriteFilesMore`).
    2. Extract small helpers from `move_in_section` (e.g. `cursor_after_move`, `move_favorite_file_place`) so its cyclomatic complexity is `<= 10`.
    3. In `follow_visible_cursor`, replace `*visible.last().expect(...)` with `visible.last().copied().unwrap_or(0)` to eliminate the `codescan` `panic_call` finding.
    4. Update `persist_snapshot` (or add `persist_snapshot_with(state: &SidebarState, prior: &SidebarPersist) -> SidebarPersist` and call it from `root/commands.rs` and `root/list.rs`) so unplugged `devices` keys already present in `prior.devices` are retained rather than dropped when `sidebar.toml` is saved while a drive is unplugged.
    5. Add unit tests proving: (a) `move_in_section` rejects moving `FavoriteFilesMore` or moving a `FavoriteFile` onto `FavoriteFilesMore`, and (b) saving `sidebar.toml` while a previously ordered device is unplugged preserves its key in `devices`.
  - Done when: `cargo test -p bower-core sidebar && cargo test -p bower-ui persistence && cargo clippy --workspace --all-targets -- -D warnings` pass and `codescan` reports no `panic_call` on `follow_visible_cursor` and no `complexity` finding on `move_in_section`.
  - Watch: Keep `persist_snapshot` pure (no FS I/O, `C-1`).

- [x] W8-T2 Guard `FavoriteFilesMore` in pointer reorder drag and reduce complexity of `sidebar_element` and `element_with_eject` | files: crates/bower-ui/src/root/drag.rs, crates/bower-ui/src/root/render.rs, crates/bower-ui/src/sidebar.rs, crates/bower-ui/src/root/tests/drag.rs | test: cargo test -p bower-ui sidebar && cargo test -p bower-ui drag && cargo test -p bower-ui --test theme && cargo clippy --workspace --all-targets -- -D warnings | commit: fix(ui): guard FavoriteFilesMore drag reorder and simplify sidebar render helpers
  - Why: R-7, N-2, C-2, codescan (`complexity`, `long_function`)
  - Context: Read `crates/bower-ui/src/root/drag.rs` (`begin_sidebar_reorder` / `sidebar_reorder_row` lines 437–497), `crates/bower-ui/src/root/render.rs` (`sidebar_element` lines 667–847), and `crates/bower-ui/src/sidebar.rs` (`element_with_eject`).
  - Steps:
    1. In `crates/bower-ui/src/root/drag.rs`, reject `PlaceKind::FavoriteFilesMore` in `begin_sidebar_reorder` and `sidebar_reorder_row` so `… N more` cannot start or accept a reorder drag.
    2. Split `sidebar_element` (`render.rs`) and `element_with_eject` (`sidebar.rs`) into small cohesive helpers (row wrapper, heading wrapper, eject wrapper) so each function stays `<= 50` code lines and cyclomatic complexity `<= 10`.
    3. Add a pointer test in `crates/bower-ui/src/root/tests/drag.rs` verifying that dragging `FavoriteFilesMore` or dragging a `FavoriteFile` onto `FavoriteFilesMore` is a no-op.
  - Done when: `cargo test -p bower-ui sidebar && cargo test -p bower-ui drag && cargo test -p bower-ui --test theme && cargo clippy --workspace --all-targets -- -D warnings` pass.
  - Watch: Do not introduce any literal `px(...)`, colour, or spacing values outside `surface.rs` (`crates/bower-ui/tests/theme.rs`).

## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| W8-T1 | Rejected `PlaceKind::FavoriteFilesMore` in core `move_in_section` and UI reorder drag, and merged prior unplugged device keys in `persist_snapshot`. | Prevents more-row reorder corruption and preserves device order while unmounted. Core and pointer tests cover both. |
| W8-T1 | Replaced the `expect` fallback in `follow_visible_cursor` and split `move_in_section` into helpers. | Removes the panic-shaped call and lowers complexity. |
| W8-T2 | Split `sidebar_element` and `element_with_eject` into small helpers and added the more-row pointer test. | Lowers complexity and length with zero theme literal violations. |
| W8-T2 | Counted border focus width in `sidebar_truncated_name` and section headings in `keyboard_menu_anchor`. | Aligns tooltip width and menu row anchoring with the drawn layout. |
