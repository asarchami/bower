# ux-ergonomics: requirements

**Status:** done
**Feature:** ux-ergonomics
**Builds on:** [initial](../initial/requirements.md), [mouse](../mouse/requirements.md), [search](../search/requirements.md), [file-picker](../file-picker/requirements.md), [live-system](../live-system/requirements.md)

Bower's core engine, Wayland integration, and live system watchers are in place, but everyday file-manager ergonomics still lag behind modern desktop managers: panes lack breadcrumbs, a `Ctrl+L` path bar, frecency jumps, natural/dirs-first/case-insensitive sorting, symlink target display, draggable resize handles, a visual conflict dialog, and bulk rename; archives stop at `.zip`/`.tar`/`.tar.gz`; trash hides `.trashinfo` metadata and per-mount trashes; search disables `find:current` on SSH and lacks open-in-tab/split and content search; and the file picker uses fixed row counts with no metadata columns, quick-filter, sort, context menu, or preview. This feature closes those UX gaps across the main window and file picker.

## Behaviours

| ID | Requirement |
| --- | --- |
| R-1 | Main panes render a clickable breadcrumb path bar with visible segment separators, hover state, and right-click menu, and support `Ctrl+L` editable path entry / `pane:goto` (`cd`) with `~` expansion and `Tab` path completion. |
| R-2 | Bower records visited local directories in a frecency index (`$XDG_STATE_HOME/bower/frecency.toml`) and exposes a recent/frecency jump overlay (`nav:frecency`, shown as "Recent folders" in the palette) with keyboard, pointer, and wheel selection. |
| R-3 | `bower-fs::sort` supports natural sort (`file2` before `file10`), directories-first grouping, and case-insensitive name comparison, configurable via `[general]` keys and toggleable at runtime via commands and every pane context menu. |
| R-4 | `PaneView` and `StatusView` display symlink targets (`-> target`) with distinct broken/dangling symlink styling, and `PaneView` supports aligned multi-column metadata display. |
| R-5 | Sidebar and split-pane dividers are draggable with the pointer to resize ratios live (with hover feedback and min/max clamping, closing `initial` R-1). |
| R-6 | File conflicts open a visual conflict-resolution modal showing source vs target size and modified time, clickable `Replace` / `Keep Both` / `Skip` / `Cancel` buttons with keyboard shortcuts, and an `Apply to all` toggle. |
| R-7 | Bulk rename supports both (a) an interactive staged `RenameForm` modal with regex/template/counter transforms and live preview, and (b) `$EDITOR` bulk rename editing selected names in `$EDITOR`/`$VISUAL` and applying the diff on save. |
| R-8 | `bower-fs::archive` supports `.tar.zst`/`.tzst`, `.tar.xz`/`.txz`, `.tar.bz2`/`.tbz2`, and `.7z` for listing, browsing, extraction, and compression (all formats except read-only if any — see `A-4`) with `zstd`, `bzip2`, `xz2`, and `sevenz-rust2`. |
| R-9 | Trash browsing parses `DeletionDate=` and `Path=` from `.trashinfo`, discovers per-mount `.Trash-$uid` entries alongside `$XDG_DATA_HOME/Trash`, and displays original path and deletion date in Trash panes and status. |
| R-10 | Search enables `find:current` on SSH panes, unifies `fd`/`rg`/`Walk` query semantics over NUL-delimited output, adds `open in new tab` and `open in split` actions (keyboard + pointer) on search results, and adds an optional `rg` content-search mode. |
| R-11 | File picker stores and displays `size` and `modified` columns in `PickerEntry`, adds `/` quick-filter and sort controls (name/size/modified + reverse), and enables New Folder (`Ctrl+Shift+N` + button) in `Open { directory: true }` mode. |
| R-12 | File picker computes visible rows dynamically from window height (replacing hardcoded `LIST_ROWS = 20` / `PLACE_ROWS = 10`), adds a right-click context menu on picker rows, and adds a toggleable preview panel for the focused entry. |
| R-13 | Register `drag:cancel` in `full_registry` (`bower-core`), and apply the 4 user-approved historical doc cleanups (`docs/initial/tasks.md` D-1/D-2, `docs/theme/tasks.md` W3 `7/7`, `docs/ssh/design.md` drag note, `docs/overlays/design.md` `drag:cancel` note). |

## Quality attributes

| ID | Requirement |
| --- | --- |
| N-1 | `cargo test --workspace`, `cargo check -p bower --no-default-features`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --all -- --check`, and `cargo deny check` pass. |
| N-2 | Breadcrumb completion, frecency persistence, content search (`rg`), and picker preview never block the GPUI UI thread. |
| N-3 | Every new clickable control, row, or divider has a pointer path, hover state, and headless GPUI pointer test (`AGENTS.md` Mouse parity). |

## Out of scope

| ID | Item |
| --- | --- |
| NG-1 | Remote SSH frecency persistence or remote `$EDITOR` bulk rename (local panes only). |
| NG-2 | Image thumbnail decoding via external daemon (`tumbler`) in picker preview (reuses Bower's existing built-in text/image/dir preview rules). |
| AG-1 | `$EDITOR` bulk rename silently overwriting an existing file on name collision or running when line counts mismatch. |
| AG-2 | Hardcoding fixed pixel/row counts in the picker that clip or leave blank space on resize. |
| AG-3 | Breaking `cargo deny check` with an unapproved license when adding archive crates. |

## Constraints

| ID | Constraint |
| --- | --- |
| C-1 | Docs live in `docs/ux-ergonomics/` on branch `feat/ux-ergonomics`. |
| C-2 | Keep `bower-core` and `bower-ui` free of direct `std::fs` calls (`clippy.toml` `disallowed-methods`). |
| C-3 | Keep `gpui-kit = "=0.12.0"` unchanged. |

## Answered by you

| ID | Question | Answer |
| --- | --- | --- |
| Q-1 | Feature scope & size | Keep all 8 areas together in one `ux-ergonomics` feature (explicitly accepting >15 tasks). |
| Q-2 | Additional archive crate dependencies | Add direct `zstd`, `bzip2`, `xz2`, and `sevenz-rust2` (verifying `deny.toml` licenses). |
| Q-3 | Historical doc cleanups in other feature folders | Include the 4 historical doc cleanups (`initial` D-1/D-2, `theme` W3 count, `ssh` drag note, `overlays` `drag:cancel`) in this branch. |

## Decisions made for you

Override any row by telling me the ID and what you want instead.

| ID | Question | Chose | Why |
| --- | --- | --- | --- |
| A-1 | Default sort flags in `[general]` | `dirs_first = true`, `natural_sort = true`, `case_insensitive = true` for new configs; expose all three in `[general]` and runtime toggle commands. | Standard modern file-manager defaults; existing sort tests stay covered via explicit `SortOptions`. |
| A-2 | Frecency storage & decay | Store `(path, score, last_visit_epoch)` in `$XDG_STATE_HOME/bower/frecency.toml` capped at 200 entries with half-life decay (30 days), written atomically on visit. | Matches existing atomic persistence (`bower/src/atomic.rs`) and requires zero database dependencies. |
| A-3 | `$EDITOR` bulk rename safety | Require exact 1-to-1 line count match, reject duplicate or colliding targets before executing, and handle cycles (`a -> b`, `b -> a`) via a two-phase temp rename in one undoable `Plan`. | Prevents data loss on accidental line deletion or swap (`AG-1`). |
| A-4 | `.7z` compression support | Support list, browse, extract, and compress for `.tar.zst`, `.tar.xz`, `.tar.bz2`, and `.7z` via `sevenz-rust2` (pure Rust `compress_to_path` / `decompress`). | Consistent format matrix across all 7 archive formats with clean MIT/Apache-2.0 licensing. |
| A-5 | Multi-column metadata display | Add `LineMode::All` (aligned `permissions`, `size`, `modified` columns) alongside existing `Name`/`Permissions`/`Size`/`Time` modes. | Preserves existing `LineMode` configs while delivering multi-column density on demand or via `<leader>m`. |
| A-6 | Content search (`rg`) invocation | Add a `SearchMode::Content` toggle (e.g. `find:content`) running `rg --vimgrep --null` (or `--json` / line-numbered match rows) in the existing recursive search modal, falling back with a clear notice if `rg` is not on `PATH`. | Reuses the existing async search worker/modal without blocking the UI thread (`N-2`). |
| A-7 | `$EDITOR` launch in a GUI Wayland app | Detect known GUI editors (`code`, `zed`, `subl`, `kate`, `gedit`, `gnome-text-editor`, `gvim`, `neovide`, `emacsclient`) and spawn with wait flags; wrap terminal editors (`nvim`, `vim`, `nano`, `hx`, `micro`, `emacs`, etc.) in `resolve_terminal(...)` on a background worker thread using `Storage` for temp manifest I/O. | Prevents terminal editors from immediately exiting with no TTY (`Stdio::null`) and avoids blocking the GPUI UI thread (`N-2`, `C-2`). |
| A-8 | Conflict modal core seam & UI surfaces | Add `Outcome::Conflict(ConflictPrompt)` (leaving 3-field `InputSpec` unchanged) and reuse existing `KNOWN_SURFACES` (`overlay`, `pane`, `input`, `menu`, `preview`, `picker`, `palette`, `status`) with `const` dimensions. | Avoids breaking unrelated `InputSpec` struct-literal tests and satisfies `tests/theme.rs` style-literal and 33-surface checks cleanly. |
