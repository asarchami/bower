# sidebar: tasks

**Progress:** 17/17 tasks across 10 waves

- [x] W1 2/2 [wave-1.md](waves/wave-1.md) Config schema for `sidebar.toml` and default keymap bindings (`,,`, `t`, `z`)
- [x] W2 1/1 [wave-2.md](waves/wave-2.md) Core sidebar model (`PlaceKind::Device`, `SidebarSection`, Videos/Music, mount filter, merged `Places`, reorder/collapse)
- [x] W3 3/3 [wave-3.md](waves/wave-3.md) Core sidebar/context-menu commands, UI icons & sidebar surface tokens, and dispatch hint fallback
- [x] W4 2/2 [wave-4.md](waves/wave-4.md) Sidebar view overhaul (headings, collapse, scroll, cues, tooltip) and context menu targets
- [x] W5 1/1 [wave-5.md](waves/wave-5.md) `Persist::sidebar` trait hook, `DiskPersist` storage, and desktop boot mount/XDG wiring
- [x] W6 1/1 [wave-6.md](waves/wave-6.md) `Root` state, mount refresh, persistence triggers, row-relative `,,` menu anchor, and action helpers
- [x] W7 1/1 [wave-7.md](waves/wave-7.md) `Root` drag-to-reorder, pointer handlers, tooltip overlay, and full workspace verification gate
- [x] W8 2/2 [wave-8.md](waves/wave-8.md) Verification fixes: guard `FavoriteFilesMore` reorder, preserve unplugged device order, and clear new `codescan` complexity/panic findings
- [x] W9 3/3 [wave-9.md](waves/wave-9.md) Live-use fixes: root/external `Devices` filter, persistent tooltip with favorite full paths, and context-menu cancel recovery
- [x] W10 1/1 [wave-10.md](waves/wave-10.md) Keyboard `,,` context-menu card attached to the selected sidebar row

## Manual checks

Run in a live Bower window after W7 passes automated tests (`C-2`).

- [ ] M-1 (`R-1`, `R-2`, `R-5`, `R-6`, `R-8`): Confirm plain-text headings `Places` (including `Videos`, `Music`, and user-added folders), `Remote`, and `Favorite files`, with uniform slightly larger sidebar icons.
- [ ] M-2 (`R-4`, `R-13`): Mount an external USB/disk — `Devices` appears live with compact free space and a hover `⏏` button; click `⏏` to unmount and verify `Devices` hides when no external disks remain.
- [ ] M-3 (`R-7`, `R-15`): Drag-reorder rows in `Places`, `Remote`, and `Favorite files`, press `J`/`K` to reorder, collapse a section by clicking its heading and by pressing `z`, then restart Bower and confirm order and collapsed state persist.
- [ ] M-4 (`R-9`, `R-12`, `R-14`, `R-16`, `R-17`): Hover a truncated long sidebar name and confirm floating full-name tooltip causes zero layout shift; verify active-location highlight when pane is focused, wheel scroll + cursor-follow, `Remote` connected dot, dimmed missing favorite, and non-empty `Trash` cue.
- [ ] M-5 (`R-10`, `R-11`): Press `,,` in the sidebar and in a pane to open the context menu near the selected row; press `t` / `Ctrl+Enter` and middle-click a sidebar row to open it in a new tab; confirm `,l` / `,M` / `,U` / `,X` still work.
