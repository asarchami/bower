# overlays: wave 10

Depends on: W9 of [initial](../../initial/design.md)
Delivers: the hint panel, the palette, and the task list draw over the window.
`Esc` closes each one (R-82, R-83, R-84, D-3).
Shared interfaces: [design.md](../design.md) (the `Overlay` value and the
palette state fields).

- [x] W10-T1 Add the palette state fields and the `app:palette` command | files: crates/bower-core/src/state.rs, crates/bower-core/src/commands.rs | test: `cargo test -p bower-core` | commit: `feat(core): add the palette state and command`
  - Why: R-42, D-59
  - Context: `AppState.tasks_open` at `crates/bower-core/src/state.rs:168`. `TaskList::run` at `crates/bower-core/src/commands.rs:59`. `app_commands()` at `crates/bower-core/src/commands.rs:1035`.
  - Steps:
    1. Add `palette_open: bool`, `palette_query: String`, and `palette_cursor: usize` to `AppState` and to its `Default`.
    2. Add `AppPalette` with id `app:palette`, title `Command palette`, group `App`, and a `run` that toggles `palette_open` and clears the query on open.
    3. Add `Box::new(AppPalette)` to `app_commands()`. Leave the catalog row unchanged, because it already holds `Ctrl+Shift+P`.
  - Done when: a test runs `app:palette` twice and reads the flag and the cleared query.
  - Watch: the catalog holds the chord and the registry holds the command. `cargo test -p bower-core` fails on a mismatch (D-29).

- [x] W10-T2 Add the overlay models to `Root` | files: crates/bower-ui/src/root.rs | test: `cargo test -p bower-ui` | commit: `feat(ui): build the overlay models on each rebuild`
  - Why: R-82, D-59, D-63
  - Context: `Root` fields at `crates/bower-ui/src/root.rs:100`. `rebuild_views` at `crates/bower-ui/src/root.rs:492`. The models sit in `crates/bower-ui/src/{hints,palette,tasks}.rs`.
  - Steps:
    1. Add `overlay: Overlay`, `hint: HintPanel`, `palette: Palette`, and `task_panel: TaskPanel` to `Root`, and build each one in `Root::new`.
    2. Add `Overlay` with the five values of [design.md](../design.md). Add a `Root::derive_overlay` that reads the state flags in the order palette, task list, hint panel.
    3. Refresh the palette, the task panel, and `hint.rows` in `rebuild_views`. The task rows come from `self.tasks.snapshot()`.
  - Done when: a test sets each state flag and reads the matching `Overlay`.
  - Watch: `Palette::new` takes the registry. Read it from `self.dispatcher.registry`.

- [x] W10-T3 Start and tick the hint timer | files: crates/bower-ui/src/root.rs | test: `cargo test -p bower-ui` | commit: `feat(ui): start the hint timer on a prefix`
  - Why: R-67, N-11, D-60
  - Context: `Step::Prefix` at `crates/bower-ui/src/root.rs:203`. `HintPanel::tick` and `is_open` at `crates/bower-ui/src/hints.rs:79`. The kit gives `Window::on_next_frame`.
  - Steps:
    1. Store the prefix press time in `hint_start: Option<Instant>`.
    2. On `Step::Prefix` with two or more children, reset the panel through `HintPanel::new` and start the frame walk.
    3. In the frame callback, add the elapsed time with `tick` and call `cx.notify()` while the panel stays closed. Stop the walk after `is_open`.
    4. Clear `hint_start` on a run, a miss, and `Esc`.
  - Done when: a test ticks 0 ms and 300 ms and reads `is_open` false and then true.
  - Watch: the callback runs outside the key listener. Take the time from `Instant`, and keep the delay from `config.hint_delay`.

- [x] W10-T4 Draw the overlay above the three regions | files: crates/bower-ui/src/root.rs | test: `cargo test -p bower-ui` | commit: `feat(ui): draw the overlay above the regions`
  - Why: R-82, D-62
  - Context: `Root::render` at `crates/bower-ui/src/root.rs:646`, and `region()` at `crates/bower-ui/src/root.rs:620`. The palette colours are `palette.accent`, `row.cursor_bg`, and `region.pane_bg`.
  - Steps:
    1. Wrap the three regions in one element with `relative()` and no size change.
    2. Add `fn overlay_element(&self) -> Option<Div>` that builds the open panel: hint rows as key and title pairs, palette rows as titles, task rows as text.
    3. Append the element with `absolute()`, and set the position per panel as step 5 of the approach.
  - Done when: a view test renders each of the three overlays and reads one panel element each.
  - Watch: an element inside the layout pushes the regions. Keep the overlay absolute, and keep the regions in their shares.

- [x] W10-T5 Route a key to the open overlay | files: crates/bower-ui/src/root.rs | test: `cargo test -p bower-ui` | commit: `feat(ui): route a key to the open overlay`
  - Why: R-83, R-69, D-59
  - Context: `Root::on_key` at `crates/bower-ui/src/root.rs:181`. `Dispatcher::reset` at `crates/bower-ui/src/dispatch.rs:94`.
  - Steps:
    1. At the top of `on_key`, if an overlay is open, give the chord to it. A taken key answers `true` and returns before the keymap.
    2. Palette takes `Down`, `Up`, `Enter`, `Esc`, `Backspace`, and a printable key, and writes the query and the cursor into the state.
    3. Task list takes `j`, `k`, `x`, `Esc`. The hint panel takes `Esc` only, and any other key reaches the keymap.
    4. `Esc` closes the overlay: the palette and the task list clear their flag, and the hint panel calls `close` and `Dispatcher::reset`.
  - Done when: a test opens the palette, presses `Esc`, and reads the flag false. A second test presses `j` with the palette open and reads the cursor moved and no pane move.
  - Watch: a key that the overlay does not use must reach the keymap, or a chord stops working while a panel is open.

- [x] W10-T6 Run the palette row and the `:` line | files: crates/bower-ui/src/root.rs | test: `cargo test -p bower-ui` | commit: `feat(ui): run the palette row and the command line`
  - Why: R-84, R-42, R-70
  - Context: `palette::parse_line` and `Palette::line_command` at `crates/bower-ui/src/palette.rs`. The command run path sits in `Root::on_key` at the `Step::Run` arm.
  - Steps:
    1. Move the command run into `fn run_command(&mut self, id: CommandId, answer: Option<&str>) -> bool`, and call it from the key path.
    2. On `Enter` with a query that starts with `:`, parse the line and run the named command through the registry.
    3. On `Enter` without a `:`, run the selected row id and close the palette.
  - Done when: a test types `:tab:new`, presses `Enter`, and reads a second tab. A second test moves to `Command palette` and reads the palette open.
  - Watch: a name that the registry does not hold gives a rejected notice. Do not panic.

- [x] W10-T7 Close D-3 in the docs | files: docs/initial/tasks.md, docs/README.md | test: `cargo test --workspace` | commit: `docs: record the wave 10 result`
  - Why: R-82, D-3
  - Context: the defect table at `docs/initial/tasks.md:178`, and the manual checklist line at `docs/initial/tasks.md:167`.
  - Steps:
    1. Set the D-3 row to `Fixed by W10-T1 to W10-T6`.
    2. Flip the checklist line for the hint panel and the keymap editor.
    3. Update the status, the task counts, and the wave index in `docs/initial/tasks.md` and `docs/README.md`.
  - Done when: `docs/README.md` and `docs/initial/tasks.md` show wave 10 done, and no row calls the hint panel missing.
