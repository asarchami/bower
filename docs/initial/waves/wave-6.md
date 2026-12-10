# Wave 6 — keymap, palette, hints

The input surfaces. Edges: W2, W5.

- [x] W6-T1 Add the keymap loader: three sections, the `<leader>` expansion, the duplicate chord check, and the merge over `default_keys` (R-50, R-76, design 9) | test: a duplicate chord inside one section fails with a message, and a second `[mgr]` table names its line (DR-14) | commit: `feat(core): add the keymap loader`
- [x] W6-T2 Add the palette, the `:` line, and the input row with an argument (R-42, R-70) | test: a fuzzy title match selects the command and `tab:select 3` runs with the argument | commit: `feat(ui): add the palette and the input row`
- [ ] W6-T3 Add the hint panel: the `hint_delay` timer, ten rows, and the live keymap read (R-67, R-68, DR-10) | test: a prefix with two children opens the panel and a remap shows at once | commit: `feat(ui): add the hint panel`
- [ ] W6-T4 Add the keymap editor: `Record`, `Clear`, `Reset`, `Reset all`, and `Save` (R-47, R-48, D-31) | test: a recorded chord lands in `keymap.toml` and a conflict shows the other command name | commit: `feat(ui): add the keymap editor`
- [ ] W6-T5 Add the context menu from the registry, filtered by group and by selection (R-40) | test: the menu holds no disabled command and one row per match | commit: `feat(ui): add the context menu`
- [x] W6-T6 Add the registry-to-table test: every `CommandId` holds one row in design 9.1 and the reverse (D-29) | test: `cargo test -p bower-core --test registry` fails on a stray id | commit: `test(core): check the command registry`
