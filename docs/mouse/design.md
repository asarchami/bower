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
   calls `open_menu(menu::target_of_place(&self.state.sidebar, row), position)`
   without opening the row (R-174).
2. **Pane pointer seam.** Add a `PanePointerSink` callback or `WeakEntity<Root>`
   to `PaneDelegate`, built in `Root::pane_list`. Attach a row `on_click`
   handler and a row `on_mouse_down(MouseButton::Right)` handler in
   `PaneDelegate::render_item`. Keep kit selection for the single-click visual
   and cursor sync. The row click handler runs `pane:enter` only on
   `click_count == 2` (R-175). The right handler selects the row when the row
   is not marked and opens `MenuTarget::PaneFile`, `PaneFolder`, `PaneArchive`,
   or `PaneExecutable` by row kind at the pointer (R-176).
   Clear the kit right-clicked index after the menu opens so the secondary
   highlight does not stay. On a `Ctrl` left click, set the cursor, focus the
   pane, and toggle the mark of that row. A `Ctrl` press that moves past
   `START_PX` becomes a Copy drag instead of a mark toggle (R-185, R-186).

   A `Shift` left click marks every row between the selection anchor and the
   clicked row. A plain click or the first mark sets the anchor (R-198).
   A plain click on an unmarked row clears the old marks (R-200).
3. **Pane background and wheel.** Wrap each pane box in `Root::pane_box` with
   a right-button handler that opens `MenuTarget::PaneEmpty` when the pointer
   is not on a row. Add an `on_scroll_wheel` handler on the pane wrapper. It
   maps one wheel line to one cursor row. A pixel delta divides by the theme
   row height and rounds. It clamps the cursor and asks the list to scroll to
   the cursor row (R-176, R-177, D-169).
4. **Tab bar.** Add `TabBar::element_with` handlers for chip left click,
   middle click, right click, and empty bar right click. Left clicks call
   `tab:select`. Middle clicks call `tab:close`. A right click on a chip first
   calls `tab:select` for that chip and then opens
   `MenuTarget::TabChip(index)` at the pointer. Empty bar right click opens
   `MenuTarget::TabBar` (R-178).
5. **Overlays.** Change `overlay_layer` into a helper that takes an optional
   `Context<Self>` and installs an outside-click handler on the backdrop. The
   panel stops pointer propagation. Route the window context to each overlay
   builder. Attach click handlers to palette rows, history rows, task rows,
   tasks' cancel label, and menu rows. Palette, history, and favorite-file
   rows run the same action as `Enter`. Task row click selects it, and the
   cancel label runs `task:cancel`. Properties and checksum rows only close
   from the backdrop. Outside click closes the current overlay (R-179, D-170).
6. **Notifications.** Give `NotificationArea::element` a click hook per row.
   Add `Notifier::dismiss(index)` and call it from the row handler (R-180,
   D-171).
7. **Menu model.** Add `MenuTarget` and `MenuEntry` to `menu.rs`. Extend
   `MenuContext` with `cursor_kind`, `is_archive`, `is_executable`,
   `is_trash_place`, and `is_mount_place`. Build one ordered section list per
   target in `menu::ids_for_target`, using the exact tables in "Context menus
   by location". A builder filters each id through the registry, `can_run`,
   and `Command::available`, and inserts `MenuEntry::Separator` between
   sections. Add `Bindings::shortcut_for(id)` in `bower-core/src/keymap.rs` and
   put the first live chord in each row (R-181, R-182, R-192, N-39, D-172,
   D-173, D-183).
8. **Pointer-anchored menu.** Add `menu_target: MenuTarget`,
   `menu_anchor: Option<(f32, f32)>`, `menu_hover: Option<usize>`, and
   `menu_first: usize` to `Root`. `open_menu(target, pos)` sets `menu_open`,
   `menu_cursor = 0`, `menu_first = 0`, and the anchor. `input:context-menu`
   uses the focused region to pick a fallback target and anchor. Draw the menu
   in a `deferred`/`anchored` layer at the anchor with a small window margin.
   Show ten rows from `menu_first` and keep the cursor and hover row inside the
   window. Add row click handlers and hover handlers. A row click runs the
   command and closes the menu. Outside click and `Esc` close it (R-181,
   R-192, D-174, D-182).
9. **Hover.** Tab chips use a hover tint from the theme. The menu row under
   the pointer writes `state.menu_cursor` so the pointer and keyboard share one
   highlight (R-183, D-175).
10. **Policy.** Keep the repository `AGENTS.md` rule in force for every later
    feature. Add a test or review check in this feature's task list that reads
    the file (C-34, R-184, A-72).
11. **Drag state.** Add `crates/bower-ui/src/drag_ui.rs` with plain drag state:
    the `DragSession`, the press pane and directory, the pointer position, the
    target answer, the modifier state, the hovered directory, and the hover
    start time. Add `Root::drag: Option<DragUi>`. Start a pending drag on left
    press on a pane row. Marked rows take the full mark set, and unmarked rows
    take the press row (R-186, A-76).
12. **Drag move and spring-load.** Attach full-window pointer move, up, and
    key handlers from `Root`. Update the session on each move. Recompute the
    target with `dropzone.rs`. When the pointer stays on a directory row or a
    sidebar folder place, record the hover start. A frame tick walks the timer
    and opens the directory after `SPRING_LOAD_DELAY = 600 ms` through the
    storage seam (R-187, N-38, A-73). Keep one original pane directory per
    changed pane. A repeat hover opens a deeper directory and keeps the same
    original directory. A move off the row clears the timer.
13. **Drop, cancel, and modifiers.** Read `Shift` and `Ctrl` from the pointer
    event. `Ctrl` wins and forces Copy. `Shift` without `Ctrl` gives Move
    (R-188, R-189, A-74). For `Ctrl` plus a drop on the drag-start directory,
    use `PlanKind::Copy` with `ConflictPolicy::KeepBoth` and `build_plan`, so
    `keep_both_name` gives a fresh name. For a marked set from more than one
    directory, use the directory of the pressed pane as the source directory.
    For every other drop, use `plan_for` and the existing conflict and task
    path (R-189, R-190). A release in a spring-loaded directory keeps
    that pane there and drops into it. `Esc` cancels the drag, clears the
    target highlight, and restores the original pane directory through the
    storage seam (R-187, AG-31). File favorite rows and the more row reject
    as drop targets (R-191).
14. **Drag look.** Reuse `dropzone::ZoneAnswer` and add a `duplicate` flag.
    Paint the hovered target with `row.marked_bg` for accept, `palette.rejected`
    for reject, and `palette.accent` for duplicate. Keep the current row cursor
    and marks unchanged until the drop succeeds (R-190).

## Context menus by location

A right click selects the target first when its commands act on the cursor or
the active tab. A marked pane row keeps its mark set. A fixed mount row shows
only Open because no target-aware device command exists yet. Separators sit
between each named section and take one row in the window. Cursor movement and
pointer hover skip separators. Each id drops when the registry lacks it or a
filter rejects it. `can_run` also drops `pane:close` and `pane:swap` when no
second pane exists. It drops `view:split-v` and `view:split-h` when a second
pane already exists.

| Location | Sections and command ids |
| --- | --- |
| Pane file row | Open: `pane:enter`, `file:open-with`, `preview:open`. Edit: `file:yank`, `file:cut`, `file:duplicate`, `file:rename`, `file:trash`, `file:compress`. Info: `file:copy-path`, `file:copy-name`, `file:properties`, `file:checksum`. Metadata: `file:chmod`, `file:chown`, `file:touch`. Select: `select:toggle`, `select:clear`. |
| Pane folder row | Open: `pane:enter`. Edit: `file:yank`, `file:cut`, `file:duplicate`, `file:rename`, `file:trash`, `file:compress`. Info: `file:copy-path`, `file:copy-name`, `file:properties`, `file:folder-size`. Metadata: `file:chmod`, `file:chown`, `file:touch`. Select: `select:toggle`, `select:clear`. |
| Pane archive row | Open: `pane:enter`, `file:open-with`, `preview:open`, `archive:browse`. Edit: `file:yank`, `file:cut`, `file:duplicate`, `file:rename`, `file:trash`, `file:extract`, `file:compress`. Info: `file:copy-path`, `file:copy-name`, `file:properties`, `file:checksum`. Metadata: `file:chmod`, `file:chown`, `file:touch`. Select: `select:toggle`, `select:clear`. |
| Pane executable row | Open: `pane:enter`, `file:open-with`, `preview:open`, `file:execute`. Edit: `file:yank`, `file:cut`, `file:duplicate`, `file:rename`, `file:trash`, `file:compress`. Info: `file:copy-path`, `file:copy-name`, `file:properties`, `file:checksum`. Metadata: `file:chmod`, `file:chown`, `file:touch`. Select: `select:toggle`, `select:clear`. |
| Pane empty area | Create: `file:create-dir`, `file:create-file`, `file:create-symlink`, `file:create-hardlink`, `file:paste`. View: `view:toggle-hidden`, `view:cycle-linemode`, `view:filter`, `find:current`, `find:recursive`. Sort: `view:sort-name`, `view:sort-size`, `view:sort-mtime`, `view:sort-ext`, `view:sort-reverse`. Pane: `view:split-v`, `view:split-h`, `pane:swap`, `pane:close`, `app:terminal`, `app:shell`. History: `file:undo`, `file:redo`, `undo:history`. |
| Sidebar fixed place | Open: `sidebar:goto`. Trash only: `trash:empty`. A mount place keeps only Open. |
| Sidebar folder favorite | Open: `sidebar:goto`. Manage: `sidebar:favorite-rename`, `sidebar:favorite-move-up`, `sidebar:favorite-move-down`, `sidebar:favorite-remove`. |
| Sidebar file favorite | Open: `sidebar:goto` (reveals the parent and selects the file). Manage: the same four folder favorite row ids. |
| Sidebar more row | Open: `sidebar:goto` (opens the favorite-file list). |
| Tab chip | Tab: `tab:new`, `tab:rename`, `tab:close`, `tab:close-others`, `tab:swap`. |
| Tab bar empty area | Tab: `tab:new`. |

`MenuPanel` keeps `rows`, `cursor`, and `first`. `window()` gives ten rows
from `first`. `follow()` moves `first` so the cursor stays inside the window.
The pointer hover writes `state.menu_cursor`, so the same follow rule runs.

With more than one marked entry, a pane row menu hides `pane:enter`,
`file:open-with`, and `preview:open`. The Edit section keeps `file:compress`.
Menu labels come from the command titles: `Open`, `Copy`, and `Decompress`.

## Mouse support

| Surface | Left click | Double click | Right click | Wheel | Drag |
| --- | --- | --- | --- | --- | --- |
| Sidebar place | Select, focus, open | None | Select and menu | None | Drop target. Folder hover opens after 600 ms |
| Sidebar favorite | Select, focus, open | None | Select and menu | None | Folder drop target with hover open. File row rejects |
| Sidebar more | Open favorite list | None | Menu | None | Reject drop |
| Pane row | Select and focus. Ctrl toggles mark | `pane:enter` | Select and menu | Move cursor | Start drag. Directory hover opens after 600 ms |
| Pane empty | Focus pane | None | Pane background menu | Move cursor | Drop target for pane directory |
| Tab chip | Select tab | None | Tab menu | None | Drop target for tab directory |
| Tab bar empty | None | None | Tab bar menu | None | None |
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
| `crates/bower-ui/src/drag_ui.rs` | Plain drag state, spring-load timer, modifier and target state | new | R-186 to R-191, N-38 |
| `crates/bower-ui/src/dropzone.rs` | Duplicate flag and drag action answers | changed | R-188 to R-190 |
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
    PaneFile, PaneFolder, PaneArchive, PaneExecutable, PaneEmpty,
    SidebarFixed, SidebarFolder, SidebarFile, SidebarMore,
    TabChip(usize), TabBar,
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
pub struct MenuContext {
    pub has_selection: bool,
    pub has_second_pane: bool,
    pub tabs: usize,
    pub is_favorite: bool,
    pub cursor_kind: bower_shared::Kind,
    pub is_archive: bool,
    pub is_executable: bool,
    pub is_trash_place: bool,
    pub is_mount_place: bool,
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
//   menu_first: usize
//   drag: Option<DragUi>

// crates/bower-ui/src/drag_ui.rs
pub const SPRING_LOAD_DELAY: Duration = Duration::from_millis(600);
pub struct DragUi {
    pub session: DragSession,
    pub press_pane: PaneId,
    pub original: Location,
    pub pointer: (f32, f32),
    pub hover: Option<DragHover>,
    pub hovered_at: Option<Instant>,
    pub mods: DragMods,
    pub spring_opened: bool,
}
pub struct DragMods { pub shift: bool, pub ctrl: bool }

// crates/bower-ui/src/dropzone.rs
// ZoneAnswer adds: pub duplicate: bool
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
| Marked pane row right click | Keep the mark set and open the pane row menu | R-176, R-182 |
| Pane row is a directory | Show the folder table, not file-only rows | R-182 |
| Pane row is an archive | Show archive rows beside the file rows | R-182 |
| Pane row is executable | Show `file:execute` beside the file rows | R-182 |
| Trash fixed row menu | Show Open and Empty trash | R-182 |
| Mount fixed row menu | Show Open only | R-182 |
| Pane background menu | Show all five sections in the ten-row window | R-182, R-192 |
| Cursor moves past the tenth menu row | Move the window so the cursor row stays visible | R-192 |
| Cursor moves onto a separator | Skip the separator in the same direction | R-192 |
| More than ten entries count separators | The window counts separators as rows and scrolls | R-192 |
| Menu has one pane | Hide `pane:close` and `pane:swap`; show both split rows | R-182 |
| Menu has two panes | Hide both split rows; show close and swap | R-182 |
| Hover a directory row for 600 ms | Open that directory and keep the drag active | R-187 |
| Move off the directory before 600 ms | Clear the timer and do not open | R-187 |
| Press `Esc` during a spring-loaded open | Cancel the drag and restore the original pane directory | R-187, AG-31 |
| Release in a spring-loaded directory | Drop into that directory and stay there | R-187 |
| Release over a directory row before the timer | Drop into that row directory and stay in the current directory | R-187 |
| Hold `Ctrl` and `Shift` together | `Ctrl` wins, so the action is Copy | R-188, R-189, A-74 |
| Drop with `Ctrl` on the source directory | Create a keep-both duplicate such as `name (1).ext` | R-189 |
| Drop on the source directory without `Ctrl` | Reject the drop with the current zone rule | R-189 |
| Drag a marked row | Move or copy the full mark set | R-186, A-76 |
| Drag over a file favorite row or the more row | Show a rejected target and drop nothing | R-191 |
| `Ctrl` press with no move | Toggle the mark of that row | R-185 |
| `Ctrl` press with a move past `START_PX` | Start a Copy drag and suppress the click | R-185, R-186 |
| Drop on a tab chip | Run the drop into that tab directory and activate the tab | R-191 |
| Drag starts from a sidebar row or tab chip | No drag starts in V1 | NG-38 |
| Wheel pixel delta | Convert by row height and clamp to the row range | R-177 |
| Release on a tab chip | Activate the tab and drop into its directory | R-191 |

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
| D-177 | Use one plain `DragUi` model in the UI crate | It keeps timer, modifier, and target rules testable with no window | Store drag fields across `Root` | R-186 to R-191 |
| D-178 | Use `on_next_frame` for the spring-load timer | It matches the hint timer and never blocks the UI | Sleep a worker thread | R-187, N-38 |
| D-179 | Use `ConflictPolicy::KeepBoth` for a Ctrl drop on the source directory | The existing plan builder already names a free duplicate | Add a new plan kind | R-189 |
| D-180 | Let `Ctrl` win over `Shift` | A user who asks for Ctrl-drag wants a copy or duplicate | Make `Shift` win and lose the duplicate | R-188, R-189 |
| D-181 | Restore the original directory on Esc through the storage seam | The pane must read real rows again after a reconnect | Keep the opened listing | R-187, AG-31 |
| D-182 | Use a ten-row menu window with a follow rule | The pane background menu holds about 25 rows and must stay on screen | Draw every row or cap the menu | R-192 |
| D-183 | Keep target state in `MenuContext` | Rows must drop when the cursor entry, archive, Trash, or mount state does not fit | Show every File command on every target | R-182, N-39 |
| D-184 | Mount rows show Open only in V1 | No device command accepts a target place yet | Show a command that acts on another pane | R-182 |
| D-185 | Use the press pane directory as the duplicate source directory | It matches the drag start and handles a mark set from several folders | Use each entry parent or the first mark parent | R-189 |
| D-186 | Start drags from pane rows only in V1 | Sidebar and tab drag start need separate reorder rules | Start every kind of drag now | R-186, NG-38 |
| D-187 | Count separators in the menu window and skip them for cursor moves | The drawn list and the cursor order stay predictable | Hide separators from the row count | R-192 |
| D-188 | Rename command titles to `Open`, `Copy`, and `Decompress` | One title serves the palette, keymap editor, and menu | Override only the menu title | R-193 |
| D-189 | Put `Compress` at the end of the Edit section for file rows | One Edit order serves file, folder, archive, and executable rows | Add a separate Archive section | R-194, R-196 |
| D-190 | Treat more than one mark as multi-selection | One mark keeps the single-entry open actions | Treat any mark as multi-selection | R-196 |
| D-191 | Batch `PlanKind::Compress` items with one target into one archive call | `archive::compress` takes a source list and one output archive | Compress one source per archive | R-195 |
| D-192 | Default compress names use `.tar.gz` and the item or folder name | A single file keeps its name and multiple marks use the current folder | Use `selection.zip` for every compress | R-197 |
| D-193 | A plain click or first mark sets the range anchor, and Shift click keeps it | Repeated Shift clicks extend from the first selected row | Move the anchor on each Shift click | R-198, R-199 |
| D-194 | A plain click on an unmarked row clears all marks and sets the anchor | One plain click returns to one focused row | Keep old marks until Esc | R-200 |

## Testing

| Requirement | How it is proven | Command or check |
| --- | --- | --- |
| R-173, R-174 | Root tests for single-click open and right-click select without open | `cargo test -p bower-ui lists` |
| R-175, R-176, R-177 | Pane pointer action tests, double-click enter, right click target, wheel cursor | `cargo test -p bower-ui pane` and `cargo test -p bower-ui root` |
| R-178 | Tab click, middle close, right target, empty bar menu tests | `cargo test -p bower-ui tabbar` |
| R-179 | Overlay row click and backdrop close tests | `cargo test -p bower-ui overlays` |
| R-180 | Notification click and `Notifier::dismiss` tests | `cargo test -p bower-ui notification` and `cargo test -p bower-core notifier` |
| R-181, R-182 | Menu target rows, separators, shortcut hints, availability, anchor clamp, and target-specific rows | `cargo test -p bower-ui menu` and `cargo test -p bower-ui overlays` |
| R-192 | Menu window follow, empty row, and pointer hover row tests | `cargo test -p bower-ui menu` |
| R-193 to R-196 | Command titles, menu order, ready archive commands, and multi-selection filtering | `cargo test -p bower-core` and `cargo test -p bower-ui menu` |
| R-197 | Compress default names for one entry, several entries, and a missing folder name | `cargo test -p bower-core compress` |
| R-198, R-199 | Shift-click range marks and Ctrl-click mark toggles | `cargo test -p bower-ui lists` |
| R-200 | Plain click on an unmarked row clears all marks | `cargo test -p bower-ui lists` |
| R-185 to R-191 | Drag model, spring-load timer, modifier precedence, duplicate plan, and drop target tests | `cargo test -p bower-ui drag` and `cargo test -p bower-ui dropzone` |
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
| Menu is too long for the window | Use the ten-row `MenuPanel` window and test cursor follow at both ends |
| Target state is wrong for Trash or mount rows | Add target flags to `MenuContext` and test each place kind |
| Outside click closes more than one overlay | Close only the top overlay and keep one overlay flag rule |
| Spring-load opens a directory twice or too fast | Keep one hover timer per pointer stop and reset it on a move | 
| Esc leaves a temporary directory after a nested open | Store the original directory once per pane and restore it on cancel |
| Ctrl-drag on the source directory overwrites a source item | Pass `ConflictPolicy::KeepBoth` and test the plan name |
| A drag release fires a click on the row under the pointer | Suppress the click when a drag started from that press |
| A `Ctrl` press toggles a mark and starts a drag | Split the two paths by the `START_PX` threshold and test both |

## Wave order

W1 adds the core lookup seams, menu model, drag model, and drop answer flag.
W2 adds sidebar and tab pointer actions plus the root menu state. W3 adds pane
click, double-click, wheel, Ctrl-click, and right-click targets. W4 wires drag
start, spring-load navigation, modifiers, duplicate drops, and cancel. W5 adds
overlay row clicks, backdrop close, and notice dismiss. W6 adds the anchored
windowed context menu, shortcut hints, target rows, and hover. W7 runs the full
gate and the manual pointer checks. The task blocks live in `tasks.md` and the
wave files.

W8 updates command titles and menu row order. It makes `file:extract` and
`file:compress` ready, and hides single-entry open rows for multiple marks.
