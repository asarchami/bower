# overlays: wave 13

Depends on: W12. The rule of R-88 reads the command from wave 12.
Delivers: the palette keeps the cursor in view over 75 rows (R-87).
It also keeps one panel flag open at a time (R-88).
Shared interfaces: [design.md](../design.md) D-65 and D-66, and the `Palette`
type.

- [x] W13-T1 Keep the palette cursor in view | files: crates/bower-ui/src/palette.rs, crates/bower-ui/src/root.rs | test: `cargo test -p bower-ui` | commit: `feat(ui): keep the palette cursor in view`
  - Why: R-87, R-84, D-65
  - Context: `Palette` at `crates/bower-ui/src/palette.rs:122`, and its `new`, `set_query`, `down`, and `up`. The element is `palette_element` at `crates/bower-ui/src/root.rs:672`. The cursor copy is in `refresh_overlays` at `:425`.
  - Steps:
    1. Add `pub const PALETTE_ROWS: usize = 10;` and `pub first: usize` to `Palette`. Start `first` at 0.
    2. Add `fn follow(&mut self)`. Set `first = cursor` when `cursor < first`. Set `first = cursor + 1 - PALETTE_ROWS` when `cursor >= first + PALETTE_ROWS`.
    3. Call `follow` at the end of `set_query`, `down`, and `up`.
    4. Add `pub fn window(&self) -> &[PaletteRow]` for the rows from `first`, capped at `PALETTE_ROWS`.
    5. Draw `self.palette.window()` in `palette_element`, and compare `self.palette.first + index` with the cursor.
  - Done when: a test fills 75 rows, presses `Down` 11 times, and reads `first == 2` and `window().len() == 10`. The test also reads `selected()` on the cursor row. A test with the cursor on the last row and `Down` reads `first == 0` and `cursor == 0`.
  - Watch: `refresh_overlays` clamps `palette_cursor` after `set_query`. Run `follow` after that clamp, or the window keeps the old `first`.

- [x] W13-T2 Clear the other panel flag on open | files: crates/bower-core/src/commands.rs | test: `cargo test -p bower-core` | commit: `feat(core): clear the other panel flag on open`
  - Why: R-88, D-66
  - Context: `TaskList::run` at `crates/bower-core/src/commands.rs:76`, and `AppPalette::run` at `:1129`. `AppCommandLine::run` comes from wave 12.
  - Steps:
    1. In `AppPalette::run`, set `tasks_open = false` only on the branch that opens the palette.
    2. In `TaskList::run`, set `palette_open = false`, clear `palette_query`, and reset `palette_cursor` to 0 only on the branch that opens the list.
    3. Keep the `AppCommandLine::run` clear from wave 12.
  - Done when: a test sets `tasks_open` true, runs `app:palette`, and reads `tasks_open` false and `palette_open` true. A second test sets `palette_open` true with the query `tab`, runs `task:list`, and reads `palette_open` false, an empty query, and cursor 0.
  - Watch: the branch that closes a panel must leave the other flag alone, or `Esc` also closes the other panel (R-83).

## Evidence

Closed on `feat/overlays`. The command `cargo test --workspace` answers `492
passed (23 suites)`.

| Task | Proof | State |
| --- | --- | --- |
| W13-T1 | `the_window_follows_the_cursor_down`, `the_window_returns_to_the_first_row_on_a_wrap`, `the_window_never_holds_more_than_the_visible_rows` | closed |
| W13-T2 | `the_palette_command_closes_the_task_list`, `the_task_list_command_closes_the_palette` | closed |

## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| W13-T1 | Made `Palette::follow` public, so `Root::refresh_overlays` runs it after the cursor clamp. | The clamp runs after `set_query`, so a private call inside `set_query` leaves the old `first` in place (R-87). |
