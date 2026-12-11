# Wave 8 — archives, rename form, search

The remaining file and search commands. Edges: W4, W6.

- [x] W8-T1 Add `ArchiveEngine` with `zip`, `tar`, and `flate2` and the suffix rule (R-38, D-27) | test: one archive of each format extracts and a bad archive leaves a message | commit: `feat(fs): add the archive engine`
- [x] W8-T2 Add the staged rename form with the old name, the new name, and the preview (R-29) | test: three rows apply as one plan and `Esc` changes no name | commit: `feat(ui): add the staged rename form`
- [x] W8-T3 Add the create commands and the `file:open-with` opener rules (R-28, R-36) | test: each create command makes one entry and a MIME rule wins over a suffix rule | commit: `feat(core): add the create and opener commands`
- [x] W8-T4 Add `app:shell` and `app:terminal` with the two config keys (R-37, D-16) | test: the child starts in the pane directory and neither command waits | commit: `feat(core): add the shell and terminal commands`
- [x] W8-T5 Add `find:current` on the io pool with a generation key and the fuzzy match (R-73, R-74, R-75, DR-11) | test: a typed prefix keeps order and a stale generation drops | commit: `feat(core): add the local search`
- [x] W8-T6 Add the `fd`, `rg`, and `walkdir` runners and the `find:recursive` stream in chunks of 512 (R-34, D-30) | test: each engine returns rows and `Esc` keeps the arrived rows | commit: `feat(fs): add the recursive search`
- [x] W8-T7 Add the recursive result list and the jump to a result directory (design 22) | test: `pane:enter` on a result directory clears the search and moves the pane | commit: `feat(ui): add the recursive result list`
- [x] W8-T8 Wire the sort and filter commands and the four `linemode` values through the keymap (R-32, R-33, R-35) | test: each command changes the pane and survives a tab switch | commit: `feat(core): wire the view commands`

## Notes

- W8-T1. `deny.toml` gains `bzip2-1.0.6`, which the `zip` 9 tree holds. The
  licence is permissive and GPL compatible (C-6).
- W8-T4. The core builds a `ProcessSpec` and the app spawns the child, so a
  test starts no child and waits for nothing (D-40). `CmdCtx` gains the two
  template fields.
- W8-T6. `choose` and `from_setting` take the local `Engine`, because
  `bower-fs` reads one crate only. The caller turns `SearchEngine` into text.
- W8-T3. A create step has no source location, so it takes `CreateKind` and
  not `PlanKind`.
- W8-T7. `ResultRow` holds `is_dir`, so `enter` sends a directory to itself
  and a file to its parent directory.
- W8-T8. `Pane` gains `full`, the last read, so a hidden toggle and a filter
  give the rows back. `AppState` gains `linemode`.

## Wave close

- Gate: `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D
  warnings`, and `cargo test --workspace` all pass. Result: pass, 385 tests.
- C-6 check: `cargo deny check` passes.
- D-35 check: `cargo +stable check -p bower-ui --lib` still fails on stable
  1.94.1 with `trim_prefix_suffix`. The pin stays.
