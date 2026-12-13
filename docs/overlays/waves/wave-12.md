# overlays: wave 12

Depends on: W11
Delivers: the `:` key opens the command line with the `:` prefix (R-86).
Shared interfaces: [design.md](../design.md) D-64, and the `AppState` flags.

- [x] W12-T1 Add `app:command-line` and the `:` chord | files: crates/bower-core/src/commands.rs, crates/bower-core/src/catalog.rs | test: `cargo test -p bower-core` | commit: `feat(core): add the command line command and the colon chord`
  - Why: R-86, R-88, D-64, D-29
  - Context: `AppPalette` at `crates/bower-core/src/commands.rs:1111`, `app_commands()` at `:1146`, and the command table test at `:3630`. The `row(..)` helper sits at `crates/bower-core/src/catalog.rs:540`, and `full_registry` at `:618`.
  - Steps:
    1. Add `AppCommandLine` beside `AppPalette`. Give it the id `app:command-line`, the title `Command line`, the group `App`, and the default key `:`.
    2. Add a `run` that sets `palette_open = true`, sets `palette_query` to `:`, sets `palette_cursor` to 0, and sets `tasks_open = false` (R-88).
    3. Add `Box::new(AppCommandLine)` to `app_commands()`.
    4. Add the catalog row after `app:palette`: `row("app:command-line", "Command line", Group::App, "mgr", &[":"], "R-86")`.
    5. Add the pair to the command table test at `:3630`.
  - Done when: a test runs `app:command-line` with `tasks_open` true and reads `palette_open` true, `palette_query` `:`, `palette_cursor` 0, and `tasks_open` false. A second test reads the catalog chord `:`.
  - Watch: the key listener sends a printable key through `key_char` with shift false (D-51), so `on_key(":")` matches the chord on a US layout. A catalog row with no true command falls back to a stub, and the D-29 test fails on the stub text (D-54).
