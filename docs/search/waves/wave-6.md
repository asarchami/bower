# search: wave 6

Depends on: W5
Delivers: Recursive scan and filter workers, result list window, query edits, open, and cancel.
Shared interfaces: `FileListJob`, `ResultList`, `RecursiveSearch`, and `SearchWorkers` in design.

- [ ] W6-T8 Run recursive search workers and actions
  - Files: crates/bower-ui/src/search.rs, crates/bower-ui/src/root/{search.rs,search_worker.rs,mod.rs,tick.rs,render.rs}, crates/bower-ui/src/root/tests/search.rs
  - Test: `cargo test -p bower-fs find && cargo test -p bower-ui search`
  - Commit: `feat(ui): run recursive search workers`
  - Why: R-208, R-209, R-210, R-211, R-212, R-213, N-40, N-41, A-85, A-86, A-88, A-89, A-90, A-93, D-196, D-204, D-207, D-210
  - Context: Read `bower-ui/src/search.rs`, `FileListJob` from W1, `root/search.rs` from W3, and design steps 8 to 10.
  - Steps:
    1. Extend `ResultList` with `first`, `replace`, `visible`, `scroll`, and `follow_cursor`.
    2. Add `SearchWorkers` that starts one scan thread and one filter worker for a recursive modal.
    3. Send 512-row scan chunks to the filter worker. Keep raw rows in that worker up to the cap.
    4. On query edits, coalesce updates, bump generation, clear replies, and score raw rows in chunks.
    5. On new scan chunks, score only new rows with the current query and append them.
    6. Poll replies in `tick_search`, drop stale generations, and schedule frames while work runs.
    7. Add recursive query edits, selection wrap, wheel scroll, and pointer state methods.
    8. Add the storage-seam open action for the captured pane and the failure notices.
    9. Cancel the scan on `Esc`, close, backdrop, and successful open.
  - Done when: `cargo test -p bower-fs find` and `cargo test -p bower-ui search` pass.
  - Watch: Keep the child cancel path on every close. Do not copy raw rows to the UI.
