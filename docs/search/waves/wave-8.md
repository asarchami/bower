# search: wave 8

Depends on: W7
Delivers: Live cursor preview in current search and accent-coloured match characters in both search surfaces.

- [x] W8-T10 Add match highlight and live current preview
  - Files: crates/bower-core/src/{search.rs,lib.rs}, crates/bower-ui/src/{pane.rs,root/{search.rs,list.rs,overlay.rs},root/tests/search.rs}
  - Test: `cargo test -p bower-core search && cargo test -p bower-ui search && cargo test --workspace`
  - Commit: `feat(search): highlight matches and preview first match`
  - Why: R-218, R-219, A-96, A-97, D-213, D-214, D-215
  - Context: Read `bower-core/src/search.rs`, `bower-ui/src/pane.rs`, `root/search.rs`, `root/list.rs`, `root/overlay.rs`, and `Match highlight and live preview` in design.
  - Steps:
    1. Add `match_indices` to core and export it. Return matched char indexes for fuzzy and wildcard queries.
    2. Store the original current cursor in `CurrentSearch`. On accepted non-empty filter replies, move the captured pane cursor to the first row.
    3. Restore the original cursor on an empty query, cancel, or backdrop close.
    4. Add an optional compiled query to `RowSource` and build it while the current dialog or session reads the pane snapshot.
    5. Split pane row names into matched accent spans and plain spans. Split recursive result names the same way.
    6. Add core tests, live cursor and restore tests, pane helper tests, and recursive highlight tests.
  - Done when: All three test commands pass. Typing moves the current cursor to the first match of each query, and both surfaces colour matched characters.
  - Watch: Keep marks unchanged. Do not move the cursor while the query is empty. Do not run matching on the UI thread for filtering.

## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| W8-T10 | The cursor preview runs after an accepted filter reply and only for a non-empty query. Empty-query edits, cancels, and backdrop closes restore the saved cursor. | Opening `/` must not jump the cursor, and a cancelled preview must leave no pane change. |
| W8-T10 | Matched name spans use the accent colour. Unmatched spans of a hidden file keep `row.hidden` in the pane. | Hidden-file colour stays readable while matched characters still stand out. |
| W8-T10 | `match_indices` maps case-folded characters back to original char indexes. | Highlight spans must split the original file name correctly for Unicode entries. |
