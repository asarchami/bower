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
  `recursive_engine` and `max_depth`. It has no prewarm keys.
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
  It has no prewarm timer, warm cache, or async open state. `WindowHandles`
  has no search config.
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
   archive pane, or root-mode pane with a notice. It takes an active or
   finished warm scan for the same pane and root. It starts one scan thread
   and one filter worker when no warm scan exists and a query is non-empty.

   The scan thread sends 512-row chunks. The filter worker owns raw rows up
   to the cap. A query edit coalesces edits, bumps generation, clears
   results, and scores raw rows in chunks.

   New scan rows score only with the current query and append. Replies carry
   generation and stale generations drop. Empty queries clear rows and
   start no modal scan. A scan failure shows a notice and marks done
   (R-208 to R-211, N-40, N-41, D-196, D-204, A-85, A-86, A-88, A-90).

10. **Recursive rows and open.** Reuse `ResultRow` and `ResultList`. Add
    `first`, `replace`, `visible`, `scroll`, and `follow_cursor`.

    Query edits reset rows and select row 0 on the first new chunk. Later
    chunks keep the cursor. Up and Down wrap and stay visible. The wheel
    scrolls the window.

    `Enter` sends a parent read through storage on a worker. The modal stays
    open and ignores a second open while the read runs. The UI keeps drawing
    and handling keys.

    On success the reply moves the captured pane with history and selects the
    file. It cancels the scan, clears search, and closes. Failure shows a
    notice and keeps the modal. Close bumps the open generation and drops
    stale replies (R-211 to R-215, N-44, D-203, D-207, D-210, A-93).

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

12. **Config and frame loop.** Add `search_engine: bower_fs::Engine`,
    `search_max_depth: u32`, `search_prewarm: bool`, and
    `search_prewarm_root: bool` to `WindowHandles`. Map `Config.search` in
    `bower/src/main.rs` and set test defaults. Add `prewarm = true` and
    `prewarm_root = false` to `[search]` defaults and config.

    `schedule_frames` schedules `walk_search` while search work, prewarm, or
    an open read runs. `tick_search` polls replies, the prewarm deadline,
    open replies, and session lifetime (R-206, R-210, R-217, N-40, N-41,
    N-44).

13. **Background prewarm.** `Root` owns one `prewarm: Option<WarmScan>`,
    one `prewarm_due: Option<Instant>`, and the two prewarm flags. A focused
    local pane starts the timer when it is not an archive, not root mode,
    and not filesystem root `/` with `prewarm_root` false.

    Any key, click, pane or tab change, overlay open, or listing change
    clears the unfired deadline. When the deadline passes, one
    `SearchWorkers` scan starts with no query. The filter worker holds raw
    rows and emits no rows. A key or click does not cancel an active scan.

    A pane, tab, overlay, or listing change cancels the active child and
    drops the slot. The recursive modal is the one overlay that takes the
    warm worker and sends its query. A modal close cancels an active warm
    child and drops partial rows. A finished scan stays in the slot while
    the pane stays in the directory.

    `prewarm = false` disables the timer and cache. The modal starts its scan
    on the first non-empty query (R-217, N-44, D-211, A-94, A-95).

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
pub enum NameQuery { Fuzzy(String), Wildcard(Vec<WildcardToken>) }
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
    pub search_prewarm: bool,
    pub search_prewarm_root: bool,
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
    pub opening: Option<u64>,
    /* worker senders, reply receiver, and ScanCancel */
}
pub struct WarmScan {
    pub pane: PaneId,
    pub root: Location,
    pub done: bool,
    /* SearchWorkers with raw rows */
}
```

`Root` adds `search: Option<SearchUi>`, `prewarm: Option<WarmScan>`, and
`prewarm_due: Option<Instant>`. It also holds `search_engine`,
`search_max_depth`, `search_prewarm`, and `search_prewarm_root`.
`Overlay` adds `CurrentSearch` and `RecursiveSearch`. `OpenReply` carries the
open generation and the parent listing result.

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
| Recursive query is empty | Show no rows. A warm or started scan keeps running. | R-209, R-210, A-85 |
| Focused pane stays idle 500 ms | Start one warm scan for the pane when prewarm is on. | R-217, A-94 |
| Key, click, or overlay opens before the deadline | Reset the prewarm deadline and start no scan. | R-217 |
| Key or click after warm scan starts | Keep the active warm scan running. | R-217 |
| Overlay, tab, pane, or listing changes after warm starts | Cancel the warm child, drop the slot, and reset the deadline. | R-217, A-90 |
| Warm scan finishes and modal opens | Attach the warm worker and filter its raw rows with the query. | R-210, R-217 |
| Modal closes during an active warm scan | Cancel the child and drop partial rows. | R-213, A-90 |
| Filesystem root `/` with `prewarm_root = false` | Start no warm scan. The modal scan still works on query. | R-217, A-95 |
| `prewarm = false` | Skip the idle timer and warm cache. | R-217, A-94 |
| Recursive pane is an archive or root mode | Reject with a notice and open no modal. | R-209, A-88 |
| Recursive engine is absent | Fall back through `choose` to the walk scan. | R-210, A-89 |
| Recursive scan fails | Show an error notice, mark scan done, and keep the modal. | R-213 |
| Child reaches 100,000 rows | Stop the child, set `truncated`, and keep the first rows. | R-210 |
| Query changes while scan or filter runs | Clear visible rows, bump generation, drop stale replies, and keep the scan. | R-211, N-40 |
| New scan rows arrive after query edit | Score with the current query and append only to the current generation. | R-210, N-40 |
| `Esc` or backdrop during a recursive scan | Cancel the child, clear rows, and close without a pane change. | R-213, R-215, A-90 |
| Parent disappears or file is missing on `Enter` | Show a notice and keep the modal open. | R-213 |
| Parent read is pending on `Enter` | Ignore a second open and keep the UI responsive. | R-212, R-213, N-44 |
| Close while the parent read runs | Drop the stale reply and keep the close result. | R-213, N-44 |
| Backdrop click or `Esc` closes current search | Stop propagation, close search, and keep pane path and marks. | R-202, R-215 |
| `Space` in a search field | Insert one space character in the query. | R-202, R-211 |
| `p` with no active session | Run the normal `file:paste` key path. | R-206, A-83 |
| Search key with a preview child open | Search consumes the key first. | R-202, R-213 |

## Match highlight and live preview

Current search filters a snapshot on a worker and keeps the pane cursor until
`Enter`. Pane rows render through `RowSource` and `PaneDelegate` in
`bower-ui/src/pane.rs`, and the recursive rows render in
`root/overlay.rs`. Neither path colours matched characters.

1. **Match indices in core.** Add `match_indices(query: &NameQuery, name: &str)
   -> Option<Vec<usize>>` to `bower-core/src/search.rs` and export it. The call
   returns the char indexes of the name that the fuzzy or wildcard matcher
   accepts. A `*` match returns no indexes. Case folding follows the existing
   matcher (D-195, D-213).
2. **Live cursor preview.** Store the original cursor in `CurrentSearch` when
   the current dialog opens. On an accepted filter reply for a non-empty query,
   move the captured pane cursor to the first ranked row. On an empty query,
   close without confirm, or backdrop close, restore the original cursor. A
   confirmed search and select-all keep the first match. Do not change marks
   (R-218, D-214).
3. **Pane highlight.** Give `RowSource` an optional compiled `NameQuery`. Build
   it in `Root::pane_search_highlight` while the current dialog or confirmed
   session reads the pane snapshot. `PaneDelegate` splits each matching row name
   into unmatched and matched text spans, and colours matched spans with
   `palette.accent`. A non-matching row keeps the plain name style (R-219).
4. **Recursive highlight.** Compute the same spans for each visible recursive
   row name in `root/overlay.rs`. The parent path stays in the meta colour
   (R-219).

| Case | Behaviour | Serves |
| --- | --- | --- |
| Query is empty | The current dialog keeps the saved cursor and shows no highlight. | R-218, A-96 |
| Query has no match | The cursor stays at its last position and the dialog stays open. | R-218, R-205 |
| Current query changes between matches | The cursor follows the first row of each accepted reply. | R-218 |
| Dialog closes by `Esc`, backdrop, or listing change | The pane cursor returns to the saved position, clamped to the row count. | R-218, R-202 |
| Current search confirms or selects all | The cursor stays on the first match and the highlight remains during the session. | R-218, R-219 |
| Name has case or Unicode characters | The highlight follows the case-folded matcher and maps each matched character back to the original name. | R-219 |
| Recursive result arrives from a worker | Only rows for the current generation render, and their matched characters use the accent colour. | R-219, N-40 |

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
| D-210 | Cancel the active recursive child on every close path and keep finished warm rows. | Esc, backdrop close, and open free the child. The warm slot stays useful. | Cancel only on Esc or drop finished rows. | R-213, R-215, A-90 |
| D-211 | Prewarm after 500 ms idle with one slot and config flags. | It hides scan startup with bounded CPU and memory. | Scan on every enter or always scan `/`. | R-217, N-44, A-94, A-95 |
| D-212 | Run result parent reads on a generation-keyed worker. | Slow storage cannot block drawing or key handling. | Read the parent on the UI thread. | R-212, R-213, N-44 |
| D-213 | Put match index extraction in `bower-core` beside the matcher. | The pane and the modal need the same character positions. | Reimplement matching in the UI. | R-219 |
| D-214 | Preview the cursor only for a non-empty query and restore it on empty or cancel. | Opening the dialog with no text must not move the pane cursor. | Move the cursor for the empty query too. | R-218, A-96 |
| D-215 | Use accent-coloured name spans for both surfaces. | One visual rule serves the pane and the recursive rows. | Colour the whole matching row instead. | R-219, A-97 |

## Testing

| Requirement | How it is proven | Command or check |
| --- | --- | --- |
| R-201, R-202, R-214, R-215, N-42 | Pointer and key tests for fields, buttons, rows, hover, wheel, double click, and backdrop. Manual check for layout and translucency. | `cargo test -p bower-ui search` and M-1, M-2 |
| R-203, R-204, N-43 | Fuzzy and wildcard unit tests plus a 100,000 entry release benchmark. | `cargo test -p bower-core search` and `cargo test --release -p bower-core --test search_perf` |
| R-205 to R-207 | Key tests for Enter, OK, Ctrl+Enter, Select all, n, p, Esc, marks, and session end. | `cargo test -p bower-ui search` |
| R-208 to R-211, N-40, N-41, N-44 | Worker, runner, generation drop, depth cap, row cap, stream chunk, cancel, and UI-poll tests. | `cargo test -p bower-fs find` and `cargo test -p bower-ui search` |
| R-212, R-213, N-44 | Open-result, pending-read, stale-reply, failure, archive rejection, and root-mode rejection tests. | `cargo test -p bower-ui search` |
| R-216, R-217 | Registry, keymap, palette, menu, prewarm config, timer, cache reuse, root skip, and cancel tests. Manual CPU check. | `cargo test -p bower-core registry`, `cargo test -p bower-config`, `cargo test -p bower-ui menu`, `cargo test -p bower-ui palette`, `cargo test -p bower-ui search`, and M-4 |
| R-218, R-219 | Match index unit tests, live cursor tests for typed and cleared queries, restore tests on `Esc`, and span tests for pane and recursive names. | `cargo test -p bower-core search`, `cargo test -p bower-ui search`, and `cargo test --workspace` |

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
| Rapid directory movement starts many warm children | Debounce for 500 ms, keep one slot, and cancel on every change. |
| Prewarm burns CPU or memory for a search that never starts | One slot, config opt-out, root skip by default, and the existing row cap. |
| A slow parent read freezes the window | Run the read on a worker with an open generation and drop stale replies. |

## Wave order

W1 -> W2 -> W3 -> W4 -> W5 -> W6 -> W7. W1-T1 and W1-T2 are independent
and share only the design interfaces. W2-T3 and W2-T4 depend on W1 and are
independent.

W3-T5 depends on W1-T1, W1-T2, and W2-T4. W4-T6 depends on W3-T5. W5-T7
depends on W4-T6. W6-T8 depends on W5-T7 because both waves edit
`root/tests/search.rs`. W7-T9 depends on W6-T8. W8-T10 depends on W7-T9.
