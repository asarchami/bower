# theming: tasks

**Progress:** 0/9 tasks across 6 waves

- [ ] W1 0/1 [wave-1.md](waves/wave-1.md) Hierarchical typed `Theme` schema, Dark/Light presets, `general.theme`, and legacy-key migration errors
- [ ] W2 0/1 [wave-2.md](waves/wave-2.md) `RuntimeConfig.theme_mode`, `AppState.theme_mode`, and `view:toggle-theme` command
- [ ] W3 0/1 [wave-3.md](waves/wave-3.md) `LayoutMetrics`, hierarchical `SectionId`/`ResolvedSection` engine, Dark+Light WCAG `>= 4.5` gates, and temporary compile bridge
- [ ] W4 0/3 [wave-4.md](waves/wave-4.md) Migrate standalone views, file picker, and overlays (incl. `ViewSettings` Dark/Light toggle) to `SectionId` + `LayoutMetrics`
- [ ] W5 0/2 [wave-5.md](waves/wave-5.md) Migrate remaining `root/` draw sites and wire `ThemeMode` boot/reload in `bower`
- [ ] W6 0/1 [wave-6.md](waves/wave-6.md) Delete temporary legacy bridge, update `tests/theme.rs` for `SectionId`, and run full verification gate

## Manual checks

Run in a live Bower window and file picker after W6 passes automated tests (`C-2`).

- [ ] M-1 (`R-7`, `R-8`): Switch between Dark and Light themes via `View settings` -> `Theme` row and via command palette `Toggle light/dark theme`; verify crisp contrast and zero unreadable labels across sidebar, panes, header, tab bar, status bar, and overlays.
- [ ] M-2 (`R-9`, `AG-2`): Launch the portal file picker in both Dark and Light modes and confirm it matches the main app's sidebar, path header, entries, tooltips, and dialogs.
- [ ] M-3 (`R-1`, `R-2`, `R-4`, `R-5`, `R-6`): Edit `~/.config/bower/theme.toml` live (set `[palette] accent`, `[typography] family`, `[icons] size`, `[overlay] radius = 6.0` / `opacity = 0.96`) and confirm hot-reload updates all child overlays, tooltips, fonts, and icons without restart.
- [ ] M-4 (`R-3`, `A-5`): Place an old `[surface.sidebar]` or `[region]` key in `theme.toml` and confirm Bower keeps the last good theme and shows a clear migration error naming the new hierarchical section.
