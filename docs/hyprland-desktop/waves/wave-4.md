# hyprland-desktop: wave 4

Depends on: W3
Delivers: Native Wayland external Drag-IN (`on_drop::<ExternalPaths>` on pane body & tab bar) and external Drag-OUT (`on_drag` + `external_drag_payload` on pane rows with archive/SSH rejection and Wayland stuck-drag cleanup), proven by headless GPUI pointer/drag tests.
Shared interfaces: W2-T5 `native_drag::external_drag_payload`, `gpui_prelude::{Empty, ExternalDragPayload, ExternalPaths}`.

- [x] W4-T1 Wire native Wayland Drag-IN and Drag-OUT with headless GPUI pointer/drag tests | files: crates/bower-ui/src/pane.rs, crates/bower-ui/src/root/drag.rs, crates/bower-ui/src/root/render.rs, crates/bower-ui/src/root/tests/drag.rs | test: cargo test -p bower-ui -- drag | commit: feat(ui): wire native Wayland external Drag-IN and Drag-OUT
  - Why: R-5, C-2, A-11, D-1
  - Context: Read `crates/bower-ui/src/pane.rs` (L423-544 `PaneDelegate::render_item`), `crates/bower-ui/src/root/drag.rs`, `crates/bower-ui/src/root/render.rs` (L163-242 `pane_box`, L490-577 `tab_bar_element`, L822-857 `Render::render`), `crates/bower-ui/src/native_drag.rs`, and `crates/bower-ui/src/root/tests/drag.rs`.
  - Steps:
    1. In `crates/bower-ui/src/pane.rs` (`render_item`), define a lightweight `#[derive(Clone)] pub(crate) struct PaneDrag { pub pane: PaneId, pub at: Location, pub is_dir: bool }` (or pass the root `WeakEntity<Root>`). On the `ListItem`, chain `.on_drag(PaneDrag { ... }, |_, _, _, cx| cx.new(|_| Empty))` followed immediately by `.external_drag_payload::<PaneDrag>(...)`:
       - Resolve the dragged `(Location, bool)` list from `root.drag` (preserving multi-row marked drags) or the single `PaneDrag` row.
       - Call `native_drag::external_drag_payload(&entries)`. For `Scheme::Archive` or `Scheme::Ssh` rows, this returns `None` (no broken Wayland URI offered).
       - When returning `Some(payload)`, clear `root.drag = None`, `root.sidebar.drag_leave()`, and `root.drag_suppress_click = false` because Wayland grabs the pointer on external drag start and suppresses `MouseUpEvent`.
    2. In `crates/bower-ui/src/root/drag.rs`, add:
       - `pub(super) fn drop_external_on_pane(&mut self, pane_id: PaneId, paths: &ExternalPaths, window: &mut Window, cx: &mut Context<Self>)`: builds a copy `Plan` from local `paths.paths()` targeting `pane_id`'s directory (rejecting archive/SSH target panes cleanly with a notice, reusing existing plan/task submission).
       - `pub(super) fn drop_external_on_tab_bar(&mut self, paths: &ExternalPaths, window: &mut Window, cx: &mut Context<Self>)`: for each local path, opens directories in new tabs and files in a new tab at their parent directory with cursor on the file (`A-11`), showing a notice if unreadable/missing.
    3. In `crates/bower-ui/src/root/render.rs`:
       - Attach `.on_drop::<ExternalPaths>(...)` on `pane-box` (`L163-242`) calling `drop_external_on_pane(pane_id, paths, window, cx)`.
       - Attach `.on_drop::<ExternalPaths>(...)` on `tab-bar` (`L557`) and `("tab-chip", index)` (`L499`) calling `drop_external_on_tab_bar(paths, window, cx)`.
    4. In `crates/bower-ui/src/root/tests/drag.rs`, add headless GPUI pointer/drag tests covering:
       - External Drag-IN (`FileDropEvent::Entered` + `Submit` with `ExternalPaths`) onto a local pane body submits a copy task into that pane's directory.
       - External Drag-IN onto an archive or SSH pane is rejected with a notice and submits no task.
       - External Drag-IN onto the tab bar opens dropped directories (and file parent) in new tabs.
       - External Drag-OUT from a local pane row (including marked multi-select) produces expected `external_drag_files()` entries and clears `root.drag`; archive and SSH rows produce empty `external_drag_files()`.
  - Done when: `cargo test -p bower-ui -- drag` passes with all new headless Drag-IN and Drag-OUT pointer tests green.
  - Watch: GPUI enforces via `debug_assert!` that `.external_drag_payload::<PaneDrag>(...)` is chained *after* `.on_drag(PaneDrag { ... }, ...)` on the exact same element with the exact same type `T`. Also verify internal drag-and-drop tests in `tests/drag.rs` remain green (`on_drag` uses a 2 px threshold and calls `cx.stop_propagation()` on that single threshold-crossing move event).

## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| W4-T1 | Made `Root::open_path_tab` `pub(super)` and reused it for tab-bar drops. | This shares tab creation with external events and removes duplicate code. |
| W4-T1 | Left `PaneDelegate::render_item`, `pane_box`, and `tab_bar_element` over the length or parameter limit and recorded the codescan findings. | These functions were already over the limits before this feature. The drag hooks add no new branch in `pane_box` or `tab_bar_element`. |
