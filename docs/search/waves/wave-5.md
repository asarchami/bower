# search: wave 5

Depends on: W4
Delivers: Current search key entry, `n` and `p` traversal, and session end paths.
Shared interfaces: `SearchSession` actions from W3 and `Overlay::CurrentSearch` from W4.

- [x] W5-T7 Route current search keys and traversal lifetime
  - Files: crates/bower-ui/src/root/{keys.rs,list.rs,search.rs}, crates/bower-ui/src/root/tests/search.rs
  - Test: `cargo test -p bower-ui search`
  - Commit: `feat(ui): route search keys and traversal`
  - Why: R-202, R-205, R-206, R-207, R-213, N-42, A-83, D-199, D-209
  - Context: Read `on_key_press`, `overlay_key`, and `close_preview_key` in `keys.rs`. Read click entry points in `list.rs`.
  - Steps:
    1. Route search keys before `close_preview_key` and `overlay_key`.
    2. Consume every key while a search surface is open.
    3. Map printable keys and `Space` to query edits. Map `Backspace` to pop.
    4. Map `Enter` and `OK` to confirm. Map `Ctrl+Enter` and `Select all` to select-all.
    5. Map `Esc` to cancel and close without a pane change.
    6. During a session, consume unmodified `n` and `p` for wrapped cursor moves.
    7. End the session on any other key, pointer click, or pane and listing change.
    8. Add tests for key paths, marks, traversal wrap, `p` paste fallback, and click end.
  - Done when: `cargo test -p bower-ui search` passes and `p` runs paste after traversal ends.
  - Watch: `overlay_key` drops control chords. Do not let `close_preview_key` take search `Esc`.

## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| W5-T7 | Ended the traversal session in `tick_search` when the active tab focus differs from the captured pane, and at the `list.rs` click entry points. | Tab, focus, and pointer changes do not pass through one command hook. |
