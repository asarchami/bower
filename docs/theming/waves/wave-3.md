# theming: wave 3

Depends on: W2
Delivers: `LayoutMetrics` decoupled from `theme.toml`, the new 15-section hierarchical `SectionId` / `ResolvedSection` engine in `surface.rs`, Dark + Light WCAG `>= 4.5` contrast verification in `colour.rs`/`surface.rs`, and a temporary compile-preserving bridge so every W4/W5 parallel task compiles independently.
Shared interfaces: `docs/theming/design.md` (`Approach` step 3, `Data and interfaces`)

- [ ] W3-T1 Build `LayoutMetrics`, hierarchical `SectionId` resolver, Dark/Light WCAG contrast gates, and temporary compile bridge | files: crates/bower-ui/src/layout_metrics.rs, crates/bower-ui/src/lib.rs, crates/bower-ui/src/surface.rs, crates/bower-ui/src/colour.rs, crates/bower-ui/src/palette.rs, crates/bower-ui/src/shell.rs, crates/bower-ui/src/status.rs, crates/bower-ui/src/pane.rs, crates/bower-ui/src/root/keys.rs, crates/bower-ui/src/root/drag.rs, crates/bower-ui/src/picker/tests.rs | test: cargo check --workspace && cargo test -p bower-ui surface && cargo test -p bower-ui colour | commit: feat(ui): add LayoutMetrics, hierarchical SectionId resolver, and Dark/Light WCAG tests
  - Why: R-1, R-2, R-4, R-5, R-6, R-7, R-10, N-1, AG-1, C-1, D-1, D-3, D-5, D-6
  - Context: Read `crates/bower-ui/src/surface.rs`, `crates/bower-ui/src/colour.rs`, and `docs/theming/design.md` (`Approach` step 3, `Data and interfaces`).
  - Steps:
    1. Create `crates/bower-ui/src/layout_metrics.rs` with `LayoutMetrics::for_text_size(text_size: f32)` holding internal layout geometry (panel/row/button/control/option paddings & gaps, `Details` column widths, toolbar/add button size, indicator dot size/gap, tooltip gap, overlay width shares, min widths/heights, caret dimensions). Export in `crates/bower-ui/src/lib.rs`.
    2. Update `crates/bower-ui/src/colour.rs` for the new typed `Theme` (`hex`, `resolve_colour`, `transparent()` / `CLEAR`, `contrast`), adding WCAG `>= 4.5` contrast tests for BOTH `ThemeMode::Dark` and `ThemeMode::Light` presets.
    3. In `crates/bower-ui/src/surface.rs`, add `SectionId` (15 variants) and `ResolvedSection` (`bg`, `fg`, `muted`, `accent`, `danger`, `hidden`, `hover_bg`, `active_bg`, `marked_bg`, `clear`, `opacity`, `radius`, `font` with app-wide `typography.family`/`size`, `small_size`, `heading_size`, `icon_size`, `icons`, `border`, `separator`, `shadow`) and `pub fn resolve_section(theme: &Theme, section: SectionId) -> ResolvedSection` implementing strict `Preset(theme.mode) -> Base -> Parent -> Child` inheritance.
    4. Keep a temporary `#[allow(deprecated)]` bridge (`ResolvedSurface`, `ResolvedShape`, `pub fn resolve(theme: &Theme, name: &str) -> ResolvedSurface`) backed by `resolve_section` + `LayoutMetrics` so all unmigrated views compile cleanly during W4/W5.
    5. Update the 6 direct `theme.*` field readers (`shell.rs`, `status.rs`, `pane.rs`, `root/keys.rs`, `root/drag.rs`, `picker/tests.rs`) and `palette.rs` row count (+1 for `view:toggle-theme`) so `cargo check --workspace` passes.
    6. Add unit tests in `surface.rs` proving: (a) parent -> child inheritance (`[overlay]` -> `[overlay.tooltip]`, `[main]` -> `[main.pane]`), (b) `typography.family` applies app-wide, (c) WCAG `>= 4.5` contrast on ALL 15 `SectionId`s for BOTH Dark and Light presets.
  - Done when: `cargo check --workspace && cargo test -p bower-ui surface && cargo test -p bower-ui colour` pass.
  - Watch: The temporary bridge is deleted in W6-T1 — keep it thin and isolated at the bottom of `surface.rs`.
