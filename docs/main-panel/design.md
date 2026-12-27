# main-panel: design

This feature upgrades Bower's main panel with a Dolphin-style breadcrumb toolbar (split V, split H, search, view settings), one tabular `Details` directory view, keyboard breadcrumb focus (`Ctrl+k`/`h`/`l`/`Enter`/`Esc`/`Ctrl+j`) with clean `Ctrl+h`/`Ctrl+l` region cycling, a tab bar `+` button and `auto_hide_single_tab` option, item-anchored `,,` pane context menus, real `.desktop` `Open with` app discovery (with no `Paste` button), a structured `Properties` dialog, stepwise close keys, and end-ellipsis row names with hover tooltips.

## Approach

1. **Config and core state (`bower-config`, `bower-core`)**:
   - Keep `DetailsColumn { Size, Modified, Permissions, Owner, Group, Type }`, `general.details_columns` (default `[Size, Modified]`), and `general.auto_hide_single_tab: bool` (default `false`) in `crates/bower-config/src/config.rs` and `defaults.rs`.
   - Add `FocusId::Breadcrumb(PaneId)` in `crates/bower-core/src/focus.rs` and `Pane.breadcrumb_cursor` on the focused pane.
   - Keep per-pane `details_columns: Vec<DetailsColumn>` on `Pane` and `PaneDefaults`.
   - Add `AppClose` (`app:close`, chord `q`) in `crates/bower-core/src/commands/app_cmds.rs`. It closes the focused pane when the tab has two panes, otherwise closes the active tab when more than one tab is open, otherwise sets `quit_requested`. `AppQuit` (`app:quit`) uses chord `Q` and always sets `quit_requested`.
   - Add `view:toggle-column` and `view:toggle-auto-hide-tabs`.
   - Update `FocusLeft`/`FocusRight` (`nav_cmds.rs`) to cycle (wrap) across visible regions (`Sidebar` when not collapsed + open panes).
   - Update `FocusUp`/`FocusDown` (`nav_cmds.rs`): `Ctrl+k` from top/unsplit pane sets `FocusId::Breadcrumb(pane_id)` (selecting the last path segment); `Ctrl+j` from `FocusId::Breadcrumb(pane_id)` returns to `FocusId::Pane(pane_id)`.
2. **MIME `.desktop` app discovery (`bower-fs`, `bower-ui`)**:
   - Add `crates/bower-fs/src/desktop_apps.rs` (`DesktopApp { id, name, exec }`, `apps_for_mime(mime: &str) -> Vec<DesktopApp>`, `launch_desktop_app(app: &DesktopApp, path: &Path)`): scans `$XDG_DATA_HOME/applications`, `/usr/local/share/applications`, `/usr/share/applications`, reads `mimeapps.list` (default first, then added, excluding removed) and `MimeType=` entries, expands `%f`/`%F`/`%u`/`%U`.
   - Replace `file:open-with`'s raw text prompt with an `Overlay::OpenWith` chooser popover/dialog listing matched `DesktopApp`s + a `"Custom command…"` row (which opens `Overlay::Input` with `show_paste = false` so `Paste` never appears, `AG-1`).
3. **Structured `Properties` dialog (`bower-ui/src/properties.rs`, `overlay.rs`)**:
   - Upgrade `PropertiesPanel` to a Dolphin-style 2-column key/value dialog (`Name`, `Type` via `detect_mime`, `Location`, `Size` / async folder size trigger for dirs, `Permissions`, `Owner`, `Group`, `Target` for symlinks, `Modified`, `Accessed`, `Changed`) with hoverable click-to-copy on `Location` and `Type`, plus a `Close` button (`Esc` / `Enter` closes).
4. **Breadcrumb toolbar, keyboard breadcrumb navigation and tab bar (`bower-ui/src/tabbar.rs`, `root/render.rs`, `root/keys.rs`)**:
   - Remove `path_bar_combo` `Ctrl+l` intercept in `root/keys.rs`.
   - When `FocusId::Breadcrumb(pane_id)` is active, `h`/`l` (and `Left`/`Right`) step `breadcrumb_cursor` across `[segments..., SplitV, SplitH, Search, ViewSettings]`; `Enter` navigates to a parent segment, enters `PathBar` edit on the current segment, or triggers the focused toolbar action; `Esc` exits `PathBar` back to `Breadcrumb` (and second `Esc` or `Ctrl+j` returns to `Pane`).
   - Render the four right-side kit glyph buttons (vertical split, horizontal split, search, view settings) in `breadcrumb_element` with hover tints and floating tooltips. Clicking `View settings` (or pressing `Enter` on it) opens an anchored `ViewSettings` popover with detail column toggles, Sort field/direction, and `Show hidden`.
   - In `tabbar.rs` and `render.rs`: add right-side `+` button (`IconName::Plus`, tooltip `"New tab"`, calls `tab:new`) and hide `tab_bar_element` when `auto_hide_single_tab && self.state.tabs.len() <= 1`.
5. **`Details` view (`bower-ui/src/pane.rs`, `root/render.rs`, `root/keys.rs`)**:
   - Render a sticky column header row above the virtualized `List` for `Name` + enabled `details_columns`. Clicking a header sorts by that column (re-clicking toggles `reverse`) and displays `ChevronUp`/`ChevronDown`. Row cells align to column widths from `surface::resolve(&theme, "pane")`.
   - Apply `.truncate()` to the row name cell so a long name ends with an ellipsis. A hover handler on the row calls `Root::update_pane_item_hover`; when the estimated text width exceeds the available name-column width, render a floating tooltip (`id` `pane-name-tooltip`) with the full name using the `hint` surface and window clamping.
   - Keyboard `j`/`k` move the row cursor, `Enter` opens, right-click/`,,` opens the menu below the selected row.
6. **Item-anchored context menu (`bower-ui/src/menu.rs`, `root/keys.rs`, `root/overlay.rs`)**:
   - Update `keyboard_menu_anchor` for `FocusId::Pane(pane_id)` to compute `(x, y)` directly below the selected row (using pane bounds, scroll offset, and `Details` row geometry), clamped inside window bounds (`clamp_menu_origin`).
   - Keep `MenuTarget::PaneEmpty` with Sort and Create/View groups.

## Components

| Component | Responsibility | New / changed | Serves |
| --- | --- | --- | --- |
| `crates/bower-config/src/config.rs`, `defaults.rs` | `DetailsColumn`, `details_columns`, `auto_hide_single_tab` config and defaults | changed | R-3, R-10, AG-2 |
| `crates/bower-fs/src/desktop_apps.rs` | Parse `.desktop` files and `mimeapps.list`, launch chosen app | new | R-6, N-1, C-1 |
| `crates/bower-core/src/focus.rs`, `layout.rs`, `state.rs` | `FocusId::Breadcrumb`, breadcrumb cursor, per-pane detail columns, runtime config | changed | R-3, R-11, R-12 |
| `crates/bower-core/src/commands/` (`nav_cmds.rs`, `view_cmds.rs`, `app_cmds.rs`, `create_cmds.rs`, `catalog.rs`) | Wrapping `C-h`/`C-l`, `C-k`/`C-j` breadcrumb focus, detail column toggle, auto-hide toggle, close-step/quit keys | changed | R-1, R-3, R-6, R-10..R-14 |
| `crates/bower-ui/src/icons.rs`, `surface.rs` | Toolbar and sort chevron icons; detail column, toolbar, and dialog tokens | changed | R-1, R-3, R-9, N-2 |
| `crates/bower-ui/src/tabbar.rs` | Right-side `+` button with hover and tooltip | changed | R-9, C-2 |
| `crates/bower-ui/src/pane.rs` | Sticky detail headers, configurable detail columns, row truncation and hover hook | changed | R-2, R-3, R-15, N-1, C-2 |
| `crates/bower-ui/src/menu.rs`, `properties.rs` | `PaneEmpty` sort/create/view rows; structured `PropertiesPanel` | changed | R-5, R-7, R-8 |
| `crates/bower-ui/src/root/` (`render.rs`, `keys.rs`, `overlay.rs`, `frecency.rs`, `list.rs`, `drag.rs`) | Breadcrumb toolbar and focus nav, `ViewSettings` popover, `OpenWith` chooser, item-anchored `,,`, auto-hide tab bar, pane row tooltip | changed | R-1..R-15, AG-1, C-2 |

## Data and interfaces

Shared across waves:

```rust
// crates/bower-config/src/config.rs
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
| Breadcrumb toolbar buttons (`Split V`, `Split H`, `Search`, `View settings`) | Run command or toggle View settings popover | No-op (toolbar button) | Same as left | No-op | No-op |
| View settings popover rows | Toggle detail column, change sort, or toggle hidden | No-op (menu row) | Same as left | Scroll if overflowing | No-op |
| Detail column header | Sort by column (toggle reverse if active) | Open View settings at the pointer | Same as left | No-op | No-op |
| Detail row | Select (`Ctrl`/`Shift` multi-select) | Select and open context menu below row | Open file/folder | Scroll list vertically | Start file drag (`DragUi`) |
| Truncated detail row name | Same as row | Same as row | Same as row | Scroll list vertically | No-op (hover shows full-name tooltip) |
| Pane empty area | Clear selection or focus pane | Open `PaneEmpty` menu (incl. Sort) | No-op | Scroll pane | Drop target (`PaneBody`) |
| Tab bar `+` button | Open new tab (`tab:new`) | No-op (single action button) | Same as left | No-op | No-op |
| `Open with` chooser and `Properties` dialog | Select app, copy field, or Close | No-op (modal dialog) | Launch app | Scroll app list | No-op |

Hover states: every toolbar button, popover row, detail column header, detail row, tab `+` button, app chooser row, and copyable property field uses `style.hover_bg`; toolbar buttons, `+`, and truncated row names show floating tooltips.

## Edge cases and errors

| Case | Behaviour | Serves |
| --- | --- | --- |
| No `.desktop` apps match file MIME type | `Open with` chooser shows only `"Custom command…"` (no `Paste` button) | R-6, AG-1 |
| Narrow window or many enabled detail columns | Row name ends with an ellipsis and shows a tooltip on hover | R-3, R-15 |
| `q` with a split tab | Closes the focused pane and keeps the tab and app | R-14 |
| `q` with one pane and two tabs | Closes the active tab and keeps the app | R-14 |
| `q` with one pane and one tab | Quits the app | R-14 |
| `Q` in any state | Quits the app at once | R-14 |
| `auto_hide_single_tab = true` and user opens a second tab then closes it | Tab bar appears on the second tab and hides again when returning to one tab | R-10 |

## Testing

| Requirements | Test |
| --- | --- |
| R-3, R-10 | Unit tests in `bower-config` (`DetailsColumn`, `details_columns`, `auto_hide_single_tab` parse and defaults) |
| R-1..R-13, C-2 | Unit and pointer tests in `bower-ui` (`tabbar`, `pane` detail headers/rows, `menu` `PaneEmpty`, `properties`, `root` breadcrumb focus, item-anchored `,,`, `OpenWith`, `ViewSettings`) |
| R-14 | Unit tests in `bower-core` (`app:close`, `app:quit` catalog and command) and `bower-ui` (`q`/`Q` key tests) |
| R-15 | Unit and pointer tests in `bower-ui` (row truncation, hover tooltip state, rendered tooltip id) |
| R-1..R-15 | Manual live-window check (toolbar tooltips, detail headers/columns, `,,` anchored below row, `Open with` real apps, `Properties` dialog, `+` and auto-hide tab bar, `C-h`/`C-l`/`C-k`/`C-j`, `q`/`Q`, long-name tooltip) |

## Risks

| Risk | Mitigation |
| --- | --- |
| Narrow name column overflows with long file names | End-ellipsis truncation and full-name hover tooltip |
| Tests (`tests/theme.rs`) rejecting literal sizes for detail columns or Properties dialog | Define all new dimensions/colours in `crates/bower-ui/src/surface.rs` |
