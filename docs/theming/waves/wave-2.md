# theming: wave 2

Depends on: W1
Delivers: `theme_mode` on `AppState` and the `view:toggle-theme` command in `bower-core`.
Shared interfaces: `docs/theming/design.md` (`Approach` step 2, `Data and interfaces`)

- [x] W2-T1 Add `AppState.theme_mode` and `view:toggle-theme` | files: crates/bower-core/src/{state,commands/view_cmds,commands/mod,catalog}.rs, crates/bower-core/src/{tests/registry,commands/tests/view}.rs | test: cargo test -p bower-core | commit: feat(core): add theme toggle
  - Why: R-7, R-8
  - Context: Read `state.rs` (`AppState` and `RuntimeConfig`), `commands/view_cmds.rs`, `commands/mod.rs` (`view_commands`), `catalog.rs` (`ROWS`), `tests/registry.rs` (`ADDED_IDS`), and `commands/tests/view.rs`.
  - Steps:
    1. Add `pub theme_mode: bower_config::ThemeMode` to `AppState` with default `ThemeMode::Dark`. Do not add it to `RuntimeConfig`.
    2. Add `ViewToggleTheme` in `commands/view_cmds.rs`. Use id `"view:toggle-theme"`, title `"Toggle light/dark theme"`, group `Group::View`, and no default keys.
    3. Make `ViewToggleTheme::run` flip `cx.state.theme_mode` between `Dark` and `Light`. Return `Outcome::Handled`.
    4. Register `ViewToggleTheme` in `view_commands()` in `commands/mod.rs`.
    5. Add its catalog row in `catalog.rs`. Add `"view:toggle-theme"` to `ADDED_IDS` in `tests/registry.rs`.
    6. Update `commands/tests/view.rs`. Test the command metadata, the empty default keys, and both toggle directions.
  - Done when: `cargo test -p bower-core` passes including `tests/registry.rs` and `commands/tests/view.rs`.
  - Watch: The added row increments the palette row count tested in `crates/bower-ui/src/palette.rs`. W3-T1 updates that count.

## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| W2-T1 | Updated `crates/bower-core/tests/registry.rs` | The task path `src/tests/registry.rs` does not exist. The integration test holds `ADDED_IDS`. |
