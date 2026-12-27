# theming: wave 5

Depends on: W4
Delivers: Remaining `root/` draw sites move to `SectionId` and `LayoutMetrics`. Main-window reload syncs `Theme.mode`. The `bower` binary wires boot modes and atomic theme persistence.
Shared interfaces: `docs/theming/design.md` (`Approach` steps 2 and 4, `Edge cases and errors`, `Data and interfaces`)

- [x] W5-T1 Root views and reload | files: crates/bower-ui/src/root/{render,drag,keys,list,frecency,bulk_rename,search,events,mod,tests/{drag,menu,events,overlays}}.rs | test: cargo test -p bower-ui --lib | commit: feat(ui): migrate root views
  - Why: R-1, R-2, R-6, R-7, R-8, R-10
  - Context: Read all `surface::resolve` and `self.colour` calls in `root/`. Check `render.rs` around line 1438 and `drag_ghost_element` around line 1505. Read `apply_config_reload` in `events.rs`.
  - Steps:
    1. Replace all remaining `surface::resolve` calls in `root/{render,drag,keys,list,frecency,bulk_rename,search}.rs` with `resolve_section(&self.theme, SectionId::...)` plus `LayoutMetrics`.
    2. Replace `self.colour("region", "sidebar_bg")` in `render.rs` with `SectionId::Sidebar.bg`. Remove the `Root::colour` helper from `root/mod.rs` and any unused import.
    3. Replace `"hint"` tooltip lookups in `render.rs` with `SectionId::OverlayTooltip`.
    4. Replace the `drag_ghost_element` `"input_field"` style with `SectionId::OverlayTooltip`. Remove the `.opacity(0.72)` literal (`A-10`).
    5. In `events.rs`, update `apply_config_reload` to set `self.state.theme_mode = self.theme.mode`. The loaded theme carries the mode from `load_dir`.
    6. Keep the new mode on a reload that changes only other config keys. Test a `general.theme` change from `Dark` to `Light` and back.
    7. Update old `[surface.*]` TOML snippets in `root/tests/*.rs`. Add a test that config reload updates `Theme.mode` and `AppState.theme_mode` live.
    8. Remove direct token calls from remaining root view files.
  - Done when: `cargo test -p bower-ui --lib` passes and the reload test passes.
  - Watch: Do not edit `layout_metrics.rs`. Report a missing role field as a W3 defect.

## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| W5-T1 | `root/tests/overlays.rs` needed no edit | The file has no old surface snippets or removed helper assertions. |
| W5-T1 | `list.rs` still builds bridge surfaces through `PaneView::new` | `PaneView` and `PaneDelegate` keep `ResolvedSurface` callers until W6 removes the bridge. |
| W5-T1 | Did not refactor pre-existing findings in touched root files | Baseline codescan has the same rule and symbol categories. |
| W5-T2 | `DiskPersist::theme_mode` treats a missing config file as empty text | The first toggle still creates a minimal config with `general.theme` (A-6). |
| W5-T2 | Loaded and fallback themes both receive `config.general.theme` | Boot and error recovery must use the selected preset. |
| W5-T2 | Did not refactor pre-existing findings in touched bower files | Baseline codescan has the same rule and symbol categories. |

- [x] W5-T2 Boot mode and atomic persistence | files: crates/bower/src/{main,lib,persist}.rs | test: cargo test -p bower | commit: feat(app): wire boot and persistence
  - Why: R-7, R-8, R-9, AG-2, A-6, D-7
  - Context: Read `main.rs` (`run_desktop_window`, `load_settings`, `build_state`, `build_handles`, `AppPersist`), `lib.rs` (`PortalAdapter::load`), and `persist.rs` (`DiskPersist`).
  - Steps:
    1. In `load_settings`, set `theme.mode = config.general.theme` after theme load. The fallback theme also receives the config mode.
    2. In `run_desktop_window`, set the initial `AppState.theme_mode` from the loaded config. Build the reloader from a `Loaded` value with the same mode.
    3. In `PortalAdapter::load`, read config before theme. Set `theme.mode = config.general.theme`. Add a test for `general.theme = "light"` in the picker theme.
    4. Add `config_path` to `DiskPersist` and set it from the boot paths in `build_handles`.
    5. In `DiskPersist`, add `theme_mode(mode)`. Read the file, call `bower_config::update_general_theme_text`, then `crate::atomic::write_atomic`. Return a clear error string on failure.
    6. In `AppPersist`, override `Persist::theme_mode` and call `self.0.theme_mode(mode)`.
    7. Test that a toggle write changes `general.theme`, keeps comments, and leaves no temporary file. Test missing config file creation.
    8. Test that a write failure returns an error and does not change the old file.
  - Done when: `cargo test -p bower` passes.
  - Watch: Do not add a second runtime mode field. `AppState.theme_mode` is the live value.
