# theming: wave 4

Depends on: W3
Delivers: Standalone views, file picker, and overlays migrated to `SectionId` + `LayoutMetrics`, including dedicated `OverlayTooltip`, unified file picker styling matching the main app, and the `"Theme: Dark / Light"` toggle row in `ViewSettings`.
Shared interfaces: `docs/theming/design.md` (`Approach` step 4, `Mouse support`)

- [ ] W4-T1 Migrate standalone UI views to `SectionId` and `LayoutMetrics` | files: crates/bower-ui/src/sidebar.rs, crates/bower-ui/src/pane.rs, crates/bower-ui/src/tabbar.rs, crates/bower-ui/src/status.rs, crates/bower-ui/src/tasks.rs, crates/bower-ui/src/notification.rs, crates/bower-ui/src/shell.rs | test: cargo test -p bower-ui sidebar && cargo test -p bower-ui pane && cargo test -p bower-ui tabbar && cargo test -p bower-ui status && cargo test -p bower-ui tasks && cargo test -p bower-ui notification && cargo test -p bower-ui shell | commit: feat(ui): migrate standalone views to hierarchical SectionId and LayoutMetrics
  - Why: R-1, R-2, R-4, R-5, R-6, R-10, N-2
  - Context: Read `crates/bower-ui/src/surface.rs` (`SectionId`, `ResolvedSection`) and `crates/bower-ui/src/layout_metrics.rs` (`LayoutMetrics`).
  - Steps:
    1. Replace all `surface::resolve(&theme, "...")` and `token("palette", "transparent")` calls across `sidebar.rs` (`Sidebar`, `SidebarHeading`, `OverlayTooltip`), `pane.rs` (`MainPane`), `tabbar.rs` (`MainTabbar`), `status.rs` (`MainStatus`), `tasks.rs` (`OverlayPanel`), `notification.rs` (`OverlayNotice`), and `shell.rs` (`Window`, `MainStatus`) with `resolve_section(&self.theme, SectionId::...)` + `LayoutMetrics`.
    2. Use `style.small_size` (instead of `heading.size`) for `Devices` free-space suffix, `SSH` badge, and `TaskPanel` `"cancel"` text (`R-4`), and use `style.clear` instead of `token("palette", "transparent")` (`R-6`).
    3. Use `SectionId::OverlayTooltip` + `metrics.tooltip_gap` in `SidebarView::tooltip_element` (`R-6`).
    4. Update unit test TOML fixtures in these 7 files from old `[surface.*]` syntax to the new hierarchical syntax.
  - Done when: All 7 standalone view test suites pass with zero literal style violations.

- [ ] W4-T2 Unify file picker onto main-app `SectionId`s + optional `SectionId::Picker` | files: crates/bower-ui/src/picker/view.rs, crates/bower-ui/src/picker/run.rs, crates/bower-ui/src/picker/tests.rs | test: cargo test -p bower-ui picker | commit: feat(picker): unify file picker styling onto shared main-app theme sections
  - Why: R-1, R-3, R-6, R-7, R-9, AG-2, D-2
  - Context: Read `crates/bower-ui/src/picker/view.rs` (`PickerSurfaces::resolve` L243–253, `editing_path_row` L1050, `places_column` L1239, `tooltip_layer` L2190) and `docs/theming/design.md` (`Approach` step 4).
  - Steps:
    1. Replace `PickerSurfaces`'s 10 legacy `"picker_*"` lookups with `resolve_section(&theme, ...)`: `Window`, `Sidebar`, `MainHeader`, `MainPane`, `OverlayInput`, `OverlayMenu`, `OverlayTooltip`, `OverlayNotice`, and `Picker` (for picker-only filter/choices/save/dialog bars) + `LayoutMetrics`.
    2. Remove direct `token("palette", "transparent")` and `token(&self.theme, "icon", class)` bypasses in `picker/view.rs` (use `style.clear` and `style.icons`).
    3. Update `picker/tests.rs` fixtures to the new hierarchical syntax and add a test confirming that editing `[palette]`, `[sidebar]`, `[main.pane]`, or switching `ThemeMode::Light` updates the picker identically to the main app (`AG-2`).
  - Done when: `cargo test -p bower-ui picker` passes.

- [ ] W4-T3 Migrate overlays to `SectionId::Overlay*` and add `Theme: Dark / Light` row in `ViewSettings` | files: crates/bower-ui/src/root/overlay.rs | test: cargo test -p bower-ui overlay | commit: feat(ui): migrate overlays to SectionId and add Dark/Light toggle to ViewSettings
  - Why: R-1, R-2, R-6, R-8, R-10, C-2, A-4
  - Context: Read `crates/bower-ui/src/root/overlay.rs` (all `surface::resolve` sites + `view_settings_element` around L2325).
  - Steps:
    1. Replace all `surface::resolve` calls in `overlay.rs` with `resolve_section(&self.theme, SectionId::OverlayMenu | OverlayInput | OverlayPanel | OverlayTooltip | OverlayNotice | Sidebar)` + `LayoutMetrics`.
    2. Remove dead `#[allow(dead_code)] fn named_panel` if only kept for old `tests/theme.rs`.
    3. Add a `"Theme: Dark / Light"` row to `ViewSettings` popover that dispatches `view:toggle-theme` on click or `Enter`, with `OverlayMenu.hover_bg` hover state (`C-2`, `A-4`).
    4. Update overlay unit tests to the new hierarchical TOML syntax and add a test verifying clicking/activating the `ViewSettings` theme row toggles `Dark <-> Light`.
  - Done when: `cargo test -p bower-ui overlay` passes.
