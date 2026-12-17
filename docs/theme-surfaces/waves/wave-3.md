# theme-surfaces: wave 3

Depends on: W2
Delivers: The shared resolver reads overrides, merges shadows, and exports the surface module.
Shared interfaces: `docs/theme-surfaces/design.md` sections Data and interfaces and Decisions D-254 to D-257.

- [x] W3-T1 Finish the resolver helpers, shadow builder, and module export | files: crates/bower-ui/src/surface.rs, crates/bower-ui/src/colour.rs, crates/bower-ui/src/lib.rs | test: `cargo test -p bower-ui surface && cargo test -p bower-ui colour` | commit: `feat(ui): add shared surface resolver`
  - Why: R-252 to R-260, R-263, N-52, N-53, D-254 to D-257
  - Context: Read the design Data and interfaces section, `crates/bower-ui/src/surface.rs`, `crates/bower-ui/src/colour.rs`, and `crates/bower-ui/src/lib.rs`.
  - Steps:
    1. Move shadow assembly into `colour::shadow_tokens(&ShadowTokens)`. Keep `colour::shadow` as the wrapper for the global shadow.
    2. In `surface::resolve`, merge each surface shadow field over `Theme.shadow`. Use `shadow_tokens` for the merged value.
    3. Export `pub mod surface` in `lib.rs`. Re-export the resolved types that view modules use.
    4. Add tests for merged shadow values, zero-alpha and zero-size shadows, surface colour overrides, icon fallback, and optional font values.
    5. Add contrast tests for every surface `fg`, `muted_fg`, and heading colour on its `bg`.
  - Done when: `cargo test -p bower-ui surface && cargo test -p bower-ui colour` passes and all shadow and colour paths use the resolver.
  - Watch: Keep existing `colour::shadow` callers working until W4 updates them.

## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| W3-T1 | `colour::shadow_tokens` takes the theme plus the shadow table. | A shadow colour can be a `palette.<name>` reference, so resolution needs the theme. |
