# main-panel: wave 6

Depends on: W5
Delivers: `Overlay::ViewSettings` popover, `Overlay::OpenWith` `.desktop` chooser (with zero `Paste` button on `Open with` / `Custom command`), Dolphin-style 2-column `Properties` dialog, removal of `Ctrl+l` path-bar hijack, full `FocusId::Breadcrumb` keyboard nav (`C-k`/`h`/`l`/`Enter`/`Esc`/`C-j`), 2D `Icons` / `Columns` keyboard nav, and item-anchored `,,` context menu in panes.
Shared interfaces: `docs/main-panel/design.md` (`Approach` steps 2–6)

- [x] W6-T1 Implement `ViewSettings`/`OpenWith`/`Properties` overlays, breadcrumb keyboard nav, remove `C-l` hijack, and anchor `,,` below selected item | files: crates/bower-ui/src/root/overlay.rs, crates/bower-ui/src/root/keys.rs, crates/bower-ui/src/root/commands.rs, crates/bower-ui/src/root/tests/nav_ux.rs, crates/bower-ui/src/root/tests/menu.rs | test: cargo test -p bower-ui && cargo test -p bower-ui --test theme | commit: feat(ui): add ViewSettings/OpenWith/Properties overlays, breadcrumb keys, and anchored pane menu
  - Why: R-1, R-2, R-3, R-4, R-5, R-6, R-7, R-11, R-12, R-13, AG-1, N-2, C-2, D-5
  - Context: Read `crates/bower-ui/src/root/overlay.rs` (`Overlay` L70–105, `derive_overlay` L156–200, `overlay_element_of` L277–295, `text_element` L1750–1800, `properties_element` L2038–2058) and `crates/bower-ui/src/root/keys.rs` (`on_key_press_inner` L88–135, `overlay_panel_key` L216–235, `keyboard_menu_target` L419–437, `keyboard_menu_geometry` L489–531, `path_bar_combo` L1241–1256).
  - Steps:
    1. In `keys.rs`:
       - Remove `path_bar_combo` `Ctrl+l` intercept (`AG-1`, `R-11`) so `Ctrl+l` and `Ctrl+h` always dispatch `focus:right` / `focus:left` through the keymap.
       - Add `breadcrumb_key` handler when `FocusId::Breadcrumb(pane_id)` is focused: `h`/`Left` and `l`/`Right` move `breadcrumb_cursor` across segments + 4 toolbar buttons; `Enter` calls `activate_breadcrumb_item`; `Esc` exits `PathBar` (if active) back to `Breadcrumb` or returns to `FocusId::Pane(pane_id)`; `Ctrl+j` returns to `FocusId::Pane(pane_id)`.
       - Route `h`/`l`/`j`/`k` in `ViewMode::Icons` to 2D grid cursor movement and in `ViewMode::Columns` to Miller column navigation (`h` parent column, `l`/`Enter` open dir into next column).
       - Update `keyboard_menu_geometry` for `FocusId::Pane(id)` to compute `(x, y)` directly below the selected item via `PaneView::selected_item_anchor` (across `Details`, `Icons`, and `Columns`), clamped inside window bounds (`R-5`).
    2. In `overlay.rs`:
       - Add `Overlay::ViewSettings` and `Overlay::OpenWith` variants (and handle both in `derive_overlay`, `overlay_element_of`, and `overlay_panel_key` in `keys.rs`).
       - Render `ViewSettings` as an anchored popover (`surface: "menu"`) with Mode (`Icons`/`Details`/`Columns`), Details column checkboxes, Sort options, and `Show hidden`, navigable by both keyboard (`j`/`k`/`Enter`/`Esc`) and mouse click/hover.
       - Render `OpenWith` as a modal/popover listing matched `DesktopApp`s + `"Custom command…"` (`j`/`k`/`Enter`/`Esc` + click/hover); in `text_element` (L1781), set `show_paste = !matches!(spec.prompt.as_str(), "Archive name" | "Open with" | "Custom command")` (`AG-1`, `D-5`).
       - Upgrade `properties_element` (L2038) to render the Dolphin-style 2-column structured `PropertiesPanel` with hoverable click-to-copy fields and a `Close` button.
    3. Add unit tests for `Ctrl+l` cycling in 1-pane mode, `Ctrl+k`/`h`/`l`/`Enter`/`Esc`/`Ctrl+j` breadcrumb navigation, `OpenWith` having zero `Paste` button, `ViewSettings` popover, `Properties` dialog, and item-anchored `keyboard_menu_geometry`.
  - Done when: `cargo test -p bower-ui && cargo test -p bower-ui --test theme` pass.
  - Watch: Do not add unregistered surface names or literal style values (`tests/theme.rs`).

## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| W6-T1 | Updated stale `Ctrl+l` path-bar tests in `root/tests/nav_ux.rs` to open the path bar through `Ctrl+k` / current segment | R-11 and AG-1 remove the `Ctrl+l` intercept; the path-bar coverage stays through the new breadcrumb route |
| W6-T1 | Routed `file:open-with` in `root/commands.rs` to the new chooser and updated the stale pointer test in `root/tests/menu.rs` to click the `Custom command…` row | R-6 requires the real `.desktop` chooser with a paste-free custom prompt instead of the legacy direct prompt |
| W6-T1 | Added a `ViewSettings` and `OpenWith` overlay priority before `Input` in `derive_overlay` | The custom-command prompt must replace the chooser, and `Esc` must close the top overlay only |
