# mouse: requirements

**Status:** done
**Feature:** mouse
**Builds on:** [initial](../initial/requirements.md), [file-manager](../file-manager/requirements.md), [overlays](../overlays/requirements.md), [persistence](../persistence/requirements.md)

Bower has many keyboard paths and only a few pointer paths. Several mouse
rules in the existing docs remain unimplemented. This feature adds pointer
parity to the main surfaces and a real right-click context menu for each
surface. It also adds a project rule so later features cannot skip mouse work.

## Behaviours

| ID | Requirement |
| --- | --- |
| R-173 | A left click on a sidebar row selects it, focuses the sidebar, and opens the place on that click. A folder favorite, a fixed place, a file favorite, and the more row keep their current open action. |
| R-174 | A right click on a sidebar row selects it without opening it and opens its context menu at the pointer. |
| R-175 | A left click on a pane row selects it and gives the pane focus. A double click runs `pane:enter` for that row. A directory enters, and a file follows the open action of `pane:enter`. |
| R-176 | A right click on a pane row selects the row when the row is not marked and opens the pane-row menu at the pointer. A right click on empty pane area opens the pane-background menu and keeps the cursor. |
| R-177 | The scroll wheel over a pane moves the cursor by the wheel lines and keeps the cursor row in view. |
| R-178 | A left click on a tab chip selects that tab. A middle click closes that tab. A right click on a tab chip selects that tab and opens the tab menu. A right click on empty tab bar opens the tab-bar menu. |
| R-179 | When an overlay holds a row cursor, a left click on a row moves its cursor. A click on a row with a primary action runs that action. A left click on a task cancel label cancels that task. A click outside the panel closes the overlay. |
| R-180 | A left click on a notification row dismisses that notice. |
| R-181 | A right click or `input:context-menu` opens one context menu at the pointer. Keyboard open places it near the focused region. The menu stays inside the window, shows each visible command title and its live key hint, and shows separators between command groups. A row click runs that command and closes the menu. A click outside or `Esc` closes the menu. |
| R-182 | The context menu contents follow the target table in `design.md` section "Context menus by location": pane file row, pane folder row, pane archive or executable row, pane empty area, sidebar fixed place, sidebar folder favorite, sidebar file favorite, sidebar more row, tab chip, and tab bar. Each target shows only commands that fit its state and that can run in the current archive and pane state. |
| R-183 | Clickable rows show a hover tint. The context-menu row under the pointer shows the cursor tint. |
| R-184 | A notice, a menu row, and an overlay click use the same command or state change as the matching keyboard path. |
| R-185 | `Ctrl` plus left click on a pane row toggles the mark of that row and moves the cursor to it. Other marks stay. |
| R-186 | A left press and a move past `START_PX` on a pane row starts a drag. A marked row drags the full mark set. An unmarked row drags that row. |
| R-187 | A drag held over a directory row in a pane or a folder place in the sidebar for `SPRING_LOAD_DELAY` opens that directory in the pane and keeps the drag active. Repeated hover opens deeper directories. `Esc` cancels the drag and returns the pane to the directory at drag start. A release completes the drop in the target directory and stays there. |
| R-188 | Holding `Shift` while the pointer moves during a drag, and at the drop, sets the action to Move. Without `Shift` the action is Copy. |
| R-189 | Holding `Ctrl` during a drag sets the action to Copy. A drop on the source directory with `Ctrl` held duplicates each dropped entry with a new keep-both name. Without `Ctrl`, a drop on the source directory rejects. |
| R-190 | A drag shows the target under the pointer as accepted, rejected, or duplicate. The highlight follows the pointer during the drag. |
| R-191 | A drop on a pane body targets that pane directory. A drop on a sidebar place targets that place directory. A drop on a tab chip targets that tab directory and activates that tab. A drop on a file favorite row or the more row rejects. |
| R-192 | The context menu shows at most ten rows in one window. The cursor and pointer hover stay inside the row window. The window scrolls across the rows. |
| R-193 | The menu titles show `Open` for `pane:enter`, `Copy` for `file:yank`, and `Decompress` for `file:extract`. |
| R-194 | File, archive, and executable pane menus order `Open`, `Open with`, then `Preview`. Folder menus show `Open` only, with no `Preview`. File, folder, archive, and executable menus include `Compress`, and archive menus include `Decompress`. |
| R-195 | `file:extract` and `file:compress` are ready commands. `file:extract` builds one Extract plan for the cursor archive or the marked archives into a folder beside each archive. `file:compress` asks for one archive name in the focused directory and builds one Compress plan from the item list. Both reject inside an archive. |
| R-196 | When more than one entry is marked, pane row menus hide `pane:enter`, `file:open-with`, and `preview:open`, and keep `file:compress`. |
| R-197 | `file:compress` suggests `<entry name>.tar.gz` for one entry. For several entries it suggests `<focused folder name>.tar.gz`, with `archive.tar.gz` as the fallback. |
| R-198 | A `Shift` plus left click on a pane row marks every entry from the first selected row to the clicked row, inclusive. The click moves the cursor and focus to the row. |
| R-199 | A `Ctrl` plus left click on a marked row removes that mark and keeps other marks. A `Ctrl` plus left click on an unmarked row adds that row to the marks. |
| R-200 | A plain left click on an unmarked row clears every existing mark and sets the selection anchor to the clicked row. |

## Quality attributes

| ID | Requirement |
| --- | --- |
| N-34 | Every new pointer action calls an existing command or one core function. The pointer layer holds no second action logic. |
| N-35 | `crates/bower-core` and `crates/bower-ui` make no new file system call. The UI uses the current storage and task seams. |
| N-36 | Context-menu filtering uses `Command::available`, so the menu never shows a command that the palette hides for the same place. |
| N-39 | The context menu hides or shows a row from the target state, the mark set, the archive flag, and the command availability. |
| N-37 | Pointer tests cover each new handler with the GPUI test seam where possible. Manual window checks cover the pointer anchor and hover look. |
| N-38 | The spring-load timer uses the frame tick, so the drag never blocks the UI thread. |

## Constraints

| ID | Constraint |
| --- | --- |
| C-34 | The repository `AGENTS.md` holds the mouse parity rule for later features. |
| C-35 | The feature adds no new runtime dependency. It uses the GPUI pointer, hover, wheel, and anchored overlay hooks that `gpui_prelude` already exposes. |
| C-36 | The context menu keeps the existing command registry and keymap as the source of truth. |

## Out of scope

| ID | Item |
| --- | --- |
| NG-32 | Native drag out of the window and external file URI drops. The internal drag and drop path is in scope. |
| NG-33 | Split divider and sidebar width drag handles. |
| NG-34 | Submenus, typeahead, and sticky open menus. |
| NG-35 | Text selection and caret placement by pointer in the input row. |
| NG-36 | Status bar context menu. |
| NG-37 | Drag ghosts or thumbnail previews during a drag. The target highlight is in scope. |
| NG-38 | Starting a drag from a sidebar row or a tab chip. Drag reorder of tabs. |
| AG-26 | A pointer path that calls a different action than its keyboard path. |
| AG-27 | A right click that opens an entry, starts a drag, or changes the pane path. |
| AG-28 | A context menu that draws off screen or lists a command that cannot run. |
| AG-29 | A feature that ships a new clickable surface with no pointer behavior. |
| AG-30 | A pointer click that fires twice through both the kit list and the root listener. |
| AG-31 | `Esc` during a drag runs a file operation or leaves the pane in a temporary directory. |
| AG-32 | `Ctrl` plus drag on the source directory overwrites a source entry or opens a normal conflict row instead of a duplicate. |

## Answered by you

| ID | Question | Answer |
| --- | --- | --- |
| Q-12 | What is the first mouse feature? | The mouse core and context menu V1. The user later added drag, spring-load, and modifier rules to the same feature. Resize waits for a later feature. |
| Q-13 | Must later features keep mouse support? | Yes. Add the rule to the project `AGENTS.md`. |

## Decisions made for you

Override any row by telling me the ID and what you want instead.

| ID | Question | Chose | Why |
| --- | --- | --- | --- |
| A-64 | Feature name | `mouse` | It names the goal and matches the branch and docs folder. |
| A-65 | Sidebar left click behavior | Open on the first click | R-8 asks for one click, and sidebars open on one click in common file managers. |
| A-66 | What a right click does | Select the row without opening it, then show the menu | The user can act on the row under the pointer. |
| A-67 | Wheel step | One cursor row per wheel line | It matches the line scroll step and stays predictable. |
| A-68 | Overlay row click | Same as `Enter` on that row | One path serves key and pointer. |
| A-69 | Context menu shape | Extend the current overlay and command registry | It keeps theme, one-overlay priority, key handling, and existing tests. |
| A-70 | Menu shortcut hint | Show the first live chord of the command | The hint follows a remap. |
| A-71 | Notification click | Dismiss the clicked notice | Bower has no action handler behind the notice text yet. |
| A-72 | How to prevent future misses | Add a `Mouse parity` rule to repository `AGENTS.md` | Each feature then carries a mouse checklist and a design section. |
| A-73 | Spring-load delay | 600 ms of sustained hover | It is long enough to avoid accidental entry and short enough to feel responsive. |
| A-74 | Modifier precedence during drag | `Ctrl` wins over `Shift` and forces Copy plus source-directory duplicate | It keeps the explicit duplicate action predictable. |
| A-75 | Original directory for `Esc` | The directory of the pane at the press point | The user returns to the place where the drag started. |
| A-76 | Which entries drag | The full mark set when the press row is marked, otherwise the press row | It follows R-59 and keeps the press action local. |
| A-77 | Where the context menu contents live | Exact target tables in `design.md`, not in the terse requirements | Requirements stay short and the implementation has one source for each menu. |
| A-78 | Pane background menu length | Show all sections in one ten-row window | Keep a short menu and drop Sort and History. |
