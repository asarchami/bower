# persistence: wave 4

Depends on: W3
Delivers: A proven feature with all checks green and the manual restart check done.
Shared interfaces: none

- [x] W4-T1 Run the full verification gate and the manual restart check | files: docs/persistence/tasks.md, docs/persistence/requirements.md, docs/README.md | test: `cargo test --workspace && cargo clippy --workspace --all-targets -- -D warnings && cargo fmt --all -- --check` | commit: `chore(persistence): close verification tasks`
  - Why: N-29, N-30, N-31, R-158, all tasks
  - Context: Read `design.md` Testing and the manual check. Read the current task files.
  - Steps:
    1. Run the test, clippy, and fmt command above. Fix every failure in the owning file.
    2. Run `cargo test -p bower --features portal` because the binary feature set changes nothing but the gate checks it.
    3. Start `bower`, open two tabs and a split, move a cursor, add a favorite, quit, and start again. Confirm the tabs, split, cursor, and favorite return.
    4. Corrupt `~/.local/share/bower/favorites.toml`, start `bower`, and confirm one log line and no favorite rows. Restore the file.
    5. Check `README.md` against the five write roots and mark every task `[x]`. Update the requirements status to `done` only after every check passes.
  - Done when: Every command exits 0, the manual restart and bad-file checks pass, and all 9 tasks are checked.

## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| W4-T1 | Made the CLI path activate the first tab (D-157) | A restored session could leave another tab active and hide the requested path. |
| W4-T1 | Ran the manual check with a temporary XDG home and Hyprland key dispatch | This keeps the real user config and favorites untouched. |
