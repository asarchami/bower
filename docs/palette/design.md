# palette: design

The change is small and touches two crates. `Command` gains one method with a
default answer. The catalog stub says it cannot run. The palette drops a row
whose command cannot run. The palette element gains a centering wrapper.

## Current state

- `crates/bower-core/src/command.rs`: `pub trait Command` holds `id`,
  `title`, `group`, `default_keys`, and `run`.
- `crates/bower-core/src/catalog.rs`: `CatalogCommand` at `:596` is the row
  without a real command, and its `run` answers
  `Outcome::rejected("<id> lands in a later wave")` at `:618`. `full_registry`
  at `:626` adds one `CatalogCommand` for each such row. Twelve rows are
  stubs. A thirteenth row, `drag:cancel`, holds a real command that
  `full_registry` never registers, so it draws the stub text too.
- `crates/bower-ui/src/palette.rs`: `rows(commands, query)` reads every
  command of the registry and keeps the matching titles.
- `crates/bower-ui/src/root.rs`: `overlay_element` at `:622` answers the open
  panel. `palette_element` at `:670` builds it, with
  `.absolute().left(24).top(24).w(relative(0.55))`, so it sits at the top-left.

## Approach

1. Add `fn is_ready(&self) -> bool { true }` to `Command`
   (`crates/bower-core/src/command.rs`). Every existing command keeps the
   default.
2. Implement `is_ready` as `false` on `CatalogCommand`
   (`crates/bower-core/src/catalog.rs`).
3. Keep a command in `rows` only when `command.is_ready()` and
   `command.in_palette()` (`crates/bower-ui/src/palette.rs`).
4. Wrap the palette panel in a full-window flex container that centers its
   child (`crates/bower-ui/src/root.rs`). The panel keeps its 55% width and
   its ten-row window.

The `:` line reads the registry directly, so it still reaches a stub. The
palette alone hides the row.

## Data and interfaces

```rust
// crates/bower-core/src/command.rs
pub trait Command: Send + Sync {
    // ...
    /// True when the command can run today (R-90).
    ///
    /// A catalog stub answers false, so the palette draws no dead row.
    fn is_ready(&self) -> bool {
        true
    }
    /// True when the palette lists this command (R-91).
    fn in_palette(&self) -> bool {
        !matches!(self.group(), Group::Navigate | Group::Select)
            && !self.id().as_str().starts_with("focus:")
    }
}

// crates/bower-ui/src/root.rs
fn palette_element(&self) -> Div {
    // A full-window container centers the panel (R-89).
    div()
        .absolute()
        .top(px(0.0))
        .left(px(0.0))
        .w_full()
        .h_full()
        .flex()
        .items_center()
        .justify_center()
        .child(panel)
}
```

## Edge cases and errors

| Case | Behaviour | Serves |
| --- | --- | --- |
| A `:` line that names a stub | One rejected notice, and no panic | A-3, AG-8 |
| A query that matches only stubs | No row draws, and `Enter` runs no command | R-90 |
| No ready command at all | One empty panel, and the keys stay | R-89 |
| An empty query with 42 rows | Ten rows draw, and `first` follows the cursor | R-87, R-90 |

## Decisions

| ID | Decision | Why | Rejected | Serves |
| --- | --- | --- | --- | --- |
| D-68 | `Command::is_ready` holds the fact, with a default of `true`. | A command that forgets the method stays visible, so a miss shows a row and hides none. | A marker on the catalog row needs a second source beside the trait. | R-90 |
| D-69 | The filter sits in `palette::rows`, not in `full_registry`. | The `:` line and the keymap still reach a stub, and the stub answers one notice. | A filtered registry hides a typo in a script. | R-90, A-3 |
| D-70 | A full-window flex container centers the panel, and the panel keeps 55%. | The overlay element holds a zero anchor today, so one wrapper gives the center. | A computed left offset needs the window width at draw time. | R-89 |
| D-71 | `Command::in_palette` hides the Navigate and Select groups and the `focus:` ids. | One method holds the rule, and a new command joins a group and no list. | A group test alone keeps `focus:next`, which holds the View group. | R-91 |

## Testing

| Requirement | How it is proven | Command or check |
| --- | --- | --- |
| R-89 | The palette element draws, and the palette is centered in a live window | `cargo test -p bower-ui`, manual check |
| R-90 | A unit test reads the palette rows of the full registry and finds no stub id | `cargo test -p bower-ui` |
| R-91 | A unit test reads the palette rows and finds no motion id | `cargo test -p bower-ui` |
| N-12 | The overlay draws in the same frame as the state change | manual check |

## Risks

| Risk | Mitigation |
| --- | --- |
| A new command reports ready by default | The failure shows an extra row, and no working row disappears (AG-8). |
| A future stub forgets `is_ready` | The stub answers a rejected notice on `Enter`, as today. |
| `drag:cancel` holds a real command and no registry row | The palette hides it, as it hides a stub. A later fix registers `DragCancel` in `full_registry` (D-29). |

## Manual checks

The centering holds no automated test, because the workspace holds no gpui
render harness.

| ID | Check | State |
| --- | --- | --- |
| M-1 | `Ctrl+Shift+P` draws the palette in the center of the window, and the three regions keep their shares | open |
