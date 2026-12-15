# persistence: wave 11

Depends on: W10
Delivers: A proven prompt extension with all checks green and the manual check done.
Shared interfaces: none

- [ ] W11-T1 Run the prompt extension gate and manual check | files: docs/persistence/tasks.md, docs/persistence/requirements.md, docs/README.md | test: `cargo test --workspace && cargo clippy --workspace --all-targets -- -D warnings && cargo fmt --all -- --check` | commit: `chore(persistence): close favorite prompt extension`
  - Why: R-168 to R-170, all prompt extension tasks
  - Context: Read `design.md` Favorite prompt extension Testing. Read the current task files.
  - Steps:
    1. Run the test, clippy, and fmt command. Fix failures in the owning file.
    2. Run `cargo test -p bower --features portal`.
    3. With a temporary XDG home and default config, start `bower`, press `Ctrl+w a` on a folder that is not a favorite, and confirm no input row appears and the folder row is saved. Repeat `Ctrl+w A` on a file.
    4. Set `prompt_add_dir = true` in the temporary `config.toml`, restart, and confirm `Ctrl+w a` opens the name input row.
    5. Mark every prompt task `[x]` and set requirements status to `done` after all checks pass.
  - Done when: Every command exits 0, the manual checks pass, and all 18 tasks are checked.

## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| W11-T1 | Fixed boot to read the user config and keymap files and write missing defaults (D-166) | The manual check showed the prompt flag had no effect because boot ignored the user config file. |
