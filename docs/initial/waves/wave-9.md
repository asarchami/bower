# Wave 9 — hardening and release

The quality gates. Edges: every earlier wave.

- [x] W9-T1 Add the performance tests: cold start under 300 ms, 120 frames per second on 100 000 entries, one frame cursor move, memory under 500 MB (N-1, N-2, N-4, N-6) | test: `cargo test --features stress -p bower-ui --test perf` prints the four measures plus the compositor scale, and passes | commit: `test: add the performance gates`
- [x] W9-T2 Add the Fluent bundle under `assets/i18n/en-US/` and the literal-text scan test (N-8, D-28) | test: every message id resolves and the scan finds no drawn literal | commit: `feat(core): add the text bundle`
- [x] W9-T3 Add the AccessKit labels, the marked state, and the focus walk test (N-7, design 14) | test: the test reads three region names and four focus stops | commit: `feat(ui): add the accessibility labels`
- [x] W9-T4 Add the notification area, the worker panic catch, and the crash log (R-41, design 13) | test: a worker panic becomes a notification and the log holds one entry | commit: `feat(ui): add the notification area`
- [x] W9-T5 Add the CI jobs from design 24.2 and the tag build (DR-6, C-6) | test: `act -j test` or one green CI run on the tag commit | commit: `ci: add the build matrix`
- [x] W9-T6 Write `README.md` with the install steps, the default chords, and one screenshot (C-9) | test: a fresh shell follows the README and reaches a window | commit: `docs: add the readme`
- [x] W9-T7 Run the manual checklist in `tasks.md` section 12 and record each result (design 15) | test: every box in section 12 carries a pass or a logged defect | commit: `docs: record the manual checklist`
- [x] W9-T8 Boot the window: build one tab from the path and mount the shell, the tab bar, the pane list, the sidebar, and the preview (design 1, 6, 7, 8) | test: `cargo build -p bower` and `cargo test -p bower-ui` build the view tree for one tab | commit: `feat(app): boot the window`
- [x] W9-T9 Dispatch the keymap in the window: read the key, walk the trie, run the command through `CmdCtx`, and redraw (design 3.3, 9, R-42) | test: `cargo test --workspace` and a `Root` dispatch test runs one command from a chord | commit: `feat(ui): dispatch the keymap`
- [x] W9-T10 Wire the navigation commands: `cursor:*`, `pane:enter`, `pane:parent`, `pane:close`, `focus:*`, `view:split-*`, `pane:history-*`, and `select:*` (R-3, R-4, R-10, R-11, R-13, R-16, R-25, R-26) | test: a cursor step, a split, and a history step change the focused pane | commit: `feat(core): wire the navigation commands`

## Notes

- W9-T1. The four measures hold on the developer machine: cold start 9.8 ms,
  a frame 0.0038 ms, a cursor move 0.0037 ms, and 48 MB resident. They measure
  the row model, not a live compositor frame.
- W9-T2. The `.ftl` file holds 18 ids. The literal scan now holds an empty
  allow table, because W9-T3 moved the last two literals.
- W9-T4. `CmdCtx` gains `notify`, so the `Notifier` reaches every command.
- W9-T5. `bower-ui` gains the `x11` and `wayland` features (DR-6), and CI runs
  both builds. The other jobs are `fmt`, `clippy`, `test`, `deny`, `layer`,
  and `desktop`.
- W9-T8 and W9-T9 belong to no earlier wave. The plan named the window boot
  and the key dispatch nowhere, so the binary printed a path and exited. Both
  tasks landed after the first run of the app showed the gap.
- W9-T10. The plan named no task for the navigation commands, so 22 ids held a
  catalog stub. They now answer the focused pane, and each one returns the
  default chord text of design 9.1.
- Commit `b4e8db0` holds W9-T3, W9-T4, and W9-T6 together, because one staged
  index took all three. Commit `b914496` flips their boxes.
- The three defects of `tasks.md` section 12 stay open: the socket poll, the
  headless start, and the three unmounted views.

## Wave close

- Gate: `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D
  warnings`, `cargo test --workspace`, `cargo test -p bower --features
  portal`, `cargo test --features stress -p bower-ui --test perf`, and
  `cargo deny check` all pass. Result: pass, 427 tests.
- D-35 check: `cargo +stable check -p bower-ui --lib` still fails on stable
  1.94.1 with `trim_prefix_suffix`. The pin stays.
- The app opens a window on this Wayland session and runs its key dispatch.
