# search: requirements

**Status:** done
**Feature:** search
**Builds on:** [initial](../initial/requirements.md), [file-manager](../file-manager/requirements.md), [mouse](../mouse/requirements.md), [overlays](../overlays/requirements.md)

The repository already holds fuzzy matching and recursive runner seams. The
commands remain stubs and the UI has no search surface. This feature adds a
fast name search in the current directory and a recursive file search below
it.

## Behaviours

| ID | Requirement |
| --- | --- |
| R-201 | `/` opens the current-directory search dialog for the focused pane, including an archive pane. The dialog is one translucent line at the top center with a focused text field, an `OK` button, and a `Select all` button. |
| R-202 | Typing edits the query, including `Space`, and `Backspace` removes the last character. `Esc` and a click outside the panel close the dialog without a pane change. |
| R-203 | The current search reads only the loaded visible listing and runs no file system call. Plain queries use case-insensitive fuzzy name matching. |
| R-204 | In a query, `*` matches zero or more characters and `%` matches exactly one character. A query with a wildcard matches the whole name case-insensitively. |
| R-205 | `Enter` or `OK` with a match closes the dialog and moves the cursor to the first ranked match. It keeps existing marks. With no match, the dialog and cursor stay. |
| R-206 | After `Enter` or `OK`, unmodified `n` moves to the next match and `p` moves to the previous match with wrap. Any other key, listing or pane change, or click ends this traversal. |
| R-207 | `Ctrl+Enter` or `Select all` with matches replaces the marks with every match, moves the cursor to the first match, and closes the dialog. With no match, the dialog and state stay. |
| R-208 | `<leader>/` opens the recursive search modal. The modal is large and centered with a focused text field above a result list. It has no select-all action. |
| R-209 | Recursive search lists files below the focused local directory. An archive pane or a root-mode pane rejects it with a notice. An empty query shows no rows and starts no modal scan. |
| R-210 | Recursive search uses one scan per directory. The modal reuses an active or finished warm scan for that directory. Later typing filters arrived and new rows without a new scan. The scan includes hidden files, does not follow symbolic links, and stops at `[search].max_depth` and 100,000 rows. |
| R-211 | Typing edits the recursive query and resets the selected result to the first row. `Up` and `Down` move the selection by one row. `Backspace` edits the query. |
| R-212 | The first result is selected when rows arrive. `Enter` reveals the selected file in the captured focused pane: the pane moves to its parent folder and selects that file. |
| R-213 | `Esc` or any other close cancels an active recursive scan and closes the modal without a pane change. A failed row open shows a notice and keeps the modal open. |
| R-214 | Recursive result rows show the file name and its parent path. Buttons and recursive result rows show a hover tint. |
| R-215 | A left click selects a recursive row. A double click opens it like `Enter`. The scroll wheel scrolls the result list. A backdrop click closes the modal without a pane change. |
| R-216 | `find:current` and `find:recursive` are ready commands in the registry, palette, keymap, and pane context menu. The pane context menu shows them in a View section for every pane target and hides recursive search inside an archive. |
| R-217 | With `[search].prewarm = true`, the focused local pane starts one background scan after 500 ms idle. Any key, click, pane or tab change, overlay open, or listing change resets the idle timer before it fires. A pane, tab, overlay, or listing change cancels an active warm scan, except the recursive modal which attaches to it. The timer starts no scan for an archive pane, root-mode pane, or filesystem root `/` when `[search].prewarm_root = false`. One warm slot exists for the focused pane. A finished scan stays cached for a reopen. |

| R-218 | In current search, as a non-empty query filters, the cursor moves to the first ranked match in the focused pane. A changed query moves it to the new first match. Clearing the query or closing without confirm restores the cursor from before the dialog opened. |
| R-219 | Both search surfaces highlight the name characters that match the query in the accent colour. Current search highlights matching loaded rows in the pane. Each recursive result highlights its matching name characters. |

## Quality attributes

| ID | Requirement |
| --- | --- |
| N-40 | Current search filtering and recursive query filtering run on a worker with a generation key. Stale results drop. |
| N-41 | Recursive search streams chunks of 512 rows on a worker and cancels its child on `Esc`. |
| N-42 | Search surfaces have screen-reader labels, hover states, and pointer paths that call the same action as the keyboard path. |
| N-43 | A current-directory filter over 100,000 loaded entries returns within 16 ms on the baseline machine. |
| N-44 | Search prewarm, scans, filtering, and result parent reads run away from the UI thread. The app keeps drawing and accepts keys while search work runs. |

## Out of scope

| ID | Item |
| --- | --- |
| NG-39 | Content search inside files, line results, match snippets, and regex file reading. |
| NG-40 | Full regular expressions, character classes, anchors, alternation, and wildcard escaping. |
| NG-41 | Recursive search inside archive panes. |
| NG-42 | Search history, saved queries, and query persistence across restarts. |
| NG-43 | Pointer caret placement and text selection inside the search fields. |
| NG-44 | A right-click context menu on search fields, dialog controls, or result rows. |

## Constraints

| ID | Constraint |
| --- | --- |
| C-37 | The feature adds no new runtime dependency. The simple wildcard matcher lives in `bower-core`. |
| C-38 | `bower-core` and `bower-ui` keep no direct file system call. Recursive traversal uses the `bower-fs` runner seam and file open uses the storage seam. |
| C-39 | One overlay holds the keyboard at a time. A search modal closes every other overlay when it opens and consumes every key while it is open. |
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
| A-85 | Empty queries | Current search matches all loaded entries. Recursive search shows no rows and starts no modal scan. | Current search stays pure and recursive search shows no rows on open. |
| A-86 | Recursive scan timing | One scan serves a directory through prewarm or the first non-empty query. Later queries filter the same row set. | This avoids one child process for every keystroke. |
| A-87 | Backdrop and right click | A backdrop click closes both dialogs. Search rows have no right-click menu. | Overlay close stays consistent and result rows have no pane target menu yet. |
| A-88 | Recursive search in a root-mode pane | Reject it with a notice. | The child process reads with local rights, not elevated rights. |
| A-89 | Recursive scan file set | Include hidden files and skip symbolic links. | This matches the hidden flag and the non-following walk fallback. |
| A-90 | Recursive scan on close | Any close of the modal cancels the active scan and child. A finished warm scan stays cached while the pane stays in the directory. | A backdrop click or successful open must not leave a child process. |
| A-91 | Pane context-menu placement | Show both find rows in the View section of every pane target. Hide recursive search inside an archive. | The commands act on the focused directory, so they fit every pane target. |
| A-92 | Current search listing snapshot | Snapshot the visible loaded rows and refresh the snapshot when the listing changes. | The dialog stays live without a file system call and stale row indexes drop. |
| A-93 | Recursive open target | Capture the focused pane id on open and reveal the file in that pane. | The modal holds the keyboard, so the target pane stays stable. |
| A-94 | Background prewarm | Default on after 500 ms idle with one slot. Keep a finished scan for the focused pane. | It hides scan startup with bounded CPU and memory. |
| A-95 | Root warm skip | Skip filesystem root `/` unless `[search].prewarm_root = true`. | `/` can cause heavy I/O for a search that may never happen. |
| A-96 | Live cursor preview | Move the pane cursor only for a non-empty query. An empty query, a cancel, or a backdrop close restores the saved cursor. | Opening `/` with no text must not jump the cursor. |
| A-97 | Match highlight | Colour the matching name characters with the accent colour in the pane and in recursive result rows. Keep the highlight during a confirmed current-search session. | This gives every matching file a visible mark like yazi. |
