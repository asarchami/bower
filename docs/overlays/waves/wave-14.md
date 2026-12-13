# overlays: wave 14

Depends on: W13
Delivers: the palette draws in the center, and it lists only commands that run.
Shared interfaces: [design.md](../design.md) D-68 to D-71, and
`Command::is_ready` / `Command::in_palette`.

- [x] W14-T1 Hide a command that cannot run | files: crates/bower-core/src/command.rs, crates/bower-core/src/catalog.rs, crates/bower-ui/src/palette.rs | test: `cargo test -p bower-ui` | commit: `feat(core): hide a command that cannot run`
  - Why: R-90, D-68, D-69
  - Context: `pub trait Command` at `crates/bower-core/src/command.rs`. `CatalogCommand` at `crates/bower-core/src/catalog.rs:596`. `rows` at `crates/bower-ui/src/palette.rs`.
  - Steps:
    1. Add `fn is_ready(&self) -> bool { true }` to `Command`.
    2. Answer `false` on `CatalogCommand`.
    3. Keep a command in `rows` only when `command.is_ready()`.
    4. Add `the_palette_hides_a_command_that_is_not_ready`.
  - Done when: the full registry gives 63 ready rows, and the test names the 13 not-ready ids.
  - Watch: do not filter `full_registry`. The `:` line still reaches a stub (D-69).

- [x] W14-T2 Center the palette | files: crates/bower-ui/src/root.rs | test: `cargo test -p bower-ui` | commit: `feat(ui): center the command palette`
  - Why: R-89, N-12, D-70
  - Context: `palette_element` at `crates/bower-ui/src/root.rs`. The window root is `div().relative().size_full()`.
  - Steps:
    1. Wrap the panel in a full-window absolute container with `items_center` and `justify_center`.
    2. Keep the panel at 55% width and ten rows.
  - Done when: a live window draws the palette in the center (M-1), and `cargo test -p bower-ui` passes.
  - Watch: the wrapper stays absolute, or the regions lose their width shares (R-82).

- [x] W14-T3 Hide the motion rows | files: crates/bower-core/src/command.rs, crates/bower-ui/src/palette.rs | test: `cargo test -p bower-ui` | commit: `feat(core): keep the motion rows out of the palette`
  - Why: R-91, D-71, A-4
  - Context: `focus:next` holds the View group in section 9.1, so a group test alone keeps it.
  - Steps:
    1. Add `fn in_palette(&self) -> bool` to `Command`.
    2. Filter `rows` on it.
    3. Add `the_palette_hides_a_motion_command`.
  - Done when: the full registry gives 43 rows, and no motion id draws.

## Evidence

| Task | Proof | State |
| --- | --- | --- |
| W14-T1 | `the_palette_hides_a_command_that_is_not_ready` | closed |
| W14-T2 | `the_overlay_element_exists_only_while_a_panel_is_open` reads the element. The center is M-1, and it stays open. | open |
| W14-T3 | `the_palette_hides_a_motion_command` | closed |
