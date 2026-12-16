# search: wave 3

Depends on: W2
Delivers: Current search state, worker filtering, confirm, select-all, and session actions.
Shared interfaces: `SearchUi`, `CurrentSearch`, `SearchSession`, and `Overlay` in design.

- [x] W3-T5 Add current-search state, worker, and actions
  - Files: crates/bower-ui/src/root/{search.rs,mod.rs,tick.rs,render.rs}, crates/bower-ui/src/root/tests/{mod.rs,search.rs}
  - Test: `cargo test -p bower-ui search`
  - Commit: `feat(ui): add current search state and worker`
  - Why: R-201 to R-205, R-206, R-207, N-40, A-79, A-82, A-84, A-85, A-92, D-194, D-197, D-202, D-205
  - Context: Read `Root` in `root/mod.rs`, `run_command` in `root/commands.rs`, `root/tick.rs`, `root/render.rs`, and `Data and interfaces` in design.
  - Steps:
    1. Add `root/search.rs` with `SearchMode`, `SearchUi`, `CurrentSearch`, `SearchSession`, and `SearchHover`.
    2. Add `search: Option<SearchUi>` to `Root` and include the module in `root/mod.rs`.
    3. Intercept `find:current` and `find:recursive` in `Root::run_command` before dispatch.
    4. Reject a missing pane, archive recursive pane, and root-mode recursive pane with a notice.
    5. For current search, clear other overlay flags and snapshot `Arc::clone(&pane.listing.entries)`.
    6. Start one filter worker. Send query, generation, and snapshot for each edit or listing change.
    7. Poll replies in `tick_search`. Accept only the current generation and refresh on an `Arc` change.
    8. Add confirm, select-all, query edit, and traversal methods. Confirm starts a session and select-all does not.
    9. Schedule a frame walk while search work runs.
    10. Add tests for filtering, stale drop, marks, no-match state, and session wrap.
  - Done when: `cargo test -p bower-ui search` passes for state actions and worker tests.
  - Watch: Do not add `std::fs` to `bower-ui`. Do not use row indexes from a stale generation.

## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| W3-T5 | Kept `Root::search` as `Some(SearchUi)` after confirm, with `current = None` and `session = Some(SearchSession)`. | The dialog must close while the `n`/`p` traversal session stays active. |
| W3-T5 | Edited `crates/bower-ui/src/root/commands.rs` to add the narrow `run_command` interception hook. | W3-T5 step 3 and D-202 require the hook before dispatch. The supervisor approved the boundary change. |
