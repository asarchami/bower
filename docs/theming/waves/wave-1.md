# theming: wave 1

Depends on: none
Delivers: `ThemeMode` (`Dark`/`Light`) + `general.theme` in `bower-config`, new hierarchical typed `Theme` schema with built-in Dark/Light presets, legacy-key migration diagnostics, minimal commented `THEME_TEXT`, and automatic `theme.mode = config.general.theme` wiring in `load_dir`.
Shared interfaces: `docs/theming/design.md` (`Data and interfaces`)

- [ ] W1-T1 Replace `bower-config` theme schema with hierarchical typed `Theme`, Dark/Light presets, and `general.theme` | files: crates/bower-config/src/config.rs, crates/bower-config/src/theme.rs, crates/bower-config/src/defaults.rs, crates/bower-config/src/lib.rs | test: cargo test -p bower-config | commit: feat(config): replace flat 33-surface theme with hierarchical Dark/Light schema
  - Why: R-1, R-2, R-3, R-4, R-5, R-7, N-3, A-2, A-3, A-5, D-1, D-4, D-5, D-6
  - Context: Read `crates/bower-config/src/config.rs` (`General` + `the_default_text_parses_to_the_default_value`), `crates/bower-config/src/theme.rs`, `crates/bower-config/src/defaults.rs` (`CONFIG_TEXT`, `THEME_TEXT`), and `crates/bower-config/src/lib.rs` (`load_dir`).
  - Steps:
    1. In `config.rs`, add `#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)] #[serde(rename_all = "kebab-case")] pub enum ThemeMode { #[default] Dark, Light }` and `pub theme: ThemeMode` on `General` (default `Dark`). Update `defaults::CONFIG_TEXT` `[general]` with `theme = "dark"` so `the_default_text_parses_to_the_default_value` passes.
    2. Rewrite `crates/bower-config/src/theme.rs` with the hierarchical typed `Theme` (`#[serde(skip)] pub mode: ThemeMode`, `palette: PaletteOverrides`, `typography: TypographyOverrides`, `metrics: MetricsOverrides`, `icons: IconOverrides`, `window: SectionStyle`, `sidebar: SidebarTheme`, `main: MainTheme`, `overlay: OverlayTheme`, `picker: SectionStyle`), all with `#[serde(default, deny_unknown_fields)]`.
    3. Add built-in `ThemePreset` (`preset_dark()`, `preset_light()`, `preset(ThemeMode)`) using the WCAG-verified Dark and Light palettes (`D-5`), plus `Theme::with_mode(self, mode: ThemeMode) -> Self` and `Theme::resolve_colour(&self, value: &str) -> Option<&str>` (resolving hex or `"palette.<field>"` against overrides + active preset).
    4. In `Theme::from_text`, inspect top-level TOML keys via `ImDocument::parse` before serde deserialization: if any legacy table (`region`, `row`, `text`, `border`, `radius`, `shadow`, `surface`) is present, return a `ConfigError` with the 1-based line number and a clear migration hint naming the replacement section (`A-5`, `R-3`). Validate all hex colours, palette references, positive sizes, `0.0..=1.0` opacity, and non-empty `family`.
    5. Replace `defaults::THEME_TEXT` with a concise, commented override template (`A-2`) so empty/default `theme.toml` parses to `Theme::default()` and never shadows `ThemeMode::Light`.
    6. In `crates/bower-config/src/lib.rs`, re-export `ThemeMode` and the new theme types, and in `load_dir` set `theme.mode = config.general.theme`.
    7. Write comprehensive unit tests in `theme.rs`, `config.rs`, and `defaults.rs` for hierarchical overrides, Dark/Light presets, empty `theme.toml`, legacy-key migration errors with line numbers, and unknown-key typo rejection.
  - Done when: `cargo test -p bower-config` passes cleanly.
  - Watch: Remove `KNOWN_SURFACES`, `region.preview_bg`, `shape.margin_*`, and all 33 flat surface names completely (`R-3`). Ensure `Config::from_text(..., defaults::CONFIG_TEXT) == Config::default()`.
