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
| R-153 | Favorites live in `$XDG_DATA_HOME/bower/favorites.toml`. The shipped default `config.toml` holds no favorite rows. |
| R-154 | Boot loads favorite rows from the data file. When the data file is absent, boot imports rows from an old `[favorites]` table and writes the data file. |
| R-155 | Each handled `sidebar:favorite-*` command saves the new favorite rows to the data file with an atomic replace. |
| R-156 | The config loader accepts an old `[favorites]` table without error and ignores it after migration. |
| R-157 | A favorite path that starts with `~/` expands from home on load. A missing path stays in the sidebar, and `sidebar:goto` reports the read error. |
| R-158 | `README.md` names every write location: config, data, state, runtime, trash, and applications. |
| R-159 | An explicit command-line path opens the first tab and makes it active. A file path also puts the cursor on that file. |
| R-160 | The favorites data file holds folders in `items` and files in `files`. An old file without `files` loads with no file rows. |
| R-161 | `file:favorite-add` adds the cursor file with a prompt for the name. Duplicate paths reject the command. The default chord is `Ctrl+w A`. |
| R-162 | The sidebar shows a `★ Favorite files` section after folder favorites. It shows at most five file rows, then a `… N more` row when more rows exist. |
| R-163 | `sidebar:goto` and a sidebar click on a file favorite open the parent folder in the focused pane and put the cursor on that file. |
| R-164 | `sidebar:goto` and a click on the `… N more` row open the full favorite-file list overlay. |
| R-165 | The full list shows each file name and parent path. Up and Down move the cursor, Enter and click open the file in its parent folder, and Esc closes the list. |
| R-166 | The favorite remove, rename, move-up, and move-down commands act on the folder or file favorite at the sidebar cursor. The more row rejects them. |
| R-167 | Each handled favorite change saves both folder rows and file rows to `favorites.toml`. |
| R-168 | `[favorites]` holds `prompt_add_dir` and `prompt_add_file` booleans. Both default to `false`. |
| R-169 | When `prompt_add_dir` is false, `sidebar:favorite-add` adds with the folder name and shows no input row. When true, it asks for the name as today. |
| R-170 | When `prompt_add_file` is false, `file:favorite-add` adds with the file name and shows no input row. When true, it asks for the name as today. |
| R-171 | Boot reads `config.toml` and `keymap.toml` from `$XDG_CONFIG_HOME/bower/` and writes missing default files, so config values take effect. |
| R-172 | `sidebar:favorite-remove` works on `d` and `Delete`. It asks `Remove favorite <name>? [y/N]` before it removes a folder or file favorite. A yes answer removes the row. A no answer keeps it. A fixed row or the more row rejects with no prompt. |

## Quality attributes

| ID | Requirement |
| --- | --- |
| N-29 | A missing or bad session or favorites file does not block startup. The app logs one line and uses defaults. |
| N-30 | A failed write never replaces the last good session or favorites file with a partial file. |
| N-31 | `crates/bower-core` and `crates/bower-ui` make no file system call. The binary crate owns the file writes. |
| N-32 | A favorites file with only `items` loads without error, and a save round-trips folders and files. |
| N-33 | File favorites use the current storage and persistence seams. The feature adds no new dependency. |

## Constraints

| ID | Constraint |
| --- | --- |
| C-29 | Config stays under `$XDG_CONFIG_HOME/bower/`, user data under `$XDG_DATA_HOME/bower/`, and state under `$XDG_STATE_HOME/bower/`. |
| C-30 | No new runtime dependency and no database. |
| C-31 | All current tests and the no-file-call rule of `initial` stay in force. |
| C-32 | The `items` array keeps folder favorites, so old data files need no migration. |
| C-33 | `Ctrl+w a` stays on folder add. File add uses `Ctrl+w A`. |

## Out of scope

| ID | Item |
| --- | --- |
| NG-24 | File favorites, their commands, and their navigation UI. |
| NG-25 | An activity or use-history log. |
| NG-26 | SQLite or any search index. |
| NG-27 | Per-pane sort, filter, hidden, and scroll state in the session file. |
| NG-28 | Live reload of favorites after an external edit. The file loads at the next start. |
| NG-29 | A search filter inside the favorite-file list. |
| NG-30 | Adding marked entries to file favorites. The command adds the cursor file only. |
| NG-31 | Adding a directory as a file favorite. Folder favorites keep that role. |
| AG-21 | A copied `config.toml` carries favorites or machine state. |
| AG-22 | A favorite change stays in memory and disappears at exit. |
| AG-23 | A write failure leaves a truncated session or favorites file. |
| AG-24 | The more row opens a directory or takes a drop target. |
| AG-25 | A file favorite change stays in memory and disappears at exit. |

## Answered by you

| ID | Question | Answer |
| --- | --- | --- |
| Q-7 | Where should favorites live? | In `~/.local/share/bower/`, separate from `config.toml`. |
| Q-8 | Do we add an activity log now? | No. Revisit it after the undo history review. |
| Q-9 | What is in this feature? | Session persistence, favorites persistence, and correct artifact locations only. |
| Q-10 | Do file favorites need a separate sidebar section? | Yes. Use a `★ Favorite files` section after folder favorites. |
| Q-11 | How does a long file list show in the sidebar? | Show a short list, then `… N more`. A click opens the full list. |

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
| A-55 | What does Enter on a favorite file do? | Open its parent folder and put the cursor on the file | This matches the command-line file path and Bower navigation. |
| A-56 | How many file favorite rows show in the sidebar? | Five, with a `… N more` row after them | Five keeps the sidebar compact on a small window. |
| A-57 | What shape is the full list? | A centered overlay list with no filter | It needs no virtual file location and keeps file actions safe. |
| A-58 | How does file add choose entries? | The cursor entry only | Marked-set add needs its own rules and order. |
| A-59 | Which commands manage file favorites? | The existing favorite remove, rename, move-up, and move-down commands | One set of keys serves both favorite kinds. |
| A-60 | Where do file favorites live? | A `files` array beside `items` in `favorites.toml` | Old files stay valid and folder data stays unchanged. |
| A-61 | Which chord adds a file favorite? | `Ctrl+w A` | `Ctrl+w a` stays folder add and `Ctrl+w f` is focus next. |
| A-62 | Are the add prompts controlled separately? | Yes. `prompt_add_dir` and `prompt_add_file` are two keys | The user asked for separate controls for folders and files. |
| A-63 | What is the default for the add prompts? | Both are false, so the dialog stays hidden | The user asked for hidden by default. |
