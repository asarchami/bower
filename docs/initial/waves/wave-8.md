# Wave 8 — archives, rename form, search

The remaining file and search commands. Edges: W4, W6.

- [x] W8-T1 Add `ArchiveEngine` with `zip`, `tar`, and `flate2` and the suffix rule (R-38, D-27) | test: one archive of each format extracts and a bad archive leaves a message | commit: `feat(fs): add the archive engine`
- [x] W8-T2 Add the staged rename form with the old name, the new name, and the preview (R-29) | test: three rows apply as one plan and `Esc` changes no name | commit: `feat(ui): add the staged rename form`
- [x] W8-T3 Add the create commands and the `file:open-with` opener rules (R-28, R-36) | test: each create command makes one entry and a MIME rule wins over a suffix rule | commit: `feat(core): add the create and opener commands`
- [ ] W8-T4 Add `app:shell` and `app:terminal` with the two config keys (R-37, D-16) | test: the child starts in the pane directory and neither command waits | commit: `feat(core): add the shell and terminal commands`
- [x] W8-T5 Add `find:current` on the io pool with a generation key and the fuzzy match (R-73, R-74, R-75, DR-11) | test: a typed prefix keeps order and a stale generation drops | commit: `feat(core): add the local search`
- [x] W8-T6 Add the `fd`, `rg`, and `walkdir` runners and the `find:recursive` stream in chunks of 512 (R-34, D-30) | test: each engine returns rows and `Esc` keeps the arrived rows | commit: `feat(fs): add the recursive search`
- [ ] W8-T7 Add the recursive result list and the jump to a result directory (design 22) | test: `pane:enter` on a result directory clears the search and moves the pane | commit: `feat(ui): add the recursive result list`
- [ ] W8-T8 Wire the sort and filter commands and the four `linemode` values through the keymap (R-32, R-33, R-35) | test: each command changes the pane and survives a tab switch | commit: `feat(core): wire the view commands`
