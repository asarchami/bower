# overlays: design

The window draws one overlay above the three regions. A command writes a state
flag, and the root paints it. The IDs and the section number continue
`docs/initial/design.md` (C-11).

## Current state

- `crates/bower-ui/src/hints.rs`: `HintPanel` holds the pending chord, the
  delay, the elapsed time, and up to ten rows. `is_open` needs the delay and
  two children.
- `crates/bower-ui/src/palette.rs`: `Palette` holds the query, the cursor, and
  the rows. `parse_line` reads a `:` line.
- `crates/bower-ui/src/tasks.rs`: `TaskPanel` turns `TaskView` into rows.
- `crates/bower-ui/src/input.rs`: `InputRow` and `from_spec` describe one row.
- `crates/bower-core/src/state.rs`: `palette_open`, `palette_query`,
  `palette_cursor`, `tasks_open`, and `task_cursor`.
- `crates/bower-core/src/command.rs`: `Answer` holds a prompt and a text.
  `CmdCtx::ask` returns the answer that matches its prompt.
- `crates/bower-ui/src/root.rs`: `Root` holds the four models, the time of the
  prefix press, and the open input row.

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
   (AG-2).
5. `Step::Prefix` starts the hint timer. `walk_hint` adds one frame step and
   asks for the next frame while `hint_walking` holds (D-60).
6. `run_command` answers the outcome. `Outcome::NeedsInput` stores the spec and
   the command id, and the input row draws.
7. `Enter` builds `Answer { prompt, text }` and runs the command again. A `:`
   line gives its arguments as the answer text (R-84, R-85).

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

## Decisions

| ID | Decision | Reason |
| --- | --- | --- |
| D-59 | `Root` derives one overlay from the state flags, in the order input row, palette, task list, hint panel. A command writes a flag and never touches a view. | Three independent overlay fields need a priority rule for keys and for drawing. A wrong rule fails quietly (R-82, R-83). |
| D-60 | The hint timer reads `Window::on_next_frame` between the prefix press and the open frame, and the panel stores a start instant. | The delay is 300 ms, and the app holds no async runtime for it. A frame tick stops when the prefix clears (N-11). A spawn with a sleep needs a cancel path for each new prefix. |
| D-61 | `CmdCtx` gains one `answer: Option<&Answer>` field, and one `ask` helper returns `NeedsInput` when no answer holds the prompt. | Ten call sites ask for text, and one field serves the typed row and the confirm row (R-70, R-27). The prompt in `Answer` tells the two apart. |
| D-62 | One absolute element per overlay, built from the plain data of its module. The app uses no kit modal. | The four models hold plain data, and a kit modal brings its own focus and dismiss rules (R-82). |
| D-63 | The palette and the task list read the state on each rebuild, and the hint panel reads the keymap on each open. | A command writes a flag, and `rebuild_views` paints it (D-59). The hint panel reads the live keymap at draw time (R-68). |

## Testing

| Requirement | How it is proven | Command or check |
| --- | --- | --- |
| R-82 | A unit test derives the overlay from each flag. A view test checks one element per open panel. | `cargo test -p bower-ui` |
| R-83 | A unit test gives `Esc` to each overlay and to a closed window. | `cargo test -p bower-ui` |
| R-84 | A unit test runs `Enter` on a row and on a `:` line. | `cargo test -p bower-ui` |
| R-85 | A unit test answers a create command and reads the new entry on a test tree. | `cargo test -p bower-ui`, `cargo test -p bower-core` |
| N-11 | A unit test ticks the hint panel past `hint_delay` and reads `is_open`. | `cargo test -p bower-ui` |

## Risks

- An overlay that swallows every key blocks the app. A handler answers `None`
  for a key that it does not use, so the keymap still sees the chord (AG-2).
- An overlay inside the layout pushes the three regions. The overlay element
  sits in a relative parent, so the regions keep their width shares.
- A frame walk that never stops costs a frame each time. It ends at the delay
  plus 250 ms (N-11).
