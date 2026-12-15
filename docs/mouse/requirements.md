# mouse: requirements

**Status:** draft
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
| R-178 | A left click on a tab chip selects that tab. A middle click closes that tab. A right click on a tab chip opens the tab menu. A right click on empty tab bar opens the tab-bar menu. |
| R-179 | A left click on an overlay row moves its cursor. A click on a row with a primary action runs that action. A left click on a task cancel label cancels that task. A click outside the panel closes the overlay. |
| R-180 | A left click on a notification row dismisses that notice. |
| R-181 | A right click or `input:context-menu` opens one context menu at the pointer. Keyboard open places it near the focused region. The menu stays inside the window, shows each visible command title and its live key hint, and shows separators between command groups. A row click runs that command and closes the menu. A click outside or `Esc` closes the menu. |
| R-182 | The context menu contents follow the target: pane row, pane empty area, sidebar folder favorite, sidebar fixed place, sidebar file favorite, sidebar more row, tab chip, and tab bar. Each target shows only commands that fit its state and that can run in the current archive and pane state. |
| R-183 | Clickable rows show a hover tint. The context-menu row under the pointer shows the cursor tint. |
| R-184 | A notice, a menu row, and an overlay click use the same command or state change as the matching keyboard path. |

## Quality attributes

| ID | Requirement |
| --- | --- |
| N-34 | Every new pointer action calls an existing command or one core function. The pointer layer holds no second action logic. |
| N-35 | `crates/bower-core` and `crates/bower-ui` make no new file system call. The UI uses the current storage and task seams. |
| N-36 | Context-menu filtering uses `Command::available`, so the menu never shows a command that the palette hides for the same place. |
| N-37 | Pointer tests cover each new handler with the GPUI test seam where possible. Manual window checks cover the pointer anchor and hover look. |

## Constraints

| ID | Constraint |
| --- | --- |
| C-34 | The repository `AGENTS.md` holds the mouse parity rule for later features. |
| C-35 | The feature adds no new runtime dependency. It uses the GPUI pointer, hover, wheel, and anchored overlay hooks that `gpui_prelude` already exposes. |
| C-36 | The context menu keeps the existing command registry and keymap as the source of truth. |

## Out of scope

| ID | Item |
| --- | --- |
| NG-32 | Drag and drop wiring from the pure `drag`, `dropzone`, and `native_drag` modules. |
| NG-33 | Split divider and sidebar width drag handles. |
| NG-34 | Submenus, typeahead, and sticky open menus. |
| NG-35 | Text selection and caret placement by pointer in the input row. |
| NG-36 | Status bar context menu. |
| NG-37 | Native drag out of the window and external file drops. |
| AG-26 | A pointer path that calls a different action than its keyboard path. |
| AG-27 | A right click that opens an entry, starts a drag, or changes the pane path. |
| AG-28 | A context menu that draws off screen or lists a command that cannot run. |
| AG-29 | A feature that ships a new clickable surface with no pointer behavior. |
| AG-30 | A pointer click that fires twice through both the kit list and the root listener. |

## Answered by you

| ID | Question | Answer |
| --- | --- | --- |
| Q-12 | What is the first mouse feature? | The mouse core and context menu V1. Drag and resize wait for later features. |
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
