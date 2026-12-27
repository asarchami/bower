# sidebar: design

This feature restructures the sidebar into four collapsible, scrollable sections (`Places`, `Devices`, `Remote`, `Favorite files`), merges folder favorites into `Places` while keeping built-in vs removable distinction, restores live external mounts under `Devices` (with free space and hover unmount/eject), adds persistent in-section drag-and-drop and keyboard reordering, unifies and enlarges sidebar icons, adds active-location / remote-session / missing-path / trash cues, adds open-in-new-tab (`sidebar:open-in-new-tab`), adds a floating full-name hover tooltip, and binds `,,` to `input:context-menu`.

## Current state

- `crates/bower-core/src/state.rs`: `PlaceKind` has `Fixed`, `Server`, `Favorite`, `FavoriteFile`, `FavoriteFilesMore`. `Place` holds `{ name, icon, at, kind }`. `SidebarState` holds `{ places, cursor, collapsed, favorite_files }`.
- `crates/bower-core/src/sidebar.rs`: `USER_FOLDERS` lists 4 XDG folders (`Desktop`, `Downloads`, `Documents`, `Pictures`); `FixedFolders` omits `videos`/`music`. `load_into` drops mounts. `section_rank` ranks `Fixed=0`, `Server=1`, `Favorite=2`, `FavoriteFile|FavoriteFilesMore=3`.
- `crates/bower-core/src/commands/favorite_cmds.rs`: `sidebar:favorite-move-up` (`K`) and `sidebar:favorite-move-down` (`J`) only move `Favorite` and `FavoriteFile` rows.
- `crates/bower-fs/src/local.rs`: `Local::mounts` parses `/proc/self/mounts`, computing `Mount { at, name, free }` via `statvfs_space`, including system mounts (`/`, `/boot`, `/home`).
- `crates/bower-ui/src/root/events.rs`: `poll_mount_refresh` receives `Ok(_mounts)` on UDisks2 signals, ignores `_mounts`, and calls `load_into`.
- `crates/bower/src/main.rs`: `build_places` calls `boot_places` with `mounts: &[]`; `DiskPersist` (`crates/bower/src/persist.rs`) persists `session`, `favorites`, `servers`, `frecency`.
- `crates/bower-ui/src/sidebar.rs`: `headings()` emits `"SSH"`, `"★ Favorites"`, `"★ Favorite files"`. `icon_element` uses per-class icon colours (`icon.dir = palette.accent`, others `palette.fg`). No vertical scroll container or tooltip.
- `crates/bower-ui/src/icons.rs`: `place_icon` lacks `"videos"`, `"music"`, and `"server"`.
- `crates/bower-ui/src/surface.rs`: built-in `"sidebar"` sets `shape.icon_width = px(16.0)`.
- `crates/bower-core/src/commands/app_cmds.rs`, `catalog.rs`, `bower-config/src/defaults.rs`: `input:context-menu` defaults to `Ctrl+Shift+M` in `Section::Mgr`. `crates/bower-ui/src/dispatch.rs` checks `[self.section, Section::Mgr]` on `press`, but `hints()` only queries `self.section`.

## Approach

1. **Core state, XDG folders, mount filtering, and section state (`bower-core`, `bower-config`)**:
   - Add `PlaceKind::Device` and `SidebarSection` (`Places`, `Devices`, `Remote`, `FavoriteFiles`) to `crates/bower-core/src/state.rs`. Keep `Place { name, icon, at, kind }` unchanged and store runtime metadata on `SidebarState` (`device_free: HashMap<Location, u64>`, `missing_places: HashSet<Location>`, `trash_has_items: bool`, `collapsed_sections: BTreeSet<SidebarSection>`) so existing `Place` struct literals across all crates remain valid (D-7).
   - Add `videos` (`VIDEOS`) and `music` (`MUSIC`) to `FixedFolders` and `USER_FOLDERS` in `crates/bower-core/src/sidebar.rs`.
   - Add `filter_device_mounts(mounts: &[Mount]) -> Vec<Mount>` in `crates/bower-core/src/sidebar.rs` (keeps `/` and mounts under `/media`, `/run/media`, `/mnt`; drops other system paths such as `/var`, `/var/log`, `/var/cache`, `/proc`, `/sys`, `/dev`, `/run/user`).
   - Merge `PlaceKind::Fixed` and `PlaceKind::Favorite` into `SidebarSection::Places` (rank 0), `PlaceKind::Device` into `Devices` (rank 1), `PlaceKind::Server` into `Remote` (rank 2), `PlaceKind::FavoriteFile | PlaceKind::FavoriteFilesMore` into `FavoriteFiles` (rank 3). Update `add_favorite` to insert at the end of `Places` (before `Device`/`Server`/`FavoriteFile`), and `ssh_cmds::remember_server` to insert at the end of `Remote` (before `FavoriteFile`).
   - Add `crates/bower-config/src/sidebar.rs` with `SidebarPersist { places: Vec<String>, devices: Vec<String>, collapsed: Vec<String> }` for `$XDG_DATA_HOME/bower/sidebar.toml`.
   - Add `move_in_section`, `toggle_section`, and `apply_order` in `crates/bower-core/src/sidebar.rs`. Extend `load_into` to take `mounts: &[Mount]` and `order: &SidebarPersist`.
2. **Commands & keybindings (`bower-core`, `bower-config`, `bower-ui`)**:
   - Generalize `sidebar:favorite-move-up` (`K`) and `sidebar:favorite-move-down` (`J`) in `favorite_cmds.rs` to call `move_in_section` for any row (`Places`, `Devices`, `Remote`, `Favorite files`).
   - Add `sidebar:open-in-new-tab` (`t`, `Ctrl+Enter`) in `crates/bower-core/src/commands/sidebar_cmds.rs`: opens a new tab navigated to the selected `Place` (for `FavoriteFile`, opens parent dir with cursor on file; for `Server`/remote, creates tab and submits async SSH read).
   - Add `sidebar:toggle-section` (`z`) in `crates/bower-core/src/commands/sidebar_cmds.rs`: toggles collapse of the section containing the current cursor row (or a specified section when clicked).
   - Bind `,,` (alongside `Ctrl+Shift+M`) to `input:context-menu` in `app_cmds.rs`, `catalog.rs`, and `defaults::KEYMAP_TEXT`. Update `Dispatcher::hints` (`crates/bower-ui/src/dispatch.rs`) to include `Section::Mgr` fallback children when in `Section::Sidebar`.
   - Update `crates/bower-ui/src/menu.rs`: add `MenuTarget::SidebarDevice` (`sidebar:goto`, `sidebar:open-in-new-tab`, `device:unmount`, `device:eject`); add `sidebar:open-in-new-tab` to `SidebarFixed`, `SidebarFolder`, `SidebarServer`, and `SidebarFile`; allow `sidebar:favorite-move-up`/`down` on all reorderable rows.
3. **Sidebar view, icons, status cues, scroll, and tooltip (`bower-ui`)**:
   - Update `crates/bower-ui/src/icons.rs`: map `"videos" => Clapperboard`, `"music" => FileMusic`, `"server" => Globe` (or `Server`), and non-empty trash variant if supported by kit (or muted dot/count badge).
   - Update `crates/bower-ui/src/surface.rs`: uniform sidebar icon colour (`style.muted_fg`, overridable via `[surface.sidebar] icon.sidebar`) and slightly larger icon sizing (`icon_width = px(18.0)`, icon glyph size `px(15.0)`).
   - Update `crates/bower-ui/src/sidebar.rs`:
     - Plain-text headings: `"Places"`, `"Devices"` (hidden when empty), `"Remote"` (hidden when empty), `"Favorite files"` (hidden when empty). Collapsed sections show only their heading and skip their rows.
     - Active-location highlight: compare each row's `at` against `active_location: Option<Location>` (set from active pane) and apply a subtle marker/tint even when `focused == false`.
     - `Devices` rows: render compact formatted `Mount.free` (e.g. `42G`) in `style.muted_fg`; on hover, show a clickable eject/unmount control (`⏏`) on the right.
     - `Remote` rows: check `connected_destinations: BTreeSet<String>` (from active tab's `ssh_sessions` with `SshState::Ready`) and draw a subtle accent status dot.
     - Missing local favorites (`missing == true`) render with `style.hidden_fg` (dimmed); `Trash` with `has_items == true` shows a subtle dot/indicator.
     - Wrap rows in a vertical scroll container (`overflow_y_scroll()` with scroll handle) that scrolls to keep `state.cursor` visible.
     - Render a floating tooltip (`anchored` + `deferred`, clamped via `clamp_menu_origin`) when hovering a truncated row name.
4. **Root wiring, drag-reorder, and persistence (`crates/bower-ui/src/root/`, `crates/bower`)**:
   - Wire `SidebarPersist` into `DiskPersist` (`crates/bower/src/persist.rs`), `main.rs` boot, and `poll_mount_refresh` (`events.rs`), also checking local favorite existence and Trash non-empty state off-thread during refresh.
   - In `render.rs` & `drag.rs`:
     - Left-click on heading calls `sidebar:toggle-section`; middle-click on row calls `sidebar:open-in-new-tab`; click on `Devices` hover eject button calls `device:unmount` (`Shift`-click calls `device:eject`).
     - Left-press + move > `START_PX` (`4.0`) on a sidebar row starts `SidebarReorderDrag { section, from_index, start_pos }`; release within the same section calls `move_in_section` and persists `sidebar.toml` / `favorites.toml` / `servers.toml`.
     - Dropping a folder from a pane onto the `Places` heading adds it to `Places`.
   - Update `keyboard_menu_anchor` (`keys.rs`) to anchor near the selected sidebar row.

## Components

| Component | Responsibility | New / changed | Serves |
| --- | --- | --- | --- |
| `crates/bower-config/src/sidebar.rs` | Parse/format `sidebar.toml` (`places`, `devices`, `collapsed`) | new | R-7, R-15, N-1, C-1 |
| `crates/bower-core/src/state.rs` | `PlaceKind::Device`, `SidebarSection`, `collapsed_sections`, row metadata | changed | R-4, R-13, R-15, R-17 |
| `crates/bower-core/src/sidebar.rs` | Videos/Music, mount filter, merged `Places`, `move_in_section`, `toggle_section`, `apply_order` | changed | R-1..R-4, R-7, R-15 |
| `crates/bower-core/src/commands/sidebar_cmds.rs`, `favorite_cmds.rs`, `app_cmds.rs` | `sidebar:open-in-new-tab`, `sidebar:toggle-section`, generalized `J`/`K` reorder, `,,` context menu | changed | R-7, R-10, R-11, R-15 |
| `crates/bower-ui/src/icons.rs` & `surface.rs` | Icons for `videos`/`music`/`server`; uniform icon colour & enlarged glyph size | changed | R-2, R-5, R-8, N-2 |
| `crates/bower-ui/src/sidebar.rs` | Plain headings, collapse, scroll, active highlight, free space, eject control, remote dot, dim/trash cues, tooltip | changed | R-1, R-4..R-6, R-8, R-9, R-12..R-17 |
| `crates/bower-ui/src/menu.rs` & `dispatch.rs` | `SidebarDevice` target, `open-in-new-tab` row, reorder rows, `Mgr` hint fallback | changed | R-3, R-4, R-10, R-11 |
| `crates/bower-ui/src/root/` (`drag.rs`, `render.rs`, `events.rs`, `keys.rs`, `commands.rs`) & `crates/bower/` | Live mounts, reorder drag, middle-click/heading/eject handlers, persistence, row-relative menu anchor | changed | R-4, R-7, R-9..R-17, C-2 |

## Data and interfaces

Shared across waves:

```rust
// crates/bower-core/src/state.rs
pub enum PlaceKind { Fixed, Device, Server, Favorite, FavoriteFile, FavoriteFilesMore }

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SidebarSection { Places, Devices, Remote, FavoriteFiles }

// Added to SidebarState (Place struct fields stay unchanged, D-7):
// pub device_free: HashMap<Location, u64>,
// pub missing_places: HashSet<Location>,
// pub trash_has_items: bool,
// pub collapsed_sections: BTreeSet<SidebarSection>,

// crates/bower-config/src/sidebar.rs
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SidebarPersist {
    pub places: Vec<String>,
    pub devices: Vec<String>,
    pub collapsed: Vec<String>, // "places", "devices", "remote", "favorite_files"
}

// crates/bower-ui/src/root/mod.rs (Persist trait addition)
// fn sidebar(&self, data: &bower_config::SidebarPersist);

// crates/bower-core/src/sidebar.rs
pub fn place_order_key(place: &Place) -> String;
pub fn filter_device_mounts(mounts: &[Mount]) -> Vec<Mount>;
pub fn apply_order(places: &mut Vec<Place>, order: &SidebarPersist);
pub fn move_in_section(state: &mut SidebarState, from: usize, to: usize) -> bool;
pub fn toggle_section(state: &mut SidebarState, section: SidebarSection) -> bool;
```

## Keyboard context menu card

A `,,` open in the sidebar draws a context-menu card that starts at the selected row top and covers that row. The card matches the row width, shows the selected item as its first highlighted line, then a divider, then the action rows. The card uses the menu surface border and shadow. Right-click menus keep their pointer anchor and no item header.

## Mouse support

| Surface | Left | Right | Double | Wheel | Drag |
| --- | --- | --- | --- | --- | --- |
| Sidebar `Places` row | Select & open (`sidebar:goto`) | Select & open context menu (`SidebarFixed` / `SidebarFolder` incl. Open in new tab) | Same as left | Scroll sidebar | Drag > 4px to reorder within `Places`; drop from pane copies/moves into dir |
| Sidebar `Devices` row | Select & open (`sidebar:goto`); click hover `⏏` button unmounts (`Shift`+click ejects) | Select & open context menu (`SidebarDevice`: Open, Open in new tab, Unmount, Eject) | Same as left | Scroll sidebar | Drag > 4px to reorder within `Devices`; drop from pane copies/moves into mount |
| Sidebar `Remote` row | Select & connect (`sidebar:goto`) | Select & open context menu (`SidebarServer`: Connect, Open in new tab, Reconnect, Remove, Add) | Same as left | Scroll sidebar | Drag > 4px to reorder within `Remote` |
| Sidebar `Favorite files` row | Select & open parent at file (`sidebar:goto`) | Select & open context menu (`SidebarFile`: Open, Open in new tab, Rename, Move up/down, Remove) | Same as left | Scroll sidebar | Drag > 4px to reorder within `Favorite files` |
| Any sidebar row (Middle) | — (Middle-click opens in new tab via `sidebar:open-in-new-tab`) | — | — | — | — |
| Section heading (`Places`, `Devices`, `Remote`, `Favorite files`) | Collapse / expand section (`sidebar:toggle-section`) | No-op (section toggle, not a file target) | Same as left | Scroll sidebar | `Places` heading accepts folder drop from pane to add favorite |
| Hover tooltip | Non-interactive floating overlay; shows full name for a truncated row and full path for a user-added favorite after 600 ms | Non-interactive | Non-interactive | Pass-through | Hidden while dragging |

Hover states: every clickable row, section heading, and `Devices` eject button uses `style.hover_bg`; truncated rows show the floating full-name tooltip; reorder drag highlights the target insertion edge with `style.border.focus_color`.

## Edge cases and errors

| Case | Behaviour | Serves |
| --- | --- | --- |
| `~/Videos` or `~/Music` missing on disk | Silently omitted from `Places`; appears on next refresh if created | R-2 |
| No root or external mounts present | `Devices` heading and rows stay hidden | R-4 |
| Mount unplugged while in `sidebar.toml` | Row disappears; its key stays in `sidebar.toml` so it returns to its slot when remounted | R-4, R-7 |
| Corrupt or missing `sidebar.toml` | Missing uses default order/expanded; malformed logs a notice and falls back to defaults | N-1 |
| Keyboard cursor inside a section that gets collapsed | Cursor moves to the next visible row (or stays clamped when all sections collapse) | R-15 |
| Dragging across section boundaries or clicking < 4px | Cross-section drops are ignored; < 4px movement acts as normal click | R-7, C-2 |
| Pressing `,` then `l`/`M`/`U`/`X` vs `,,` | Existing `,x` chords work unchanged; only `,,` opens context menu | R-10, AG-1 |
| Opening a missing local favorite in a new tab | Shows standard error notice and does not leave a broken empty tab | R-11, R-17 |
| Long name or favorite path near bottom/right edge | Tooltip clamps inside window bounds (`clamp_menu_origin`) with zero sidebar reflow. The full-name tooltip stays while the pointer stays over the row. A user-added favorite path appears after a 600 ms hover delay. | R-9, AG-2 |

## Decisions

| ID | Decision | Why | Rejected | Serves |
| --- | --- | --- | --- | --- |
| D-1 | Add `PlaceKind::Device` and `SidebarSection` enum | Clean section rank, collapse state, and `SidebarDevice` menu target | Stringly-typed `icon == "mount"` checks | R-4, R-15 |
| D-2 | Store `Places`/`Devices` order and collapsed sections in `sidebar.toml` | Backward-compatible with `favorites.toml` and `servers.toml` | Mutating `favorites.toml` schema for built-in/UI state | R-7, R-15, N-1 |
| D-3 | Filter `Devices` in `bower-core`, not `Local::mounts` | Keeps `Local::mounts` intact for file picker `"Root"` and existing tests | Filtering inside `Local::mounts` | R-4 |
| D-4 | Uniform sidebar icon colour via `style.muted_fg` (overridable via `icon.sidebar`) | Fixes gold-vs-white mismatch while obeying `tests/theme.rs` | Hardcoded hex colour | R-8, N-2 |
| D-5 | Bind `,,` to `input:context-menu` and extend `Dispatcher::hints` with `Mgr` fallback | Uniform across sidebar, panes, and future surfaces; zero conflict with `,x` | Separate sidebar-only command | R-10, AG-1 |
| D-6 | Generalize `K`/`J` (`sidebar:favorite-move-up`/`down`) via `move_in_section` | Zero new key conflicts and full keyboard parity with drag-reorder | Adding duplicate reorder commands | R-7, C-2 |
| D-7 | Store `device_free`, `missing_places`, `trash_has_items`, and `collapsed_sections` on `SidebarState` rather than `Place` | Avoids breaking dozens of `Place { .. }` struct literals across 4 crates while keeping `SidebarState::default()` clean | Adding 3 fields to `Place` | R-13, R-15, R-17 |

## Sidebar theming notes (for future theme cleanup feature)

Per Q-1, repo-wide theming cleanup is deferred. Carry forward into the theming feature:
- **Single sidebar icon token**: Replace per-kind icon lookups in sidebar with a dedicated `sidebar.icon` token (currently unified via `style.muted_fg` with `[surface.sidebar] icon.sidebar` override).
- **Explicit icon glyph size**: Add `icon_size` to `SurfaceStyle` / `ResolvedShape` (separate from `icon_width` and body `font.size`).
- **Heading, status dot & tooltip surfaces**: Split sidebar section headings, status indicators, and hover tooltips into composable tokens instead of overloading `hint` / `heading` fields.

## Testing

| Requirement | How it is proven | Command or check |
| --- | --- | --- |
| R-1..R-4, R-7, R-15 | Unit tests in `bower-config::sidebar` and `bower-core::sidebar` (Videos/Music, mount filter, merged `Places`, `move_in_section`, `toggle_section`, `apply_order`) | `cargo test -p bower-config sidebar && cargo test -p bower-core sidebar` |
| R-10, R-11, AG-1 | Unit tests in `bower-core` (`sidebar:open-in-new-tab`, `sidebar:toggle-section`, `keymap`) and `bower-ui` (`dispatch`, `menu`) | `cargo test -p bower-core && cargo test -p bower-ui menu` |
| R-5, R-6, R-8, R-12, R-13, R-16, R-17 | Unit tests in `bower-ui::sidebar` (plain headings, uniform enlarged icons, active highlight, free-space text, remote status dot, dimmed missing row, trash indicator, collapsed sections) | `cargo test -p bower-ui sidebar` |
| N-2 | Theme literal scan test | `cargo test -p bower-ui --test theme` |
| R-4, R-7, R-9, R-10, R-11, R-13, R-14, R-15 | Manual live-window check (mount/unmount USB, hover eject, drag-reorder & collapse across restart, hover tooltip, middle-click & `t` new tab, scroll, `,,` context menu) | Manual checklist in `tasks.md` |

## Risks

| Risk | Mitigation |
| --- | --- |
| Left-button reorder drag conflicts with normal click or eject button | Require `START_PX` (`4.0`) threshold; stop propagation on eject button click |
| Existing `bower-ui` sidebar tests assert old headings (`"SSH"`, `"★ Favorites"`) and `icon.dir` colour | Update affected unit tests in W4 alongside the sidebar view changes |
| `tests/theme.rs` rejects any literal px/colour for tooltip, status dot, or icon size | Put all new sizes/colours in `crates/bower-ui/src/surface.rs` built-in `"sidebar"` style |

## Wave order

W1 -> W2 -> W3 -> W4 -> W5 -> W6 -> W7.
- **W1** (`bower-config`, 2 parallel tasks): `sidebar.rs` (`SidebarPersist`) and `defaults.rs` (`KEYMAP_TEXT` with `,,`, `t`, `z`).
- **W2** (`bower-core` model + compile-preserving `Device` arms): `state.rs`, `sidebar.rs`, `lib.rs`, `ssh_cmds.rs`, plus `PlaceKind::Device` arms in `bower-core` and `bower-ui` so the workspace stays green. Depends on W1 (`SidebarPersist`).
- **W3** (`bower-core` commands + `bower-ui` icons/surface + `bower-ui` dispatch, 3 parallel tasks): depends on W2 (`PlaceKind::Device`, `SidebarSection`, `move_in_section`, `toggle_section`).
- **W4** (`bower-ui` sidebar view + `bower-ui` menu, 2 parallel tasks): depends on W3 (new commands, icons, surface tokens).
- **W5** (`Persist` trait + `bower` binary boot/storage): depends on W1 (`SidebarPersist`) and W2 (`load_into` with mounts & order).
- **W6** (`bower-ui` `Root` events, keys, commands, list, root_mode): depends on W3, W4, and W5.
- **W7** (`bower-ui` `Root` drag-reorder & render + full workspace verification gate): depends on W6's `Root` helper methods.
