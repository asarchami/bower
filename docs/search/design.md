# search: design

This feature wires the existing search and find seams into two surfaces. A
small top dialog filters the loaded directory listing. A large centered modal
scans files below the focused directory and filters them while the user types.
The change adds command implementations, UI state, two modal elements, and
tests.

## Current state

- `crates/bower-core/src/search.rs` holds `score`, `search_entries`,
  `filter_rows`, and `SearchState`. `SearchState` keeps a generation key and
  drops stale results. The scorer handles substring and fuzzy matches.
- `crates/bower-fs/src/find.rs` holds `Engine`, `argv`, `parse_line`,
  `walk_rows`, `RowStream`, and `spawn`. It matches a pattern in `fd`, `rg`,
  or a `walkdir` fallback. `[search]` holds `recursive_engine` and
  `max_depth`.
- `crates/bower-ui/src/search.rs` holds `ResultRow` and `ResultList` with a
  100,000 row cap. It contains no modal view, worker, or key path.
- `crates/bower-core/src/catalog.rs` holds `find:current` and
  `find:recursive` rows. The registry fills both with `CatalogCommand` stubs,
  so `is_ready` is false and the palette hides them.
- `crates/bower-config/src/defaults.rs` binds `<leader>f` to `find:current`
  and `<leader>/` to `find:recursive`. No key uses `/`.
- `crates/bower-ui/src/root/overlay.rs`, `root/keys.rs`, and `root/mod.rs`
  own the overlay enum, panel drawing, input keys, and root state. Existing
  overlays close on a backdrop click and stop pointer propagation inside the
  panel. `Overlay` is one value at a time.
- `crates/bower-ui/src/root/commands.rs::run_command` runs a command for
  keys, the palette, and context-menu rows. `root/keys.rs::apply_step` also
  opens a view directly for `input:context-menu`.
- The project `AGENTS.md` mouse parity rule applies to every new surface.

## Approach

1. **Commands and keys.** Add `commands/search_cmds.rs` with `FindCurrent`
   and `FindRecursive`. Wire both commands into the registry, catalog chords,
   palette, and keymap. Bind `/` and `<leader>f` to `find:current`, and keep
   `<leader>/` for `find:recursive`. Route both ids in `Root::run_command` to
   one search open path (R-201, R-208, R-216).

2. **Matcher.** Extend `bower-core/src/search.rs` with `NameQuery` and
   `match_name`. A plain query uses the current fuzzy scorer.
   A query with `*` or `%` compiles to wildcard tokens and matches the whole
   name case-insensitively. `*` matches zero or more characters. `%` matches
   one character (R-203, R-204, C-37).

3. **Current dialog state.** Add `SearchUi` and `SearchSession` to
   `root/mod.rs` or a new `root/search.rs`. The state holds the query,
   generation, matches, cursor, hover, and worker channel. A worker filters
   `pane.listing.entries`. Each edit sends a new generation and stale replies
   drop (R-203, N-40).

4. **Current dialog view.** Add `Overlay::CurrentSearch` to
   `root/overlay.rs`. Draw one translucent line at the top center with the
   text field, `OK`, and `Select all`. Use `palette.bg` near alpha `0.92` and
   the existing border token. Stop pointer propagation on the panel and use
   the shared backdrop close handler. Buttons gain hover colour (R-201,
   R-202, R-214, N-42).

5. **Current keys and marks.** Route search overlay keys before the keymap.
   Accept printable characters, `Backspace`, `Esc`, `Enter`, and `Ctrl+Enter`.
   `Enter` and `OK` share one confirm method. `Ctrl+Enter` and `Select all`
   share one select-all method (R-202, R-205, R-207).

6. **Current confirm and traversal.** With matches, confirm closes the dialog
   and moves the cursor to the first ranked match. It keeps the marks.
   Select-all replaces the marks with every match and moves to the first
   match. Empty results do nothing. Confirm keeps a `SearchSession` for `n`
   and `p` traversal (R-205 to R-207, A-82 to A-84).

7. **Traversal lifetime.** During a `SearchSession`, `n` moves to the next
   match and `p` moves to the previous match with wrap. Any other key ends the
   session and runs its normal path. A pane, tab, or listing change ends the
   session (R-206, A-83).

8. **Recursive scan seam.** Add a raw file-listing mode to
   `bower-fs/src/find.rs`. The `fd` mode runs with `--type f`, `--hidden`,
   and `--max-depth`, while `rg` keeps `--files`, `--hidden`, and
   `--max-depth`. A `walkdir` fallback filters to files. A worker sends
   512-row chunks and enforces `max_depth` and the 100,000 row cap. Escape
   cancels the child (R-209, R-210, N-41, C-38).

9. **Recursive modal state.** Add a large centered modal with a text field
   above the result list. Start one scan when the first non-empty query
   arrives. Each query edit bumps a generation and asks the filter worker to
   score raw and arriving rows. The worker sends only the newest generation.
   Filtering never restarts the child (R-208 to R-211, N-40, A-85).

10. **Recursive rows and selection.** Show each row as file name plus parent
    path. The first row takes the cursor on first results and on each query
    change. New rows keep the current cursor row. Printable characters and
    `Backspace` edit the query, and `Up` and `Down` move selection only. All
    other printable keys edit the query (R-211, R-214).

11. **Recursive open and cancel.** `Enter` opens the selected file. Read the
    parent directory through the storage seam, move the pane there, select
    the file, record pane history, clear the search, and close the modal.
    A failed read or missing file shows an error notice and keeps the modal
    open. `Esc` cancels the child and closes the modal without a pane change
    (R-209, R-212, R-213).

12. **Recursive pointer path.** Attach hover and left-click selection to
    result rows. A double click opens the row like `Enter`. The result list
    handles wheel scrolling. The backdrop closes the modal, and the panel
    stops propagation. Search dialogs and result rows hold no right-click menu
    (R-214, R-215, A-87).

13. **Accessibility.** Give fields, buttons, and rows stable ids and
    screen-reader labels. Add `test_support` hooks for GPUI pointer tests
    (R-214, N-42).

## Mouse support

| Surface | Left click | Right click | Double click | Wheel | Drag |
| --- | --- | --- | --- | --- | --- |
| Search dialog button | Run the same action as its key | No context menu | None | None | None |
| Search text field | Focus the field | No context menu | None | None | None |
| Search backdrop | Close the top search modal | None | None | None | None |
| Recursive result row | Select the row | No result menu in V1 | Open the file | Scroll the list | None |

The search dialog has no right-click menu because its rows are text input and
buttons. Recursive result rows act on search results before a pane move. A
pane target menu fits only after the pane opens the parent folder.

## Data and interfaces

```rust
// crates/bower-core/src/search.rs
pub enum NameQuery {
    Fuzzy,
    Wildcard(Vec<WildcardToken>),
}
pub enum WildcardToken {
    Star,
    Percent,
    Literal(char),
}
pub fn compile_query(query: &str) -> NameQuery;
pub fn match_name(query: &NameQuery, name: &str) -> Option<u32>;

// crates/bower-ui/src/root/search.rs
pub struct SearchUi {
    pub query: String,
    pub mode: SearchMode,
    pub generation: u64,
    pub matches: Vec<SearchResult>,
    pub cursor: usize,
    pub first: usize,
    pub hover: Option<usize>,
    pub session: Option<SearchSession>,
    pub recursive: Option<RecursiveScan>,
}
pub enum SearchMode { Current, Recursive }
pub struct SearchResult { pub at: Location, pub name: String, pub dir: String }
pub struct SearchSession {
    pub pane: PaneId,
    pub at: Location,
    pub cursor: usize,
    pub matches: Vec<usize>,
}
pub struct RecursiveScan {
    pub root: Location,
    pub raw: Vec<Location>,
    pub done: bool,
    pub truncated: bool,
}
```

`Root` adds `search: Option<SearchUi>` and search worker handles. `Overlay`
adds `CurrentSearch` and `RecursiveSearch`. Existing `MenuTarget` and command
rows stay unchanged. The `find:current` row chords become
`["/", "<leader>f"]`. The `find:recursive` row keeps `["<leader>/"]`.

## Edge cases and errors

| Case | Behaviour | Serves |
| --- | --- | --- |
| Current query matches no row | `Enter` and `Select all` keep the dialog and state. | R-205, R-207 |
| Current query is empty | It matches every loaded entry. | R-203, A-85 |
| Recursive query is empty | Show no rows and start no scan. | R-209, A-85 |
| Recursive pane is an archive | Reject with a notice and open no modal. | R-209, NG-41 |
| Parent disappears before `Enter` | Show an error notice and keep the modal. | R-213 |
| Child prints more than 100,000 rows | Stop at the cap and set the truncated flag. | R-210 |
| `Esc` during a recursive scan | Cancel the child, clear rows, close the modal. | R-213 |
| Query changes while a filter runs | Bump the generation and drop stale results. | N-40 |
| A row disappears during the scan | Open shows a notice and keeps the modal. | R-213 |
| Backdrop click or `Esc` closes search | Close the search overlay only. Keep pane path and marks. | R-202, R-215 |
| `p` with no active session | Run the normal `file:paste` key path. | R-206, A-83 |

## Decisions

| ID | Decision | Why | Rejected | Serves |
| --- | --- | --- | --- | --- |
| D-194 | Split the UI into a top current dialog and a centered recursive modal. | The two searches have different result needs. | One shared overlay with modes. | R-201, R-208 |
| D-195 | Use fuzzy scoring for plain queries and whole-name wildcard matching for patterns. | Simple patterns stay predictable and fuzzy typing stays fast. | Put wildcards into the fuzzy scorer. | R-203, R-204 |
| D-196 | Filter the recursive stream in memory after one scan starts. | Typing must not spawn a process per character. | Restart `fd` on each query edit. | R-210, A-86 |
| D-197 | Use a worker with a generation key for both searches. | The pane must keep drawing while a query runs. | Run the matcher on the UI thread. | N-40, R-205 |
| D-198 | Route both search commands through one root open path. | Keys, palette, and context-menu rows need one behavior. | Open the modal only in the key handler. | R-216, N-42 |
| D-199 | Keep `n` and `p` traversal active only inside a current search session. | `p` keeps its paste action for normal pane work. | Bind `p` globally to previous match. | R-206, A-83 |
| D-200 | Omit a right-click menu on search result rows in V1. | A result has no pane target before its parent opens. | Build a separate result command table now. | R-215, A-87 |

## Testing

| Requirement | How it is proven | Command or check |
| --- | --- | --- |
| R-201, R-202, R-214, R-215, N-42 | GPUI pointer tests for buttons, rows, hover, and backdrop. Manual check for layout and translucency. | `cargo test -p bower-ui search` and a live window check |
| R-203, R-204, N-43 | Wildcard and fuzzy unit tests plus a 100,000 entry filter benchmark. | `cargo test -p bower-core search` and `cargo test -p bower-ui search` |
| R-205 to R-207 | Current dialog key tests for Enter, Ctrl+Enter, n, p, Esc, and marks. | `cargo test -p bower-ui search` |
| R-208 to R-211, N-40, N-41 | Recursive modal and runner tests for streaming, generation drop, depth cap, row cap, and cancel. | `cargo test -p bower-fs find` and `cargo test -p bower-ui search` |
| R-212, R-213 | Open-result and failure tests over a test storage. | `cargo test -p bower-ui search` |
| R-216 | Registry and keymap tests for ready search commands and chords. | `cargo test -p bower-core registry` and `cargo test -p bower-config` |

## Risks

| Risk | Mitigation |
| --- | --- |
| A stale worker result overwrites a newer query | Send a generation with every reply and reject old values. |
| A recursive scan leaves a child after `Esc` | Cancel the token, kill the child, and close stdout. |
| A wildcard pattern hangs on a long query | Compile once per query and use a linear matcher. |
| Recursive rows fill memory before the cap | Keep `raw` at the 100,000 row cap and stream in 512 row chunks. |
| `p` conflicts between paste and traversal | Intercept `p` only while a `SearchSession` is active. |
| A modal click closes the panel behind it | Stop pointer propagation on the panel and test inside clicks. |
| Search inside an archive starts a local child | Reject archive panes before spawning a scan. |
