# overlays: requirements

**Status:** done
**Feature:** overlays
**Builds on:** [initial](../initial/requirements.md)

The window held four panel models and no view. This feature draws them over the
three regions. It also carries the typed answer of an input row back to the
command that asked.

## Behaviours

| ID | Requirement |
| --- | --- |
| R-82 | The hint panel, the command palette, and the task list draw over the three regions as overlays. An overlay takes no layout space and no focus. The pointer falls through to the row below. |
| R-83 | `Esc` closes the open overlay first. `Esc` with no overlay runs `input:cancel` (R-69). |
| R-84 | `Enter` in the palette runs the command under the cursor. A `:` line runs the same command with its arguments (R-42, R-70). |
| R-85 | A command that asks for an argument draws an input row. `Enter` runs the command with the typed text (R-70, R-28, R-27). |

## Quality attributes

| ID | Requirement | Level |
| --- | --- | --- |
| N-11 | The hint panel draws on the first frame after `hint_delay` elapses. An overlay draws on the frame that opens it, with no second layout pass of the three regions. | MUST |

## Constraints

| ID | Constraint |
| --- | --- |
| C-10 | The four panel modules keep their plain-data shape. `Root` holds the only view code. |
| C-11 | Requirement, quality, and design IDs continue the numbering of `initial`, so a code comment cites one ID in one place. |

## Out of scope

| ID | Item |
| --- | --- |
| NG-9 | A second overlay draws beside the first. One overlay is open at a time. |
| AG-2 | An overlay swallows a key that it does not use, so a chord stops working while a panel is open. |
