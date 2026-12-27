# theming: wave 2

Depends on: W1
Delivers: `theme_mode: ThemeMode` on `RuntimeConfig` and `AppState`, and the `view:toggle-theme` command registered in `bower-core`.
Shared interfaces: `docs/theming/design.md` (`Approach` step 2)

- [ ] W2-T1 Add `theme_mode` state and `view:toggle-theme` command in `bower-core` | files: crates/bower-core/src/state.rs, crates/bower-core/src/commands/view_cmds.rs, crates/bower-core/src/commands/mod.rs, crates/bower-core/src/catalog.rs, crates/bower-core/tests/registry.rs, crates/bower-core/src/commands/tests/view.rs | test: cargo test -p bower-core | commit: feat(core): add theme_mode runtime state and view:toggle-theme command
  - Why: R-7, R-8
  - Context: Read `crates/bower-core/src/state.rs` (`RuntimeConfig`, `AppState`), `crates/bower-core/src/commands/view_cmds.rs`, `commands/mod.rs` (`view_commands`), `catalog.rs` (`ROWS`), `tests/registry.rs` (`ADDED_IDS`), and `commands/tests/view.rs`.
  - Steps:
    1. Add `pub theme_mode: bower_config::ThemeMode` to `RuntimeConfig` (initialized from `config.general.theme` in `RuntimeConfig::from_config`) and `pub theme_mode: bower_config::ThemeMode` on `AppState` (default `ThemeMode::Dark`).
    2. Add `ViewToggleTheme` (`"view:toggle-theme"`, `"Toggle light/dark theme"`, `Group::View`, `&[]`) in `crates/bower-core/src/commands/view_cmds.rs` flipping `cx.state.theme_mode` between `Dark` and `Light`.
    3. Register `ViewToggleTheme` in `view_commands()` (`commands/mod.rs`), add its row to `catalog::ROWS` (`catalog.rs`), add `"view:toggle-theme"` to `ADDED_IDS` (`tests/registry.rs`), and update `commands/tests/view.rs`.
    4. Add unit tests verifying `ViewToggleTheme` toggles `Dark <-> Light` and `RuntimeConfig::from_config` reads `general.theme`.
  - Done when: `cargo test -p bower-core` passes including `tests/registry.rs` and `commands/tests/view.rs`.
  - Watch: Adding a command to `view_commands()` increments the palette row count tested in `crates/bower-ui/src/palette.rs` (updated in W3-T1).
