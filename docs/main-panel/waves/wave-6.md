# main-panel: wave 6

Depends on: W5
Delivers: `Overlay::ViewSettings` popover, `Overlay::OpenWith` `.desktop` chooser (with no `Paste` button on `Open with` / `Custom command`), structured 2-column `Properties` dialog, removal of `Ctrl+l` path-bar hijack, full `FocusId::Breadcrumb` keyboard nav, and item-anchored `,,` context menu in panes.
Shared interfaces: `docs/main-panel/design.md` (`Approach` steps 2-6)

- [x] W6-T1 Implement `ViewSettings`/`OpenWith`/`Properties` overlays, breadcrumb keyboard nav, remove `C-l` hijack, and anchor `,,` below the selected row | files: crates/bower-ui/src/root/overlay.rs, crates/bower-ui/src/root/keys.rs, crates/bower-ui/src/root/commands.rs, crates/bower-ui/src/root/tests/nav_ux.rs, crates/bower-ui/src/root/tests/menu.rs | test: cargo test -p bower-ui && cargo test -p bower-ui --test theme | commit: feat(ui): add ViewSettings/OpenWith/Properties overlays, breadcrumb keys, and anchored pane menu
  - Why: R-1, R-2, R-3, R-5, R-6, R-7, R-11, R-12, R-13, AG-1, N-2, C-2
  - Steps:
    1. Remove the `Ctrl+l` path-bar intercept in `keys.rs`.
    2. Add `breadcrumb_key` for `h`/`l`/`Enter`/`Esc`/`Ctrl+j`.
    3. Add `Overlay::ViewSettings` and `Overlay::OpenWith` variants, detail column toggles and sorting in the popover, and the no-`Paste` custom prompt.
    4. Render the structured `Properties` dialog with click-to-copy fields and a Close button.
    5. Add unit tests for all overlay and keyboard flows.
  - Done when: `cargo test -p bower-ui && cargo test -p bower-ui --test theme` pass.
