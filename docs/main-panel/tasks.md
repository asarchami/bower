# main-panel: tasks

**Progress:** 15/15 tasks across 10 waves

- [x] W1 1/1 [wave-1.md](waves/wave-1.md) `DetailsColumn`, `details_columns`, `auto_hide_single_tab` config and `.desktop`/MIME app discovery
- [x] W2 1/1 [wave-2.md](waves/wave-2.md) Core `FocusId::Breadcrumb`, per-pane detail columns, wrapping `C-h`/`C-l`, `C-k`/`C-j`, and runtime config
- [x] W3 3/3 [wave-3.md](waves/wave-3.md) UI toolbar icons and surface tokens, tab bar `+` button, and structured `PropertiesPanel`
- [x] W4 1/1 [wave-4.md](waves/wave-4.md) `PaneView` sortable `Details` headers and configurable columns
- [x] W5 1/1 [wave-5.md](waves/wave-5.md) `Root` state, config wiring, `OpenWith` discovery/launch, `Properties` metadata, and action helpers
- [x] W6 1/1 [wave-6.md](waves/wave-6.md) `Root` overlays (`ViewSettings`, `OpenWith` without `Paste`, `Properties` dialog), breadcrumb keyboard nav, and item-anchored `,,`
- [x] W7 1/1 [wave-7.md](waves/wave-7.md) `Root` breadcrumb toolbar and tooltips, `+`/auto-hide tab bar, detail pointer handlers, and full verification gate
- [x] W8 1/1 [wave-8.md](waves/wave-8.md) Verification fixes: `tab.focus` wrap sync, hidden-tabbar `,,` anchor, and `View settings` anchor
- [x] W9 1/1 [wave-9.md](waves/wave-9.md) Verification fixes: scroll-aware `,,` anchors, `Ctrl+j` path-bar exit, C-2 keyboard parity, and R-7 task-file reconciliation
- [x] W10 1/1 [wave-10.md](waves/wave-10.md) Keep only `Details` view, add stepwise `q`/`Q` close keys, and add row-name ellipsis with full-name tooltip

## Manual checks

Run in a live Bower window after W10 passes automated tests (`C-2`).

- [ ] M-1 (`R-1`, `R-13`): Hover all four breadcrumb right-side glyph buttons (`Split V`, `Split H`, `Search`, `View settings`) to confirm icons and tooltips. Click each and verify the View settings popover toggles detail columns, changes sort, and toggles hidden files.
- [ ] M-2 (`R-2`, `R-3`): Click detail column headers to sort and reverse, and toggle `Size`/`Modified`/`Permissions`/`Owner`/`Group`/`Type` in View settings.
- [ ] M-3 (`R-5`, `R-6`, `R-7`, `R-8`, `AG-1`): Press `,,` in the pane and confirm the context menu opens directly below the selected row. Open `Open with` and verify real `.desktop` apps appear, and `"Custom command…"` has no `Paste` button. Open `Properties` and copy a field. Right-click empty pane area and verify Sort options.
- [ ] M-4 (`R-9`, `R-10`): Click `+` on the right of the tab bar to open a new tab. Enable `auto_hide_single_tab = true` and verify the tab bar hides with one tab and reappears on two tabs.
- [ ] M-5 (`R-11`, `R-12`): Press `Ctrl+h` and `Ctrl+l` in single-pane and split-pane modes to verify clean region cycling. Press `Ctrl+k` to focus the breadcrumb, step with `h`/`l`, press `Enter` on the current segment to edit the path, `Esc` to exit edit, and `Ctrl+j` to return to the pane.
- [ ] M-6 (`R-14`): With a split tab, press `q` to close one pane. With one pane and two tabs, press `q` to close the active tab. With one pane and one tab, press `q` to quit the app. In any state, press `Q` to quit at once.
- [ ] M-7 (`R-15`): Resize the window or enable more detail columns so a row name exceeds the name column width. Confirm the name ends with an ellipsis and hovering shows a floating tooltip with the full name.
