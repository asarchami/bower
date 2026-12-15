# persistence: wave 12

Depends on: none
Delivers: Favorite remove asks for confirmation and accepts the Delete key.
Shared interfaces: `design.md` Favorite remove confirmation Approach.

- [ ] W12-T1 Add remove confirmation and the Delete key | files: crates/bower-core/src/commands/favorite_cmds.rs, crates/bower-core/src/catalog.rs, crates/bower-core/src/commands/tests/favorite.rs, crates/bower-config/src/defaults.rs, crates/bower-ui/src/root/tests, crates/bower-ui/src/root/tests/persistence.rs | test: `cargo test -p bower-core favorite` and `cargo test -p bower-ui persistence` | commit: `feat(core): confirm favorite removal`
  - Why: R-172, D-167
  - Context: Read `design.md` Favorite remove confirmation Approach steps 26 and 27. Read `crates/bower-core/src/commands/favorite_cmds.rs` around `FavoriteRemove` and `crates/bower-core/src/commands/file_cmds.rs::trash_items` for the confirm pattern.
  - Steps:
    1. Change `FavoriteRemove` default keys to `&["d", "Delete"]` and update its catalog row chords to the same pair.
    2. After resolving the favorite target at the sidebar cursor, build `Remove favorite <name>? [y/N]` and call `cx.confirm(&prompt, false)`. On false return `Outcome::Handled` before any remove call. On true remove as today.
    3. Keep fixed rows and the more row rejected before the prompt.
    4. Update command tests: existing remove tests answer the prompt with yes; add tests for the prompt text, no answer keeps the row, fixed row rejects with no prompt, catalog keys include Delete, and `Delete` reaches the command through the keymap if a keymap test is the right seam.
    5. Update UI persistence tests that call favorite remove to answer the confirm row with yes or no. Confirm no removes nothing when it gets no.
  - Done when: The favorite command tests and UI persistence tests pass.

- [ ] W12-T2 Run the remove confirmation gate and manual check | files: docs/persistence/tasks.md, docs/persistence/requirements.md, docs/README.md | test: `cargo test --workspace && cargo clippy --workspace --all-targets -- -D warnings && cargo fmt --all -- --check` | commit: `chore(persistence): close favorite remove confirmation`
  - Why: R-172, all wave 12 tasks
  - Context: Read `design.md` Favorite remove confirmation Testing.
  - Steps:
    1. Run the test, clippy, and fmt command. Fix failures in the owning file.
    2. Run `cargo test -p bower --features portal`.
    3. With a temporary XDG home, add a favorite, select the favorite in the sidebar, press `d`, and confirm the prompt appears. Answer `n` and confirm the row stays. Press `Delete`, answer `y`, and confirm the row leaves and the data file updates.
    4. Mark both wave 12 tasks `[x]` and set requirements status to `done` after all checks pass.
  - Done when: Every command exits 0, the manual checks pass, and all 20 tasks are checked.
