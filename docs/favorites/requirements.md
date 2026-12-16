# favorites: requirements

**Status:** planned
**Feature:** favorites
**Builds on:** [initial](../initial/requirements.md), [persistence](../persistence/requirements.md), [mouse](../mouse/requirements.md), [overlays](../overlays/requirements.md)

The app has separate folder-favorite and file-favorite commands. Folder
favorites can also render after visible file favorites until a restart, and
drops onto favorite rows reject or copy files. This feature unifies the add
action, fixes the sidebar order, and makes favorites drop targets.

## Behaviours

| ID | Requirement |
| --- | --- |
| R-220 | The command palette shows one favorite add item, `Add to Favorites`. It acts on the cursor entry. A directory goes to `Favorites` and another entry goes to `Favorite files`. The prompt follows the list that receives the row. |
| R-221 | `sidebar:favorite-add` has the title `Add current directory to Favorites` and the palette hides it. It adds the focused pane directory to `Favorites`. |
| R-222 | A folder favorite added while file favorites exist shows under `Favorites` before the `★ Favorite files` section without a restart. |
| R-223 | Dropping pane entries on a sidebar favorites heading, a file favorite row, or the more row adds each dropped item to the matching favorite list. A directory goes to `Favorites` and a file goes to `Favorite files`. The drop saves the favorites data. |
| R-224 | Dropping on a fixed or folder favorite row keeps the existing copy or move into that directory. The drag highlight and hover rule apply to each new favorite drop target. |

## Quality attributes

| ID | Requirement |
| --- | --- |
| N-45 | Favorite additions from a drop use the storage seam for the item kind and the existing favorites save path. No new runtime dependency enters the tree. |

## Constraints

| ID | Constraint |
| --- | --- |
| C-41 | The repository `AGENTS.md` mouse parity rule applies to the new drop targets. |
| C-42 | `bower-core` and `bower-ui` make no direct file system call. |

## Decisions made for you

Override any row by telling me the ID and what you want instead.

| ID | Question | Chose | Why |
| --- | --- | --- | --- |
| A-98 | Command ids and chords | Keep `sidebar:favorite-add` on `Ctrl+w a` and `file:favorite-add` on `Ctrl+w A`. | Existing keymaps and saved configs keep working. |
| A-99 | Drop prompts | A favorite drop uses the item name with no input row. | A drag release has no prompt step. |
| A-100 | Drop route on both headings | Both headings accept files and directories and route each item by kind. | A user drops on the visible favorites area without choosing a list first. |
