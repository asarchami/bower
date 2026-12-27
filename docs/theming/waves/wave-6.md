# theming: wave 6

Depends on: W5
Delivers: Temporary legacy bridge deleted from `surface.rs`, `tests/theme.rs` updated for the 15 `SectionId`s and `LayoutMetrics`, and full workspace verification gate passing.
Shared interfaces: `docs/theming/design.md` (`Testing`)

- [ ] W6-T1 Remove legacy theme bridge, update `tests/theme.rs` for `SectionId`, and run full verification gate | files: crates/bower-ui/src/surface.rs, crates/bower-ui/src/sidebar.rs, crates/bower-ui/src/pane.rs, crates/bower-ui/src/tabbar.rs, crates/bower-ui/src/status.rs, crates/bower-ui/src/tasks.rs, crates/bower-ui/src/notification.rs, crates/bower-ui/src/shell.rs, crates/bower-ui/src/picker/view.rs, crates/bower-ui/src/root/overlay.rs, crates/bower-ui/src/root/render.rs, crates/bower-ui/src/root/drag.rs, crates/bower-ui/src/root/keys.rs, crates/bower-ui/src/root/list.rs, crates/bower-ui/src/root/frecency.rs, crates/bower-ui/src/root/bulk_rename.rs, crates/bower-ui/src/root/search.rs, crates/bower-ui/tests/theme.rs | test: cargo test --workspace -- --skip metadata_chown_undo_then_redo_applies_the_new_owner && cargo test -p bower-ui --test theme && cargo clippy --workspace --all-targets -- -D warnings && cargo fmt --all -- --check | commit: refactor(ui): remove legacy theme bridge and enforce SectionId draw-site scan
  - Why: R-3, N-2, AG-1
  - Context: Read `crates/bower-ui/src/surface.rs` (temporary bridge from W3-T1) and `crates/bower-ui/tests/theme.rs` (`SURFACE_DRAW_SITES`, `every_surface_name_resolves_at_a_draw_site`, `views_hold_no_local_style_literal`).
  - Steps:
    1. Delete the temporary `ResolvedSurface`, `ResolvedShape`, and `resolve(&Theme, &str)` bridge from `crates/bower-ui/src/surface.rs`, and rename `resolve_section` -> `resolve` across all call sites.
    2. Update `crates/bower-ui/tests/theme.rs`:
       - Exclude `layout_metrics.rs` alongside `colour.rs` and `surface.rs` in `view_sources()`.
       - Update `SURFACE_DRAW_SITES` / `every_surface_name_resolves_at_a_draw_site` to verify every `SectionId` variant resolves at its draw site(s) and zero legacy string surface names remain.
       - Keep `views_hold_no_local_style_literal` strict across all view files.
    3. Run the full verification gate: workspace tests, `tests/theme.rs`, `clippy -- -D warnings`, and `rustfmt --check`.
  - Done when: Zero legacy surface strings remain, `tests/theme.rs` passes 100%, and all workspace tests, clippy, and rustfmt pass with zero warnings.
  - Watch: Confirm no `#[allow(deprecated)]` or unused helper remains in `surface.rs`.
