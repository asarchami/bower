# persistence: requirements

**Status:** planned
**Feature:** persistence
**Builds on:** [initial](../initial/requirements.md), [quality-refactor](../quality-refactor/requirements.md)

Bower has session and favorite code, but the running app does not load or save
either one. Favorites also live in `config.toml`, so a copied config carries
machine data. This feature wires both stores, moves favorites to user data, and
fixes the artifact locations.

## Behaviours

| ID | Requirement |
| --- | --- |
| R-151 | Boot restores the last session from `session.toml` when `[session].restore` is true. Tabs, active tab, split axis and ratio, pane paths, and cursors return. |
| R-152 | A clean exit writes the current session to `$XDG_STATE_HOME/bower/session.toml` with an atomic replace when `[session].restore` is true. |
| R-153 | Favorites live in `$XDG_DATA_HOME/bower/favorites.toml`. The shipped default `config.toml` holds no favorite table. |
| R-154 | Boot loads favorite rows from the data file. When the data file is absent, boot imports rows from an old `[favorites]` table and writes the data file. |
| R-155 | Each handled `sidebar:favorite-*` command saves the new favorite rows to the data file with an atomic replace. |
| R-156 | The config loader accepts an old `[favorites]` table without error and ignores it after migration. |
| R-157 | A favorite path that starts with `~/` expands from home on load. A missing path stays in the sidebar, and `sidebar:goto` reports the read error. |
| R-158 | `README.md` names every write location: config, data, state, runtime, trash, and applications. |
| R-159 | An explicit command-line path opens the first tab and makes it active. A file path also puts the cursor on that file. |

## Quality attributes

| ID | Requirement |
| --- | --- |
| N-29 | A missing or bad session or favorites file does not block startup. The app logs one line and uses defaults. |
| N-30 | A failed write never replaces the last good session or favorites file with a partial file. |
| N-31 | `crates/bower-core` and `crates/bower-ui` make no file system call. The binary crate owns the file writes. |

## Constraints

| ID | Constraint |
| --- | --- |
| C-29 | Config stays under `$XDG_CONFIG_HOME/bower/`, user data under `$XDG_DATA_HOME/bower/`, and state under `$XDG_STATE_HOME/bower/`. |
| C-30 | No new runtime dependency and no database. |
| C-31 | All current tests and the no-file-call rule of `initial` stay in force. |

## Out of scope

| ID | Item |
| --- | --- |
| NG-24 | File favorites, their commands, and their navigation UI. |
| NG-25 | An activity or use-history log. |
| NG-26 | SQLite or any search index. |
| NG-27 | Per-pane sort, filter, hidden, and scroll state in the session file. |
| NG-28 | Live reload of favorites after an external edit. The file loads at the next start. |
| AG-21 | A copied `config.toml` carries favorites or machine state. |
| AG-22 | A favorite change stays in memory and disappears at exit. |
| AG-23 | A write failure leaves a truncated session or favorites file. |

## Answered by you

| ID | Question | Answer |
| --- | --- | --- |
| Q-7 | Where should favorites live? | In `~/.local/share/bower/`, separate from `config.toml`. |
| Q-8 | Do we add an activity log now? | No. Revisit it after the undo history review. |
| Q-9 | What is in this feature? | Session persistence, favorites persistence, and correct artifact locations only. |

## Decisions made for you

Override any row by telling me the ID and what you want instead.

| ID | Question | Chose | Why |
| --- | --- | --- | --- |
| A-46 | Feature name | `persistence` | It names the goal and matches the branch and docs folder. |
| A-47 | Which favorites are in scope? | Existing folder favorites only | The file-favorite feature needs its own commands and UI. |
| A-48 | How do old config favorites move? | Import on first boot, then leave the config key ignored | Users keep their rows, and old config files still load. |
| A-49 | What is the favorites format? | A TOML file with one `items` array | It matches the current schema and stays readable. |
| A-50 | When does the session save? | On clean quit and window close | This keeps disk writes out of the key loop. |
| A-51 | What happens to a missing favorite folder? | Keep the row | The user can rename or remove it without a separate repair step. |
| A-52 | Why not move the session to data? | It stays in state | Session state belongs to one machine and one login session. |
| A-53 | What does `[session].restore = false` do? | Skip both session load and save | A user who disables restore wants no session state written. |
| A-54 | Does migration edit an old `config.toml`? | No. The old table stays and stays ignored | Boot never rewrites user config. The default file has no table. |
