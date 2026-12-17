# theme: wave 1

Depends on: none
Delivers: The `Theme` type holds border, radius, and shadow sections with validation. Alpha hex passes. A semantic error names its line.
Shared interfaces: `docs/theme/design.md` sections Data and interfaces, Edge cases and errors.

- [ ] W1-T1 Extend the theme schema, validation, line lookup, and reload test | files: crates/bower-config/src/theme.rs, crates/bower-config/src/reload.rs | test: `cargo test -p bower-config theme && cargo test -p bower-config reload` | commit: `feat(config): extend theme schema with shape tokens`
  - Why: R-243 to R-249, N-50, C-52, D-241, D-243, D-244, D-248
  - Context: Read `crates/bower-config/src/theme.rs`, `crates/bower-config/src/error.rs`, and `docs/theme/design.md` sections Data and interfaces and Edge cases.
  - Steps:
    1. Add `BorderTokens`, `RadiusTokens`, and `ShadowTokens` with `serde(default, deny_unknown_fields)` and `Default`. Add `border`, `radius`, and `shadow` fields to `Theme`.
    2. Change `is_hex` to accept `#` plus 3, 6, or 8 hex digits. Keep 4 digits invalid. Change `Theme::from_text` to pass the text into validation.
    3. Add private `line_of_key(text, section, key) -> Option<usize>`. Use it for palette, group, text, border, radius, and shadow errors.
    4. Validate every numeric key as finite. Check width, focus width, radius, and blur are zero or positive. Check `text.size` is finite and positive. Check `shadow.color` with `resolve`.
    5. Add tests for old text defaults, alpha hex, bad alpha hex, negative values, `nan`, `inf`, shadow palette reference, line numbers, and a 5 000-entry palette.
    6. Add a reload test in `reload.rs`. A bad new shadow value keeps the old theme and returns the error.
  - Done when: The new sections parse, old text keeps the old defaults, and every bad value reports its line.
  - Watch: Keep the old `region.preview_bg` test and the `#abcd` rejection test.
