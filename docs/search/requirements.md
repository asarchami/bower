# search: requirements

**Status:** draft
**Feature:** search
**Builds on:** [initial](../initial/requirements.md), [file-manager](../file-manager/requirements.md), [mouse](../mouse/requirements.md)

The repository already holds fuzzy matching and recursive runner seams. The
commands remain stubs and the UI has no search surface. This feature adds a
fast name search in the current directory and a recursive file search below
it.

## Behaviours

| ID | Requirement |
| --- | --- |
| R-201 | `/` opens the current-directory search dialog. The dialog is one translucent line at the top center with a focused text field, an `OK` button, and a `Select all` button. |
| R-202 | Typing edits the query and `Backspace` removes the last character. `Esc` and a click outside the panel close the dialog without a pane change. |
| R-203 | The current search reads only the loaded listing and runs no file system call. Plain queries use fuzzy name matching. |
| R-204 | In a query, `*` matches zero or more characters and `%` matches exactly one character. A query with a wildcard matches the whole name case-insensitively. |
| R-205 | `Enter` or `OK` with a match closes the dialog and moves the cursor to the first ranked match. It keeps existing marks. |
| R-206 | After `Enter`, `n` moves to the next match and `p` moves to the previous match with wrap. Any other key, a pane change, or a click ends this traversal. |
| R-207 | `Ctrl+Enter` or `Select all` with matches replaces the marks with every match, moves the cursor to the first match, and closes the dialog. |
| R-208 | `<leader>/` opens the recursive search modal. The modal is large and centered with a focused text field above a result list. It has no select-all action. |
| R-209 | Recursive search lists files below the focused local directory. An archive pane rejects it with a notice. An empty query starts no scan and shows no rows. |
| R-210 | Recursive search starts one scan on the first non-empty query. Later typing filters arrived and new rows without a new scan. The scan stops at `[search].max_depth` and 100,000 rows. |
| R-211 | Typing edits the recursive query and resets the selected result to the first row. `Up` and `Down` move the selection by one row. `Backspace` edits the query. |
| R-212 | The first result is selected when rows arrive. `Enter` opens the selected file in the focused pane. The pane moves to its parent folder and selects that file. |
| R-213 | `Esc` cancels a recursive scan and closes the modal without a pane change. A failed row open shows a notice and keeps the modal open. |
| R-214 | Search result rows show the file name and its parent path. Rows and buttons show a hover tint. |
| R-215 | A left click selects a recursive row. A double click opens it like `Enter`. The scroll wheel scrolls the result list. A backdrop click closes the modal. |
| R-216 | `find:current` and `find:recursive` are ready commands in the registry, palette, keymap, and pane context menu. |

## Quality attributes

| ID | Requirement |
| --- | --- |
| N-40 | Current search filtering and recursive query filtering run on a worker with a generation key. Stale results drop. |
| N-41 | Recursive search streams chunks of 512 rows on a worker and cancels its child on `Esc`. |
| N-42 | Search surfaces have screen-reader labels, hover states, and pointer paths that call the same action as the keyboard path. |
| N-43 | A current-directory filter over 100,000 loaded entries returns within 16 ms on the baseline machine. |

## Out of scope

| ID | Item |
| --- | --- |
| NG-39 | Content search inside files, line results, match snippets, and regex file reading. |
| NG-40 | Full regular expressions, character classes, anchors, alternation, and wildcard escaping. |
| NG-41 | Recursive search inside archive panes. |
| NG-42 | Search history, saved queries, and query persistence across restarts. |
| NG-43 | Pointer caret placement and text selection inside the search fields. |
| NG-44 | A right-click context menu on search dialog rows and fields. |

## Constraints

| ID | Constraint |
| --- | --- |
| C-37 | The feature adds no new runtime dependency. The simple wildcard matcher lives in `bower-core`. |
| C-38 | `bower-core` and `bower-ui` keep no direct file system call. Recursive traversal uses the `bower-fs` runner seam and file open uses the storage seam. |
| C-39 | One overlay holds the keyboard at a time. A search modal closes every other overlay when it opens. |
| C-40 | The repository `AGENTS.md` mouse parity rule applies to both search surfaces. |

## Answered by you

| ID | Question | Answer |
| --- | --- | --- |
| Q-14 | What should search V1 include? | Fuzzy current-directory search with `/`, `n` and `p` traversal, `Ctrl+Enter` select-all, simple `*` and `%` patterns, and a large recursive file modal. Content search can wait. |

## Decisions made for you

Override any row by telling me the ID and what you want instead.

| ID | Question | Chose | Why |
| --- | --- | --- | --- |
| A-79 | Wildcard meaning | `*` is any run and `%` is one character. The pattern matches the whole name. | This gives useful simple patterns without a regex engine. |
| A-80 | Search keys | `/` opens current search, `<leader>f` stays an alias, and `<leader>/` opens recursive search. | `/` matches your request and the existing recursive chord stays. |
| A-81 | Recursive result kinds | Files only. | You asked for recursive file search and file selection after open. |
| A-82 | `Enter` current result | The cursor moves and marks stay unchanged. | Marks are a separate multi-selection set. |
| A-83 | `n` and `p` lifetime | Both keys act only during active traversal. Any other key ends traversal. | `p` must keep its paste action outside search. |
| A-84 | `Ctrl+Enter` marks | The match set replaces old marks. | The selected set equals all matches. |
| A-85 | Empty queries | Current search matches all loaded entries. Recursive search shows no rows and starts no scan. | Current search stays pure and recursive search avoids a whole-tree scan on open. |
| A-86 | Recursive scan timing | One scan starts on the first non-empty query. Later queries filter the same row set. | This avoids one child process for every keystroke. |
| A-87 | Backdrop and right click | A backdrop click closes both dialogs. Search rows have no right-click menu. | Overlay close stays consistent and result rows have no pane target menu yet. |
