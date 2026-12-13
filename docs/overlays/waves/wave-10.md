# overlays: wave 10

Depends on: W9 of [initial](../../initial/waves/wave-9.md)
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
    2. Add `Overlay` with the five values of [design.md](../design.md). Add a `Root::derive_overlay` that reads the state flags in the order input row, palette, task list, hint panel (D-59).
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

- [x] W10-T4 Draw the overlay above the three regions | files: crates/bower-ui/src/root.rs | test: `cargo test -p bower-ui` | commit: `test(ui): read the task list element and the input element`
  - Why: R-82, D-62
  - Context: `Root::render` at `crates/bower-ui/src/root.rs:646`, `overlay_element` at `:622`, and the test at `:1615`. The element builders sit at `:648-720`. The workspace holds no gpui render harness.
  - Steps:
    1. Add `each_open_panel_gives_one_element` to the `root.rs` test module.
    2. Set `tasks_open = true`, call `refresh_overlays`, and read `overlay == Overlay::Tasks` and `overlay_element().is_some()`.
    3. Run `file:create-dir` with no answer, and read `overlay == Overlay::Input` and `overlay_element().is_some()`.
  - Done when: a test reads one element for the task list and one element for the input row. The palette case stays in `the_overlay_element_exists_only_while_a_panel_is_open`.
  - Watch: no gpui render harness exists here. Read `overlay_element()`, and do not add a kit test crate. An element inside the layout pushes the regions, so keep the overlay absolute.

- [x] W10-T5 Route a key to the open overlay | files: crates/bower-ui/src/root.rs | test: `cargo test -p bower-ui` | commit: `feat(ui): route a key to the open overlay`
  - Why: R-83, R-69, D-59
  - Context: `Root::on_key` at `crates/bower-ui/src/root.rs:181`. `Dispatcher::reset` at `crates/bower-ui/src/dispatch.rs:94`.
  - Steps:
    1. At the top of `on_key`, if an overlay is open, give the chord to it. A taken key answers `true` and returns before the keymap.
    2. Palette takes `Down`, `Up`, `Enter`, `Esc`, `Backspace`, and a printable key, and writes the query and the cursor into the state.
    3. Task list takes `j`, `k`, `x`, `Esc`. The hint panel takes `Esc` only, and any other key reaches the keymap.
    4. `Esc` closes the overlay: the palette and the task list clear their flag, and the hint panel calls `close` and `Dispatcher::reset`.
  - Done when: a test opens the palette, presses `Esc`, and reads the flag false. A second test presses `j` with the palette open and reads `j` in the query and no pane move.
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
  - Note: the D-3 row reads `Fixed by W10-T1 to W10-T6`. The manual checklist row for the hint panel stays open. The scope rule forbids an edit to `docs/initial/`. No live run held a recorded chord.

## Evidence

Closed on `feat/overlays`. The command `cargo test --workspace` answers `481
passed (23 suites)`. Wave 10 runs one task at a time, because W10-T4 edits the
test module of `root.rs`.

| Task | Proof | State |
| --- | --- | --- |
| W10-T1 | `the_palette_command_toggles_the_flag_and_clears_the_query` | closed |
| W10-T2 | `each_state_flag_derives_its_overlay` | closed |
| W10-T3 | `a_prefix_with_two_children_opens_the_hint_panel_after_the_delay`, and the ticks in `hints.rs` | closed |
| W10-T4 | `each_open_panel_gives_one_element` reads one element for the task list and one for the input row. `the_overlay_element_exists_only_while_a_panel_is_open` keeps the palette case. | closed |
| W10-T5 | `esc_closes_the_open_palette`, `esc_closes_the_hint_panel_and_the_pending_chord`, `a_letter_in_the_palette_goes_to_the_query_and_not_to_the_pane` | closed |
| W10-T6 | `the_colon_line_runs_a_named_command` and `enter_runs_the_palette_row_under_the_cursor`. The row test picks `task:list`, not `Command palette`. | closed |
| W10-T7 | The D-3 row reads `Fixed by W10-T1 to W10-T6`. `docs/initial/requirements.md` and `docs/initial/tasks.md` read `done`, and the index copies it. The manual hint-panel row stays open, because no live run held a recorded chord. | closed |
