# overlays: design

The window draws one overlay above the three regions. A command writes a state
flag, and the root paints it. The IDs and the section number continue
`docs/initial/design.md` (C-11).

## Current state

- `crates/bower-ui/src/hints.rs`: `HintPanel` holds the pending chord, the
  delay, the elapsed time, and up to ten rows. `is_open` needs the delay and
  two children. `MAX_ROWS` is ten.
- `crates/bower-ui/src/palette.rs`: `Palette` holds the query, the cursor, and
  the rows. `parse_line` reads a `:` line. The element draws every row.
- `crates/bower-ui/src/tasks.rs`: `TaskPanel` turns `TaskView` into rows.
- `crates/bower-ui/src/input.rs`: `InputRow` and `from_spec` describe one row.
  `Root` does not call them.
- `crates/bower-core/src/state.rs`: `palette_open`, `palette_query`,
  `palette_cursor`, `tasks_open`, and `task_cursor`.
- `crates/bower-core/src/command.rs`: `Answer` holds a prompt and a text.
  `CmdCtx::ask` returns the answer that matches its prompt.
- `crates/bower-core/src/commands.rs`: `AppPalette` toggles `palette_open`.
  `TaskList` toggles `tasks_open`. Neither command reads the other flag.
- The catalog holds 75 ids. Wave 12 adds `app:command-line`, so the table and
  the registry hold 76 after that wave.
- `crates/bower-ui/src/root.rs`: `Root` holds the four models, the time of the
  prefix press, the open input spec, the typed text, and the command id.
- `crates/bower-core/src/catalog.rs`: `CatalogCommand` answers `<id> lands in
  a later wave`, and 12 rows are stubs. `drag:cancel` holds a real command
  that `full_registry` never registers.
- `crates/bower-config/src/defaults.rs`: `KEYMAP_TEXT` holds the shipped
  chords. `[mgr]` holds `C-w v`, `C-w s`, `C-w c`, and `C-w f`. The plain `p`
  key is free.
- `crates/bower-core/src/layout.rs`: `Tab::split` and `Tab::close` exist. No
  swap exists, and `Tab::root` holds at most one split (D-9).
- `crates/bower-ui/src/sidebar.rs`: one flat list of places, with no heading.
- `crates/bower-ui/src/root.rs`: `region()` puts a left border on all three
  regions. `palette_element` anchors the palette at left 24 and top 24. The
  main column draws one list.

## Approach

1. `app:palette` and `task:list` toggle a state flag
   (`crates/bower-core/src/commands.rs`). A command never touches a view.
2. `Root::refresh_overlays` rebuilds the palette from the query and the cursor,
   the task panel from `tasks.snapshot()`, and the hint rows from the live
   keymap. It runs at the end of `rebuild_views` and after each overlay key.
3. `Root::derive_overlay` reads one overlay in a fixed order: input row,
   palette, task list, hint panel (D-59).
4. `Root::on_key` gives the key to `overlay_key` first. A handler answers
   `None` for a key that it does not use, so the keymap still sees that key
   (AG-7).
5. `Step::Prefix` starts the hint timer. `walk_hint` adds one frame step and
   asks for the next frame while `hint_walking` holds (D-60).
6. `run_command` answers the outcome. `Outcome::NeedsInput` stores the spec and
   the command id, and the input row draws.
7. `Enter` builds `Answer { prompt, text }` and runs the command again. A `:`
   line gives its arguments as the answer text (R-84, R-85).
8. `app:command-line` sets `palette_open` and sets the query to `:`
   (`crates/bower-core/src/commands.rs`). The catalog holds its row and the
   chord `:` (`crates/bower-core/src/catalog.rs`).
9. `Palette` holds `first`, and `window` returns ten rows from `first`.
   `Root::refresh_overlays` moves `first` after each key, so the cursor row
   stays inside the window (`crates/bower-ui/src/palette.rs`, `root.rs`).
10. `AppPalette::run`, `AppCommandLine::run`, and `TaskList::run` clear the
    other panel flags, so the state holds one open panel (R-88).
11. `Command::is_ready` defaults to `true`, and `CatalogCommand` answers
    `false`. `palette::rows` drops a command that is not ready
    (`crates/bower-core/src/command.rs`, `catalog.rs`,
    `crates/bower-ui/src/palette.rs`).
12. `Command::in_palette` hides the Navigate and Select groups and the
    `focus:` ids. `palette::rows` drops those rows too (R-91).
13. `palette_element` wraps the panel in a full-window absolute container that
    centers it. The panel keeps its 55% width and its ten-row window (R-89).
14. `Tab::swap_panes` swaps the two child boxes of the split, and `PaneSwap`
    runs it. The command holds the id `pane:swap` and the chord `Ctrl+w z`
    (`crates/bower-core/src/layout.rs`, `commands.rs`, `lib.rs`).
15. The four pane commands hold `Ctrl+w p q`, `Ctrl+w p s`, `Ctrl+w p v`,
    and `Ctrl+w p x` as their `default_keys`. `Ctrl+w` holds the child `p`, and
    `p` holds four children, so the hint timer opens each layer in turn. A
    row for a child with no command reads its group name, so `p` reads `Pane`
    (`crates/bower-config/src/defaults.rs`, `crates/bower-ui/src/hints.rs`,
    R-92, D-72).
16. `Root::rebuild_list` builds a second list for the other pane, and
    `main_column` draws both lists at the split axis and ratio. `split_pane`
    reads the new pane directory, so the new pane holds the same rows and the
    same sort (R-11).
17. `region()` takes a left-edge flag. The sidebar draws none, and the preview
    keeps one. The sidebar draws a `Favorites` heading before its favorite
    rows (`crates/bower-ui/src/root.rs`, `sidebar.rs`, R-7).

## Data and interfaces

```rust
// crates/bower-ui/src/root.rs
pub enum Overlay {
    None,
    Palette,
    Tasks,
    Hints,
    Input,
}

// crates/bower-core/src/state.rs
pub struct AppState {
    // ...
    pub palette_open: bool,
    pub palette_query: String,
    pub palette_cursor: usize,
    pub tasks_open: bool,
    pub task_cursor: usize,
}

// crates/bower-core/src/command.rs
pub struct Answer {
    pub prompt: String,
    pub text: String,
}

impl CmdCtx<'_> {
    /// The answer to `prompt`, or the request for the row.
    pub fn ask(&self, prompt: &str, initial: &str) -> Result<String, Outcome>;
}

// crates/bower-ui/src/palette.rs
pub const PALETTE_ROWS: usize = 10;

impl Palette {
    pub first: usize,
    /// The rows to draw, from `first`, capped at `PALETTE_ROWS`.
    pub fn window(&self) -> &[PaletteRow];
    /// Move `first`, so the cursor row stays inside the window.
    fn follow(&mut self);
}

// crates/bower-core/src/catalog.rs (D-29)
row("app:command-line", "Command line", Group::App, "mgr", &[":"], "R-86");

// crates/bower-core/src/command.rs (R-90, R-91)
impl Command for ... {
    fn is_ready(&self) -> bool { true }
    fn in_palette(&self) -> bool {
        !matches!(self.group(), Group::Navigate | Group::Select)
            && !self.id().as_str().starts_with("focus:")
    }
}

// crates/bower-core/src/layout.rs (R-93)
impl Tab {
    pub fn swap_panes(&mut self) -> bool;
}

// crates/bower-config/src/defaults.rs, [mgr] (R-92, C-12)
"C-w z" = "pane:swap"
"p q"   = "pane:close"
"p s"   = "view:split-h"
"p v"   = "view:split-v"
"p x"   = "pane:swap"
```

## Edge cases and errors

| Case | Behaviour | Serves |
| --- | --- | --- |
| A prefix with one child | No panel, because `is_open` needs two rows | R-82 |
| `Esc` with an overlay open | The overlay closes, and the keymap runs nothing | R-83 |
| `Esc` with no overlay | The keymap runs `input:cancel` | R-83 |
| A palette query with no match | No row draws, and `Enter` runs no command | R-84 |
| A task list with no task | One empty panel, and the keys stay | R-82 |
| A command that asks twice | `Answer` matches the prompt, so each question reads its own answer | R-85 |
| A `:` line that names no command | One error notice, and no panic | R-84 |
| A command that runs without an ask | The `:` text is dropped and the views rebuild | R-84 |
| The delay passes with one child | The frame walk stops after `hint_delay` plus 250 ms | N-11 |
| An empty query with 75 commands | The palette draws ten rows from `first`, and `first` follows the cursor | R-87 |
| The cursor on row 10 and `Down` | The cursor moves to row 11, and `first` moves to 2 | R-87 |
| The cursor on the last row and `Down` | The cursor wraps to row 1, and `first` returns to 0 | R-87 |
| The task list open and `app:palette` | The palette opens and `tasks_open` becomes false | R-88 |
| The task list open and `app:command-line` | The command line opens and `tasks_open` becomes false | R-86, R-88 |
| The input row open and `app:palette` | The input row stays drawn, because it holds the top place (D-59) | R-82, R-88 |
| A confirm row with the initial `yes` | The text field holds `yes`, and `Enter` sends `yes` | R-85 |
| `:` pressed with a pane focus | The command line opens, and the pending chord clears | R-86 |
| A `:` line that names a stub | One rejected notice, and no panic | A-3, AG-8 |
| A query that matches only stubs | No row draws, and `Enter` runs no command | R-90 |
| An empty query with 43 rows | Ten rows draw, and `first` follows the cursor (R-87) | R-89, R-91 |
| A tab with one pane and `p x` | `the tab holds one pane`, and the tree stays | R-93 |
| `p` with a sidebar focus | The sidebar section holds no `p` chord, so the key is a miss | R-92 |

## Decisions

| ID | Decision | Reason |
| --- | --- | --- |
| D-59 | `Root` derives one overlay from the state flags, in the order input row, palette, task list, hint panel. A command writes a flag and never touches a view. | Three independent overlay fields need a priority rule for keys and for drawing. A wrong rule fails quietly (R-82, R-83). |
| D-60 | The hint timer reads `Window::on_next_frame` between the prefix press and the open frame, and the panel stores a start instant. | The delay is 300 ms, and the app holds no async runtime for it. A frame tick stops when the prefix clears (N-11). A spawn with a sleep needs a cancel path for each new prefix. |
| D-61 | `CmdCtx` gains one `answer: Option<&Answer>` field, and one `ask` helper returns `NeedsInput` when no answer holds the prompt. | Ten call sites ask for text, and one field serves the typed row and the confirm row (R-70, R-27). The prompt in `Answer` tells the two apart. |
| D-62 | One absolute element per overlay, built from the plain data of its module. The app uses no kit modal. | The four models hold plain data, and a kit modal brings its own focus and dismiss rules (R-82). |
| D-63 | The palette and the task list read the state on each rebuild, and the hint panel reads the keymap on each open. | A command writes a flag, and `rebuild_views` paints it (D-59). The hint panel reads the live keymap at draw time (R-68). |
| D-64 | A new command `app:command-line` holds the chord `:`, and it writes the query `:` on open. | D-29 gives one registry row for each chord, and `app:palette` keeps an empty query. The alternative, one command with two chords, needs a second keymap section for one flag (R-86). |
| D-65 | `Palette` holds `first`, and the element draws a window of ten rows from `first`. | The registry holds 75 commands, so the full list is taller than a window. A drawn row that no one sees can run on `Enter` (R-87, R-84). The rejected option, a kit scroll area, adds a second builder to the view (D-62). |
| D-66 | A panel command clears the other panel flags. | Two flags stay true today, and `Esc` reveals the hidden panel. One place holds the rule (R-88). The rejected option, one enum field, needs a rewrite of the two commands and the tests that read the flags. |
| D-67 | `Root` stores `InputSpec` and `input_text`, and not `InputRow`. | The text field holds the initial answer, so `Enter` sends an answer with no click row. `InputRow`, `from_spec`, and `to_outcome` keep their unit tests and wait for a click row (R-85). |
| D-68 | `Command::is_ready` holds the fact, with a default of `true`. | A command that forgets the method stays visible, so a miss shows a row and hides none (R-90). |
| D-69 | The ready filter sits in `palette::rows`, not in `full_registry`. | The `:` line and the keymap still reach a stub, and the stub answers one notice (R-90, A-3). |
| D-70 | A full-window flex container centers the panel, and the panel keeps 55%. | The overlay element holds a zero anchor today, so one wrapper gives the center. |
| D-71 | `Command::in_palette` hides Navigate, Select, and the `focus:` ids. | `focus:next` holds the View group in the table, so a group test alone keeps it (R-91). |
| D-72 | The chords are the command defaults under `Ctrl+w p`, and the panel names a group row from `GROUP_TITLES`. | A nested which-key layer needs one row for the group and one for each leaf. The command table stays the source of the chords (R-92, C-12). |
| D-73 | `Tab::swap_panes` swaps the two child boxes. | Each pane keeps its own state, and the focus stays on its pane (R-93). |
| D-74 | The hint panel centers in the window, and it is no longer anchored at the bottom left. | The user asked for the menu in the middle, and the bottom-left anchor left wasted space (R-67). |
| D-75 | `split_pane` reads the new pane directory and applies the sort and the hidden flag of the copied pane. | An empty second pane looks like a failed split, and it ignores R-32 and R-35 (R-11). |
| D-76 | The tab commands hold `Ctrl+w t n`, `Ctrl+w t q`, and `Ctrl+w t Q`, and `tab:close-others` is new. | The pane group sets the pattern for a nested which-key group (R-92, R-94). |
| D-77 | `app:terminal` moves to `<leader>t`. | The `Ctrl+w t` node needs its children, and one chord cannot both run a command and wait for a child (R-94). |
| D-78 | `TabClose` rejects the last tab, `TabNew` reads the new pane, and the hint panel dims a row that cannot run, through `menu::tab_ready`. | One rule serves the context menu and the which-key layer, and a new tab draws real rows (R-95). |

## Testing

| Requirement | How it is proven | Command or check |
| --- | --- | --- |
| R-82 | A unit test derives the overlay from each flag. The palette element holds a view test. The task list and the input row hold none. | `cargo test -p bower-ui` |
| R-83 | A unit test gives `Esc` to each overlay and to a closed window. | `cargo test -p bower-ui` |
| R-84 | A unit test runs `Enter` on a row and on a `:` line. | `cargo test -p bower-ui` |
| R-85 | A unit test answers a create command and reads the new entry on a test tree. | `cargo test -p bower-ui`, `cargo test -p bower-core` |
| R-86 | A test reads the catalog row, the chord, and the query after the command runs. | `cargo test -p bower-core` |
| R-87 | A test fills the palette with 75 rows, moves the cursor past row 10, and reads `first` and `window`. | `cargo test -p bower-ui` |
| R-88 | A test opens the task list, runs `app:palette`, and reads both flags. | `cargo test -p bower-core` |
| N-11 | A unit test ticks the hint panel past `hint_delay` and reads `is_open`. | `cargo test -p bower-ui` |
| R-89 | The palette element draws, and a live window draws it in the center | `cargo test -p bower-ui`, M-1 |
| R-90 | A unit test reads the palette rows of the full registry and finds no stub id | `cargo test -p bower-ui` |
| R-91 | A unit test reads the palette rows and finds no motion id | `cargo test -p bower-ui` |
| R-92 | A unit test reads the four children of `Ctrl+w p`. A live run draws `p Pane` and then the four rows | `cargo test -p bower-core`, M-2 |
| R-94 | A unit test reads the three children of `Ctrl+w t`. A live run draws the three rows | `cargo test -p bower-core`, M-4 |
| R-94 | `close_others` keeps the active tab and drops the rest | `cargo test -p bower-core` |
| R-95 | A unit test rejects the last close and reads the new tab rows. A live run shows the new tab with the same rows | `cargo test -p bower-core`, M-7 |
| R-95 | A unit test reads the dim flag with one tab. A live run draws the two rows dim | `cargo test -p bower-ui`, M-6 |
| R-93 | A unit test swaps a split and reads the leaves in reverse order | `cargo test -p bower-core` |
| R-11 | A unit test presses the split chord and reads two panes and the axis. A live run reads rows in both panes | `cargo test -p bower-ui`, `cargo test -p bower-core`, M-2 |
| R-92 | A live run draws four rows for `p` | M-2 |

The N-11 clause on the layout pass holds no test. Four Done-when rows of
waves 10 and 11 hold no test today. They are W10-T4, W11-T1, W11-T2, and
W11-T3. The wave files name each missing test.

## Risks

- An overlay that swallows every key blocks the app. A handler answers `None`
  for a key that it does not use, so the keymap still sees the chord (AG-7).
- An overlay inside the layout pushes the three regions. The overlay element
  sits in a relative parent, so the regions keep their width shares.
- A frame walk that never stops costs a frame each time. It ends at the delay
  plus 250 ms (N-11).
- The hint panel keeps its cap of ten rows and holds no scroll. Row 11 and
  later stay hidden, and `docs/initial/design.md` section 18 names a scroll and
  a section column. A later wave closes both.
- A split pane with no flex parent draws an empty column. Each pane holds a
  flex column at the split share (R-11).
- The palette centering has no automated test. The workspace holds no gpui
  render harness, so M-1 stays a live check.
- `drag:cancel` holds a real command and no registry row, so the palette hides
  it. A later fix registers `DragCancel` in `full_registry` (D-29).

## Manual checks

| ID | Check | State |
| --- | --- | --- |
| M-1 | `Ctrl+Shift+P` draws the palette in the center of the window, and the three regions keep their shares | open |
| M-2 | `Ctrl+w` lists `p Pane`, `Ctrl+w p` lists four rows, and `Ctrl+w p v` draws two panes with the same rows | closed. A live run on 2026-12-13 shows all three. |
| M-3 | `Ctrl+w p x` swaps the two panes, and each keeps its rows | closed. A live run on 2026-12-13 shows the cursor pane move from the left to the right. |
| M-4 | `Ctrl+w t` draws `n New tab`, `q Close tab`, and `Q Close other tabs` | closed. A live run on 2026-12-13 shows the three rows. |
| M-5 | `Ctrl+w t Q` closes every other tab and keeps the active one | open. The key injector cannot send Shift, so the unit test is the proof. |
| M-6 | With one tab, `Ctrl+w t` draws `q` and `Q` dim | closed. A live run on 2026-12-13 shows the two grey rows. |
| M-7 | `Ctrl+w t n` opens a tab in the same directory with the same rows | closed. A live run on 2026-12-13 shows tab 2 with the rows. |
