# sidebar: design

This feature restructures the sidebar into four clean sections (`Places`, `Devices`, `Remote`, `Favorite files`), merges folder favorites into `Places` while preserving built-in vs removable distinction, restores live external mounts under `Devices`, adds persistent in-section drag-and-drop reordering, unifies and enlarges sidebar icons, adds a floating full-name hover tooltip, and binds `,,` to `input:context-menu`. It is a targeted refactor across `bower-config`, `bower-core`, `bower-ui`, and `bower`.

## Current state

- `crates/bower-core/src/state.rs`: `PlaceKind` has `Fixed`, `Server`, `Favorite`, `FavoriteFile`, `FavoriteFilesMore`. `Place` holds `{ name, icon, at, kind }`.
- `crates/bower-core/src/sidebar.rs`: `USER_FOLDERS` lists 4 XDG folders (`Desktop`, `Downloads`, `Documents`, `Pictures`); `FixedFolders` omits `videos`/`music`. `load_into` calls `fixed_places(folders, &[], exists)` and drops mounts. `section_rank` ranks `Fixed=0`, `Server=1`, `Favorite=2`, `FavoriteFile|FavoriteFilesMore=3`.
- `crates/bower-fs/src/local.rs`: `Local::mounts` parses `/proc/self/mounts`, skipping `PSEUDO_FILESYSTEMS`, returning all real mounts including `/`, `/boot`, `/home`.
- `crates/bower-ui/src/root/events.rs`: `poll_mount_refresh` receives `Ok(_mounts)` from `storage.mounts()` on UDisks2 signals, ignores `_mounts`, and calls `load_into`.
- `crates/bower/src/main.rs`: `build_places` calls `boot_places` with `mounts: &[]`; `DiskPersist` (`crates/bower/src/persist.rs`) persists `session`, `favorites`, `servers`, `frecency`.
- `crates/bower-ui/src/sidebar.rs`: `headings()` emits `"SSH"`, `"★ Favorites"`, `"★ Favorite files"` (no `Places` or `Devices`). `icon_element` looks up per-class icon colours (`icon.dir = palette.accent`, others fall back to `palette.fg`), causing `Favorites` icons to differ in colour.
- `crates/bower-ui/src/icons.rs`: `place_icon` lacks `"videos"`, `"music"`, and `"server"` (falls back to `Folder`).
- `crates/bower-ui/src/surface.rs`: built-in `"sidebar"` sets `shape.icon_width = px(16.0)` and inherits body font size `12.0`.
- `crates/bower-ui/src/root/render.rs` & `drag.rs`: sidebar rows bind `on_click`, `on_mouse_down(Right)`, `on_mouse_move`, `on_hover`, but do not initiate left-button drag-to-reorder.
- `crates/bower-core/src/commands/app_cmds.rs`, `catalog.rs`, `bower-config/src/defaults.rs`: `input:context-menu` defaults to `Ctrl+Shift+M` in `Section::Mgr`. `crates/bower-ui/src/dispatch.rs` checks `[self.section, Section::Mgr]` on `press`, but `hints()` only queries `self.section`.

## Approach

1. **Extend `PlaceKind`, XDG folders, and mount filtering (`bower-core`, `bower-fs`)**:
   - Add `PlaceKind::Device` to `crates/bower-core/src/state.rs`.
   - Add `videos` (`VIDEOS`) and `music` (`MUSIC`) to `FixedFolders` and `USER_FOLDERS` in `crates/bower-core/src/sidebar.rs`.
   - Add `filter_device_mounts(mounts: &[Mount]) -> Vec<Mount>` in `crates/bower-core/src/sidebar.rs` (pure function: keeps mounts outside system paths `/`, `/boot`, `/boot/*`, `/home`, `/var`, `/usr`, `/nix`, `/opt`, `/srv`, `/tmp`, `/etc`, `/snap/*`, `/efi`).
   - Merge `PlaceKind::Fixed` and `PlaceKind::Favorite` into section rank `0` (`Places`), `PlaceKind::Device` into `1` (`Devices`), `PlaceKind::Server` into `2` (`Remote`), `PlaceKind::FavoriteFile | PlaceKind::FavoriteFilesMore` into `3` (`Favorite files`).
   - Update `load_into` to accept `mounts: &[Mount]` and `order: &SidebarOrder`, rebuilding `Places` and `Devices` in persisted order while keeping `Remote` and `Favorite files` intact.
2. **Persist sidebar order (`bower-config`, `crates/bower`)**:
   - Add `crates/bower-config/src/sidebar.rs` with `SidebarOrder { places: Vec<String>, devices: Vec<String> }`, `parse_sidebar_order`, and `sidebar_order_text` for `$XDG_DATA_HOME/bower/sidebar.toml`.
   - Wire atomic load/save into `crates/bower/src/persist.rs` (`DiskPersist`) and `crates/bower/src/main.rs` (boot + `poll_mount_refresh` in `crates/bower-ui/src/root/events.rs`).
   - Add `move_place`, `move_device`, and `move_server` in `crates/bower-core/src/sidebar.rs` (alongside existing `move_favorite_file`). Reordering in `Places` or `Devices` writes `sidebar.toml` (and `favorites.toml` if folder favorite relative order changed); reordering in `Remote` writes `servers.toml`; reordering in `Favorite files` writes `favorites.toml`.
3. **Update sidebar rendering, glyphs, and hover tooltip (`bower-ui`)**:
   - Update `crates/bower-ui/src/icons.rs`: map `"videos" => IconName::Clapperboard` (or `Film`), `"music" => IconName::FileMusic`, `"server" => IconName::Globe` (or `Server`).
   - Update `crates/bower-ui/src/sidebar.rs`:
     - `headings()` emits `"⌂ Places"` (at first `Places` row), `"⏏ Devices"` (only if any `PlaceKind::Device` exists), `"⇄ Remote"` (only if any `PlaceKind::Server` exists), and `"★ Favorite files"` (only if any `PlaceKind::FavoriteFile` exists).
     - `icon_element` uses one uniform sidebar icon colour (`style.muted_fg` or `style.icon.get("sidebar")` fallback to `style.fg`) and renders icons at `style.shape.icon_width` (bumped to `px(18.0)` with icon glyph size `px(15.0)` in `surface.rs`).
     - Track `hover_anchor: Option<(usize, (f32, f32))>` and draw a floating tooltip (`anchored` + `deferred`, styled via `surface::resolve(&self.theme, "sidebar")` / `"hint"`) when the hovered row's name exceeds the available sidebar label width, without changing row height or width.
4. **In-section drag-and-drop reordering (`bower-ui/src/root/render.rs`, `drag.rs`)**:
   - Attach `on_mouse_down(MouseButton::Left)` on sidebar rows to arm a `SidebarReorderDrag { section_rank, from_index, start_pos }`.
   - Once pointer moves past `START_PX` (`4.0`), enter reorder drag; hovering another row in the same `section_rank` sets an insertion indicator (`reorder_target: Option<usize>`).
   - Releasing within the same section calls the core reorder helper (`move_place` / `move_device` / `move_server` / `move_favorite_file`) and persists immediately. Dropping outside the section or pressing `Esc` cancels cleanly.
   - Dropping a folder from a pane onto the `Places` heading (replacing the old `Favorites` heading) adds it as a `PlaceKind::Favorite` inside `Places`.
5. **Bind `,,` to `input:context-menu` (`bower-core`, `bower-config`, `bower-ui`)**:
   - Add `",,"` to `InputContextMenu::default_keys()` (`&[",,", "Ctrl+Shift+M"]`), `catalog.rs`, and `defaults::KEYMAP_TEXT` (under `[mgr]` and `[sidebar]` or via `Dispatcher::hints` fallback to `Section::Mgr`).
   - Update `Dispatcher::hints` (`crates/bower-ui/src/dispatch.rs`) so prefix hints in `Section::Sidebar` include fallback bindings from `Section::Mgr`, making `,` show `,, -> Open context menu` in both panes and sidebar.
   - Update `keyboard_menu_anchor` (`crates/bower-ui/src/root/keys.rs`) to position the menu near the currently selected sidebar row (using row index × row height) instead of a fixed `(24.0, 96.0)`.
   - Update `crates/bower-ui/src/menu.rs`: add `MenuTarget::SidebarDevice` (for `PlaceKind::Device`: `sidebar:goto`, `device:unmount`, `device:eject`), keep `SidebarFixed` non-removable (with `trash:empty` on Trash), and keep `SidebarFolder` (user-added dir in `Places`) removable/renameable.

## Components

| Component | Responsibility | New / changed | Serves |
| --- | --- | --- | --- |
| `crates/bower-config/src/sidebar.rs` | Parse and format `sidebar.toml` (`places`, `devices` order keys) | new | R-7, N-1, C-1 |
| `crates/bower-core/src/state.rs` | Add `PlaceKind::Device` | changed | R-4 |
| `crates/bower-core/src/sidebar.rs` | Add Videos/Music, mount filtering, merged `Places`, in-section reorder & order apply | changed | R-1, R-2, R-3, R-4, R-7 |
| `crates/bower-ui/src/icons.rs` | Icons for `videos`, `music`, `server` | changed | R-2, R-5, R-8 |
| `crates/bower-ui/src/surface.rs` | Uniform sidebar icon colour default and slightly larger icon size | changed | R-8, N-2 |
| `crates/bower-ui/src/sidebar.rs` | Section headings with glyphs, uniform icon render, reorder indicator, tooltip state | changed | R-1, R-4, R-5, R-6, R-8, R-9 |
| `crates/bower-ui/src/root/drag.rs` & `render.rs` | Sidebar reorder drag lifecycle, `Places` drop-to-favorite, tooltip overlay | changed | R-7, R-9, C-2 |
| `crates/bower-ui/src/root/events.rs` & `crates/bower/src/main.rs` | Pass live mounts and `SidebarOrder` on boot and UDisks2 refresh | changed | R-4, R-7 |
| `crates/bower-core/src/commands/app_cmds.rs`, `dispatch.rs`, `menu.rs`, `keys.rs` | `,,` chord, hint fallback, `SidebarDevice` menu target, row-relative menu anchor | changed | R-3, R-4, R-10, C-2 |

## Data and interfaces

Shared across waves:

```rust
// crates/bower-core/src/state.rs
pub enum PlaceKind {
    Fixed,
    Device,
    Server,
    Favorite,
    FavoriteFile,
    FavoriteFilesMore,
}

// crates/bower-config/src/sidebar.rs
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SidebarOrder {
    pub places: Vec<String>,  // e.g. "builtin:home", "~/work", "ssh://box/srv"
    pub devices: Vec<String>, // e.g. "/run/media/ali/USB"
}

// crates/bower-core/src/sidebar.rs
pub fn place_order_key(place: &Place) -> String;
pub fn filter_device_mounts(mounts: &[Mount]) -> Vec<Mount>;
pub fn apply_order(places: &mut Vec<Place>, order: &SidebarOrder);
pub fn move_in_section(state: &mut SidebarState, from: usize, to: usize) -> bool;
```

`sidebar.toml` format (`$XDG_DATA_HOME/bower/sidebar.toml`):

```toml
places = ["builtin:home", "builtin:desktop", "~/work", "builtin:downloads"]
devices = ["/run/media/ali/USB"]
```

## Mouse support

| Surface | Left | Right | Double | Wheel | Drag |
| --- | --- | --- | --- | --- | --- |
| Sidebar `Places` row | Select & open directory (`sidebar:goto`) | Select & open context menu (`SidebarFixed` or `SidebarFolder`) | Same as left | Scroll sidebar when overflowing | Drag past 4px to reorder within `Places`; drop from pane copies/moves into directory |
| Sidebar `Devices` row | Select & open mount (`sidebar:goto`) | Select & open context menu (`SidebarDevice`: Open, Unmount, Eject) | Same as left | Scroll sidebar | Drag past 4px to reorder within `Devices`; drop from pane copies/moves into mount |
| Sidebar `Remote` row | Select & connect (`sidebar:goto`) | Select & open context menu (`SidebarServer`: Connect, Reconnect, Remove, Add) | Same as left | Scroll sidebar | Drag past 4px to reorder within `Remote` |
| Sidebar `Favorite files` row | Select & open parent at file (`sidebar:goto`) | Select & open context menu (`SidebarFile`: Open, Rename, Move up/down, Remove) | Same as left | Scroll sidebar | Drag past 4px to reorder within `Favorite files` |
| Sidebar `Places` heading | No-op | No-op (heading is a section label, not a file action) | No-op | Scroll sidebar | Drop a folder from a pane to add it to `Places` |
| Sidebar row hover tooltip | Non-interactive floating overlay | Non-interactive | Non-interactive | Pass-through | Hidden while dragging |

Hover states: every clickable sidebar row keeps `style.hover_bg`; hovering a truncated row shows the floating full-name tooltip. Reorder drag highlights the target insertion edge using `style.border.focus_color`.

## Edge cases and errors

| Case | Behaviour | Serves |
| --- | --- | --- |
| `~/Videos` or `~/Music` missing on disk | Silently omitted from `Places`; appears on next refresh if created | R-2 |
| No external mounts present | `Devices` heading and rows are completely hidden | R-4 |
| Mount unplugged while in `sidebar.toml` | Row disappears from `Devices`; its key stays in `sidebar.toml` so it returns to its slot when remounted | R-4, R-7 |
| Corrupt or missing `sidebar.toml` | Missing file uses default order; malformed file logs a warning notice and falls back to default order | N-1 |
| Dragging a row across section boundaries | Reorder clamps/ignores targets in other sections; dropping outside its section is a no-op | R-7 |
| Clicking a row without dragging (< 4px) | Treated as a normal click (`sidebar:goto`), never starts a reorder | R-7, C-2 |
| User presses `,` then `l` / `M` / `U` / `X` | Resolves existing `,`-prefixed chords; only `,` followed by `,` opens context menu | R-10, AG-1 |
| Very long filename near bottom/right of sidebar | Tooltip clamps inside window bounds (`clamp_menu_origin`) and never resizes the sidebar | R-9, AG-2 |

## Decisions

| ID | Decision | Why | Rejected | Serves |
| --- | --- | --- | --- | --- |
| D-1 | Add `PlaceKind::Device` instead of reusing `PlaceKind::Fixed` with `icon == "mount"` | Clean section rank, separate `Devices` heading, explicit `SidebarDevice` menu target | Stringly-typed `icon == "mount"` checks | R-4 |
| D-2 | Store `Places` and `Devices` order in `$XDG_DATA_HOME/bower/sidebar.toml` | Backward-compatible with existing `favorites.toml` and `servers.toml`; handles mixed built-in + favorite rows | Rewriting `favorites.toml` schema to include built-in entries | R-7, N-1 |
| D-3 | Filter `Devices` in `bower-core` rather than changing `Local::mounts` | Preserves `Local::mounts` for file picker and tests while giving sidebar exact external-mount filtering | Filtering inside `Local::mounts` (would break picker `"Root"` / existing tests) | R-4 |
| D-4 | Uniform sidebar icon colour from `style.muted_fg` (overridable via `[surface.sidebar] icon.sidebar`) | Eliminates gold-vs-white mismatch between `Favorites` and built-in places while respecting theme surfaces | Hardcoding a hex colour (violates `tests/theme.rs`) | R-8, N-2 |
| D-5 | Bind `,,` to existing `input:context-menu` and extend `Dispatcher::hints` to include `Mgr` fallback | Works uniformly in sidebar, panes, and future surfaces with zero conflict against `,x` chords | Separate sidebar-only command (would duplicate logic) | R-10, AG-1 |

## Sidebar theming notes (for future theme cleanup feature)

Per Q-1, repo-wide theming cleanup is deferred. When the theming feature starts, carry forward these sidebar requirements:
- **Single sidebar icon token**: Replace per-kind icon lookups in sidebar with a dedicated `sidebar.icon` token (currently unified via `style.muted_fg` with `[surface.sidebar] icon.sidebar` override).
- **Explicit icon glyph size**: Add an `icon_size` field to `SurfaceStyle` / `ResolvedShape` (separate from `icon_width` and body `font.size`) so sidebar and pane glyphs can be sized independently in `theme.toml`.
- **Heading & tooltip surfaces**: Split sidebar section headings and hover tooltips into cleaner, composable tokens rather than overloading `hint` / `heading` fields across 33 flat surfaces.

## Testing

| Requirement | How it is proven | Command or check |
| --- | --- | --- |
| R-1, R-2, R-3, R-4 | Unit tests in `bower-core::sidebar` (Videos/Music, mount filtering, merged `Places`, removable vs fixed) | `cargo test -p bower-core sidebar` |
| R-7, N-1 | Unit tests in `bower-config::sidebar` (parse/format round-trip) + `bower-core::sidebar` (`move_in_section`, `apply_order`) | `cargo test -p bower-config sidebar && cargo test -p bower-core sidebar` |
| R-5, R-6, R-8 | Unit tests in `bower-ui::sidebar` (headings with glyphs, uniform icon colour, enlarged icon size) | `cargo test -p bower-ui sidebar` |
| R-10, AG-1 | Unit tests in `bower-core::keymap` + `bower-ui::dispatch` (`,,` resolves, `,M`/`,l` unshadowed, hints show `,,`) + `bower-ui::menu` (`SidebarDevice`) | `cargo test -p bower-core keymap && cargo test -p bower-ui menu` |
| N-2 | Theme literal scan test | `cargo test -p bower-ui --test theme` |
| R-4, R-7, R-9, R-10 | Manual live-window check: mount/unmount USB, drag-reorder across restart, hover truncated name, press `,,` in sidebar and pane | Manual checklist in `tasks.md` |

## Risks

| Risk | Mitigation |
| --- | --- |
| Left-button reorder drag conflicts with normal click or pane-to-sidebar drag | Require `START_PX` (`4.0`) threshold before entering reorder mode; keep `SidebarReorderDrag` distinct from file `DragUi` |
| Existing `bower-ui` sidebar tests assert old headings (`"SSH"`, `"★ Favorites"`) and `icon.dir` colour | Update affected unit tests in the same wave as the sidebar view change |
| `tests/theme.rs` rejects any literal px/colour added for tooltip or icon size | Put all new sizes/colours in `crates/bower-ui/src/surface.rs` built-in `"sidebar"` style |

## Wave order

W1 -> W2 -> W3 -> W4.
- **W1** (Data & core): `bower-config/src/sidebar.rs` + `bower-core` (`PlaceKind::Device`, Videos/Music, mount filter, merged `Places`, reorder helpers, `,,` default key).
- **W2** (UI primitives & menu): `bower-ui` (`icons.rs`, `surface.rs`, `sidebar.rs`, `menu.rs`, `dispatch.rs`) — depends on W1's `PlaceKind::Device` and `SidebarOrder`.
- **W3** (Root wiring & persistence): `crates/bower` (`persist.rs`, `main.rs`) + `bower-ui/src/root/` (`drag.rs`, `render.rs`, `events.rs`, `keys.rs`, `commands.rs`) — depends on W1 and W2.
- **W4** (Verification): Full workspace test suite, `tests/theme.rs`, clippy, and manual check list.
