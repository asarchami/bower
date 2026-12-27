# theming: wave 6

Depends on: W5
Delivers: The temporary bridge leaves `surface.rs`. `tests/theme.rs` checks drawable `SectionId`s, tokens, and `LayoutMetrics`. The full workspace gate passes.
Shared interfaces: `docs/theming/design.md` (`Testing`)

- [x] W6-T1 Remove bridge and update scan | files: crates/bower-ui/{src/{surface,sidebar,pane,tabbar,status,tasks,notification,shell,picker/view,root/overlay,root/render,root/drag,root/keys,root/list,root/frecency,root/bulk_rename,root/search},tests/theme}.rs | test: cargo test --workspace -- --skip metadata_chown_undo_then_redo_applies_the_new_owner | commit: refactor(ui): remove bridge
  - Why: R-3, N-2, AG-1
  - Context: Read `surface.rs` (bridge from W3-T1) and `tests/theme.rs`. Check `SURFACE_DRAW_SITES`, `every_surface_name_resolves_at_a_draw_site`, `views_hold_no_local_style_literal`, `picker_uses_token_helper`, and `overlay_panel_resolves_radius_and_shadow`.
  - Steps:
    1. Delete `ResolvedSurface`, `ResolvedShape`, and `resolve(&Theme, &str)` from `surface.rs`. Rename `resolve_section` to `resolve` at every call site.
    2. Exclude `layout_metrics.rs` with `colour.rs` and `surface.rs` in `view_sources()`.
    3. Rewrite the draw-site scan for `SectionId` variants. Cover the 13 drawable variants. Test parent inheritance for `Sidebar`, `Main`, and `Overlay`.
    4. Add a no-token scan. Reject `colour::token`, `Root::colour`, and local `token(...)` in view code. Update synthetic scan fixtures.
    5. Replace `picker_uses_token_helper` with a no-token assertion for picker sources.
    6. Replace the `named_panel` assertion with direct `panel_element` assertions for radius and shadow.
    7. Update scan fixtures from `ResolvedSurface` and `style.shape` examples to `ResolvedSection` and `LayoutMetrics` examples.
    8. Run the workspace test command in the task line. Then run `cargo test -p bower-ui --test theme`, `cargo clippy --workspace --all-targets -- -D warnings`, and `cargo fmt --all -- --check`. Fix every failure.
  - Done when: no legacy surface string remains. `tests/theme.rs` passes. Workspace tests, clippy, and rustfmt pass with zero warnings.
  - Watch: Remove every `#[allow(deprecated)]` and unused helper. Keep `LayoutMetrics` excluded from literal scans.

## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| W6-T1 | Removed the bridge and also updated `lib.rs`, `colour.rs`, `picker/tests.rs`, and `root/tests/{drag,events,menu,overlays}.rs` | These files held old exports, call sites, or test helpers that depended on `ResolvedSurface` or `resolve_section`. |
| W6-T1 | Kept `colour::token`, `colour::radius`, and `colour::shadow` helpers | View code no longer calls them, and the new scan rejects direct token reads in view code. |
| W6-T1 | Left pre-existing codescan debt in `root/overlay.rs`, `picker/view.rs`, `picker/tests.rs`, `sidebar.rs`, and `bower/src/main.rs` | The final scan marks 72 touched pre-existing long-function, duplication, nesting, and parameter findings. Baseline codescan holds the same rule and symbol categories. |
| W6-T1 | Manual checks M-1 through M-6 stay unchecked | They need a live Bower window and live file picker. Automated tests, clippy, and rustfmt pass. |
