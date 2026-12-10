# Wave 5 — sidebar, tabs, session

Places, tabs, and the restored workspace. Edges: W2, W4.

- [x] W5-T1 Add `SidebarState`, the fixed places from `xdg-user-dir`, and the mount list (R-6, design 7) | test: a missing folder drops and a mount list maps to rows | commit: `feat(core): add the sidebar places`
- [x] W5-T2 Add the five favorite commands and the `toml_edit` write that keeps a comment (R-7, design 7) | test: add, remove, rename, move up, and move down each survive a reload | commit: `feat(core): add the favorite commands`
- [x] W5-T3 Add the sidebar view with the focus path and the drop target (R-8, R-61, R-64) | test: a click on a row moves the focused pane and a drag highlights the row | commit: `feat(ui): add the sidebar`
- [x] W5-T4 Add the `Tab` model and the seven tab commands (R-43, D-13) | test: close of the last tab opens home and a swap keeps both pane trees | commit: `feat(core): add the tabs`
- [x] W5-T5 Add the tab bar with the index, the task dot, and the title (R-56, design 6) | test: a digit selects a tab and a rename changes the chip text | commit: `feat(ui): add the tab bar`
- [x] W5-T6 Add the session file at `$XDG_STATE_HOME/bower/session.toml` in the `bower` crate (R-44, D-26) | test: a save then load restores tabs, split, and cursors, and a dead path falls back to home | commit: `feat(app): add the session file`
- [ ] W5-T7 Add the CLI path argument and the first tab rule (R-77, D-24) | test: no argument takes the current directory and a file path puts the cursor on the file | commit: `feat(app): add the path argument`
