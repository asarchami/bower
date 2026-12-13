# overlays: requirements

**Status:** planned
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
| R-86 | The `:` key opens the command line with the `:` prefix in the query. |
| R-87 | The palette draws a maximum of ten rows. The list moves so that the cursor row stays in view. |
| R-88 | One overlay state is open at a time. A command that opens a panel clears the other panel flags. |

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
| NG-10 | A second overlay draws beside the first. One overlay is open at a time. |
| AG-7 | An overlay swallows a key that it does not use, so a chord stops working while a panel is open. |

## Decisions made for you

Override any row by telling me the ID and what you want instead.

| ID | Question | Chose | Why |
| --- | --- | --- | --- |
| A-1 | Which command runs on the `:` key? | A new command `app:command-line`, which opens the palette with the query `:`. | D-29 needs one registry row for each chord. `app:palette` opens an empty query and keeps its chord. |
| A-2 | How many palette rows draw? | Ten, the same limit as the hint panel (`hints.rs::MAX_ROWS`). | One limit serves both panels, and ten rows fit a small window. |
| A-3 | Does the palette follow the cursor? | Yes, the first drawn row moves to keep the cursor in view. | The keys are the only path to a row (R-82). A cursor outside the window runs an unseen command (R-84). |
