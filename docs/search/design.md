# search: design

This feature wires the existing search and find seams into two surfaces. A
small top dialog filters the loaded directory listing. A large centered modal
scans files below the focused directory and filters them while the user types.

## Current state

- `crates/bower-core/src/search.rs` holds `score`, `search_entries`,
  `filter_rows`, and `SearchState`. Plain queries use the fuzzy scorer. No
  wildcard matcher exists.
- `crates/bower-core/src/lib.rs` exports only the current search names.
- `crates/bower-fs/src/find.rs` holds `Engine`, `choose`, `argv`, `parse_line`,
  `walk_rows`, `RowStream`, and `spawn`. The pattern paths print newline
  paths. No raw file-list stream or cancel handle exists.
- `crates/bower-config/src/defaults.rs` holds `[search]` keys. The keys are
  `recursive_engine` and `max_depth`.
- `crates/bower-ui/src/search.rs` holds `ResultRow` and `ResultList`. The list
  has a 100,000 row cap, wrapping `up` and `down`, and `enter`. It lacks a
  visible window, replace call, and wheel scroll.
- `crates/bower-core/src/catalog.rs` holds both find rows in
  `Group::Navigate`. Their registry entries are stubs. `Command::in_palette`
  excludes Navigate rows.
- `crates/bower-config/src/defaults.rs` binds `<leader>f` and `<leader>/`.
  No key uses `/`. `README.md` lists the same chords. `menu.rs` lists both
  find rows only in the `PaneEmpty` View section.
- `root/overlay.rs`, `root/keys.rs`, `root/tick.rs`, and `root/render.rs` own
  overlay state, key order, and frame polling. `root/mod.rs` owns root state.
  `WindowHandles` has no search config.
- `overlay_backdrop` does not stop propagation. `overlay_key` drops control
  chords. `close_preview_key` runs before overlay keys.
- `root/commands.rs::run_command` runs commands for keys, palette, and menu
  rows. `run_outcome` intercepts UI commands before dispatch. The `AGENTS.md`
  mouse parity rule applies to every new surface.

## Approach

1. **Commands and keys.** Add `commands/search_cmds.rs` with `FindCurrent`
   and `FindRecursive`. Both keep `Group::Navigate` and override
   `in_palette()` to true. `FindRecursive::archive_ok()` answers false.

   Chain `search_commands()` before the catalog stubs. Update the
   `find:current` chords to `["/", "<leader>f"]`, the default keymap, and the
   README.

   Route both ids in `Root::run_command` before dispatch to `open_search`
   (R-201, R-208, R-216, D-198, D-201, D-202).

2. **Menu and palette rows.** Add a View section with both find rows to every
   pane target in `menu.rs`. Keep the existing `PaneEmpty` order.

   The archive palette hides `find:recursive` through `archive_ok` and keeps
   `find:current`. Update the palette not-ready test and menu target tests
   (R-209, R-216, D-208, A-91).

3. **Matcher.** Add `NameQuery`, `WildcardToken`, `compile_query`, and
   `match_name` to `bower-core/src/search.rs`. Plain queries use the fuzzy
   scorer.

   A query with `*` or `%` compiles once and uses a linear greedy whole-name
   matcher. Both sides fold case. Wildcard matches score `100` and keep
   listing order.

   Update `search_entries` to compile once and export the new names
   (R-203, R-204, C-37, D-195).

4. **Current state and worker.** Add `root/search.rs` with `SearchUi`,
   `CurrentSearch`, `SearchSession`, and `SearchHover`. `Root` keeps
   `search: Option<SearchUi>` plus the search engine and depth.

   `open_search(Current)` clears other overlays and snapshots the loaded
   entries. One filter worker receives query, generation, and snapshot.

   Each edit or listing change bumps the generation. `tick_search` accepts
   only the current generation (R-203, N-40, D-197, D-205, A-92).

5. **Current actions.** `confirm_current` acts only when the applied
   generation matches the query. With a match it closes the dialog, moves the
   cursor to the first match, and keeps marks.

   Confirm starts a `SearchSession` with pane id, directory, match indexes,
   and position. Select-all replaces marks with all matches. It sets
   `mark_anchor` to the first match, moves the cursor, and closes without a
   session.

   Both keep the dialog open on no match or a pending filter (R-205 to R-207,
   A-82, A-84).

6. **Current view and pointer.** Add `Overlay::CurrentSearch` to
   `root/overlay.rs`. Draw one top-center translucent line with the field,
   `OK`, and `Select all`. Use `palette.bg` near alpha `0.92` and the existing
   border.

   Panels stop pointer events and backdrops stop propagation before close.
   Buttons use hover colour, stable ids, and labels. A backdrop click closes
   only search and keeps pane path, cursor, and marks (R-201, R-202, R-214,
   N-42, D-194).

7. **Current keys and traversal.** Route search overlay keys before
   `close_preview_key` and `overlay_key`. This lets `Esc`, `Ctrl+Enter`, and
   printable keys reach the dialog. `Space` edits the query.

   `Enter` and `OK` share confirm, and `Ctrl+Enter` and `Select all` share
   select-all. The dialog consumes every key while open.

   During a session, exact unmodified `n` and `p` move the cursor with wrap.
   Any other key ends the session and continues normal handling. Every click,
   pane change, tab change, and listing change also ends it (R-202, R-205 to
   R-207, D-199, D-209).

8. **Runner seam.** Add `FileListJob` and cloneable `ScanCancel` to
   `bower-fs/src/find.rs` and export both. Keep the existing pattern APIs and
   tests unchanged.

   Raw `fd` args are `--type f --hidden --max-depth <depth> --print0`. Raw
   `rg` args are `--files --hidden --max-depth <depth> --null`. Parse NUL
   tokens.

   The fallback walk keeps regular files, includes hidden entries, and skips
   links. Resolve engines through `choose` and fall back to `Walk`.

   Chunks hold up to 512 rows. The job kills the child at 100,000 rows or on
   cancel and sets `truncated` (R-209, R-210, N-41, C-38, D-206, A-89).

9. **Recursive workers.** `open_search(Recursive)` rejects a missing pane,
   archive pane, or root-mode pane with a notice. It creates an empty
   `RecursiveSearch`.

   The first non-empty query starts one scan thread and one filter worker.
   The scan thread sends 512-row chunks. The filter worker owns raw rows up
   to the cap.

   A query edit coalesces edits, bumps generation, clears results, and scores
   raw rows in chunks. New scan rows score only with the current query and
   append. Replies carry generation and stale generations drop.

   Empty queries clear rows. A started scan keeps running and keeps raw rows.
   A scan failure shows a notice and marks done (R-208 to R-211, N-40, N-41,
   D-196, D-204, A-85, A-86, A-88, A-90).

10. **Recursive rows and open.** Reuse `ResultRow` and `ResultList`. Add
    `first`, `replace`, `visible`, `scroll`, and `follow_cursor`.

    Query edits reset rows and select row 0 on the first new chunk. Later
    chunks keep the cursor. Up and Down wrap and stay visible. The wheel
    scrolls the window.

    `Enter` reads the file parent through storage and checks the file. On
    success it moves the captured pane with history, selects the file,
    cancels the scan, clears search, and closes.

    Failure shows a notice and keeps the modal. Every close cancels the
    worker and child (R-211 to R-215, D-203, D-207, D-210, A-93).

11. **Recursive view, keys, and pointer.** Add `Overlay::RecursiveSearch`
    with a large centered panel. Put the field above a 12-row result window
    and route keys before preview close and `overlay_key`.

    Printable keys and `Space` edit the query. `Backspace` pops. Up and Down
    move selection. `Enter` opens and `Esc` closes with cancel. Consume all
    keys while open.

    Rows take hover and left click. Double click opens. Wheel scrolls the
    list. Panels stop pointer events.

    A backdrop click stops propagation, cancels, and closes without a pane
    change. There is no right-click menu (R-208, R-211 to R-215, N-42, C-40,
    D-200).

12. **Config and frame loop.** Add `search_engine: bower_fs::Engine` and
    `search_max_depth: u32` to `WindowHandles`. Map `Config.search` in
    `bower/src/main.rs` and set test defaults.

    `schedule_frames` schedules `walk_search` while search work runs.
    `tick_search` polls replies and session lifetime (R-206, R-210, N-40,
    N-41).

## Mouse support

| Surface | Left click | Right click | Double click | Wheel | Drag |
| --- | --- | --- | --- | --- | --- |
| Current dialog field | Focus the field | No context menu | None | None | None |
| Current dialog buttons | Run the same action as the key | No context menu | None | None | None |
| Recursive result row | Select the row | No result menu in V1 | Open the file | Scroll the visible list | None |
| Search backdrop | Close the top search modal without a pane change | None | None | None | None |

The panel stops pointer events, so an inside click never closes it. The modal
has no right-click menu because rows have no pane target before their parent
opens. The backdrop click calls one close path for both dialogs.

## Data and interfaces

```rust
// crates/bower-core/src/search.rs
pub enum NameQuery { Fuzzy, Wildcard(Vec<WildcardToken>) }
pub enum WildcardToken { Star, Percent, Literal(char) }
pub fn compile_query(query: &str) -> NameQuery;
pub fn match_name(query: &NameQuery, name: &str) -> Option<u32>;
pub const WILDCARD_POINTS: u32 = 100;

// crates/bower-fs/src/find.rs
pub struct ScanCancel { /* cloneable cancel flag and child handle */ }
pub struct FileListJob { /* scan state */ }
impl FileListJob {
    pub fn start(root: &Location, engine: Engine, max_depth: u32) -> Result<Self>;
    pub fn handle(&self) -> ScanCancel;
    pub fn next_chunk(&mut self, size: usize) -> Result<Option<Vec<Location>>>;
    pub fn truncated(&self) -> bool;
}
impl ScanCancel { pub fn cancel(&self); }

// crates/bower-ui/src/root/mod.rs
pub struct WindowHandles {
    // existing fields
    pub search_engine: bower_fs::Engine,
    pub search_max_depth: u32,
}

// crates/bower-ui/src/search.rs
impl ResultList {
    pub fn replace(&mut self, rows: impl IntoIterator<Item = (Location, bool)>);
    pub fn scroll(&mut self, delta: i32, window: usize);
    pub fn follow_cursor(&mut self, window: usize);
    // existing push_batch, finish, clear, up, down, enter, report
}

// crates/bower-ui/src/root/search.rs
pub enum SearchMode { Current, Recursive }
pub enum SearchHover { Ok, SelectAll, Row(usize) }
pub struct SearchUi {
    pub mode: SearchMode,
    pub pane: PaneId,
    pub query: String,
    pub generation: u64,
    pub hover: Option<SearchHover>,
    pub session: Option<SearchSession>,
    pub current: Option<CurrentSearch>,
    pub recursive: Option<RecursiveSearch>,
}
pub struct CurrentSearch {
    pub entries: Arc<[Entry]>,
    pub rows: Vec<usize>,
    pub applied_generation: u64,
}
pub struct SearchSession {
    pub pane: PaneId,
    pub dir: Location,
    pub matches: Vec<usize>,
    pub position: usize,
}
pub struct RecursiveSearch {
    pub pane: PaneId,
    pub root: Location,
    pub list: ResultList,
    /* worker senders, reply receiver, and ScanCancel */
}
```

`Root` adds `search: Option<SearchUi>`, `search_engine`, and
`search_max_depth`. `Overlay` adds `CurrentSearch` and `RecursiveSearch`.

`find:current` row chords become `["/", "<leader>f"]` and the command
`default_keys` matches the row. `find:recursive` keeps `["<leader>/"]`.
Shared interfaces are these types, the `ResultList` methods, and the command
ids.

## Edge cases and errors

| Case | Behaviour | Serves |
| --- | --- | --- |
| Current query matches no row | `Enter`, `OK`, and `Select all` keep the dialog and state. | R-205, R-207 |
| Current filter is pending | Confirm and select-all wait for the current generation and change nothing. | R-205, R-207, N-40 |
| Current query is empty | It matches every loaded visible entry. | R-203, A-85 |
| Current listing reloads while dialog is open | Re-snapshot the listing, bump generation, and drop old rows. | R-203, A-92 |
| Current pane closes while dialog is open | Close the dialog and end any session. | R-202, R-206 |
| Traversal key is not `n` or `p` | End the session and run the normal key path. | R-206, A-83 |
| Recursive query is empty | Show no rows and start no scan. A started scan keeps running. | R-209, R-210, A-85 |
| Recursive pane is an archive or root mode | Reject with a notice and open no modal. | R-209, A-88 |
| Recursive engine is absent | Fall back through `choose` to the walk scan. | R-210, A-89 |
| Recursive scan fails | Show an error notice, mark scan done, and keep the modal. | R-213 |
| Child reaches 100,000 rows | Stop the child, set `truncated`, and keep the first rows. | R-210 |
| Query changes while scan or filter runs | Clear visible rows, bump generation, drop stale replies, and keep the scan. | R-211, N-40 |
| New scan rows arrive after query edit | Score with the current query and append only to the current generation. | R-210, N-40 |
| `Esc` or backdrop during a recursive scan | Cancel the child, clear rows, and close without a pane change. | R-213, R-215, A-90 |
| Parent disappears or file is missing on `Enter` | Show a notice and keep the modal open. | R-213 |
| Backdrop click or `Esc` closes current search | Stop propagation, close search, and keep pane path and marks. | R-202, R-215 |
| `Space` in a search field | Insert one space character in the query. | R-202, R-211 |
| `p` with no active session | Run the normal `file:paste` key path. | R-206, A-83 |
| Search key with a preview child open | Search consumes the key first. | R-202, R-213 |

## Decisions

| ID | Decision | Why | Rejected | Serves |
| --- | --- | --- | --- | --- |
| D-194 | Split the UI into a top current dialog and a centered recursive modal. | The two searches have different result needs. | One shared overlay with modes. | R-201, R-208 |
| D-195 | Use fuzzy scoring for plain queries and whole-name wildcard matching for patterns with score `100`. | Patterns stay predictable and fuzzy typing stays fast. | Put wildcards into the fuzzy scorer. | R-203, R-204 |
| D-196 | Filter recursive rows in memory after one scan starts. | Typing must not spawn a process per character. | Restart `fd` on each query edit. | R-210, A-86 |
| D-197 | Use a worker with a generation key for both searches. | The pane must keep drawing while a query runs. | Run the matcher on the UI thread. | N-40, R-205 |
| D-198 | Route both search commands through one root open path. | Keys, palette, and menu rows need one behavior. | Open the modal only in the key handler. | R-216, N-42 |
| D-199 | Keep `n` and `p` traversal active only inside a current search session. | `p` keeps its paste action for normal pane work. | Bind `p` globally to previous match. | R-206, A-83 |
| D-200 | Omit a right-click menu on search controls and result rows in V1. | A result has no pane target before its parent opens. | Build a separate result command table now. | R-215, A-87, NG-44 |
| D-201 | Keep the find rows in `Group::Navigate` and override `in_palette()` to true. | The historical group stays and the palette gains both commands. | Move the rows to `Group::View`. | R-216 |
| D-202 | Intercept both search ids in `Root::run_command` before dispatch. | One UI path covers keys, palette, and menu rows. | Store search UI flags in `AppState`. | R-216, D-198 |
| D-203 | Reuse `ResultList` and `ResultRow` in `bower-ui/src/search.rs`. | One row model serves the existing tests and the modal. | Add a second row type in `root/search.rs`. | R-214, R-215 |
| D-204 | Keep raw rows in the recursive filter worker and score new rows incrementally. | Query edits avoid rescoring all raw rows on every scan chunk. | Keep raw rows in the UI or send a snapshot per query. | R-210, N-40, N-41 |
| D-205 | Re-snapshot the loaded current listing when its `Arc` changes. | The dialog stays pure and old row indexes drop. | Freeze the first snapshot for the dialog lifetime. | R-203, N-40, A-92 |
| D-206 | Use NUL-delimited output for raw `fd` and `rg` listings. | File names with newlines stay one row. | Split raw output at newlines. | R-210, N-41 |
| D-207 | Wrap Up and Down and let the wheel move only the visible window. | This matches `ResultList` and keeps the selection stable. | Clamp selection or move selection with the wheel. | R-211, R-215 |
| D-208 | Add a View section with both find rows to every pane target and reject recursive search in archives. | Pointer parity holds on every pane surface. | Keep the rows only on the empty-pane menu. | R-216, R-209, C-40 |
| D-209 | Route search keys before preview close and generic overlay keys. | `Esc` closes search and `Ctrl+Enter` reaches the dialog. | Extend the generic overlay key filter. | R-202, R-207, R-213 |
| D-210 | Cancel the recursive scan on every close path. | Esc, backdrop close, and open all free the child and workers. | Cancel only on Esc. | R-213, R-215, A-90 |

## Testing

| Requirement | How it is proven | Command or check |
| --- | --- | --- |
| R-201, R-202, R-214, R-215, N-42 | Pointer and key tests for fields, buttons, rows, hover, wheel, double click, and backdrop. Manual check for layout and translucency. | `cargo test -p bower-ui search` and M-1, M-2 |
| R-203, R-204, N-43 | Fuzzy and wildcard unit tests plus a 100,000 entry release benchmark. | `cargo test -p bower-core search` and `cargo test --release -p bower-core --test search_perf` |
| R-205 to R-207 | Key tests for Enter, OK, Ctrl+Enter, Select all, n, p, Esc, marks, and session end. | `cargo test -p bower-ui search` |
| R-208 to R-211, N-40, N-41 | Worker, runner, generation drop, depth cap, row cap, stream chunk, and cancel tests. | `cargo test -p bower-fs find` and `cargo test -p bower-ui search` |
| R-212, R-213 | Open-result, missing-file, archive rejection, root-mode rejection, and failure tests. | `cargo test -p bower-ui search` |
| R-216 | Registry, keymap, palette, and menu tests for ready rows, chords, and archive visibility. | `cargo test -p bower-core registry`, `cargo test -p bower-config`, `cargo test -p bower-ui menu`, `cargo test -p bower-ui palette` |

## Risks

| Risk | Mitigation |
| --- | --- |
| A stale worker result overwrites a newer query | Send a generation with every reply and reject old values. |
| A recursive scan leaves a child after close | Cancel the token, kill the child, close stdout, and stop workers. |
| A wildcard pattern hangs on a long query | Compile once per query and use a linear greedy matcher. |
| Recursive rows fill memory before the cap | Keep raw rows at the cap and stream 512-row chunks. |
| Incremental filtering rescans all rows per scan chunk | Score only new scan rows and rescan all rows only on query edits. |
| `p` conflicts between paste and traversal | Intercept `p` only while a `SearchSession` is active. |
| A modal click closes the panel behind it | Stop pointer events on panels and backdrop, then test both clicks. |
| `Ctrl+Enter` never reaches the dialog | Route search keys before `overlay_key`, and test the key path directly. |
| Search inside an archive starts a local child | Reject archive and root-mode panes before spawning a scan. |
| Newline file names split into false rows | Use NUL-delimited raw output and parse tokens at NUL. |
| Existing mouse menu tests break on new View sections | Update the exact target expectations with the new rows. |

## Wave order

W1 -> W2 -> W3 -> W4 -> W5 -> W6 -> W7. W1-T1 and W1-T2 are independent
and share only the design interfaces. W2-T3 and W2-T4 depend on W1 and are
independent.

W3-T5 depends on W1-T1, W1-T2, and W2-T4. W4-T6 depends on W3-T5. W5-T7
depends on W4-T6. W6-T8 depends on W5-T7 because both waves edit
`root/tests/search.rs`. W7-T9 depends on W6-T8.
