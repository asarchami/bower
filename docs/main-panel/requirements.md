# main-panel: requirements

**Status:** done

The main panel currently offers only a single flat list view (`LineMode`), no pane-header action buttons, an always-visible tab bar with no `+` button, a generic text prompt for `Open with` (with a stray `Paste` button), a plain-text `Properties` overlay, an unanchored pane `,,` menu, and a `Ctrl+l` override that hijacks region focus to edit the path. This feature upgrades the main panel to Dolphin/Finder-grade usability while preserving Bower's keyboard-first and mouse-parity design.

## Behaviours

| ID | Requirement |
| --- | --- |
| R-1 | The right side of each pane's breadcrumb line shows four glyph buttons with hover tooltips: Split vertically (`view:split-v`), Split horizontally (`view:split-h`), Search (`find:current`), and View settings (opens view-settings popover). |
| R-2 | The pane shows directory entries in one tabular `Details` view. The `Details` view is the only directory view. |
| R-3 | The `Details` view supports Dolphin-style toggleable columns (`Name` always on, plus `Size`, `Modified`, `Permissions`, `Owner`, `Group`, `Type`) with clickable column headers that sort and show sort-direction chevrons (`▲`/`▼`). |
| R-5 | Pressing `,,` in a pane opens the context menu anchored right below the selected row, matching right-click (`input:context-menu`). |
| R-6 | `Open with` presents a real menu of installed `.desktop` applications registered for the file's MIME type (with a "Custom command…" fallback prompt that has no `Paste` button). |
| R-7 | `Properties` opens a structured Dolphin-style dialog showing Name, Type (MIME), Location, Size (and async folder size), Permissions, Owner/Group, Symlink target, and Timestamps (Modified/Accessed/Changed), with copyable fields and a Close control. |
| R-8 | Right-clicking the empty area of a pane offers Sort options alongside existing Create/Paste/View actions. |
| R-9 | The right side of the tab bar displays a `+` glyph button with hover tooltip that opens a new tab (`tab:new`). |
| R-10 | A config option `general.auto_hide_single_tab` (boolean) automatically hides the tab bar when only one tab is open and shows it as soon as a second tab opens. |
| R-11 | `Ctrl+h` and `Ctrl+l` cycle focus horizontally across the sidebar and open panes (removing the 1-pane `Ctrl+l` path-bar intercept). |
| R-12 | Pressing `Ctrl+k` from a pane focuses its breadcrumb line; `h`/`l` moves across breadcrumb segments and right-side toolbar buttons; `Enter` activates the focused item (navigates to parent segment, edits path on the current segment, or triggers the toolbar button); `Esc` exits path editing; `Ctrl+j` returns focus to the pane body. |
| R-13 | The View settings popover exposes the detail column toggles, Sort field/direction (`Name`, `Size`, `Modified`, `Extension`, `Permissions`, `Owner`, `Group`, `Type`, `Reverse`, `Directories first`), and `Show hidden files`. |
| R-14 | `q` closes the focused pane when the active tab holds two panes. With one pane, `q` closes the active tab when another tab is open. With one pane and one tab, `q` quits the app. `Q` always quits the app. |
| R-15 | A detail row name that is wider than the available name column ends with an ellipsis. Hovering a truncated row name shows a floating tooltip with the full name. |

## Quality attributes

| ID | Requirement |
| --- | --- |
| N-1 | The `Details` list stays virtualized and bounded so large directories stay responsive. `.desktop` app lookup runs off the UI thread or is cached without stalling keystrokes. |
| N-2 | All new colours, sizes, spacing, borders, and radii resolve through `surface::resolve` / `colour::token` so `crates/bower-ui/tests/theme.rs` passes with zero literal style violations. |

## Out of scope

| ID | Item |
| --- | --- |
| NG-1 | Image/video thumbnail generation in the pane (uses kit file/folder icons; thumbnails are a separate feature). |
| NG-2 | Inline editing of permissions/owner inside the `Properties` dialog (uses existing `file:chmod`/`file:chown` commands). |
| AG-1 | Keeping the `Paste` button on `Open with` or letting `Ctrl+l` hijack region focus in single-pane mode. |
| AG-2 | Breaking the `LineMode` config keys or `tests/theme.rs` literal-style checks. |

## Constraints

| ID | Constraint |
| --- | --- |
| C-1 | `bower-core` performs no filesystem I/O; `.desktop` / MIME app discovery lives in `bower-fs` (or `crates/bower`), while `bower-core` stays pure. |
| C-2 | Mouse parity (`AGENTS.md`): every new button, row, header, popover, and dialog has matching pointer and keyboard paths, hover states, and tests. |

## Answered by you

| ID | Question | Answer |
| --- | --- | --- |
| Q-1 | Was anything missing from the unfinished last bullet? | Nothing missing — proceed with the listed items. |
| Q-2 | Split into two features or keep in one `main-panel` feature? | Keep everything together in a single `main-panel` feature. |
| Q-3 | Branch base (relative to `feat/sidebar` `f7f4d74`)? | Already merged to `main`; branch `feat/main-panel` from `main`. |
| Q-4 | Directory view scope after the design review | Keep only the `Details` view. Remove the other directory views and their state. |
| Q-5 | Close key behaviour | `q` steps from pane to tab to app. `Q` quits the app at once. |
| Q-6 | Long row name display | End ellipsis, with a hover tooltip that shows the full name. |

## Decisions made for you

Override any row by telling me the ID and what you want instead.

| ID | Question | Chose | Why |
| --- | --- | --- | --- |
| A-1 | Feature and branch name | `main-panel` (`feat/main-panel`) | Matches the request and `docs/main-panel/`. |
| A-2 | Default `general.auto_hide_single_tab` value | `false` (opt-in in `config.toml`, toggleable via command/view settings) | Preserves existing tab-bar visibility for current users while enabling auto-hide cleanly. |
| A-3 | Directory view | One tabular `Details` view with configurable detail columns | Matches the keyboard-focused file manager goal with one predictable interaction model. |
| A-4 | Default detail columns | `Name`, `Size`, `Modified` enabled by default (`Permissions`, `Owner`, `Group`, `Type` toggleable) | Matches Dolphin's clean default details layout. |
| A-5 | `Ctrl+h` / `Ctrl+l` at region edges | Cycle (wrap) across `[Sidebar, Left Pane, Right Pane]` (skipping sidebar when collapsed) | User asked to "cycle through the panes and left panel". |
| A-6 | `Ctrl+k` / `Ctrl+j` in a horizontally split (top/bottom) tab | When in a bottom pane, `Ctrl+k` moves to the top pane first; from the top (or unsplit) pane, `Ctrl+k` focuses its breadcrumb; `Ctrl+j` from breadcrumb returns to its pane | Preserves vertical split navigation while giving direct breadcrumb focus. |
| A-7 | Toolbar icons (from `gpui-kit-assets`) | Kit glyphs for vertical split, horizontal split, search, view settings, and new tab | All verified present in `gpui-kit-assets-0.12.0`. |
