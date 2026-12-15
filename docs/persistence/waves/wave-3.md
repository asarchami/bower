# persistence: wave 3

Depends on: W2
Delivers: Session restore, favorite migration at boot, and the live persistence hook in the binary.
Shared interfaces: `design.md` Data and interfaces.

- [x] W3-T1 Wire boot and the CLI path | files: crates/bower/src/main.rs, crates/bower/src/session.rs, crates/bower/src/favorites.rs | test: `cargo test -p bower` | commit: `feat(bower): restore session and favorites at boot`
  - Why: R-151, R-153, R-154, R-157, R-159, D-146, D-151
  - Context: Read `design.md` Approach steps 5 to 10. Read `crates/bower/src/main.rs` around `main`, `load_settings`, `build_state`, and `run_window`.
  - Steps:
    1. Resolve `state_home`, `data_home`, and `home` before `load_settings`. Load session when `config.session.restore` is true. Load favorites with `load_or_migrate` and pass the legacy config rows.
    2. Pass the favorite rows through `sidebar::favorite_places` and append them after the fixed and mount rows.
    3. Build the state from the restored session when it exists. When the command line gives a path, replace the first tab with one pane at that directory and keep the other tabs. Set the cursor to the file name for a file path. Add a pure helper in `session.rs` for this override and test it.
    4. Construct `DiskPersist` with the session path, favorites path, and home path. Pass it in `WindowHandles` with `session_restore` from config. Keep the existing no-session boot path at the CLI path or cwd.
    5. Add tests for restore on, restore off, a bad session, a CLI directory, and a CLI file cursor.
  - Done when: A clean restart shows the tabs, splits, cursors, and favorites from the last run.

## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| W3-T1 | Added `AppPersist` in `main.rs` | The wrapper keeps the W2 file adapter free of view code and implements the UI trait in one place. |
| W3-T1 | Hydrated restored pane listings in `main.rs` | `session::to_state` gives empty listings, and the first frame draws the state without a directory read. |
| W3-T1 | Put the boot helpers and tests in `main.rs` | This keeps the W2-T1 commit file set clean and keeps boot logic at its call site. |
