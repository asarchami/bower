# pane-menu: design

Two small changes. `Tab` gains a swap, and `pane:swap` joins the registry. The
shipped keymap gains a `p` layer. The hint panel already draws a layer, so the
view needs no new code.

## Current state

- `crates/bower-config/src/defaults.rs`: `KEYMAP_TEXT` holds the shipped
  chords. `[mgr]` holds `C-w v`, `C-w s`, `C-w c`, and `C-w f`. The plain `p`
  key is free.
- `crates/bower-core/src/layout.rs`: `Tab { root: Node, panes, focus }`, and
  `Node::Split { axis, ratio, first, second }`. `Tab::split` and `Tab::close`
  exist. No swap exists.
- `crates/bower-core/src/commands.rs`: `SplitV`, `SplitH`, and `PaneClose`.
- `crates/bower-core/src/lib.rs`: `nav_commands()` holds the pane commands.
- `crates/bower-core/src/catalog.rs`: one row for each command. A test reads
  `docs/initial/design.md` section 9.1 and fails on a missing row.
- `crates/bower-ui/src/hints.rs`: `HintPanel` lists the children of a prefix.
  The root walks the timer and draws the panel (N-11, D-60).

## Approach

1. Add `Tab::swap_panes`: swap the two `Box<Node>` children of the split
   (`crates/bower-core/src/layout.rs`).
2. Add the `PaneSwap` command with the id `pane:swap`, the title `Swap panes`,
   the group `View`, and the chord `Ctrl+w z`
   (`crates/bower-core/src/commands.rs`).
3. Add it to `nav_commands()` (`crates/bower-core/src/lib.rs`).
4. Add the catalog row and the section 9.1 row (`catalog.rs`,
   `docs/initial/design.md`).
5. Add the `p` chords to `KEYMAP_TEXT`: `p q`, `p s`, `p v`, `p x`
   (`crates/bower-config/src/defaults.rs`).
6. The trie gives `p` four children, so the root starts the hint timer on the
   `p` step. The panel lists the four rows with no new view code.

## Data and interfaces

```rust
// crates/bower-core/src/layout.rs
impl Tab {
    /// Swap the two panes of the tab (R-93).
    pub fn swap_panes(&mut self) -> bool;
}

// crates/bower-config/src/defaults.rs  ([mgr] rows)
"C-w z" = "pane:swap"
"p q"   = "pane:close"
"p s"   = "view:split-h"
"p v"   = "view:split-v"
"p x"   = "pane:swap"
```

## Edge cases and errors

| Case | Behaviour | Serves |
| --- | --- | --- |
| A tab with one pane | `pane:swap` reports `the tab holds one pane`, and the tree stays | R-93 |
| A tab with no active tab | `pane:swap` reports `the tab is gone` | R-93 |
| `p` pressed with a sidebar focus | The sidebar section holds no `p` chord, so the key is a miss | R-92 |
| `p` then an unused key | The layer clears and the keymap takes the key (AG-7) | R-92 |
| `Ctrl+w v` still pressed | The old chord still splits | A-5 |

## Decisions

| ID | Decision | Why | Rejected | Serves |
| --- | --- | --- | --- | --- |
| D-72 | The `p` chords live in `KEYMAP_TEXT`, not in `default_keys`. | The command table keeps its rows, and the shipped keymap holds the layer. | A `default_keys` edit rewrites three table rows for one layer. | R-92, C-14 |
| D-73 | `Tab::swap_panes` swaps the two child boxes. | Each pane keeps its own state, and the focus stays on its pane. | A move of the panes in the map loses no state, but the draw order follows the tree. | R-93 |

## Testing

| Requirement | How it is proven | Command or check |
| --- | --- | --- |
| R-92 | A unit test reads the shipped keymap and finds the four `p` rows | `cargo test -p bower-config` |
| R-93 | A unit test swaps a split and reads the leaves in reverse order | `cargo test -p bower-core` |
| R-93 | A second test reads one pane and the notice | `cargo test -p bower-core` |
| N-13 | The hint panel timer holds a test (W10-T3). The layer itself needs a live check | `cargo test -p bower-ui`, M-2 |

## Risks

| Risk | Mitigation |
| --- | --- |
| A `p` chord shadows a typed command in `[mgr]` | The keymap conflict check rejects a duplicate chord. `p` was free. |
| A split draws two lists with no render test | The view test reads the split plan, and M-2 checks the window. |

## Manual checks

| ID | Check | State |
| --- | --- | --- |
| M-2 | `p` opens the layer, and `p v` draws two panes side by side | open |
| M-3 | `p x` swaps the two panes, and each keeps its rows | open |
