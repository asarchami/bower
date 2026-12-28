# theming: wave 1

Depends on: none
Delivers: `ThemeMode` and `general.theme` in `bower-config`. It adds a hierarchical typed `Theme` with built-in Dark/Light presets, migration errors, and a concise `THEME_TEXT`. It adds the theme-update text helper and sets `theme.mode` in `load_dir`.
Shared interfaces: `docs/theming/design.md` (`Data and interfaces`)

- [x] W1-T1 Hierarchical `bower-config` theme, presets, and `general.theme` | files: crates/bower-config/src/{config,theme,defaults,lib}.rs | test: cargo test -p bower-config | commit: feat(config): new theme schema
  - Why: R-1, R-2, R-3, R-4, R-5, R-7, N-1, N-3, A-2, A-3, A-5, A-9, D-1, D-4, D-5, D-6
  - Context: Read `config.rs` (`General` and `the_default_text_parses_to_the_default_value`), `theme.rs`, `defaults.rs`, and `lib.rs` (`load_dir`).
  - Steps:
    1. In `config.rs`, add `ThemeMode { #[default] Dark, Light }` with kebab-case serde. Add `pub theme: ThemeMode` to `General` with default `Dark`.
    2. Update `defaults::CONFIG_TEXT` `[general]` with `theme = "dark"`. Then `the_default_text_parses_to_the_default_value` passes.
    3. Add `update_general_theme_text(text, mode)` in `config.rs`. It edits `[general].theme` through `toml_edit::DocumentMut` and keeps all other text.
    4. Make the helper create `[general]` when absent. Add tests for comment and key preservation.
    5. Rewrite `theme.rs` with the typed `Theme` fields named in `Data and interfaces`. All fields are `Option<T>` or section structs with optional fields.
    6. Give leaf structs `#[serde(default, deny_unknown_fields)]`. Do not use `deny_unknown_fields` on `SidebarTheme`, `MainTheme`, or `OverlayTheme`.
    7. Add a `toml_edit` key allowlist for the flattened group tables. Test exact 1-based line errors for `[sidebar]` and `[overlay.menu]` (`N-3`).
    8. Add `SectionStyle` with the 20 fields from `Data and interfaces`. Include `hidden` and `ShadowOverrides`.
    9. Add `Theme::preset(mode) -> Theme` with complete section values for both modes. Start from the D-5 palettes and `A-9` typography defaults. Set `Sidebar` background to `surface`. Set `MainHeader`, `MainStatus`, and `SidebarHeading` foreground to `muted`.
    10. Set icon defaults: `size = 13.0`, `dir = palette.accent`, `file = palette.fg`, `symlink = palette.muted`, `broken = palette.danger`, and `sidebar = palette.muted`. Set `Sidebar` default `icon_size = 15.0`.
    11. Add `Theme::with_mode` and `Theme::resolve_colour`. Resolve hex directly. Resolve `"palette.<name>"` against user overrides first, then the active preset.
    12. In `Theme::from_text`, inspect top-level keys and old `[palette]` keys before serde. Detect `region`, `row`, `icon`, `text`, `border`, `radius`, `shadow`, and `surface`.
    13. Detect old palette keys `sidebar`, `cursor`, `rejected`, and `transparent`. Return a `ConfigError` with line and replacement (`A-5`, `R-3`).
    14. Validate colors. Palette entries must be hex. Section colors accept hex or `"palette.<name>"`. Reject palette references inside `[palette]`.
    15. Validate positive finite font sizes and icon size. Validate `0.0..=1.0` opacity, positive finite font weight, and non-negative border, radius, and focus values. Validate shadow offsets, blur, and spread.
    16. Replace `defaults::THEME_TEXT` with a concise commented override template (`A-2`). It must hold no active values that shadow the Light preset.
    17. Re-export `ThemeMode` and the new theme types in `lib.rs`. In `load_dir`, set `theme.mode = config.general.theme`.
    18. Add tests in `theme.rs`, `config.rs`, and `defaults.rs` for hierarchy, overrides, both presets, unknown keys, migration lines, invalid values, and update text.
  - Done when: `cargo test -p bower-config` passes. `Config::from_text(..., defaults::CONFIG_TEXT) == Config::default()` holds.
  - Watch: Remove `KNOWN_SURFACES`, `region.preview_bg`, `shape.margin_*`, and all flat surface names (`R-3`). Do not use `deny_unknown_fields` with `flatten`.

## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| W1-T1 | Updated two existing tests in `reload.rs` and `tests/write_defaults.rs` | The clean break in R-3 and the new typed `Theme` make the old assertions invalid. The edits keep the test intent. |
| W1-T1 | Used `MetricsOverrides` fields `border_width`, `focus_width`, `radius_panel`, `radius_control`, `radius_row`, and `shadow` | These names match the design contract for W3. |
