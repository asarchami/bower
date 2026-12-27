# sidebar: requirements

**Status:** done

The sidebar currently mixes unheaded built-in folders, a separate `Favorites` section with mismatched icon colours, an `SSH` label, no mounted `Devices` section, no drag-to-reorder, no open-in-new-tab action, truncated names with no hover preview, and a hard-to-reach `Ctrl+Shift+M` context-menu binding. This feature reorganizes the sidebar sections, restores live external mounts with free space and quick eject, adds persistent drag-and-drop and keyboard reordering, unifies and enlarges sidebar icons, adds status cues, collapsible sections, vertical scrolling, hover tooltips, open-in-new-tab, and binds `,,` to open the context menu.

## Behaviours

| ID | Requirement |
| --- | --- |
| R-1 | The top sidebar section is titled `Places` and merges built-in user folders (`Home`, `Desktop`, `Downloads`, `Documents`, `Pictures`, `Videos`, `Music`, `Trash`) with user-added folder favorites. |
| R-2 | `Places` includes `~/Videos` (`XDG_VIDEOS_DIR`) and `~/Music` (`XDG_MUSIC_DIR`) when present on disk, dropping missing folders like the other built-in places. |
| R-3 | User-added directories in `Places` can be renamed and removed; built-in places remain non-removable. |
| R-4 | A `Devices` section lists the root disk `/` and mounted external/user disks (`/run/media`, `/media`, `/mnt`), hides when none are mounted, and updates live via the existing UDisks2 watcher. System mounts such as `/var/log`, `/var/cache`, `/proc`, `/sys`, and `/run/user` stay hidden. |
| R-5 | The `SSH` section is renamed to `Remote`. |
| R-6 | Section headings (`Places`, `Devices`, `Remote`, `Favorite files`) render as plain text with no leading glyph. |
| R-7 | Dragging a sidebar item within its section—or pressing `J`/`K`—reorders it; the new order persists across sessions for `Places`, `Devices`, `Remote`, and `Favorite files`. |
| R-8 | All sidebar row icons render in one uniform colour and at a slightly larger glyph size than before. |
| R-9 | Hovering a truncated sidebar row displays its full name in a floating tooltip without shifting or resizing the sidebar layout. The tooltip stays visible while the pointer remains over the row. Hovering a user-added `Places` folder or `Favorite files` row shows its full path after a short delay. |
| R-10 | Pressing `,,` opens the context menu for the currently selected item (in the sidebar, panes, and future focus surfaces), invoking the same `input:context-menu` command as right-click. For sidebar focus, the card starts at the selected row top, covers that row, matches its width, and shows the item as its first highlighted line above the actions. |
| R-11 | Any sidebar item (`Places`, `Devices`, `Remote`, `Favorite files`) can be opened in a new tab via `sidebar:open-in-new-tab` (`t` / `Ctrl+Enter`), middle-click, or the context menu. |
| R-12 | The sidebar highlights the row matching the active pane's current directory even when focus is outside the sidebar. |
| R-13 | `Devices` rows show a compact muted free-space suffix (from `Mount.free`) and reveal a hover unmount/eject button calling `device:unmount` / `device:eject`. |
| R-14 | The sidebar scrolls vertically via wheel and keeps the keyboard cursor visible when rows exceed the window height. |
| R-15 | Sections (`Places`, `Devices`, `Remote`, `Favorite files`) can be collapsed and expanded by clicking the heading or pressing `z` (`sidebar:toggle-section`), persisted in `sidebar.toml`. |
| R-16 | `Remote` rows show a subtle connection status indicator when the active tab holds a live SSH session for that destination. |
| R-17 | User-added `Places` and `Favorite files` whose local target is missing on disk render dimmed; `Trash` shows a subtle non-empty indicator when it contains items. |

## Quality attributes

| ID | Requirement |
| --- | --- |
| N-1 | Reordering or collapsing persists atomically with no perceptible UI stall; existing `favorites.toml` and `servers.toml` files load without migration errors. |
| N-2 | All sidebar colours, spacing, font sizes, and icon sizes resolve through `surface::resolve` / `colour::token` so `crates/bower-ui/tests/theme.rs` passes with zero literal style violations. |

## Out of scope

| ID | Item |
| --- | --- |
| NG-1 | Repo-wide theme reorganization and cleanup (tracked as a separate future feature; sidebar theming notes are recorded in `design.md`). |
| NG-2 | Unmounted block devices or partition-level management in `Devices`. |
| AG-1 | Binding bare `,` in `Mgr` or `Sidebar`, which would shadow the existing `,`-prefixed chord family (`,l`, `,M`, `,U`, `,X`, etc.). |
| AG-2 | Layout jitter or horizontal overflow when hovering long sidebar names or showing badges/eject controls. |

## Constraints

| ID | Constraint |
| --- | --- |
| C-1 | `bower-core` performs no filesystem I/O; persistence lives in `bower-config` (pure parse/format) and `crates/bower` (atomic disk writes). |
| C-2 | Mouse parity (`AGENTS.md`): every new sidebar action has matching pointer and keyboard paths, hover states, and tests. |

## Answered by you

| ID | Question | Answer |
| --- | --- | --- |
| Q-1 | Handle theming cleanup now or as a separate feature? | Separate feature: apply only sidebar icon color/size fixes now and record sidebar theming notes in `design.md`. |
| Q-2 | Which mounted disks belong under `Devices`? | The root disk `/` plus external & user mounts under `/run/media`, `/media`, and `/mnt`. Other system mounts stay hidden. |

## Decisions made for you

Override any row by telling me the ID and what you want instead.

| ID | Question | Chose | Why |
| --- | --- | --- | --- |
| A-1 | Feature and branch name | `sidebar` (`feat/sidebar`) | Short, matches `docs/sidebar/` and existing single-word feature names. |
| A-2 | Section order in the sidebar | `Places`, `Devices` (when non-empty), `Remote` (when non-empty), `Favorite files` (when non-empty) | Keeps primary navigation on top, transient mounts below, remote and files after. |
| A-3 | Where `Places`/`Devices` order and collapsed sections persist | `$XDG_DATA_HOME/bower/sidebar.toml` | Keeps `favorites.toml` and `servers.toml` backward-compatible while storing mixed order and collapsed section state. |
| A-4 | Dropping a folder from a pane onto the sidebar to favorite it | Drop onto the `Places` heading | Replaces the removed `Favorites` heading drop target after merging `Favorites` into `Places`. |
| A-5 | Default keys for new sidebar commands | `,,` (+ `Ctrl+Shift+M`) for context menu, `t` / `Ctrl+Enter` for open-in-new-tab, `z` for toggle-section, existing `J`/`K` for reorder | Conflict-free in `[sidebar]` and idiomatic for Vim-style navigation. |
| A-6 | Hover eject button action on `Devices` | Calls `device:unmount` on click (and `device:eject` on `Shift`-click or via context menu) | Safe default for both fixed mounts and USB drives; full eject remains one click/key away. |
| A-7 | Expanding a collapsed section via keyboard | Pressing `z` toggles the cursor's section; if all sections are collapsed, `z` expands all; clicking any collapsed heading always toggles it | Keeps a single keybinding without trapping the keyboard user when all rows are hidden. |
