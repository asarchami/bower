# Wave 7 — drag and drop, desktop

Pointer input and the desktop surface. Edges: W4, W5.

- [x] W7-T1 Add `DragSession`, the 4 px start, the highlight, and the `DropZone` answer (R-59, R-64, design 17) | test: a press and a 4 px move start a session and a source directory shows a rejected target | commit: `feat(core): add the drag session`
- [x] W7-T2 Add the drop zones on a pane, a place row, a tab chip, and the preview panel (R-60 to R-63) | test: each zone builds the expected plan and `Shift` makes it a move | commit: `feat(ui): add the drop zones`
- [x] W7-T3 Add the native drag out and the drag in, plus `drag:cancel` (R-39, R-66, R-65) | test: a drag out hands over the entry list and `Esc` runs no task | commit: `feat(ui): add the native drag`
- [x] W7-T4 Add the single instance socket and the second process path send (R-52, design 12) | test: a second process adds one tab and a bind failure starts a second window | commit: `feat(app): add the single instance`
- [x] W7-T5 Add `assets/bower.desktop` and `install.sh` with one target and one prompt (R-51, C-9, D-26) | test: `desktop-file-validate` passes and the script copies one file per prompt | commit: `feat(app): add the desktop entry`
- [x] W7-T6 Add the `zbus` `org.freedesktop.FileManager1` service for `ShowItems` and `ShowItemProperties` (R-55) | test: `busctl call` on a stub bus reaches the handler | commit: `feat(app): add the file manager service`
- [x] W7-T7 Add the portal handler behind a feature flag for `OpenDirectory` and `OpenURI` (R-53) | test: the feature builds and a stub portal request opens a tab | commit: `feat(app): add the portal handler`

## Notes

- W7-T5. `desktop-file-validate` refuses `DBusActivatable` when the file name
  is not reverse-DNS, so the entry is `assets/org.bower.Bower.desktop`, and
  `install.sh` copies that name (D-39).
- W7-T7. The task line named `ashpd`, and the crate is a portal client. An
  incoming `OpenURI` request never reaches an app directly. D-39 answers it
  through `org.freedesktop.Application`, and the app stays small.
- W7-T7. The `portal` feature is on by default, and `--no-default-features`
  builds without it.
- W7-T2. The tab and the place zone apply the source-directory rule too, so a
  drop on the place of the source runs no task (R-41).
- W7-T3. `NativeDrag` holds the payload and the cancel flag. The gpui drag
  hook is not in the pinned kit, so W9 names the manual check.

## Wave close

- Gate: `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D
  warnings`, `cargo test --workspace`, and `cargo test -p bower --features
  portal` all pass. Result: pass, 321 tests.
- C-6 check: `cargo deny check` passes. `zbus` was already in the tree.
- D-35 check: `cargo +stable check -p bower-ui --lib` still fails on stable
  1.94.1 with `trim_prefix_suffix`. The pin stays.
