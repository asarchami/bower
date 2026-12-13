# pane-menu: requirements

**Status:** done
**Feature:** pane-menu
**Builds on:** [palette](../palette/requirements.md)

The pane commands sit under the `Ctrl+w` chord, and they hold no swap command.
This feature adds a `p` layer that lists the pane keys, in the style of
which-key. It also adds `pane:swap`.

## Behaviours

| ID | Requirement |
| --- | --- |
| R-92 | The `p` key starts a pane layer. The hint panel lists it as `p q` close, `p s` split horizontal, `p v` split vertical, and `p x` swap panes. |
| R-93 | The `pane:swap` command swaps the two panes of the tab. Each pane keeps its listing, its cursor, and its history. The focus stays on its pane. |

## Quality attributes

| ID | Requirement | Level |
| --- | --- | --- |
| N-13 | The pane layer draws with the hint panel delay (R-67), and it takes no focus. | MUST |

## Constraints

| ID | Constraint |
| --- | --- |
| C-14 | The `p` chords live in the shipped `keymap.toml` (`KEYMAP_TEXT`). The `Ctrl+w` chords stay as aliases. |
| C-15 | `docs/initial/design.md` section 9.1 holds one row for each command (D-29), so `pane:swap` adds one row there. |

## Out of scope

| ID | Item |
| --- | --- |
| NG-12 | A pane layer on a second key. |
| AG-9 | A `p` chord shadows a command that a person types. |

## Answered by you

| ID | Question | Answer |
| --- | --- | --- |
| Q-5 | Which keys should the pane layer hold? | `q` close, `s` split horizontal, `v` split vertical, `x` swap panes. |
| Q-6 | Does the old `Ctrl+w` prefix stay? | The user asked for all pane commands under `p`. |

## Decisions made for you

Override any row by telling me the ID and what you want instead.

| ID | Question | Chose | Why |
| --- | --- | --- | --- |
| A-5 | Does a `Ctrl+w` chord stay? | Yes. The `p` chords join the shipped keymap, and the old chords stay. | The tests, the docs, and the muscle memory hold the old chords. A removal is a second step. |
| A-6 | Which default chord does `pane:swap` take? | `Ctrl+w z`. | `Ctrl+w x` already belongs to `tab:swap`, and the keymap rejects a duplicate chord. |
