# theme: wave 2

Depends on: W1
Delivers: The default theme text shows every new key. `colour` parses alpha and reads radius and shadow values.
Shared interfaces: `docs/theme/design.md` sections Data and interfaces, Contrast pairs, and Decisions D-245 and D-247.

- [ ] W2-T1 Add the new keys to the default theme text | files: crates/bower-config/src/defaults.rs | test: `cargo test -p bower-config defaults` | commit: `feat(config): add theme shape defaults`
  - Why: R-246, R-250, A-117 to A-121, D-247
  - Context: Read `crates/bower-config/src/defaults.rs` and `docs/theme/design.md` section Data and interfaces.
  - Steps:
    1. Add `transparent = "#00000000"` to the `[palette]` block of `THEME_TEXT`.
    2. Add `[border]` with width 1 and focus_width 2. Add `[radius]` with panel, control, and row at 0. Add `[shadow]` with clear colour and zero offsets and sizes.
    3. Extend the defaults test to assert every new key and its value. Keep the parse test for the whole default file.
  - Done when: `theme.toml` holds every new key, all defaults keep the current look, and the default text parses.
  - Watch: Do not set a visible radius or shadow. The default must match the current look.

- [ ] W2-T2 Add alpha parsing, radius, and shadow helpers | files: crates/bower-ui/src/colour.rs | test: `cargo test -p bower-ui colour` | commit: `feat(ui): add theme shape helpers`
  - Why: R-242, R-244, R-245, R-249, N-49, N-51, D-245, D-250
  - Context: Read `crates/bower-ui/src/colour.rs`, `docs/theme/design.md` section Data and interfaces, and the Contrast pairs list.
  - Steps:
    1. Change `hex` to accept only `#` with 3, 6, or 8 hex digits. Read the alpha byte for 8 digits. Keep the bad-value fallback.
    2. Make `token` return a clear colour for a missing `palette.transparent`. Keep the existing fallback pair and its tests.
    3. Add `radius(theme, name) -> Pixels` for `panel`, `control`, and `row`. Return 0 for an unknown name.
    4. Add `shadow(theme) -> Vec<BoxShadow>`. Return an empty `Vec` when the alpha is 0 or every offset and size is 0. Use `BoxShadow::new` with blur and spread.
    5. Change `text_pairs` to return `Vec<(&'static str, f32)>`. Expand it to every pair in the design Contrast pairs list. Add tests for alpha hex, bad alpha, transparent fallback, all three radius names, unknown radius, empty shadow, and a visible shadow.
  - Done when: The helpers read every new value and the expanded contrast gate passes.
  - Watch: Use inline TOML in new tests. Do not depend on the W2-T1 `THEME_TEXT` keys.
