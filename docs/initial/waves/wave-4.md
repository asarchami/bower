# Wave 4 — file operations and tasks

The plan, the stream, the task list, and the confirm. Edges: W2, W3.

- [x] W4-T1 Add the plan builder and the conflict policy: `Replace`, `KeepBoth`, `Skip`, `Ask each` (design 21, DR-9) | test: each policy produces the expected `PlanItem` list | commit: `feat(core): add the plan builder`
- [x] W4-T2 Add the chunked copy and move stream with a 1 MiB chunk and a cancel check (R-31, design 4) | test: a 5 MiB copy reports `Progress` and a cancel stops inside one chunk | commit: `feat(fs): add the chunked transfer`
- [x] W4-T3 Add the `trash` call and the `remove` fallback (D-6, design 3.2) | test: a `tempfile` entry reaches the trash and a backend without trash falls back | commit: `feat(fs): add the trash call`
- [x] W4-T4 Add `TaskEngine::submit`, `cancel`, and `snapshot` on the io pool (design 3.5, R-30) | test: two plans run at once and one cancel leaves the other running | commit: `feat(core): add the task engine`
- [x] W4-T5 Add the task list panel and the `task:list` and `task:cancel` commands (R-30) | test: the panel shows a byte count and a cancel row | commit: `feat(ui): add the task list panel`
- [x] W4-T6 Add the confirm row and the conflict row as palette input rows (R-27, AG-1, R-70) | test: `confirm_delete = "never"` skips the row and `"always"` shows it | commit: `feat(ui): add the confirm and conflict rows`
- [x] W4-T7 Wire `file:copy`, `file:move`, `file:trash`, `file:delete`, `paste:copy`, `paste:move` to the plan builder (R-14, R-27) | test: each command builds one plan from the mark set, or from the cursor entry | commit: `feat(core): wire the file commands`

## Notes

- W4-T1. The plan types live in `bower-core` (design 3.5), so the commit scope
  is `core` and not `fs`. The wave line now says so.
- W4-T2. `Local::copy` runs `copy_chunked`, so the key path and the drop path
  share one chunk rule.
- W4-T3. `trash::send` answers `Trashed` or `Removed`. `Local::trash` reports
  `Ok` for both, and the task list names the substitution when W9 adds the
  notification row.
- W4-T4. The engine uses `std::thread` with a mutex queue and a `Condvar`.
  It adds no crate, so the design note in section 4 that names `crossbeam`
  stays a plan for a later wave.
- W4-T4. `Plan::total_bytes` counts a directory source by its entry size
  only. A tree total arrives with the walk in W8.
- W4-T6. `ConfirmDelete::Big` asks at 100 MiB. `config.toml` holds no
  threshold key, so `input::BIG_BYTES` holds the number.
- W4-T7. `file:delete` always returns the confirm row. The `confirm_delete`
  rule reaches the call from the view in W6.

## Wave close

- Gate: `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D
  warnings`, and `cargo test --workspace` all pass. Result: pass, 161 tests.
- C-6 check: `cargo deny check` passes. The `trash` crate adds eight
  permissive dependencies.
- D-35 check: `cargo +stable check -p bower-ui --lib` still fails on stable
  1.94.1 with `trim_prefix_suffix`. The pin stays.
- The pane view and the task panel are not yet mounted in the shell. W6
  places the keymap views.
