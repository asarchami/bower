# Wave 5 — sidebar, tabs, session

Places, tabs, and the restored workspace. Edges: W2, W4.

- [x] W5-T1 Add `SidebarState`, the fixed places from `xdg-user-dir`, and the mount list (R-6, design 7) | test: a missing folder drops and a mount list maps to rows | commit: `feat(core): add the sidebar places`
- [x] W5-T2 Add the five favorite commands and the `toml_edit` write that keeps a comment (R-7, design 7) | test: add, remove, rename, move up, and move down each survive a reload | commit: `feat(core): add the favorite commands`
- [x] W5-T3 Add the sidebar view with the focus path and the drop target (R-8, R-61, R-64) | test: a click on a row moves the focused pane and a drag highlights the row | commit: `feat(ui): add the sidebar`
- [x] W5-T4 Add the `Tab` model and the seven tab commands (R-43, D-13) | test: close of the last tab opens home and a swap keeps both pane trees | commit: `feat(core): add the tabs`
- [x] W5-T5 Add the tab bar with the index, the task dot, and the title (R-56, design 6) | test: a digit selects a tab and a rename changes the chip text | commit: `feat(ui): add the tab bar`
- [x] W5-T6 Add the session file at `$XDG_STATE_HOME/bower/session.toml` in the `bower` crate (R-44, D-26) | test: a save then load restores tabs, split, and cursors, and a dead path falls back to home | commit: `feat(app): add the session file`
- [x] W5-T7 Add the CLI path argument and the first tab rule (R-77, D-24) | test: no argument takes the current directory and a file path puts the cursor on the file | commit: `feat(app): add the path argument`

## Notes

- W5-T1 and W5-T4 share `bower-core/src/lib.rs`, so they landed in one
  commit, as wave 2 did for its shared files.
- W5-T2. `bower-config` owns the `toml_edit` edit and answers new text. The
  caller writes the file. The `[favorites]` row survives a reload (D-11).
- W5-T2. `bower-core` gained the `bower-config` edge that design section 2
  already named.
- W5-T6. The session tab holds `axis` and `ratio`, so R-44 restores the
  split. `SessionAxis` is a local enum, because `bower-core` holds no serde
  derive.
- W5-T6. A tab with more than two pane records restores the first two,
  because the first release allows one split (D-9).
- W5-T7. `main.rs` parses the arguments and prints the first directory. The
  window boot arrives in W7.

## Wave close

- Gate: `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D
  warnings`, and `cargo test --workspace` all pass. Result: pass, 227 tests.
- C-6 check: `cargo deny check` passes.
- D-35 check: `cargo +stable check -p bower-ui --lib` still fails on stable
  1.94.1 with `trim_prefix_suffix`. The pin stays.
