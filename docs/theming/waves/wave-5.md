# theming: wave 5

Depends on: W4
Delivers: All remaining `root/` draw sites migrated to `SectionId` + `LayoutMetrics`, live `view:toggle-theme` & hot-reload syncing `Theme.mode`, and `bower` binary boot/picker `ThemeMode` wiring.
Shared interfaces: `docs/theming/design.md` (`Approach` step 4, `Edge cases and errors`)

- [ ] W5-T1 Migrate remaining `root/` modules to `SectionId` and wire `view:toggle-theme` & hot-reload `ThemeMode` | files: crates/bower-ui/src/root/render.rs, crates/bower-ui/src/root/drag.rs, crates/bower-ui/src/root/keys.rs, crates/bower-ui/src/root/list.rs, crates/bower-ui/src/root/frecency.rs, crates/bower-ui/src/root/bulk_rename.rs, crates/bower-ui/src/root/search.rs, crates/bower-ui/src/root/events.rs, crates/bower-ui/src/root/commands.rs, crates/bower-ui/src/root/mod.rs, crates/bower-ui/src/root/tests/drag.rs, crates/bower-ui/src/root/tests/menu.rs, crates/bower-ui/src/root/tests/events.rs, crates/bower-ui/src/root/tests/overlays.rs | test: cargo test -p bower-ui root | commit: feat(ui): migrate root draw sites to SectionId and sync live ThemeMode
  - Why: R-1, R-2, R-6, R-7, R-8, R-10, C-2
  - Context: Read all `surface::resolve` and `self.colour("region", "sidebar_bg")` calls in `crates/bower-ui/src/root/` (notably `render.rs:1438` and `drag_ghost_element` at `render.rs:1505`).
  - Steps:
    1. Replace all remaining `surface::resolve` calls across `root/{render,drag,keys,list,frecency,bulk_rename,search}.rs` with `resolve_section(&self.theme, SectionId::...)` + `LayoutMetrics`.
    2. Replace `self.colour("region", "sidebar_bg")` (`render.rs:1438`) with `SectionId::Sidebar.bg`, replace tooltip `"hint"` lookups (`render.rs:828,850`) with `SectionId::OverlayTooltip`, and replace `drag_ghost_element` (`render.rs:1505`) `"input_field"` hijack with `SectionId::OverlayTooltip` (no literal `.opacity(0.72)`).
    3. In `commands.rs` / `events.rs`, sync `self.theme.mode = self.state.theme_mode` whenever `view:toggle-theme` runs, and sync both `self.state.theme_mode` and `self.theme` on config/theme hot-reload (`apply_config_reload` / `apply_theme_reload`).
    4. Update any legacy `[surface.*]` TOML snippets in `root/tests/*.rs` and add a test verifying `view:toggle-theme` and config hot-reload update `self.theme.mode` live.
  - Done when: `cargo test -p bower-ui root` passes.

- [ ] W5-T2 Wire `general.theme` (`ThemeMode`) into main window and file picker boot in `bower` | files: crates/bower/src/main.rs, crates/bower/src/lib.rs | test: cargo test -p bower | commit: feat(app): propagate config.general.theme to main window and file picker on boot
  - Why: R-7, R-8, R-9, AG-2
  - Context: Read `crates/bower/src/main.rs` (`run_desktop_window`, `build_state`, `run_window` L1001) and `crates/bower/src/lib.rs` (picker launch around L278).
  - Steps:
    1. Ensure boot sets `state.theme_mode = loaded.config.general.theme` and `theme.mode = loaded.config.general.theme` for both the main window (`main.rs`) and the portal file picker (`lib.rs`).
    2. Add unit tests verifying `general.theme = "light"` propagates `ThemeMode::Light` into both `AppState` and the picker's `Theme`.
  - Done when: `cargo test -p bower` passes.
