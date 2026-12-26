# ux-ergonomics: tasks

**Progress:** 16/16 tasks across 7 waves

Waves land `bower-fs` and `bower-config` foundations first, then `bower-core` types/registry and standalone UI/persist modules, then core commands + pane/status + picker model/actions, then main-window nav/layout and picker view parity in parallel, then conflict/bulk-rename modals, then search upgrades, and finally historical doc cleanups and the full workspace verification gate.

- [x] W1 5/5 [wave-1.md](waves/wave-1.md) `SortOptions`, 4 new archive formats, `.trashinfo` `DeletionDate` + per-mount trash, NUL `find` + `rg` content search, and `[general]` config keys + `LineMode::All`
- [x] W2 3/3 [wave-2.md](waves/wave-2.md) `bower-core` types/registry (`Outcome::Conflict`, `SortOptions`, `FrecencyStore`, `editor_rename`, `DragCancel`, `find:current` SSH), `icons`/`rename`/`palette`/`menu`, and atomic frecency persistence
- [x] W3 3/3 [wave-3.md](waves/wave-3.md) Core commands (`view`, `ConflictPrompt`, `split_archive_suffix`, Trash metadata), `PaneView`/`StatusView` symlinks + `LineMode::All`, and picker model/actions/keys parity
- [x] W4 2/2 [wave-4.md](waves/wave-4.md) Main-window breadcrumbs + `Ctrl+L` path bar + frecency overlay + resize handles, and picker view/dynamic rows/context menu/preview parity
- [x] W5 1/1 [wave-5.md](waves/wave-5.md) Visual conflict-resolution modal (`Overlay::Conflict`) and dual-mode Bulk Rename modal (`RenameForm` + Wayland `$EDITOR`)
- [x] W6 1/1 [wave-6.md](waves/wave-6.md) Search modal upgrades (`find:current` on SSH, open in new tab/split, and `rg` content search)
- [x] W7 1/1 [wave-7.md](waves/wave-7.md) Historical doc cleanups (`Q-3`), full workspace verification gate, and live desktop manual checklist
