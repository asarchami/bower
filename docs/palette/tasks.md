# palette: tasks

**Progress:** 2/2

The two tasks touch different files, so they run in the order below. T1 adds
the ready flag, and T2 moves the panel. The two can run side by side.

- [x] T1 Hide a command that cannot run | files: crates/bower-core/src/command.rs, crates/bower-core/src/catalog.rs, crates/bower-ui/src/palette.rs | test: `cargo test -p bower-ui` | commit: `feat(core): hide a command that cannot run`
  - Why: R-90, D-68, D-69
  - Context: `pub trait Command` at `crates/bower-core/src/command.rs`. `CatalogCommand` sits at `crates/bower-core/src/catalog.rs:596`. Its `run` sits at `:618`. `rows` sits in `crates/bower-ui/src/palette.rs`, and `Palette::new` and `set_query` call it.
  - Steps:
    1. Add `fn is_ready(&self) -> bool { true }` to `Command`.
    2. Implement `is_ready` as `false` on `CatalogCommand`.
    3. In `palette::rows`, keep a command only when `command.is_ready()`.
    4. Add the test `the_palette_hides_a_command_that_is_not_ready`. Build a `Palette` from `bower_core::catalog::full_registry()`. Read the row ids. Assert that no id is one of the 13 not-ready ids: `file:rename`, `file:compress`, `file:extract`, `find:current`, `find:recursive`, `app:open-config`, `app:keymap-editor`, `app:quit`, `file:keymap-reset`, `file:keymap-reset-all`, `input:context-menu`, `sidebar:toggle`, `drag:cancel`. Assert that `tab:new` and `file:create-dir` still hold a row.
  - Done when: the test reads 63 rows from the full registry for an empty query, and no not-ready id appears. `drag:cancel` holds a real command that `full_registry` never registers, so it hides here too (see the risk row in design.md).
  - Watch: do not filter `full_registry`. The `:` line and the keymap still reach a stub (D-69). The palette test module builds a `Fake` command, and its `is_ready` takes the default.

- [x] T2 Center the command palette | files: crates/bower-ui/src/root.rs | test: `cargo test -p bower-ui` | commit: `feat(ui): center the command palette`
  - Why: R-89, N-12, D-70
  - Context: `palette_element` at `crates/bower-ui/src/root.rs:670`, and `overlay_element` at `:622`. The window root is `div().relative().size_full()`, and the overlay is its last child.
  - Steps:
    1. Wrap the panel in a full-window container: `.absolute().top(px(0.0)).left(px(0.0)).w_full().h_full().flex().items_center().justify_center()`.
    2. Keep the panel width at 55% and the ten-row window.
    3. Keep the existing element test green.
  - Done when: a live window draws the palette in the center (M-1), and `cargo test -p bower-ui` passes.
  - Watch: the wrapper must stay `absolute`, or the three regions lose their width shares (R-82).

## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| T1 | Asserted 63 ready rows, not 66, and listed 13 not-ready ids in the test. | The registry holds 12 catalog stubs, not 10. `drag:cancel` holds a real `DragCancel` that `full_registry` never registers, so it hides too (D-29 gap, see the risk row in design.md). |
| T1 | Kept `full_registry` unfiltered. | The `:` line and the keymap still reach a stub, and the stub answers one notice (D-69). |
