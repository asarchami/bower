# theme-surfaces: wave 5

Depends on: W4
Delivers: The source scan guards every surface and the README shows a surface table.
Shared interfaces: `docs/theme-surfaces/design.md` sections Risks, Testing, and Decisions D-264 and D-265.

- [x] W5-T1 Update the surface source scan and cross-view tests | files: crates/bower-ui/tests/theme.rs | test: `cargo test -p bower-ui --test theme` | commit: `test(ui): scan view surface literals`
  - Why: R-263, N-54, AG-47, D-264
  - Context: Read `crates/bower-ui/tests/theme.rs`, the design Testing and Risks sections, and all view files changed in W4.
  - Steps:
    1. Scan all view source for local colour, font, size, styled spacing, border, radius, shadow, caret, and separator literals. Skip `colour.rs`, `surface.rs`, test-only code, fixed layout offsets, and flex alignment.
    2. Allow `surface::resolve`, `colour::token`, and their helper calls. Assert each of the 33 surface names appears at its draw site.
    3. Add planted-violation tests for each literal class. Replace old `panel` radius and shadow assertions with resolver assertions.
  - Done when: `cargo test -p bower-ui --test theme` passes and the scan catches every style literal class.
  - Watch: Keep the scan able to skip `#[cfg(test)]` modules. Do not allow a literal in a view file.

- [x] W5-T2 Document one surface table in the README | files: README.md | test: `grep -q '\[surface\.' README.md && cargo test --workspace` | commit: `docs: document theme surface tables`
  - Why: R-251, R-262, D-265
  - Context: Read the `theme.toml` text under `## Config files` in `README.md` and the design Data and interfaces section.
  - Steps:
    1. Add one commented `[surface.palette]` example with the main keys.
    2. State that a missing surface or key falls back to current values and that old files still load.
    3. Keep the current default radius and shadow note.
  - Done when: The README shows one surface table and `cargo test --workspace` passes.
  - Watch: Do not claim live theme reload. The app loads the theme at startup.
