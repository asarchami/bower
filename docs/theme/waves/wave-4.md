# theme: wave 4

Depends on: W3
Delivers: A source scan guards the view audit. The README describes the new theme keys.
Shared interfaces: `docs/theme/design.md` sections Approach, Testing, and Risks.

- [x] W4-T1 Add the view source-scan test | files: crates/bower-ui/tests/theme.rs | test: `cargo test -p bower-ui --test theme && cargo test --workspace` | commit: `test(ui): scan views for theme literals`
  - Why: R-242 to R-245, AG-39, N-51
  - Context: Read `crates/bower-core/tests/layer.rs` for the source-scan style. Read `docs/theme/design.md` section Risks.
  - Steps:
    1. Read every Rust source below `crates/bower-ui/src` except `colour.rs` and test-only files.
    2. Assert that no view file holds a hex colour literal, `transparent_black()`, or a fixed border width.
    3. Assert that no view file calls `.rounded(px(` or `.shadow(` with a literal value. Keep the helper calls allowed.
    4. Assert that `root/overlay.rs` panel calls `colour::radius` and `colour::shadow`. Assert that the picker calls `colour::token` and holds no hex parser.
  - Done when: The scan passes on the finished views and fails if a local colour or fixed shape value returns.
  - Watch: Skip `colour.rs` and test-only files. The helper owns the fallback values.

- [x] W4-T2 Document the new theme keys in the README | files: README.md | test: `grep -q "radius" README.md && grep -q "shadow" README.md` | commit: `docs: document theme shape keys`
  - Why: R-241, R-246
  - Context: Read the `theme.toml` text under `## Config files` in `README.md` and `docs/theme/design.md` section Data and interfaces.
  - Steps:
    1. Replace the one-line theme example with `[palette]`, `[border]`, `[radius]`, and `[shadow]` examples.
    2. State that the theme stays a TOML file and that the app has no theme editor.
    3. Keep the note about the old `region.preview_bg` key.
  - Done when: The README names the new sections and their default values. It states that the theme file is the only source.
  - Watch: Do not claim live theme reload. The app loads the theme at startup.

## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| W4-T1 | Treat `#[cfg(test)]` module content and test-only paths as test code. | View files keep unit tests with hex values. The scan checks production view code only. |
