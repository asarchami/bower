# palette: requirements

**Status:** planned
**Feature:** palette
**Builds on:** [overlays](../overlays/requirements.md)

The palette lists all 76 registry rows, and 10 of them do nothing. It also
draws at the top-left corner of the window. This feature centers the palette
and removes the rows that cannot run.

## Behaviours

| ID | Requirement |
| --- | --- |
| R-89 | The palette draws as a centered modal. It takes no layout space, and it holds a width of 55% of the window and at most ten rows (R-87). |
| R-90 | The palette lists a command only when that command can run. A catalog stub does not draw as a row. |

## Quality attributes

| ID | Requirement | Level |
| --- | --- | --- |
| N-12 | The palette draws on the frame that opens it, with no second layout pass of the three regions. | MUST |

## Constraints

| ID | Constraint |
| --- | --- |
| C-12 | Requirement, quality, and design IDs continue the numbering of `overlays` (C-11). |
| C-13 | The `Group` values stay as they are. This feature adds no group. |

## Out of scope

| ID | Item |
| --- | --- |
| NG-11 | A user-defined list of favourite commands. |
| AG-8 | A command that works fails to draw in the palette. |

## Answered by you

| ID | Question | Answer |
| --- | --- | --- |
| Q-1 | Which panel drew at the bottom left? | The `Ctrl+Shift+P` palette. The panel after a chord is separate. |
| Q-2 | What happens to the 10 stub commands? | Hide them. The palette holds no useless row. |
| Q-3 | Which background should the preview take? | The sidebar colour. |

## Decisions made for you

Override any row by telling me the ID and what you want instead.

| ID | Question | Chose | Why |
| --- | --- | --- | --- |
| A-1 | How does the palette know that a row cannot run? | A new `Command::is_ready` method with a default of `true`. `CatalogCommand` answers `false`. | The registry holds the fact. An id list in the view would drift from the registry (D-29). |
| A-2 | Which commands stay in the palette? | Every ready command, including the motion commands. | The motion rows work, and the keymap already holds them (R-3). |
| A-3 | Does the `:` line reach a stub? | Yes. The line answers one rejected notice. Only the palette hides the row. | A script names an id, and a silent miss hides a typo (AG-8). |
