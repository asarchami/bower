# theme-surfaces: wave 1

Depends on: none
Delivers: `Theme` holds surface overrides with validation and nested line lookup.
Shared interfaces: `docs/theme-surfaces/design.md` sections Data and interfaces, Validation, and Edge cases and errors.

- [ ] W1-T1 Add the surface schema, known names, validation, and nested line lookup | files: crates/bower-config/src/theme.rs | test: `cargo test -p bower-config theme` | commit: `feat(config): add theme surface schema`
  - Why: R-251 to R-258, R-260, R-264, AG-45, D-251 to D-253, D-266
  - Context: Read `crates/bower-config/src/theme.rs`, `crates/bower-config/src/error.rs`, `crates/bower-config/Cargo.toml`, and the design Data and Validation sections.
  - Steps:
    1. Add the surface style types. Add `pub surface: BTreeMap<String, SurfaceStyle>` to `Theme`.
    2. Add `KNOWN_SURFACES` with the 33 design names. Reject an unknown surface name and an unknown field inside a surface table.
    3. Validate every colour and icon value through `Theme::resolve`. Validate finite values and the ranges in the design Validation table. Reject an empty font family.
    4. Use `toml_edit` spans to find the error line for nested headers, dotted keys, inline tables, and bad surface headers. Wrap serde errors with the surface path.
    5. Add tests for every field group and all TOML key forms. Cover an unknown surface, an unknown nested key, bad colours, bad numbers, empty family, empty tables, and missing surface tables.
  - Done when: The surface schema parses, old text defaults the surface map, and every bad value reports the file, line, surface, and key.
  - Watch: Keep the current `Theme::validate` signature behavior for `from_text` tests. Do not break the old `#abcd` rejection.
