# theming: wave 4

Depends on: W3
Delivers: Standalone views, file picker, and overlays move to `SectionId` and `LayoutMetrics`. Tooltips use `OverlayTooltip`. The picker matches the main app. `ViewSettings` gets a persisted `Light theme` row.
Shared interfaces: `docs/theming/design.md` (`Approach` step 4, `Mouse support`, `Data and interfaces`)

- [x] W4-T1 Migrate standalone views | files: crates/bower-ui/src/{sidebar,pane,tabbar,status,tasks,notification,shell}.rs | test: cargo test -p bower-ui --lib | commit: feat(ui): migrate standalone views
  - Why: R-1, R-2, R-4, R-5, R-6, R-10, N-2
  - Context: Read `surface.rs` (`SectionId`, `ResolvedSection`) and `layout_metrics.rs` (`LayoutMetrics`). Read the seven view files and their current tests.
  - Steps:
    1. Replace `surface::resolve(&theme, "...")` with `resolve_section(&self.theme, SectionId::...)` plus `LayoutMetrics` role geometry in all seven files.
    2. Map sections as follows. `sidebar.rs` uses `Sidebar`, `SidebarHeading`, and `OverlayTooltip`. `pane.rs` uses `MainPane`. `tabbar.rs` uses `MainTabbar`. `status.rs` uses `MainStatus`.
    3. `tasks.rs` uses `OverlayPanel`. `notification.rs` uses `OverlayNotice`. `shell.rs` uses `Window` and `MainStatus`.
    4. Use `style.small_size` for the `Devices` free-space suffix, the `SSH` badge, and the `TaskPanel` cancel text (`R-4`).
    5. Use `style.clear` instead of `token("palette", "transparent")` in `sidebar.rs` (`R-6`).
    6. Map sidebar cues per design. Use `Sidebar.border.focus_color` for the active marker. Use `Sidebar.accent` for `Remote` and `Trash` dots. Use `Sidebar.fg` for hover eject and `Sidebar.clear` otherwise.
    7. Use `SectionId::OverlayTooltip` and `metrics.tooltip_gap` in `SidebarView::tooltip_element`.
    8. Use typed `style.icons` for icons. Use `style.muted`, `style.hidden`, and `style.danger` in place of old field names.
    9. Update old `[surface.*]` TOML fixtures in all seven test suites to hierarchical sections. Keep the tests free of direct `token` calls outside test helpers.
  - Done when: `cargo test -p bower-ui --lib` passes and the scan reports no literal styles.
  - Watch: Do not edit `layout_metrics.rs`. Report a missing role field as a W3 defect.

## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| W4-T1 | Kept temporary `PaneStyle` and `NoticeStyle` traits for remaining root callers | W5 owns `root/list.rs` and `root/render.rs`. The traits keep the workspace compiling until then. |
| W4-T1 | Kept flat pane style fields for `PaneView` and `PaneDelegate` callers | Root caller migration belongs to W5. Pane drawing uses `ResolvedSection` and `LayoutMetrics`. |
| W4-T1 | Did not refactor pre-existing long functions and duplication blocks in migrated views | Baseline codescan has the same rule and symbol categories. These findings are existing debt, not new defects. |
| W4-T2 | Mapped the picker context menu to `OverlayMenu` | R-9 and AG-2 require picker parity with the main app menu section. |
| W4-T2 | Used `cargo test -p bower-ui --lib picker` as the task proof | `tests/theme.rs` is a stale integration test owned by W6 and does not compile before W6. |
| W4-T2 | Did not refactor pre-existing long functions and duplication blocks in picker files | Baseline codescan has the same rule categories. These findings are existing debt. |
| W4-T3 | Removed `named_panel` and `Root::panel` | The overlay now resolves typed sections directly. W6 replaces the old test assertion. |
| W4-T3 | Kept legacy `ResolvedSurface` helpers in `overlay.rs` for `render.rs` | W5 migrates the remaining root callers. The helpers do not call `surface::resolve`. |
| W4-T3 | Did not refactor pre-existing long functions and duplication blocks in `overlay.rs` | Baseline codescan has the same rule and symbol categories. These findings are existing debt. |

- [x] W4-T2 Unify picker on shared sections | files: crates/bower-ui/src/picker/{view,run,tests}.rs | test: cargo test -p bower-ui picker | commit: feat(picker): share main theme sections
  - Why: R-1, R-3, R-6, R-7, R-9, AG-2, D-2
  - Context: Read `picker/view.rs` (`PickerSurfaces::resolve`, `editing_path_row`, `places_column`, `tooltip_layer`), `picker/run.rs`, and the design section mapping.
  - Steps:
    1. Replace the 10 `picker_*` lookups in `PickerSurfaces`. Map `picker_window` to `Window`, `picker_path` to `MainHeader`, `picker_places` to `Sidebar`, and `picker_entries` to `MainPane`.
    2. Map `picker_filter`, `picker_choices`, `picker_save`, `picker_new_folder`, and `picker_dialog` to `Picker`. Map `picker_messages` to `OverlayNotice`.
    3. Use `OverlayInput` for path editing and `OverlayTooltip` for picker tooltips. Add `LayoutMetrics` role values for picker geometry.
    4. Remove the `transparent` field from `PickerSurfaces`. Use `style.clear` for idle marker fill.
    5. Remove `token(&self.theme, "icon", class)`. Use typed `style.icons`. Map fifo, socket, char, and block kinds to the `file` colour.
    6. Update `picker/tests.rs` fixtures to hierarchical syntax. Remove direct token assertions in view tests.
    7. Add a parity test for Light mode and overrides. Editing `[palette]`, `[sidebar]`, or `[main.pane]` must change the picker like the main app (`AG-2`).
  - Done when: `cargo test -p bower-ui picker` passes.
  - Watch: Keep `Picker` parent as `OverlayInput`. Do not add picker-only duplication.

- [x] W4-T3 Overlays and theme row | files: crates/bower-ui/src/root/{overlay,mod,commands}.rs | test: cargo test -p bower-ui --lib | commit: feat(ui): overlay theme row
  - Why: R-1, R-2, R-6, R-8, R-10, C-2, A-4, A-6, D-7
  - Context: Read `root/overlay.rs` (`surface::resolve` sites, `view_settings_rows`, `view_settings_element`, pointer tests), `root/commands.rs` (`run_command`), and `root/mod.rs` (`Persist`, `Root`).
  - Steps:
    1. Replace `surface::resolve` in `overlay.rs` with `resolve_section(&self.theme, SectionId::OverlayMenu | OverlayInput | OverlayPanel | OverlayTooltip | OverlayNotice | Sidebar)` plus `LayoutMetrics`.
    2. Remove the dead `named_panel` helper. Use `panel_element` with resolved sections.
    3. Add a default `Persist::theme_mode(&self, _mode) -> Result<(), String>` method returning `Ok(())` in `root/mod.rs`.
    4. In `root/commands.rs`, detect `view:toggle-theme` after a handled run. Set `self.theme.mode = self.state.theme_mode`. Call `self.persist.theme_mode(mode)`.
    5. On a persistence error, call `self.notify_error(error)`. Keep the new mode in memory (`A-6`).
    6. Add a `Light theme` row at the end of `view_settings_rows`. Set `checked = self.state.theme_mode == ThemeMode::Light`. Dispatch `view:toggle-theme` on click or `Enter`.
    7. Use `OverlayMenu.hover_bg` for hover. Keep the existing cursor highlight and row pointer events (`C-2`).
    8. Update row-count tests. Add a persistence recorder test for `view:toggle-theme`.
    9. Add a pointer test for hover and click on the `Light theme` row. Check `Theme.mode` and `theme_mode` after the click.
    10. Update overlay test fixtures from `[surface.*]` to hierarchical sections.
  - Done when: `cargo test -p bower-ui --lib` passes and the overlay pointer test passes.
  - Watch: The row must use the same command path for pointer and keyboard. Do not add a context-menu row (`C-2`).
