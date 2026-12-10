# Wave 4 — file operations and tasks

The plan, the stream, the task list, and the confirm. Edges: W2, W3.

- [x] W4-T1 Add the plan builder and the conflict policy: `Replace`, `KeepBoth`, `Skip`, `Ask each` (design 21, DR-9) | test: each policy produces the expected `PlanItem` list | commit: `feat(core): add the plan builder`
- [x] W4-T2 Add the chunked copy and move stream with a 1 MiB chunk and a cancel check (R-31, design 4) | test: a 5 MiB copy reports `Progress` and a cancel stops inside one chunk | commit: `feat(fs): add the chunked transfer`
- [x] W4-T3 Add the `trash` call and the `remove` fallback (D-6, design 3.2) | test: a `tempfile` entry reaches the trash and a backend without trash falls back | commit: `feat(fs): add the trash call`
- [x] W4-T4 Add `TaskEngine::submit`, `cancel`, and `snapshot` on the io pool (design 3.5, R-30) | test: two plans run at once and one cancel leaves the other running | commit: `feat(core): add the task engine`
- [x] W4-T5 Add the task list panel and the `task:list` and `task:cancel` commands (R-30) | test: the panel shows a byte count and a cancel row | commit: `feat(ui): add the task list panel`
- [x] W4-T6 Add the confirm row and the conflict row as palette input rows (R-27, AG-1, R-70) | test: `confirm_delete = "never"` skips the row and `"always"` shows it | commit: `feat(ui): add the confirm and conflict rows`
- [ ] W4-T7 Wire `file:copy`, `file:move`, `file:trash`, `file:delete`, `paste:copy`, `paste:move` to the plan builder (R-14, R-27) | test: each command builds one plan from the mark set, or from the cursor entry | commit: `feat(core): wire the file commands`
