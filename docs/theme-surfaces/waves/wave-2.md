# theme-surfaces: wave 2

Depends on: W1
Delivers: The default file documents surfaces. One built-in style exists for every surface.
Shared interfaces: `docs/theme-surfaces/design.md` sections Data and interfaces and Surface map.

- [x] W2-T1 Add the commented surface example and known name list to the default text | files: crates/bower-config/src/defaults.rs | test: `cargo test -p bower-config defaults` | commit: `feat(config): document theme surfaces in defaults`
  - Why: R-262, A-127, D-265
  - Context: Read `crates/bower-config/src/defaults.rs` and the design Data and interfaces section.
  - Steps:
    1. Add one commented `[surface.palette]` example that shows every surface key with an example value.
    2. List all 33 known surface names in a comment.
    3. Add no active `[surface.*]` key. Extend the defaults test to assert the example text and the name list.
  - Done when: The default text parses to an empty surface map, names every surface, and keeps the current look on old files.
  - Watch: An active surface key would pin a value and block shared-token fallback.

- [ ] W2-T2 Add built-in surface styles and resolver tests | files: crates/bower-ui/src/surface.rs, crates/bower-ui/src/lib.rs | test: `cargo test -p bower-ui surface` | commit: `feat(ui): add built-in surface styles`
  - Why: R-251 to R-261, R-263, N-52, N-53, D-254, D-255, D-261, A-128, A-129
  - Context: Read the design Surface map, Data and interfaces, and the current view files named in the map.
  - Steps:
    1. Add the resolved style structs and `pub fn resolve(theme: &Theme, name: &str) -> ResolvedSurface`.
    2. Add the module to `lib.rs` so the tests compile and run.
    3. Add the built-in style for all 33 surfaces. Read the current token where each view reads one.
    4. Use the current code constants for local values. Keep font family and weight `None` in every built-in.
    5. Keep built-in shadow empty outside floating surfaces.
    6. Add tests for every known surface, override isolation, old text defaults, radius fallback, and shadow scope.
  - Done when: `cargo test -p bower-ui surface` passes and every built-in style is covered.
  - Watch: Do not add radius to tab bar or status where the current code sets none. Do not apply a global shadow to non-floating surfaces.
