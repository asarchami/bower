# search: wave 6

Depends on: W5
Delivers: Recursive workers, prewarm cache, async open, result list window, query edits, and cancel.
Shared interfaces: `FileListJob`, `ResultList`, `RecursiveSearch`, `WarmScan`, and `SearchWorkers` in design.

- [x] W6-T8 Run recursive workers, prewarm, and async open actions
  - Files: crates/bower-ui/src/search.rs, crates/bower-ui/src/root/{search.rs,search_worker.rs,mod.rs,tick.rs,render.rs,keys.rs,list.rs,overlay.rs}, crates/bower-ui/src/root/tests/search.rs
  - Test: `cargo test -p bower-fs find && cargo test -p bower-ui search`
  - Commit: `feat(ui): run recursive search workers`
  - Why: R-208, R-209, R-210, R-211, R-212, R-213, R-217, N-40, N-41, N-44, A-85, A-86, A-88, A-89, A-90, A-93, A-94, A-95, D-196, D-204, D-207, D-210, D-211, D-212
  - Context: Read `bower-ui/src/search.rs`, `FileListJob` from W1, `root/search.rs` from W3, config fields from W2, and design steps 8 to 10 and 13.
  - Steps:
    1. Extend `ResultList` with `first`, `replace`, `visible`, `scroll`, and `follow_cursor`.
    2. Add `SearchWorkers` that starts one scan thread and one filter worker and keeps raw rows.
    3. Send 512-row scan chunks to the filter worker. Stop at the row cap and cancel on close.
    4. On query edits, coalesce updates, bump generation, clear replies, and score raw rows in chunks.
    5. On new scan chunks, score only new rows with the current query and append them.
    6. Add the 500 ms prewarm timer and one `WarmScan` slot. Reset before it fires and cancel on change.
    7. Skip archive, root-mode, and root `/` default. Attach warm rows on modal open.
    8. On modal close, cancel an active child and drop partial rows. Keep finished rows in the slot.
    9. Poll replies and the deadline in `tick_search`, drop stale generations, and schedule frames.
    10. Add recursive query edits, selection wrap, wheel scroll, and pointer state methods.
    11. Run the parent read through storage on a worker with an open generation. Ignore a second open.
    12. Drop a stale open reply and close. Apply success or show a failure notice.
  - Done when: `cargo test -p bower-fs find` and `cargo test -p bower-ui search` pass.
  - Watch: Keep one warm slot and one child. Do not block the UI on scan, filter, or parent read.

## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| W6-T8 | Added `tick_search_at(now)` and kept `tick_search()` as its `Instant::now()` wrapper. | Deterministic prewarm tests must fire and reset the 500 ms deadline without sleeps. |
| W6-T8 | Tagged recursive filter replies with replace or append; a query edit replaces rows and resets cursor 0, and later scan chunks append and keep the cursor. | This matches R-211 and D-204 while rows stream in. |
| W6-T8 | Returned a finished warm scan to the one `prewarm` slot on modal close and cancelled an active scan there. | A finished scan stays cached for reopen and an active child must not outlive the modal (A-90, D-210). |
