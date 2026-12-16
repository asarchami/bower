# search: wave 2

Depends on: W1
Delivers: Ready search commands in the registry, keymap, palette, menus, and config plumbing.
Shared interfaces: `Data and interfaces` in [design.md](../design.md).

- [ ] W2-T3 Make find commands ready with keymap, menu, palette, and README rows
  - Files: crates/bower-core/src/{commands/search_cmds.rs,commands/mod.rs,catalog.rs,lib.rs}, crates/bower-core/tests/registry.rs, crates/bower-config/src/defaults.rs, crates/bower-ui/src/{menu.rs,palette.rs}, README.md
  - Test: `cargo test -p bower-core registry && cargo test -p bower-config && cargo test -p bower-ui menu && cargo test -p bower-ui palette`
  - Commit: `feat(search): make find commands ready`
  - Why: R-201, R-208, R-216, R-209, N-42, C-40, D-198, D-201, D-208
  - Context: Read `crates/bower-core/src/command.rs`, `crates/bower-core/src/catalog.rs`, `crates/bower-config/src/defaults.rs`, `crates/bower-ui/src/menu.rs`, and `crates/bower-ui/src/palette.rs`.
  - Steps:
    1. Add `FindCurrent` and `FindRecursive` in `commands/search_cmds.rs`.
    2. Keep `Group::Navigate`, override `in_palette()` to true, and make `FindRecursive::archive_ok()` false.
    3. Return `Outcome::Handled` from both commands because `Root` owns the open path.
    4. Add `search_commands()` to `commands/mod.rs` and chain it before the catalog stubs.
    5. Set the `find:current` row and command chords to `["/", "<leader>f"]`.
    6. Add `"/" = "find:current"` to `KEYMAP_TEXT` and update the README chord row.
    7. Add the View section with both find rows to every pane target in `menu.rs`.
    8. Remove both find ids from the palette not-ready list and add availability tests.
    9. Update registry, menu target, and palette tests.
  - Done when: The four test commands pass. The palette shows both rows locally and hides recursive in an archive.
  - Watch: Do not change the historical `Group::Navigate` value. Update exact menu target expectations.

- [ ] W2-T4 Plumb search config into WindowHandles
  - Files: crates/bower/src/main.rs, crates/bower-ui/src/root/mod.rs, crates/bower-ui/src/root/tests/mod.rs
  - Test: `cargo test -p bower-ui root::tests && cargo check -p bower`
  - Commit: `feat(ui): plumb search config into root`
  - Why: R-210, C-38
  - Context: Read `WindowHandles` in `root/mod.rs`, `build_state` in `crates/bower/src/main.rs`, `Config.search`, and `handles()` in `root/tests/mod.rs`.
  - Steps:
    1. Add `search_engine: bower_fs::Engine` and `search_max_depth: u32` to `WindowHandles`.
    2. Add matching fields on `Root` and copy them in `Root::new`.
    3. Map `bower_config::SearchEngine` to `bower_fs::Engine` in `crates/bower/src/main.rs`.
    4. Set test defaults to `Engine::Auto` and depth `8`.
    5. Update every `WindowHandles` initializer.
  - Done when: `cargo check -p bower` passes and `Root` holds both search config values.
  - Watch: Search every `WindowHandles` literal before editing. Keep defaults equal to `Config::default()`.
