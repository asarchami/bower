# sidebar: requirements

**Status:** draft

The sidebar currently mixes unheaded built-in folders, a separate `Favorites` section with mismatched icon colors, an `SSH` label, no mounted `Devices` section, no drag-to-reorder, truncated names with no hover preview, and a hard-to-reach `Ctrl+Shift+M` context-menu binding. This feature reorganizes the sidebar sections, restores live mounted devices, adds persistent drag-and-drop reordering, unifies and enlarges sidebar glyphs, adds full-name hover tooltips, and binds `,,` to open the context menu from the keyboard.

## Behaviours

| ID | Requirement |
| --- | --- |
| R-1 | The top sidebar section is titled `Places` and merges built-in user folders (`Home`, `Desktop`, `Downloads`, `Documents`, `Pictures`, `Videos`, `Music`, `Trash`) with user-added folder favorites. |
| R-2 | `Places` includes `~/Videos` (`XDG_VIDEOS_DIR`) and `~/Music` (`XDG_MUSIC_DIR`) when present on disk, dropping missing folders like the other built-in places. |
| R-3 | User-added directories in `Places` can be renamed and removed; built-in places remain non-removable. |
| R-4 | A `Devices` section lists mounted external/user disks and hides completely when none are mounted; mount changes update it live via the existing UDisks2 watcher. |
| R-5 | The `SSH` section is renamed to `Remote`. |
| R-6 | Section headings (`Places`, `Devices`, `Remote`, `Favorite files`) each display a small leading glyph matching the `Favorite files` heading style. |
| R-7 | Dragging a sidebar item within its section reorders it; the new order persists across sessions for `Places`, `Devices`, `Remote`, and `Favorite files`. |
| R-8 | All sidebar row icons render in one uniform colour and at a slightly larger glyph size than before. |
| R-9 | Hovering a sidebar row whose name is truncated displays the full name in a floating tooltip without shifting or resizing the sidebar layout. |
| R-10 | Pressing `,,` opens the context menu for the currently selected item (in the sidebar, panes, and future focus surfaces), invoking the same `input:context-menu` command as right-click. |

## Quality attributes

| ID | Requirement |
| --- | --- |
| N-1 | Reordering a row persists atomically on drop with no perceptible UI stall; existing `favorites.toml` and `servers.toml` files load without migration errors. |
| N-2 | All sidebar colours, spacing, font sizes, and icon sizes resolve through `surface::resolve` / `colour::token` so `crates/bower-ui/tests/theme.rs` passes with zero literal style violations. |

## Out of scope

| ID | Item |
| --- | --- |
| NG-1 | Repo-wide theme reorganization and cleanup (tracked as a separate future feature; sidebar theming notes are recorded in `design.md`). |
| NG-2 | Unmounted block devices or partition-level management in `Devices`. |
| AG-1 | Binding bare `,` in `Mgr` or `Sidebar`, which would shadow the existing `,`-prefixed chord family (`,l`, `,M`, `,U`, `,X`, etc.). |
| AG-2 | Layout jitter or horizontal overflow when hovering long sidebar names. |

## Constraints

| ID | Constraint |
| --- | --- |
| C-1 | `bower-core` performs no filesystem I/O; persistence lives in `bower-config` (pure parse/format) and `crates/bower` (atomic disk writes). |
| C-2 | Mouse parity (`AGENTS.md`): every new sidebar action has matching pointer and keyboard paths, hover states, and tests. |

## Answered by you

| ID | Question | Answer |
| --- | --- | --- |
| Q-1 | Handle theming cleanup now or as a separate feature? | Separate feature: apply only sidebar icon color/size fixes now and record sidebar theming notes in `design.md`. |
| Q-2 | Which mounted disks belong under `Devices`? | External & user mounts only (`/run/media`, `/media`, `/mnt`, and non-system partitions; excludes `/`, `/boot`, `/home`) so `Devices` hides when none are mounted. |

## Decisions made for you

Override any row by telling me the ID and what you want instead.

| ID | Question | Chose | Why |
| --- | --- | --- | --- |
| A-1 | Feature and branch name | `sidebar` (`feat/sidebar`) | Short, matches `docs/sidebar/` and existing single-word feature names. |
| A-2 | Section order in the sidebar | `Places`, `Devices` (when non-empty), `Remote` (when non-empty), `Favorite files` (when non-empty) | Keeps primary navigation on top, transient mounts below, remote and files after. |
| A-3 | Where `Places` and `Devices` order is persisted | `$XDG_DATA_HOME/bower/sidebar.toml` | Keeps `favorites.toml` and `servers.toml` backward-compatible while storing mixed built-in + user-added order and remembered mount order. |
| A-4 | Dropping a folder from a pane onto the sidebar to favorite it | Drop onto the `Places` heading (or a `Places` row with drag-to-favorite) | Replaces the removed `Favorites` heading drop target after merging `Favorites` into `Places`. |
| A-5 | Keep `Ctrl+Shift+M` alongside `,,`? | Keep `Ctrl+Shift+M` as a secondary default binding alongside `,,` | Zero breakage for existing muscle memory while making `,,` the primary keyboard shortcut. |
| A-6 | Section heading glyphs | Unicode symbols matching `★ Favorite files`: `⌂ Places`, `⏏ Devices`, `⇄ Remote`, `★ Favorite files` | Matches existing heading text rendering without extra layout complexity. |
