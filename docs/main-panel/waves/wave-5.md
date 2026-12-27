# main-panel: wave 5

Depends on: W3, W4
Delivers: `Root` and `bower` config wiring for `details_columns` and `auto_hide_single_tab`, background `.desktop` `OpenWith` discovery and launch, `Properties` MIME and async folder size, and breadcrumb/view-settings action helpers.
Shared interfaces: `docs/main-panel/design.md` (`Approach` steps 2-5)

- [x] W5-T1 Wire `Root` config, `.desktop` `OpenWith`, `Properties` metadata, and breadcrumb helpers | files: crates/bower-ui/src/root/mod.rs, crates/bower-ui/src/root/events.rs, crates/bower-ui/src/root/list.rs, crates/bower-ui/src/root/commands.rs, crates/bower-ui/src/root/frecency.rs, crates/bower-ui/src/root/root_mode.rs, crates/bower/src/main.rs | test: cargo test -p bower && cargo test -p bower-ui | commit: feat(ui): wire desktop OpenWith and Properties metadata
  - Why: R-1, R-3, R-6, R-7, R-10, R-12, R-13, N-1, C-1
  - Steps:
    1. Wire `details_columns` and `auto_hide_single_tab` at boot and on config hot-reload.
    2. Add `ViewSettingsState`, `OpenWithState`, `Properties` metadata enrichment, detail column toggles, and breadcrumb activation helpers.
    3. Add unit tests for `OpenWith`, `Properties` MIME and copy, `ViewSettings` toggles, and breadcrumb activation.
  - Done when: `cargo test -p bower && cargo test -p bower-ui` pass.
