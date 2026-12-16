# search: wave 2

Depends on: W1
Delivers: Ready search commands in the registry, keymap, palette, menus, and prewarm config plumbing.
Shared interfaces: `Data and interfaces` in [design.md](../design.md).

- [x] W2-T3 Make find commands ready with menu and palette rows
  - Files: crates/bower-core/src/{commands/search_cmds.rs,commands/mod.rs,catalog.rs,lib.rs}, crates/bower-core/tests/registry.rs, crates/bower-ui/src/{menu.rs,palette.rs}
  - Test: `cargo test -p bower-core registry && cargo test -p bower-ui menu && cargo test -p bower-ui palette`
  - Commit: `feat(search): make find commands ready`
  - Why: R-201, R-208, R-216, R-209, N-42, C-40, D-198, D-201, D-208
  - Context: Read `crates/bower-core/src/command.rs`, `crates/bower-core/src/catalog.rs`, `crates/bower-ui/src/menu.rs`, and `crates/bower-ui/src/palette.rs`.
  - Steps:
    1. Add `FindCurrent` and `FindRecursive` in `commands/search_cmds.rs`.
    2. Keep `Group::Navigate`, override `in_palette()` to true, and make `FindRecursive::archive_ok()` false.
    3. Return `Outcome::Handled` from both commands because `Root` owns the open path.
    4. Add `search_commands()` to `commands/mod.rs` and chain it before the catalog stubs.
    5. Set the `find:current` row and command chords to `["/", "<leader>f"]`.
    6. Add the View section with both find rows to every pane target in `menu.rs`.
    7. Remove both find ids from the palette not-ready list and add availability tests.
    8. Update registry, menu target, and palette tests.
  - Done when: The three test commands pass. The palette shows both rows locally and hides recursive in an archive.
  - Watch: Do not change the historical `Group::Navigate` value. Update exact menu target expectations.

- [ ] W2-T4 Add search and prewarm config plumbing
  - Files: crates/bower-config/src/{config.rs,defaults.rs}, crates/bower/src/main.rs, crates/bower-ui/src/root/mod.rs, crates/bower-ui/src/root/tests/mod.rs, README.md
  - Test: `cargo test -p bower-config && cargo test -p bower-ui root::tests && cargo check -p bower`
  - Commit: `feat(search): add prewarm config plumbing`
  - Why: R-201, R-210, R-216, R-217, N-44, C-38, D-211
  - Context: Read `Search` in `bower-config/src/config.rs`, `CONFIG_TEXT` and `KEYMAP_TEXT` in `defaults.rs`, `WindowHandles` in `root/mod.rs`, and `build_state` in `bower/src/main.rs`.
  - Steps:
    1. Add `prewarm: true` and `prewarm_root: false` fields to the `Search` config type.
    2. Add both keys to `CONFIG_TEXT` and keep `Config::default()` equal to the text.
    3. Add `"/" = "find:current"` to `KEYMAP_TEXT` and update the README chord row.
    4. Add `search_engine`, `search_max_depth`, `search_prewarm`, and `search_prewarm_root` to `WindowHandles`.
    5. Add matching fields on `Root` and copy them in `Root::new`.
    6. Map `Config.search` in `crates/bower/src/main.rs` and set test defaults.
    7. Update every `WindowHandles` initializer and config test.
  - Done when: All three test commands pass and `Root` holds all four search config values.
  - Watch: Search every `WindowHandles` literal before editing. Keep defaults equal to `Config::default()`.

## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| W2-T3 | Added a View section with `find:current` and `find:recursive` only to the non-empty pane targets. | D-208 requires both rows on every pane target. The empty pane keeps its existing View rows and order. |
| W2-T4 | Kept the `SearchEngine` to `bower_fs::Engine` mapping in `bower/src/main.rs`. | The config crate stays free of a `bower-fs` dependency. |
