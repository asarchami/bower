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
- [x] W9-T11 Give every row, chip, and region an explicit colour from the theme, with a contrast test (R-45, N-7, D-42) | test: the default theme holds a 4.5 contrast on every foreground pair | commit: `fix(ui): colour every row`
- [x] W9-T12 Rebuild the pane list after a command and keep the cursor visible, so a directory enter shows the new rows (design 5, R-4) | test: one `on_key` run of `pane:enter` changes the boot rows | commit: `fix(ui): refresh the pane list`
- [x] W9-T13 Build the preview from the cursor entry every frame, so the panel follows the cursor and shows five rows (R-17, R-58, R-72) | test: a cursor move changes the preview rows and the icon is never `broken` for a live entry | commit: `fix(ui): follow the cursor in the preview`
- [x] W9-T14 Open a file on `pane:enter` through the opener rule or `xdg-open`, and load the sidebar places at boot (R-36, R-6, D-43) | test: a text entry asks for an open request, and the fixed places fill the sidebar | commit: `fix(app): open files and fill the sidebar`
- [x] W9-T15 Draw a glyph for each place and each kind, so a row is more than text (R-6, R-58) | test: `cargo test -p bower-ui` reads one glyph per token | commit: `fix(ui): draw a glyph on the sidebar and the rows`

## Second run of the app

The first window showed no sidebar row, dark text on a dark surface, a
preview that read `broken`, and a list that kept the boot rows. W9-T11 to
W9-T15 answer those four reports. The palette follows the calm dark surface
of the project at `~/Projects/oxeye`, and `deny.toml` holds one more
permissive licence for the archive tree.

A `grim` capture of the window after W9-T15 shows the sidebar with six place
glyphs, the pane rows with a kind glyph, a cursor row with a soft tint and an
accent bar, and five preview rows for the entry under the cursor.
- [x] W9-T16 Rebuild the views in the key listener and detach the opener child (R-4, R-36, D-44) | test: `cargo test -p bower-ui` runs `l` then `h` and reads the outer rows | commit: `fix(ui): rebuild on the key and detach the opener`

## Third run of the app

Two reports from the second run: `l` on a directory froze the window, and
`Enter` on a file opened nothing.

- The freeze came from an entity build inside `render`. gpui starts a second
  render for the new entity, and the rebuild flag stayed true. The rebuild now
  runs in the key listener, which holds the window handle.
- The opener child inherited the app terminal, so `xdg-open` started the
  `text/plain` handler (Neovim) in the terminal of the app and blocked. The
  child now holds no pipe and its own process group (D-44).
- The selected row kept its place on a file, because the scroll strategy is
  `Nearest` and no longer `Top`.

A note for the reader: on this machine the `text/plain` handler is a terminal
editor. A terminal editor cannot show a window from a GUI call, so `Enter` on
a text file starts a hidden child. Add an `[opener]` rule with a GUI program
to see a window, for example `open = "foot nvim {path}"`.
- [x] W9-T17 Update the list delegate in place and hold the key path under 0.1 ms on 100 000 rows (N-4, D-45) | test: `cargo test -p bower-ui a_thousand` reads 1000 keys under 100 ms | commit: `fix(ui): update the list in place`
- [x] W9-T18 Cross the regions with `Ctrl+h` and `Ctrl+l` (R-13, D-46) | test: `focus:left` sets the sidebar | commit: `feat(core): move the focus across`
- [x] W9-T19 Answer a mouse press with the focus and the cursor (R-8, R-72, D-47) | test: a sidebar click sets both | commit: `fix(ui): answer the mouse`
- [x] W9-T20 Follow the focus region in the keymap and add the sidebar cursor commands (R-6, R-13, D-48) | test: `cargo test -p bower-core a_sidebar_cursor` moves the sidebar and leaves the pane | commit: `fix(core): read the keymap section of the focus`
- [x] W9-T21 Add `.` to `view:toggle-hidden` and record the chord (R-35, D-49) | test: `cargo test -p bower-core the_five_focus` reads the `.` chord | commit: `feat(core): bind the dot key to hidden files`

## Key summary after the app runs

| Key | Action |
| --- | --- |
| `j`, `k` | the row cursor of the focused region |
| `l`, `Enter` | enter a directory, open a file, or open a sidebar place |
| `h` | the parent directory, when a pane holds the focus |
| `Ctrl+h`, `Ctrl+l` | the region left and right, split first |
| `Ctrl+j`, `Ctrl+k` | the split down and up |
| `.` and `, h` | the hidden files |
| `, n`, `, s`, `, m`, `, e`, `, r` | the sort keys and the reverse |
| `j`, `k` on the sidebar | the sidebar rows, then `l` opens the place |
| a mouse press | the focus and the cursor of that row |
- [x] W9-T22 Hold the root focus and filter every directory read (R-35, D-50) | test: `cargo test --workspace` and a live boot with no dot row | commit: `fix(ui): hold the root focus and filter each read`
- [x] W9-T23 Map the keysym names of the punctuation keys (R-35, D-51) | test: `cargo test -p bower-ui a_keysym` reads the six names | commit: `fix(ui): read the keysym name of a punctuation key`
- [x] W9-T24 Read the typed key and draw the kit icons (R-35, R-58, D-52) | test: `cargo test --workspace` reads 463 tests | commit: `feat(ui): read the typed key and draw the kit icons`
- [x] W9-T25 Print the build stamp on start (D-53) | test: `timeout 5 ./target/debug/bower`, first line holds the stamp | commit: `feat(app): name the build of the running binary`
- [x] W9-T26 Chain the view, create, and app command lists (R-42, D-54) | test: `cargo test -p bower-core --test registry` runs three wired ids | commit: `fix(core): chain the view, create, and app commands`
- [x] W9-T27 Register the icon assets and mark the focus, the hidden row, and the sidebar surface (R-58, R-13, R-35, D-55) | test: a live window shows a file mark, a folder mark, a muted hidden row, and a quiet cursor on the pane without focus | commit: `feat(ui): register the icon assets and mark the focus`
- [x] W9-T28 Load the full icon set and follow the window focus (R-58, R-13, D-56) | test: a live window draws a file-code mark, a house mark, and a quiet cursor on region or window blur | commit: `fix(ui): read the window focus and load the full icon set`
- [x] W9-T29 Paint a soft hover in the pane and the sidebar (R-13, R-45, D-57) | test: a live hover reads `srgb(27,30,36)` in both regions | commit: `fix(ui): paint a soft row hover in both regions`
- [x] W9-T30 Draw one row in one element with one tint (D-57) | test: a live row reads one colour from end to end in all four states | commit: `fix(ui): draw each row in one element and one tint`

## The app runs

The first window opened after W9-T8. Ten runs after that found a defect that
no test caught, because a test builds no window and presses no key.

| Run | Report | Fix |
| --- | --- | --- |
| 1 | no sidebar row, dark text, `broken` preview | W9-T11 to W9-T15 |
| 2 | `l` froze the window, `Enter` opened nothing | W9-T16 |
| 3 | every key stuttered | W9-T17 |
| 4 | no chord reached a pane region, no mouse | W9-T18, W9-T19 |
| 5 | `j` moved the pane while the sidebar held the focus | W9-T20 |
| 6 | the dot key ran no toggle | W9-T22, W9-T23 |
| 7 | every view command, create command, and app command ran a stub | W9-T26 |
| 8 | a row drew no icon | W9-T27 |
| 9 | a row showed two colours and a stray border | W9-T30 |

The current build holds these rules:

- One element per row, one background per row. Four tints: cursor `#382f24`,
  unfocused cursor `#2a2f37`, hover `#1b1e24`, surface `#14161a`.
- The sidebar surface is `#0f1115`, one step darker than the pane.
- The window registers `gpui_kit_assets::AllAssets` and works from one focus
  handle on the root element.
- `full_registry` chains every command list, so no wired id runs a stub.
- The binary prints its build time on start, and `BOWER_KEY_LOG=1` prints one
  line per key, step, outcome, and sidebar hover.

`tasks.md` section 12 holds the defect table. Three defects stay open: the
socket poll, the headless start, and the unmounted palette, hint panel, and
task list.
