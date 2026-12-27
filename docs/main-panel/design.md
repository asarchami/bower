# main-panel: design

This feature upgrades Bower's main panel with a Dolphin-style breadcrumb toolbar (split V, split H, search, view settings), three per-pane view modes (`Icons` grid, `Details` sortable columns, `Columns` Miller tree), keyboard breadcrumb focus (`Ctrl+k`/`h`/`l`/`Enter`/`Esc`/`Ctrl+j`) with clean `Ctrl+h`/`Ctrl+l` region cycling, a tab bar `+` button and `auto_hide_single_tab` option, item-anchored `,,` pane context menus, real `.desktop` `Open with` app discovery (with no `Paste` button), and a structured `Properties` dialog.

## Current state

- `crates/bower-core/src/focus.rs`: `FocusId` has `Sidebar` and `Pane(PaneId)`. `AppState::focus_order()` (`state.rs:431-440`) lists `[Sidebar, ...leaves]`.
- `crates/bower-core/src/commands/nav_cmds.rs`: `FocusLeft`/`FocusRight` stop at edges without wrapping. `crates/bower-ui/src/root/keys.rs:1244-1259` (`path_bar_combo`) intercepts `Ctrl+l` in 1-pane tabs to open `PathBar`.
- `crates/bower-core/src/layout.rs`: `Pane` holds `sort`, `reverse`, `sort_options`, `filter`, `show_hidden`. `AppState::linemode` (`LineMode`) is app-global.
- `crates/bower-ui/src/pane.rs`: `PaneView` renders only a single virtualized `List` (`PaneDelegate`) with trailing muted text per `LineMode`; no column headers, grid, or Miller columns.
- `crates/bower-ui/src/root/render.rs`: `breadcrumb_element` (`L152-260`) renders segments + trailing spacer with no right-side toolbar buttons. `main_column` (`L498-516`) unconditionally renders `tab_bar_element` (`tabbar.rs`) with no `+` button.
- `crates/bower-ui/src/menu.rs`: `PaneEmpty` lacks view-mode actions. `Root::keyboard_menu_anchor` (`keys.rs:421-438`) uses a hardcoded `(260.0, 112.0)` anchor for panes.
- `crates/bower-core/src/commands/create_cmds.rs`: `FileOpenWith` calls `cx.ask("Open with", "")`, which inherits `PASTE_LABEL` from `Root::text_element` (`overlay.rs:1781`).
- `crates/bower-fs/src/mime.rs`: `detect_mime` detects MIME types via `/usr/share/mime/globs2` + `xdg-mime`, but no `.desktop` app enumerator exists yet.
- `crates/bower-ui/src/properties.rs` & `overlay.rs:1960-1983`: `PropertiesPanel` draws plain stacked text lines with no structured fields, MIME type, symlink target, folder size, or copy actions.

## Approach

1. **Config & core state (`bower-config`, `bower-core`)**:
   - Add `ViewMode { Icons, Details, Columns }` (default `Details`), `DetailsColumn { Size, Modified, Permissions, Owner, Group, Type }` (default `[Size, Modified]`), `general.view_mode`, `general.details_columns`, and `general.auto_hide_single_tab: bool` (default `false`) in `crates/bower-config/src/config.rs` and `defaults.rs`.
   - Add `FocusId::Breadcrumb(PaneId)` in `crates/bower-core/src/focus.rs` and `BreadcrumbFocus { pane: PaneId, index: usize }` on `AppState`.
   - Add per-pane `view_mode: ViewMode`, `details_columns: Vec<DetailsColumn>`, and `columns_trail: Vec<ColumnSlice>` (cached ancestor/child directory slices for Miller `Columns` view) on `Pane` (`crates/bower-core/src/layout.rs`).
   - Add commands in `crates/bower-core/src/commands/`:
     - `view:mode-icons`, `view:mode-details`, `view:mode-columns`, `view:toggle-column` (parameterized or individual toggles), `view:toggle-auto-hide-tabs`.
     - Update `FocusLeft`/`FocusRight` (`nav_cmds.rs`) to cycle (wrap) across visible regions (`Sidebar` when not collapsed + open panes).
     - Update `FocusUp`/`FocusDown` (`nav_cmds.rs`): `Ctrl+k` from top/unsplit pane sets `FocusId::Breadcrumb(pane_id)` (selecting the last path segment); `Ctrl+j` from `FocusId::Breadcrumb(pane_id)` returns to `FocusId::Pane(pane_id)`.
2. **MIME `.desktop` app discovery (`bower-fs`, `bower-ui`)**:
   - Add `crates/bower-fs/src/desktop_apps.rs` (`DesktopApp { id, name, exec, mime_types }`, `apps_for_mime(mime: &str) -> Vec<DesktopApp>`, `launch_desktop_app(app: &DesktopApp, path: &Path)`): scans `$XDG_DATA_HOME/applications`, `/usr/local/share/applications`, `/usr/share/applications`, reads `mimeapps.list` (default first, then added, excluding removed) and `MimeType=` entries, expands `%f`/`%F`/`%u`/`%U`.
   - Replace `file:open-with`'s raw text prompt with an `Overlay::OpenWith` chooser popover/dialog listing matched `DesktopApp`s + a `"Custom command…"` row (which opens `Overlay::Input` with `show_paste = false` so `Paste` never appears, `AG-1`).
3. **Structured `Properties` dialog (`bower-ui/src/properties.rs`, `overlay.rs`)**:
   - Upgrade `PropertiesPanel` to a Dolphin-style 2-column key/value dialog (`Name`, `Type` via `detect_mime`, `Location`, `Size` / async folder size trigger for dirs, `Permissions`, `Owner`, `Group`, `Target` for symlinks, `Modified`, `Accessed`, `Changed`) with hoverable click-to-copy on `Location` and `Type`, plus a `Close` button (`Esc` / `Enter` closes).
4. **Breadcrumb toolbar, keyboard breadcrumb navigation & tab bar (`bower-ui/src/tabbar.rs`, `root/render.rs`, `root/keys.rs`)**:
   - Remove `path_bar_combo` `Ctrl+l` intercept in `root/keys.rs`.
   - When `FocusId::Breadcrumb(pane_id)` is active, `h`/`l` (and `Left`/`Right`) step `breadcrumb_cursor` across `[segments..., SplitV, SplitH, Search, ViewSettings]`; `Enter` navigates to a parent segment, enters `PathBar` edit on the current segment, or triggers the focused toolbar action; `Esc` exits `PathBar` back to `Breadcrumb` (and second `Esc` or `Ctrl+j` returns to `Pane`).
   - Render the four right-side glyph buttons (`Columns2`, `Rows2`, `Search`, `SlidersHorizontal`) in `breadcrumb_element` with hover tints and floating tooltips. Clicking `View settings` (or pressing `Enter` on it) opens an anchored `ViewSettings` popover with Mode (`Icons`/`Details`/`Columns`), Details columns checkboxes, Sort field/direction, and `Show hidden`.
   - In `tabbar.rs` & `render.rs`: add right-side `+` button (`IconName::Plus`, tooltip `"New tab"`, calls `tab:new`) and hide `tab_bar_element` when `auto_hide_single_tab && self.state.tabs.len() <= 1`.
5. **Three directory view modes (`bower-ui/src/pane.rs`, `root/render.rs`, `root/keys.rs`)**:
   - **`Details` view**: render a sticky column header row above the virtualized `List` for `Name` + enabled `details_columns`. Clicking a header sorts by that column (re-clicking toggles `reverse`) and displays `ChevronUp`/`ChevronDown`. Row cells align to column widths from `surface::resolve(&theme, "pane")`.
   - **`Icons` view**: compute `cols = ((viewport_width - padding) / tile_width).max(1)` from pane width; group entries into virtualized rows of `cols` tiles, each tile showing a larger centered kit icon above a 2-line truncated name. Keyboard `h`/`l` move left/right across columns, `j`/`k` move down/up by `cols`, `Enter` opens, right-click/`,,` opens menu below tile.
   - **`Columns` view (Miller columns)**: render a horizontal scrollable strip of column lists (`columns_trail` + active pane listing). Navigating into a folder appends a column and scrolls right; `h` moves focus to parent column; `l`/`Enter` opens focused dir into next column (or opens file). Clicking any entry in an earlier column truncates columns to its right and updates the active pane.
6. **Item-anchored context menu (`bower-ui/src/menu.rs`, `root/keys.rs`, `root/overlay.rs`)**:
   - Update `keyboard_menu_anchor` for `FocusId::Pane(pane_id)` to compute `(x, y)` directly below the selected row/tile/column item (using pane bounds, scroll offset, and active view mode geometry), clamped inside window bounds (`clamp_menu_origin`).
   - Update `MenuTarget::PaneEmpty` in `menu.rs` to include a `View Mode` section (`view:mode-icons`, `view:mode-details`, `view:mode-columns`) alongside `Sort` and `Create`/`View`.

## Components

| Component | Responsibility | New / changed | Serves |
| --- | --- | --- | --- |
| `crates/bower-config/src/config.rs`, `defaults.rs` | `ViewMode`, `DetailsColumn`, `auto_hide_single_tab` config & defaults | changed | R-2, R-3, R-10, AG-2 |
| `crates/bower-fs/src/desktop_apps.rs` | Parse `.desktop` files & `mimeapps.list`, launch chosen app | new | R-6, N-1, C-1 |
| `crates/bower-core/src/focus.rs`, `layout.rs`, `state.rs` | `FocusId::Breadcrumb`, per-pane `ViewMode`/`DetailsColumn`/`columns_trail` | changed | R-2..R-4, R-11, R-12 |
| `crates/bower-core/src/commands/` (`nav_cmds.rs`, `view_cmds.rs`, `create_cmds.rs`, `catalog.rs`) | Wrapping `C-h`/`C-l`, `C-k`/`C-j` breadcrumb focus, view mode & column commands | changed | R-1..R-4, R-6, R-10..R-13 |
| `crates/bower-ui/src/icons.rs`, `surface.rs` | Toolbar/view-mode/chevron icons; column/grid/tooltip/dialog tokens | changed | R-1..R-4, R-9, N-2 |
| `crates/bower-ui/src/tabbar.rs` | Right-side `+` button with hover & tooltip | changed | R-9, C-2 |
| `crates/bower-ui/src/pane.rs` | `Details` header + columns, `Icons` responsive grid, `Columns` Miller strip | changed | R-2, R-3, R-4, N-1, C-2 |
| `crates/bower-ui/src/menu.rs`, `properties.rs` | `PaneEmpty` view-mode rows; Dolphin-style structured `PropertiesPanel` | changed | R-5, R-7, R-8 |
| `crates/bower-ui/src/root/` (`render.rs`, `keys.rs`, `overlay.rs`, `frecency.rs`, `list.rs`) | Breadcrumb toolbar & focus nav, `ViewSettings` popover, `OpenWith` chooser, item-anchored `,,`, auto-hide tab bar | changed | R-1..R-13, AG-1, C-2 |

## Data and interfaces

Shared across waves:

```rust
// crates/bower-config/src/config.rs
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ViewMode { Icons, #[default] Details, Columns }

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DetailsColumn { Size, Modified, Permissions, Owner, Group, Type }

// crates/bower-core/src/focus.rs
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum FocusId { #[default] Sidebar, Pane(PaneId), Breadcrumb(PaneId) }

// crates/bower-fs/src/desktop_apps.rs
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DesktopApp { pub id: String, pub name: String, pub exec: String }
pub fn apps_for_mime(mime: &str) -> Vec<DesktopApp>;
```

## Mouse support

| Surface | Left | Right | Double | Wheel | Drag |
| --- | --- | --- | --- | --- | --- |
| Breadcrumb toolbar buttons (`Split V`, `Split H`, `Search`, `View settings`) | Run command / toggle View settings popover | No-op (toolbar button) | Same as left | No-op | No-op |
| View settings popover rows | Switch view mode / toggle column / change sort / toggle hidden | No-op (menu row) | Same as left | Scroll if overflowing | No-op |
| `Details` column header | Sort by column (toggle reverse if active) | Open column-visibility toggle menu | Same as left | No-op | No-op |
| `Icons` tile | Select (`Ctrl`/`Shift` multi-select) | Select & open context menu below tile | Open file/folder | Scroll grid vertically | Start file drag (`DragUi`) |
| `Columns` column row | Select (dir opens next column) | Select & open context menu below row | Open file | Scroll column vertically / strip horizontally | Start file drag (`DragUi`) |
| Pane empty area | Clear selection / focus pane | Open `PaneEmpty` menu (incl. Sort & View Mode) | No-op | Scroll pane | Drop target (`PaneBody`) |
| Tab bar `+` button | Open new tab (`tab:new`) | No-op (single action button) | Same as left | No-op | No-op |
| `Open with` chooser & `Properties` dialog | Select app / copy field / Close | No-op (modal dialog) | Launch app | Scroll app list | No-op |

Hover states: every toolbar button, popover row, column header, icon tile, column row, tab `+` button, app chooser row, and copyable property field uses `style.hover_bg`; toolbar buttons and `+` show floating tooltips.

## Edge cases and errors

| Case | Behaviour | Serves |
| --- | --- | --- |
| No `.desktop` apps match file MIME type | `Open with` chooser shows only `"Custom command…"` (no `Paste` button) | R-6, AG-1 |
| `Columns` view on SSH or archive pane | Shows current remote/archive column cleanly; ancestor expansion works on local & SSH paths | R-4 |
| Narrow pane width in `Icons` view | Column count clamps to `>= 1` so tiles never overlap or clip horizontally | R-2 |
| `auto_hide_single_tab = true` and user opens 2nd tab then closes it | Tab bar appears on 2nd tab and hides again when returning to 1 tab | R-10 |
| `Sidebar` collapsed when pressing `Ctrl+h` / `Ctrl+l` | Cycling skips collapsed sidebar and wraps cleanly between visible panes | R-11, A-5 |
| `Ctrl+k` pressed while `PathBar` is active or on empty pane | Focuses breadcrumb cleanly; `Esc` exits `PathBar` without losing pane state | R-12 |
| `Properties` opened on multi-selection | Displays summary (item count, combined size) cleanly without panicking | R-7 |

## Decisions

| ID | Decision | Why | Rejected | Serves |
| --- | --- | --- | --- | --- |
| D-1 | Add `FocusId::Breadcrumb(PaneId)` rather than a separate boolean flag | Keeps focus mutually exclusive across Sidebar, Pane, and Breadcrumb in one source of truth | Ad-hoc `breadcrumb_focused: bool` (easy to desync on clicks) | R-12 |
| D-2 | Per-pane `ViewMode` & `DetailsColumn` list, initialized from `config.toml` | Allows independent views in split panes (Dolphin parity) while keeping global defaults | App-global `ViewMode` | R-2, R-3, A-3 |
| D-3 | Parse `.desktop` + `mimeapps.list` directly in `bower-fs` | Zero external runtime dependency beyond XDG files; testable with fixture directories | Shelling out to `gio`/`ktraderclient` (not always installed on Hyprland) | R-6, C-1 |
| D-4 | Virtualize `Icons` by grouping `N` tiles per list row | Reuses GPUI's `List` virtualization so 100k-file dirs stay fast | Flat `flex_wrap` div (O(N) layout freeze) | R-2, N-1 |
| D-5 | Hide `Paste` button explicitly for `Open with` custom command prompt (`show_paste = false`) | Directly removes the nonsensical `Paste` button while keeping `Paste` on rename/path inputs if needed | Removing `Paste` globally from all inputs | R-6, AG-1 |

## Testing

| Requirement | How it is proven | Command or check |
| --- | --- | --- |
| R-2, R-3, R-10 | Unit tests in `bower-config` (`ViewMode`, `DetailsColumn`, `auto_hide_single_tab` parse/defaults) | `cargo test -p bower-config` |
| R-6, C-1 | Unit tests in `bower-fs::desktop_apps` (fixture `.desktop` + `mimeapps.list`, default ordering, `%f`/`%u` expansion) | `cargo test -p bower-fs desktop_apps` |
| R-1..R-4, R-11..R-13 | Unit tests in `bower-core` (`FocusId::Breadcrumb`, wrapping `C-h`/`C-l`, `C-k`/`C-j`, view mode & column commands, `registry.rs`) | `cargo test -p bower-core` |
| R-1..R-13, C-2 | Unit & pointer tests in `bower-ui` (`tabbar`, `pane` Icons/Details/Columns, `menu` `PaneEmpty`, `properties`, `root` breadcrumb focus, item-anchored `,,`, `OpenWith`, `ViewSettings`) | `cargo test -p bower-ui` |
| N-2 | Theme literal scan test | `cargo test -p bower-ui --test theme` |
| R-1..R-13 | Manual live-window check (toolbar tooltips, Icons/Details/Columns views, `,,` anchored below item, `Open with` real apps, `Properties` dialog, `+` & auto-hide tab bar, `C-h`/`C-l`/`C-k`/`C-j`) | Manual checklist in `tasks.md` |

## Risks

| Risk | Mitigation |
| --- | --- |
| Adding `FocusId::Breadcrumb(PaneId)` breaks exhaustive `FocusId` matches | Add compile-preserving match arms in the same wave as `FocusId::Breadcrumb` |
| Miller `Columns` view async directory reads racing on rapid `j`/`k` | Tag column reads with generation/path and discard stale replies |
| `tests/theme.rs` rejecting literal sizes for Icons tiles, Details column widths, or Properties dialog | Define all new dimensions/colours in `crates/bower-ui/src/surface.rs` |

## Wave order

W1 -> W2 -> W3 -> W4 -> W5 -> W6 -> W7.
- **W1** (`bower-config` & `bower-fs`, 2 parallel tasks): `ViewMode`/`DetailsColumn`/`auto_hide_single_tab` config + `desktop_apps.rs` `.desktop`/MIME discovery.
- **W2** (`bower-core`, 1 task + compile-preserving workspace arms): `FocusId::Breadcrumb`, per-pane `ViewMode`/`DetailsColumn`/`columns_trail`/`breadcrumb_cursor`, wrapping `C-h`/`C-l`, `C-k`/`C-j`, view-mode/column commands, `catalog.rs` & `registry.rs`, plus all 4 exhaustive `FocusId` matches and 8 `PaneDefaults` literals.
- **W3** (`bower-ui` primitives, 3 parallel tasks): `icons.rs` & `surface.rs` tokens, `tabbar.rs` (`+` button), `menu.rs` (`PaneEmpty` view modes) & `properties.rs` (structured dialog).
- **W4** (`bower-ui` view modes, 1 task): `pane.rs` (`Details` sortable headers + configurable columns, `Icons` virtualized responsive grid, `Columns` Miller strip).
- **W5** (`bower-ui` `Root` state/actions & `bower` boot, 1 task): `root/{mod,events,list,commands,frecency,root_mode}.rs` + `crates/bower/src/main.rs` (config wiring, Miller column async reads, `OpenWith` discovery/launch, `Properties` MIME + folder size, breadcrumb/view-settings helpers).
- **W6** (`bower-ui` `Root` overlays & keys, 1 task): `root/{overlay,keys}.rs` (`Overlay::ViewSettings`, `Overlay::OpenWith` without `Paste`, structured `Properties` dialog, remove `C-l` hijack, breadcrumb keyboard nav, item-anchored `,,`).
- **W7** (`bower-ui` `Root` render & verification gate, 1 task): `root/render.rs` (breadcrumb toolbar buttons + tooltips, `+` & auto-hide tab bar, view-mode pointer handlers, pointer tests) + full workspace test/theme/clippy/fmt gate.
