# main-panel: tasks

**Progress:** 12/14 tasks across 9 waves

- [x] W1 2/2 [wave-1.md](waves/wave-1.md) Config schema (`ViewMode`, `DetailsColumn`, `auto_hide_single_tab`) and `.desktop`/MIME app discovery
- [x] W2 1/1 [wave-2.md](waves/wave-2.md) Core `FocusId::Breadcrumb`, per-pane view modes/columns, wrapping `C-h`/`C-l`, `C-k`/`C-j`, and view commands
- [x] W3 3/3 [wave-3.md](waves/wave-3.md) UI icons & surface tokens, tab bar `+` button, `PaneEmpty` view modes, and structured `PropertiesPanel`
- [x] W4 1/1 [wave-4.md](waves/wave-4.md) `PaneView` directory view modes: sortable `Details` columns, responsive virtualized `Icons` grid, and Miller `Columns`
- [x] W5 1/1 [wave-5.md](waves/wave-5.md) `Root` state, config wiring, Miller column async reads, `OpenWith` discovery/launch, `Properties` metadata, and action helpers
- [x] W6 1/1 [wave-6.md](waves/wave-6.md) `Root` overlays (`ViewSettings`, `OpenWith` without `Paste`, `Properties` dialog), breadcrumb keyboard nav, and item-anchored `,,`
- [x] W7 1/1 [wave-7.md](waves/wave-7.md) `Root` breadcrumb toolbar + tooltips, `+`/auto-hide tab bar, view-mode pointer handlers, and full verification gate
- [x] W8 2/2 [wave-8.md](waves/wave-8.md) Verification fixes: `tab.focus` wrap sync, `Icons` click/scroll sync, `Columns` Enter & horizontal scroll, hidden-tabbar `,,` anchor, and `View settings` anchor
- [ ] W9 0/2 [wave-9.md](waves/wave-9.md) Verification fixes: scroll-aware `,,` anchors, `Ctrl+j` path-bar exit, C-2 keyboard parity, and R-7 task-file reconciliation

## Manual checks

Run in a live Bower window after W7 passes automated tests (`C-2`).

- [ ] M-1 (`R-1`, `R-13`): Hover all four breadcrumb right-side glyph buttons (`Split V`, `Split H`, `Search`, `View settings`) to confirm icons + tooltips; click each and verify the View settings popover switches modes, toggles columns, changes sort, and toggles hidden files.
- [ ] M-2 (`R-2`, `R-3`, `R-4`): Switch between `Icons` (resize window to verify responsive column count), `Details` (click column headers to sort/reverse and toggle `Size`/`Modified`/`Permissions`/`Owner`/`Group`/`Type`), and `Columns` (navigate deep directories with `h`/`l` and click).
- [ ] M-3 (`R-5`, `R-6`, `R-7`, `R-8`, `AG-1`): Press `,,` in `Details`, `Icons`, and `Columns` views and confirm the context menu opens directly below the selected item; open `Open with` and verify real `.desktop` apps appear (and `"Custom command…"` has no `Paste` button); open `Properties` dialog and copy a field; right-click empty pane area and verify Sort + View Mode options.
- [ ] M-4 (`R-9`, `R-10`): Click `+` on the right of the tab bar to open a new tab; enable `auto_hide_single_tab = true` and verify the tab bar hides with 1 tab and reappears on 2 tabs.
- [ ] M-5 (`R-11`, `R-12`): Press `Ctrl+h` / `Ctrl+l` in single-pane and split-pane modes to verify clean region cycling (no `Ctrl+l` path-bar hijack); press `Ctrl+k` to focus breadcrumb, step with `h`/`l`, press `Enter` on current segment to edit path, `Esc` to exit edit, and `Ctrl+j` to return to the pane.
