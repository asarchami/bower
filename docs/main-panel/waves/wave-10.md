# main-panel: wave 10

Depends on: W9
Delivers: Keeping only the `Details` directory view, stepwise `q` close keys with `Q` as immediate quit, and end-ellipsis detail row names with a full-name hover tooltip.
Shared interfaces: `docs/main-panel/design.md` (`Approach`, `Mouse support`, `Testing`)

- [x] W10-T1 Remove the non-details directory views, add stepwise `q`/`Q` close keys, and add detail-row ellipsis with full-name tooltip | files: crates/bower-config/src/config.rs, crates/bower-config/src/defaults.rs, crates/bower-config/src/lib.rs, crates/bower-core/src/catalog.rs, crates/bower-core/src/commands/mod.rs, crates/bower-core/src/commands/app_cmds.rs, crates/bower-core/src/commands/view_cmds.rs, crates/bower-core/src/commands/tests/app.rs, crates/bower-core/src/commands/tests/view.rs, crates/bower-core/src/layout.rs, crates/bower-core/src/lib.rs, crates/bower-core/src/state.rs, crates/bower-core/src/tabs.rs, crates/bower-core/tests/registry.rs, crates/bower-ui/src/icons.rs, crates/bower-ui/src/menu.rs, crates/bower-ui/src/palette.rs, crates/bower-ui/src/pane.rs, crates/bower-ui/src/surface.rs, crates/bower-ui/src/root/commands.rs, crates/bower-ui/src/root/drag.rs, crates/bower-ui/src/root/events.rs, crates/bower-ui/src/root/frecency.rs, crates/bower-ui/src/root/keys.rs, crates/bower-ui/src/root/list.rs, crates/bower-ui/src/root/mod.rs, crates/bower-ui/src/root/overlay.rs, crates/bower-ui/src/root/render.rs, crates/bower-ui/src/root/root_mode.rs, crates/bower-ui/src/root/tests/drag.rs, crates/bower-ui/src/root/tests/events.rs, crates/bower-ui/src/root/tests/keys.rs, crates/bower-ui/src/root/tests/menu.rs, crates/bower/src/main.rs, crates/bower/src/session.rs, docs/main-panel/requirements.md, docs/main-panel/design.md, docs/main-panel/tasks.md, docs/main-panel/waves/wave-1.md, docs/main-panel/waves/wave-2.md, docs/main-panel/waves/wave-3.md, docs/main-panel/waves/wave-4.md, docs/main-panel/waves/wave-5.md, docs/main-panel/waves/wave-6.md, docs/main-panel/waves/wave-7.md, docs/main-panel/waves/wave-8.md, docs/main-panel/waves/wave-9.md, docs/main-panel/waves/wave-10.md | test: cargo test --workspace -- --skip metadata_chown_undo_then_redo_applies_the_new_owner && cargo test -p bower-ui --test theme && cargo clippy --workspace --all-targets -- -D warnings && cargo fmt --all -- --check | commit: fix(ui): keep Details view and add close keys and name tooltips
  - Why: R-2, R-3, R-8, R-13, R-14, R-15, N-1, N-2, C-2
  - Context: The removed view-mode state and config keys drove two extra directory views. Row names used overflow clipping without ellipsis or tooltip. `q` bound to `app:quit` in the pane section, so it skipped pane and tab close.
  - Steps:
    1. Remove the extra view-mode enum, config keys, pane fields, commands, callbacks, UI branches, tests, and docs. Keep the sortable `Details` view as the only directory view.
    2. Add `AppClose` on chord `q` that closes a split pane, then the active tab, then quits. Bind `Q` to `AppQuit`.
    3. Truncate detail row names with `.truncate()` and add a hover tooltip on truncated names with the full name.
    4. Add tests for `q`/`Q` steps and the truncated detail-row tooltip.
  - Done when: workspace tests, theme scan, clippy, and rustfmt pass.
  - Watch: Keep all new style values in `surface.rs`.

## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| W10-T1 | Added `app:close` instead of changing `app:quit` | `q` steps through pane, tab, and app; `Q` still quits at once |
| W10-T1 | Removed the view-mode config keys and enum completely | The sortable `Details` view is the only directory view, so the extra state has no user |
| W10-T1 | Reused the sidebar tooltip model for pane rows | Matches the existing hint surface, hover state, and window clamping behavior |
