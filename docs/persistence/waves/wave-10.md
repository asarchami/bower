# persistence: wave 10

Depends on: none
Delivers: Two config settings control the folder and file add prompts, and both hide the prompt by default.
Shared interfaces: `design.md` Favorite prompt extension Data and interfaces.

- [ ] W10-T1 Add the favorite prompt settings to config | files: crates/bower-config/src/config.rs, crates/bower-config/src/defaults.rs, crates/bower-config/tests | test: `cargo test -p bower-config favorites` | commit: `feat(config): add favorite prompt settings`
  - Why: R-168, D-164, A-62, A-63
  - Context: Read `design.md` Favorite prompt extension Approach step 22. Read `config.rs` around `Favorites` and `defaults.rs` around `CONFIG_TEXT`.
  - Steps:
    1. Add `prompt_add_dir: bool` and `prompt_add_file: bool` to `Favorites`, both false in `Default`.
    2. Add a `[favorites]` table to `CONFIG_TEXT` with both keys set to false and comment that true asks for a name. Keep no `items` rows in the default text.
    3. Update the default config test that checks `[favorites]` absence: assert no `items` rows instead.
    4. Add tests: old `[favorites] items` text without the keys loads with both false; text with both true loads true; default config has the two keys false.
  - Done when: The config tests pass and old config files still load.

- [ ] W10-T2 Apply the prompt settings in the favorite commands | files: crates/bower-core/src/command.rs, crates/bower-core/src/commands/favorite_cmds.rs, crates/bower-core/src/commands/test_support.rs, crates/bower-core/src/commands/tests, crates/bower-core/src/preview.rs, crates/bower-core/tests/registry.rs, crates/bower-ui/src/root/mod.rs, crates/bower-ui/src/root/commands.rs, crates/bower-ui/src/root/tests, crates/bower-ui/src/dispatch.rs, crates/bower/src/main.rs | test: `cargo test -p bower-core favorite` and `cargo test -p bower-ui persistence` and `cargo test -p bower` | commit: `feat(core): skip favorite name prompts by default`
  - Why: R-169, R-170, D-165
  - Context: Read `design.md` Favorite prompt extension Approach steps 23 and 24. Read `favorite_cmds.rs` for `FavoriteAdd` and `FavoriteFileAdd`, `command.rs` for `CmdCtx`, `root/commands.rs` for the `CmdCtx` literal, and `main.rs` for `WindowHandles`.
  - Steps:
    1. Add `favorite_prompt_dir: bool` and `favorite_prompt_file: bool` to `CmdCtx` and `WindowHandles`, and to `Root` fields. Fill them from `settings.config.favorites` in `main.rs`. Update all `CmdCtx` and `WindowHandles` literals and test helpers.
    2. In `FavoriteAdd`, compute the default name from `focused_dir_name`. Use it directly when `favorite_prompt_dir` is false. Call `cx.ask` only when true.
    3. In `FavoriteFileAdd`, compute the default name from the file name. Use it directly when `favorite_prompt_file` is false. Call `cx.ask` only when true.
    4. Keep duplicate rejection, directory rejection, and the handled persist path unchanged.
    5. Add tests for both commands with false (Handled and row added, no NeedsInput) and true (NeedsInput with prompt). Add one root test that adds with false and saves without an input row.
  - Done when: The three test commands pass and no prompt appears when either flag is false.
