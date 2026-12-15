# persistence: wave 9

Depends on: W8
Delivers: A proven extension with all checks green and the manual check done.
Shared interfaces: none

- [x] W9-T1 Run the extension verification gate and manual check | files: docs/persistence/tasks.md, docs/persistence/requirements.md, docs/README.md | test: `cargo test --workspace && cargo clippy --workspace --all-targets -- -D warnings && cargo fmt --all -- --check` | commit: `chore(persistence): close favorite-file extension`
  - Why: N-32, N-33, all extension tasks
  - Context: Read `design.md` Favorite-file extension Testing. Read the current task files.
  - Steps:
    1. Run the test, clippy, and fmt command above. Fix every failure in the owning file.
    2. Run `cargo test -p bower --features portal`.
    3. Start `bower` with a temporary XDG home, add a file favorite with `Ctrl+w A`, quit, and restart. Confirm the file row returns in `★ Favorite files` and the save file holds `files`.
    4. Add six file favorites. Confirm the sidebar shows five rows and `… 1 more`. Open the more row by key, move the cursor, press Enter, and confirm the parent folder opens with the cursor on the file. Press Esc to close the overlay.
    5. Check `README.md` still matches the write locations and mark every extension task `[x]`. Set requirements status to `done` only after every check passes.
  - Done when: Every command exits 0, the manual checks pass, and all 15 tasks are checked.

## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| W9-T1 | Ran the manual add and overlay check with a temporary XDG home and Hyprland key dispatch | This keeps the real user config, data, and session untouched. |
| W9-T1 | Fixed the two clippy findings in `main.rs` before the gate | The workspace gate requires `-D warnings`. |
