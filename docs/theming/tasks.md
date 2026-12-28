# theming: tasks

**Progress:** 10/10 tasks across 7 waves

- [x] W1 1/1 [wave-1.md](waves/wave-1.md) Hierarchical typed `Theme` schema, Dark/Light presets, `general.theme`, and legacy-key migration errors
- [x] W2 1/1 [wave-2.md](waves/wave-2.md) `AppState.theme_mode` and `view:toggle-theme` command
- [x] W3 1/1 [wave-3.md](waves/wave-3.md) Complete `LayoutMetrics`, `SectionId`/`ResolvedSection` engine, contrast gates, and temporary bridge
- [x] W4 3/3 [wave-4.md](waves/wave-4.md) Migrate standalone views, file picker, and overlays plus toggle persistence and row
- [x] W5 2/2 [wave-5.md](waves/wave-5.md) Migrate remaining `root/` views, sync hot reload, and wire boot and persistence
- [x] W6 1/1 [wave-6.md](waves/wave-6.md) Remove the bridge, update `tests/theme.rs`, and run the full gate
- [x] W7 1/1 [wave-7.md](waves/wave-7.md) Verification fixes: reset `hover_token_set` on theme toggle, apply `icon_size` to pane/picker icons, and replace leftover `heading_size` caption uses

## Manual checks

Run these checks in a live Bower window and file picker after W6 passes automated tests (`C-2`).

- [ ] M-1 (`R-7`, `R-8`): Toggle Dark and Light through the `Light theme` row and the command palette. Check contrast and readability across every surface.
- [ ] M-2 (`R-9`, `AG-2`): Launch the portal picker in Dark and Light modes. Confirm it matches the main app sidebar, path header, entries, tooltips, and dialogs.
- [ ] M-3 (`R-1`, `R-2`, `R-4`, `R-5`, `R-6`): Edit `theme.toml` live. Set `[palette] accent`, `[typography] family`, `[icons] size`, and `[overlay] radius` and `opacity`. Confirm overlays, tooltips, fonts, and icons update without restart.
- [ ] M-4 (`R-3`, `A-5`): Put an old `[surface.sidebar]`, `[region]`, or `[palette] sidebar` key in `theme.toml`. Confirm Bower keeps the last good theme and shows one migration error with the replacement.
- [ ] M-5 (`R-8`, `R-9`, `A-6`): Toggle to Light, restart Bower, and launch the picker. Confirm all three use Light mode. Confirm `config.toml` keeps its comments.
- [ ] M-6 (`R-8`, `A-6`): Make `config.toml` read-only and toggle the theme. Confirm the mode changes in memory and Bower shows one error notice.
