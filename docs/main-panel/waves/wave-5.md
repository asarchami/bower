# main-panel: wave 5

Depends on: W3, W4
Delivers: `Root` & `bower` config wiring for `view_mode`/`details_columns`/`auto_hide_single_tab`, Miller `Columns` async directory reads & trail updates, background `.desktop` `OpenWith` discovery & launch, `Properties` MIME + async folder size, and breadcrumb/view-settings action helpers.
Shared interfaces: `docs/main-panel/design.md` (`Approach` steps 2–5)

- [x] W5-T1 Wire `Root` view-mode state, Miller columns reads, `.desktop` `OpenWith`, `Properties` metadata, and breadcrumb helpers | files: crates/bower-ui/src/root/mod.rs, crates/bower-ui/src/root/events.rs, crates/bower-ui/src/root/list.rs, crates/bower-ui/src/root/commands.rs, crates/bower-ui/src/root/frecency.rs, crates/bower-ui/src/root/root_mode.rs, crates/bower/src/main.rs | test: cargo test -p bower && cargo test -p bower-ui | commit: feat(ui): wire view modes, Miller columns, desktop OpenWith, and Properties metadata
  - Why: R-1, R-2, R-3, R-4, R-6, R-7, R-10, R-12, R-13, N-1, C-1
  - Context: Read `crates/bower/src/main.rs` (`L779, 822-823`), `crates/bower-ui/src/root/events.rs` (`apply_config_reload` L326), `frecency.rs` (`breadcrumb_segments`, `enter_path_bar`, `path_bar_key`), `list.rs`, `commands.rs`, and `root_mode.rs`.
  - Steps:
    1. Wire `config.general.view_mode`, `details_columns`, and `auto_hide_single_tab` at boot (`main.rs`) and on config hot-reload (`events.rs`).
    2. Add `Root` state and helpers for:
       - `ViewSettingsState { open: bool, pane: PaneId, cursor: usize, anchor: (f32, f32) }` with `open_view_settings`, `close_view_settings`, and toggle helpers for `ViewMode`, `DetailsColumn`, sort key/reverse/dirs-first, and `show_hidden`.
       - `OpenWithState { open: bool, target: Location, mime: String, apps: Vec<DesktopApp>, cursor: usize, loading: bool }` populated via `bower_fs::desktop_apps::apps_for_mime` off-thread (with `"Custom command…"` fallback that opens `Overlay::Input` with prompt `"Custom command"`).
       - `Properties` enrichment: compute MIME via `bower_fs::mime::detect_mime` and trigger async folder size calculation when inspecting a directory; add click-to-copy helper (`copy_property_value`).
       - Miller `Columns` trail sync: when a pane is in `ViewMode::Columns`, maintain `columns_trail` on `pane:enter`, parent navigation, and ancestor-column click, tagging async reads with generation so stale replies drop cleanly.
       - Breadcrumb item list & activation helper (`breadcrumb_item_count`, `activate_breadcrumb_item(pane_id, index)`): parent segments navigate + return focus to pane; current/last segment calls `enter_path_bar(Some(pane_id))`; trailing 4 indices trigger `view:split-v`, `view:split-h`, `find:current`, and `open_view_settings`.
    3. Add unit tests for `OpenWith` discovery/fallback, `Properties` MIME + copy, `Columns` trail updates, `ViewSettings` toggles, and `activate_breadcrumb_item`.
  - Done when: `cargo test -p bower && cargo test -p bower-ui` pass.
  - Watch: Keep `.desktop` scanning and MIME lookup off the UI thread or cached (`N-1`). Never mutate `FocusId` out of sync with `Tab::focus`.

## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| W5-T1 | Kept `Root::new` and `main.rs` `build_state` long-function findings | Both functions already exceeded the length threshold on the base commit; W5 added only field wiring |
| W5-T1 | Intercepted only `file:open-with-custom` in `run_modal_command`; left `file:open-with` dispatch for W6 overlay selection | Avoids breaking existing menu/core tests before the chooser overlay lands |
| W5-T1 | Miller column trail sync compares a snapshot after every command plus enter/parent/ancestor hooks | Covers keyboard and pointer navigation without duplicating command cases |
