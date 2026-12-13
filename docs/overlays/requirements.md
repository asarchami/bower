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
| R-86 | The `:` key opens the command line with the `:` prefix in the query. |
| R-87 | The palette draws a maximum of ten rows. The list moves so that the cursor row stays in view. |
| R-88 | One overlay state is open at a time. A command that opens a panel clears the other panel flags. |
| R-89 | The palette draws as a centered modal. It takes no layout space, and it holds a width of 55% of the window and at most ten rows (R-87). |
| R-90 | The palette lists a command only when that command can run. A catalog stub does not draw as a row. |
| R-91 | The palette lists a command that a person picks by name: File, View, Tab, and App. It hides the Navigate and Select groups and the `focus:` keys. |
| R-92 | The `Ctrl+w` key opens the main which-key layer, and `Ctrl+w p` opens the pane layer. The pane layer lists `q` close, `s` split horizontal, `v` split vertical, and `x` swap panes. The `p` row reads `Pane`. |
| R-93 | The `pane:swap` command swaps the two panes of the tab. Each pane keeps its listing, its cursor, and its history. The focus stays on its pane. |
| R-94 | The `Ctrl+w t` chord opens the tabs group. It lists `n` new tab, `q` close tab, and `Q` close other tabs. The `t` row reads `Tabs`. |
| R-95 | A new tab opens in the directory of the active pane and reads its rows. A close with one tab open is rejected, and the `q` and `Q` rows draw dim. |

## Quality attributes

| ID | Requirement | Level |
| --- | --- | --- |
| N-11 | The hint panel draws on the first frame after `hint_delay` elapses. An overlay draws on the frame that opens it, with no second layout pass of the three regions. | MUST |
| N-12 | The palette draws on the frame that opens it, with no second layout pass of the three regions. | MUST |
| N-13 | The pane layer uses the hint panel delay (R-67), and it takes no focus. | MUST |

## Constraints

| ID | Constraint |
| --- | --- |
| C-10 | The four panel modules keep their plain-data shape. `Root` holds the only view code. |
| C-11 | Requirement, quality, and design IDs continue the numbering of `initial`, so a code comment cites one ID in one place. |
| C-12 | The pane chords are `Ctrl+w p q`, `Ctrl+w p s`, `Ctrl+w p v`, and `Ctrl+w p x`. They are the command defaults (`default_keys`), so the command table and the registry hold them (D-29). |
| C-13 | The `Group` values stay as they are. This feature adds no group. |
| C-14 | `docs/initial/design.md` section 9.1 holds one row for each command (D-29), so `pane:swap` adds one row there. |

## Out of scope

| ID | Item |
| --- | --- |
| NG-10 | A second overlay draws beside the first. One overlay is open at a time. |
| AG-7 | An overlay swallows a key that it does not use, so a chord stops working while a panel is open. |
| NG-11 | A user-defined list of favourite commands. |
| NG-12 | A pane layer on a second key. |
| AG-8 | A command that works fails to draw in the palette. |
| AG-9 | A `p` chord shadows a command that a person types. |

## Answered by you

| ID | Question | Answer |
| --- | --- | --- |
| Q-1 | Which panel drew at the bottom left? | The `Ctrl+Shift+P` palette. The panel after a chord is separate. |
| Q-2 | What happens to the 10 stub commands? | Hide them. The palette holds no useless row. |
| Q-3 | Which background should the preview take? | The sidebar colour. |
| Q-4 | Which palette rows are useless? | The motion rows. Keep the file, tab, and pane commands. |
| Q-5 | Which keys should the pane layer hold? | `q` close, `s` split horizontal, `v` split vertical, `x` swap panes. |
| Q-6 | Does the old `Ctrl+w` prefix stay? | The user asked for all pane commands under `p`. |

## Decisions made for you

Override any row by telling me the ID and what you want instead.

| ID | Question | Chose | Why |
| --- | --- | --- | --- |
| A-1 | Which command runs on the `:` key? | A new command `app:command-line`, which opens the palette with the query `:`. | D-29 needs one registry row for each chord. `app:palette` opens an empty query and keeps its chord. |
| A-2 | How many palette rows draw? | Ten, the same limit as the hint panel (`hints.rs::MAX_ROWS`). | One limit serves both panels, and ten rows fit a small window. |
| A-3 | Does the palette follow the cursor? | Yes, the first drawn row moves to keep the cursor in view. | The keys are the only path to a row (R-82). A cursor outside the window runs an unseen command (R-84). |
| A-4 | Which commands stay in the palette? | The File, View, Tab, and App commands, without the `focus:` keys. | A key moves the cursor and the focus faster than a palette row (R-91, Q-4). |
| A-5 | Does a `Ctrl+w` chord stay? | Yes. `Ctrl+w` is the main which-key layer, and it lists `p` as the Pane group. | The user compared the menu to Neovim which-key, and a nested group needs the outer prefix (R-92, Q-6). |
| A-6 | Which default chord does `pane:swap` take? | `Ctrl+w z`. | `Ctrl+w x` already belongs to `tab:swap`, and the keymap rejects a duplicate chord. |
