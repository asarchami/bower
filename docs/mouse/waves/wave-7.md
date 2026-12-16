# mouse: wave 7

Depends on: W6
Delivers: A proven mouse feature with all checks green, the manual pointer check done, and docs closed.
Shared interfaces: none

- [x] W7-T1 Run the mouse feature gate and manual pointer check | files: docs/mouse/tasks.md, docs/mouse/requirements.md, docs/README.md, AGENTS.md | test: `cargo test --workspace && cargo clippy --workspace --all-targets -- -D warnings && cargo fmt --all -- --check` | commit: `chore(mouse): close mouse feature`
  - Why: R-173 to R-192, N-34 to N-39, C-34, C-35, C-36, AG-26 to AG-32
  - Context: Read `design.md` sections "Mouse support", "Context menus by location", and "Testing". Read `AGENTS.md` and all current wave files.
  - Steps:
    1. Run the test, clippy, and fmt command. Fix failures in the owning file.
    2. Run `cargo test -p bower --features portal`.
    3. Run the rule check: `rg -n "Mouse parity" AGENTS.md` and `rg -n "## Mouse support" docs/mouse/design.md`.
    4. Use a temporary XDG home and a live window. Check sidebar left and right click, pane select, double click, Ctrl-click, right-click row and empty area, wheel, tab click/middle/right, overlay rows and backdrop close, notice dismiss, menu anchor at all edges, target rows, shortcut hints, hover, and row click.
    5. Check drag: marked set drag, 600 ms directory open, nested open, `Esc` return, release stay, `Shift` move, `Ctrl` copy, `Ctrl` duplicate on source, and target highlight. Check that one gesture runs one action.
    6. Write one `Decisions made during implementation` row for each judgment call. Mark every task `[x]` only after its checks pass, then set requirements status to `done` and the docs index row to `done`.
  - Done when: Every command exits 0, the manual checks pass, every task is checked, and requirements plus index show `done`.

## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| W7-T1 | Used a virtual Wayland pointer and keyboard with a temporary XDG home for the live check | The session has no physical pointer automation tool, and the live window still receives real pointer and key events |
