# mouse: design

This feature adds pointer paths to the existing keyboard surfaces and replaces
the centered context-menu flag with a pointer-anchored, clickable menu. It
keeps the command registry as the source of truth. It also adds a repository
rule so later features carry their own pointer work.

## Current state

- `crates/bower-ui/src/root/render.rs` gives sidebar rows `on_click` and
  `on_hover`. `Root::click_sidebar` (`root/list.rs`) selects a row and opens it
  only on the second click. The sidebar drop helpers exist and have no UI hook.
- `crates/bower-ui/src/pane.rs` uses `ListState::selectable(true)`. The kit
  selects a row on left click, and `Root::sync_list_selection` copies that
  selection into the app cursor. `PaneDelegate` does not handle double click,
  right click, or wheel input.
- `crates/bower-ui/src/tabbar.rs::TabBar::element` draws chips with no pointer
  handler. `crates/bower-ui/src/root/render.rs::main_column` places the bar.
- `crates/bower-ui/src/root/overlay.rs::menu_element` draws a centered panel.
  Rows have no click handler. `menu_open`, `menu_cursor`, and
  `root/keys.rs::menu_key` give keyboard navigation. `Root::menu_context`
  always uses `Group::File`.
- `crates/bower-ui/src/menu.rs` builds rows from one group and has the
  `can_run` filter. It has no target type, shortcut text, or separators.
- Input buttons and Favorite files rows have click handlers. Palette, task,
  history, properties, and checksum rows do not. `overlay_layer` is a full
  window element with no outside-click handler.
- `crates/bower-ui/src/notification.rs::NotificationArea::element` draws each
  notice as text. `Notice.action` is display text and has no handler.
- `crates/bower-ui/src/sidebar.rs` and `pane.rs` draw hover tints through
  GPUI state. Tab chips and menu rows have no hover state.
- `gpui_prelude` exposes `ClickEvent`, `MouseButton`, `MouseDownEvent`,
  `on_mouse_down`, `on_mouse_move`, `on_click`, `on_hover`, `on_scroll_wheel`,
  `anchored`, and `deferred`. `gpui_kit::test` exposes click and double-click
  simulation.

## Approach

1. **Sidebar click.** Change `Root::click_sidebar` so the first left click sets
   the sidebar focus, moves the cursor, and calls `open_place` on the same
   click (R-173, D-168). Keep the row selected after the open. Add a right
   button handler on each row that sets the cursor, focuses the sidebar, and
   calls `open_menu(MenuTarget::Sidebar(row), position)` without opening the
   row (R-174).
2. **Pane pointer seam.** Add a `PanePointerSink` callback or `WeakEntity<Root>`
   to `PaneDelegate`, built in `Root::pane_list`. Attach a row `on_click`
   handler and a row `on_mouse_down(MouseButton::Right)` handler in
   `PaneDelegate::render_item`. Keep kit selection for the single-click visual
   and cursor sync. The row click handler runs `pane:enter` only on
   `click_count == 2` (R-175). The right handler selects the row when the row
   is not marked and opens `MenuTarget::PaneRow(index)` at the pointer (R-176).
   Clear the kit right-clicked index after the menu opens so the secondary
   highlight does not stay.
3. **Pane background and wheel.** Wrap each pane box in `Root::pane_box` with
   a right-button handler that opens `MenuTarget::PaneEmpty` when the pointer
   is not on a row. Add an `on_scroll_wheel` handler on the pane wrapper. It
   maps the vertical delta to cursor steps of one row per line, clamps the
   cursor, and asks the list to scroll to the cursor row (R-176, R-177, D-169).
4. **Tab bar.** Add `TabBar::element_with` handlers for chip left click,
   middle click, right click, and empty bar right click. Left clicks call
   `tab:select`, middle clicks call `tab:close`, and right clicks open
   `MenuTarget::TabChip(index)` or `MenuTarget::TabBar` at the pointer (R-178).
5. **Overlays.** Change `overlay_layer` into a helper that takes an optional
   `Context<Self>` and installs an outside-click handler on the backdrop. The
   panel stops pointer propagation. Route the window context to each overlay
   builder. Attach click handlers to palette rows, history rows, task rows,
   tasks' cancel label, and menu rows. Palette, history, favorite-file, and
   properties rows run the same action as `Enter`. Task row click selects it
   and the cancel label runs `task:cancel`. Outside click closes the current
   overlay (R-179, D-170).
6. **Notifications.** Give `NotificationArea::element` a click hook per row.
   Add `Notifier::dismiss(index)` and call it from the row handler (R-180,
   D-171).
7. **Menu model.** Add `MenuTarget` and `MenuEntry` to `menu.rs`. Build a
   target-specific ordered command id list in `menu::ids_for_target`. A
   builder filters each id through the registry, `can_run`, and
   `Command::available`, and inserts `MenuEntry::Separator` between sections.
   Add `Bindings::shortcut_for(id)` in `bower-core/src/keymap.rs` and put the
   first live chord in each row (R-181, R-182, D-172, D-173).
8. **Pointer-anchored menu.** Add `menu_target: MenuTarget`,
   `menu_anchor: Option<(f32, f32)>`, and `menu_hover: Option<usize>` to
   `Root`. `open_menu(target, pos)` sets `menu_open`, `menu_cursor = 0`, and
   the anchor. `input:context-menu` uses the focused region to pick a fallback
   target and anchor. Draw the menu in a `deferred`/`anchored` layer at the
   anchor with a small window margin. Add row click handlers and hover
   handlers. A row click runs the command and closes the menu. Outside click
   and `Esc` close it (R-181, D-174).
9. **Hover.** Tab chips use a hover tint from the theme. The menu row under
   the pointer writes `state.menu_cursor` so the pointer and keyboard share one
   highlight (R-183, D-175).
10. **Policy.** Keep the repository `AGENTS.md` rule in force for every later
    feature. Add a test or review check in this feature's task list that reads
    the file (C-34, R-184, A-72).

## Mouse support

| Surface | Left click | Double click | Right click | Wheel | Drag |
| --- | --- | --- | --- | --- | --- |
| Sidebar place | Select, focus, open | None | Select and menu | None | Later feature |
| Sidebar favorite | Select, focus, open | None | Select and menu | None | Later feature |
| Sidebar more | Open favorite list | None | Menu | None | Later feature |
| Pane row | Select and focus | `pane:enter` | Select and menu | Move cursor | Later feature |
| Pane empty | Focus pane | None | Pane background menu | Move cursor | Later feature |
| Tab chip | Select tab | None | Tab menu | None | Later feature |
| Tab bar empty | None | None | Tab bar menu | None | Later feature |
| Overlay row | Select and run row action | None | None | None | None |
| Task cancel label | Cancel task | None | None | None | None |
| Overlay backdrop | Close overlay | None | None | None | None |
| Notification row | Dismiss notice | None | None | None | None |
| Menu row | Run command and close | None | None | None | None |

## Components

| Component | Responsibility | New / changed | Serves |
| --- | --- | --- | --- |
| `AGENTS.md` | Repository mouse parity rule | new | C-34, R-184 |
| `crates/bower-core/src/keymap.rs` | Live shortcut lookup for a command | changed | R-181 |
| `crates/bower-core/src/notifier.rs` | Dismiss one notice by index | changed | R-180 |
| `crates/bower-ui/src/sidebar.rs` | Sidebar row hint for right-button hit | changed | R-174 |
| `crates/bower-ui/src/pane.rs` | Pane row click and right handlers, wheel seam | changed | R-175 to R-177 |
| `crates/bower-ui/src/tabbar.rs` | Chip pointer handlers and hover | changed | R-178, R-183 |
| `crates/bower-ui/src/menu.rs` | `MenuTarget`, separators, target menus, shortcuts | changed | R-181, R-182 |
| `crates/bower-ui/src/notification.rs` | Click hook on notice rows | changed | R-180 |
| `crates/bower-ui/src/root/mod.rs` | Menu anchor, target, hover, and Tabs handlers | changed | R-174 to R-183 |
| `crates/bower-ui/src/root/list.rs` | Sidebar open-first, pane pointer methods, menu open | changed | R-173 to R-182 |
| `crates/bower-ui/src/root/overlay.rs` | Clickable rows, backdrop close, anchored menu | changed | R-179, R-181 |
| `crates/bower-ui/src/root/keys.rs` | Menu target fallback and shortcut data | changed | R-181, R-182 |
| `crates/bower-ui/src/root/render.rs` | Row, tab, and notification handlers | changed | R-173 to R-180 |
| `crates/bower-ui/src/root/tests` | Pointer and menu behavior tests | changed | N-34 to N-37 |

## Data and interfaces

```rust
// crates/bower-ui/src/menu.rs
pub enum MenuTarget {
    PaneRow, PaneEmpty, SidebarFolder, SidebarFixed,
    SidebarFile, SidebarMore, TabChip(usize), TabBar,
}
pub enum MenuEntry {
    Row(MenuRow),
    Separator,
}
pub struct MenuRow {
    pub id: &'static str,
    pub title: String,
    pub group: Group,
    pub shortcut: Option<String>,
}

// crates/bower-core/src/keymap.rs
impl Bindings {
    pub fn shortcut_for(&self, id: CommandId) -> Option<String>;
}

// crates/bower-core/src/notifier.rs
impl Notifier {
    pub fn dismiss(&self, index: usize);
}

// crates/bower-ui/src/root/mod.rs
// Root adds:
//   menu_target: MenuTarget
//   menu_anchor: Option<(f32, f32)>
//   menu_hover: Option<usize>
```

`menu::ids_for_target` holds one ordered section list per target. Example pane
row sections: `Open` (`pane:enter`, `preview:open`), `File` (`file:yank`,
`file:cut`, `file:paste`, `file:duplicate`, `file:trash`, `file:rename`,
`file:open-with`, `file:properties`, `file:checksum`, `file:extract`,
`file:compress`), and `History` (`file:undo`, `file:redo`, `undo:history`).
Each id drops when the registry lacks it or `can_run` or `available` rejects
it.

## Edge cases and errors

| Case | Behaviour | Serves |
| --- | --- | --- |
| Right click on a marked pane row | Keep the mark set and open the pane-row menu | R-176 |
| Right click on a pane with no focused pane | Keep state and open no menu, or show one notice | R-176 |
| Double click on empty pane area | Keep the cursor and do nothing | R-175 |
| Wheel at the first or last row | Clamp the cursor and keep it in view | R-177 |
| Middle click on the last tab | Reject `tab:close` with its current notice | R-178 |
| Click on the menu row that opened the menu | Close the menu before running another menu | R-181 |
| Menu near the right or bottom edge | Clamp inside the window with an 8 px margin | R-181 |
| Menu command needs input | Close the menu, then show the input row | R-181 |
| Click outside an overlay | Close only the top overlay | R-179 |
| Click on a notice while another expires | Dismiss the clicked index only when the list still holds it | R-180 |
| Click through a kit list and the root | Only the row seam runs the command | AG-30 |
| Archive pane right click | Hide write commands through `available` | R-182, N-36 |
| Sidebar fixed row menu | Show open and add-favorite rows only | R-182 |
| Sidebar more row menu | Show the open favorite-file list row only | R-182 |

## Decisions

| ID | Decision | Why | Rejected | Serves |
| --- | --- | --- | --- | --- |
| D-168 | A sidebar click opens on the first press | R-8 asks for one click and common file-manager sidebars open on one click | Keep the select-then-open two-click flow | R-173 |
| D-169 | Wheel steps the cursor by one row per line | It is predictable and matches line scroll units | Free viewport scroll only | R-177 |
| D-170 | Use one overlay backdrop with a close hook | It gives one outside-click rule for every overlay | One close handler for each panel | R-179 |
| D-171 | Notification click dismisses the notice | `Notice.action` has no handler mapping yet | Add fake action dispatch | R-180 |
| D-172 | Keep context menus in the current overlay and registry | It keeps theme, one-overlay priority, and command parity | Move to `gpui-component` `PopupMenu` now | R-181, R-182 |
| D-173 | Explicit target section lists instead of group order | A row menu needs Open, File, and History order with separators | Filter one command group | R-182 |
| D-174 | Use `deferred`/`anchored` with a window margin | It keeps the menu next to the pointer and inside the window | Center the menu like other overlays | R-181 |
| D-175 | Pointer hover writes `state.menu_cursor` | Keyboard and pointer share one highlight and one Enter target | Separate pointer highlight field | R-183 |
| D-176 | Add a `Mouse parity` rule to repository `AGENTS.md` | Later features need an explicit pointer checklist in their docs | Rely on memory and review | R-184, C-34 |

## Testing

| Requirement | How it is proven | Command or check |
| --- | --- | --- |
| R-173, R-174 | Root tests for single-click open and right-click select without open | `cargo test -p bower-ui lists` |
| R-175, R-176, R-177 | Pane pointer action tests, double-click enter, right click target, wheel cursor | `cargo test -p bower-ui pane` and `cargo test -p bower-ui root` |
| R-178 | Tab click, middle close, right target, empty bar menu tests | `cargo test -p bower-ui tabbar` |
| R-179 | Overlay row click and backdrop close tests | `cargo test -p bower-ui overlays` |
| R-180 | Notification click and `Notifier::dismiss` tests | `cargo test -p bower-ui notification` and `cargo test -p bower-core notifier` |
| R-181, R-182 | Menu target rows, separators, shortcut hints, availability, anchor clamp | `cargo test -p bower-ui menu` and `cargo test -p bower-ui overlays` |
| R-183, R-184 | Hover tests plus a rule check on `AGENTS.md` | `cargo test -p bower-ui` and `rg -n "Mouse parity" AGENTS.md` |
| N-34 to N-37 | Full workspace gate and manual live-window check | `cargo test --workspace` and `cargo clippy --workspace --all-targets -- -D warnings` |

## Risks

| Risk | Mitigation |
| --- | --- |
| Kit list click and row hook both fire | Handle single selection in the kit sync and double/right in the row hook, then add a test for one action per gesture |
| Right-click secondary highlight stays | Clear the kit right-clicked index after opening the menu |
| Wheel scrolls the viewport and moves the cursor twice | Stop propagation on the pane wheel handler and test the cursor delta |
| Menu anchor uses wrong coordinates | Store window pointer coordinates from `MouseDownEvent`, clamp with window bounds, and add a manual edge check |
| Sidebar single click change breaks existing tests | Update the click test to the new R-173 rule and keep open-place tests separate |
| Menu rows show commands that fail | Build through the registry and `available`, and test an archive pane |
| Outside click closes more than one overlay | Close only the top overlay and keep one overlay flag rule |

## Wave order

W1 adds the menu model and core lookup seams. W2 adds the pointer handlers to
sidebar, pane, and tab bar. W3 wires clickable overlays and notifications. W4
adds the anchored menu element, shortcut hints, and pointer hover. W5 adds
tests and the manual mouse check. The details and task count live in
`tasks.md` after approval.
