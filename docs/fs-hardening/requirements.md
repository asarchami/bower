# fs-hardening: requirements

**Status:** planned
**Feature:** fs-hardening
**Builds on:** [file-manager](../file-manager/requirements.md), [ssh](../ssh/requirements.md)

Bower's local file, archive, symlink, opener, and clipboard paths hold silent data-safety and broken-behaviour bugs: directory copy fails with `EISDIR`, self-copy truncates the source, `"ask each"` overwrites without backup, cross-device undo backups fail with `EXDEV`, archive compression drops files past depth 8, `Enter` fails on file symlinks, `file:open-with` loops forever, paths with `'` refuse to open, and stalled clipboard calls freeze the UI. This feature hardens those paths so everyday file operations are safe, predictable, and non-blocking.

## Behaviours

| ID | Requirement |
| --- | --- |
| R-1 | `Local::copy` copies regular files, directories recursively, and symlinks (recreating the link target without dereferencing), preserves Unix mode bits and timestamps, and removes any partial target on error or cancel. |
| R-2 | `Local::copy` rejects a self-copy (`from == to`) and a copy of a directory into itself without modifying the source. |
| R-3 | `move_item` falls back to copy-then-remove only on cross-device rename (`EXDEV`), not on arbitrary I/O errors; cross-device directory moves succeed via R-1. |
| R-4 | `ConflictPolicy::Ask` never reaches `TaskEngine` unresolved: `"ask each"` is removed or resolved before submission, every replace creates an undo backup, and remote paste resolves conflicts before running. |
| R-5 | `backup_target` and elevated trash fall back to copy-then-remove when `rename` fails with `EXDEV` across mounts. |
| R-6 | `archive::compress` collects directories at unbounded depth (no depth-8 cap), preserves regular files/dirs/symlinks, honours `CancelToken` and byte `Progress`, and `PlanKind::Compress` writes all marked sources into the single target archive instead of overwriting per item. |
| R-7 | `archive::extract` restores Unix permissions, extracts tar symlinks only when the target stays inside the extraction root, rejects pre-existing intermediate symlinks, enforces a total uncompressed size cap (zip-bomb guard), and honours `CancelToken` and `Progress`. |
| R-8 | `extract_items`, `extract_archive`, and `compress_items` check for existing targets instead of silently overwriting; `archive::extract` and `archive::compress` remove partial outputs on cancel or error. |
| R-9 | `Local::stat` resolves relative symlink `link_to` against the link's parent directory (not the link path itself), and `pane:enter` opens a symlink whose target is a file while entering a symlink whose target is a directory. |
| R-10 | `file:open-with` reads `cx.answer` and launches the entered program safely with the target path passed as a positional argument (no shell interpolation), ending the prompt loop. |
| R-11 | `open_entry` opens paths containing single quotes `'` (and any other shell metacharacters) using POSIX shell quoting for `[opener]` templates and direct argv `$1` for `xdg-open`. |
| R-12 | `process::run_feed` and `process::run_read` enforce a bounded timeout (default 2 s) and kill the child on timeout so a stalled `wl-copy` or `wl-paste` owner never freezes the UI thread. |

## Quality attributes

| ID | Requirement |
| --- | --- |
| N-1 | `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings`, and `cargo fmt --all -- --check` pass with new unit/integration tests covering every R-1..R-12 case. |
| N-2 | Cancelling a large local copy or archive extract/compress stops within one 64 KiB chunk and leaves no partial file behind. |
| N-3 | A stalled `wl-paste`/`wl-copy` mock process returns a timeout error within 2.5 s instead of blocking indefinitely. |

## Out of scope

| ID | Item |
| --- | --- |
| NG-1 | Visual conflict-resolution modal dialog with size/mtime comparison (planned in `ux-ergonomics`). |
| NG-2 | New archive formats such as `.tar.zst` or `.tar.xz` (planned in `ux-ergonomics`). |
| NG-3 | Wayland `wl-copy`/`wl-paste` MIME types (`text/uri-list`, `x-special/gnome-copied-files`) and `app_id` (planned in `hyprland-desktop`). |
| AG-1 | Truncating or deleting a source file on self-copy, self-move, or failed cross-device move. |
| AG-2 | Executing a file overwrite without an undo backup on local storage. |
| AG-3 | Shell command injection via unquoted filenames in `file:open-with` or `[opener]` rules. |
| AG-4 | A zip-slip or symlink-traversal write escaping the archive extraction target directory. |

## Constraints

| ID | Constraint |
| --- | --- |
| C-1 | Docs live in `docs/fs-hardening/` on branch `feat/fs-hardening`. |
| C-2 | No new runtime crate dependency unless required; use `std`, `nix`, `walkdir`, `tar`, `zip`, `flate2` already in `Cargo.toml`. |
| C-3 | `bower-core` and `bower-ui` make no direct filesystem calls; all storage work stays behind `bower-fs::Storage` / `bower-fs::archive`. |

## Answered by you

| ID | Question | Answer |
| --- | --- | --- |
| Q-1 | Feature structure for the full audit roadmap | 4 focused features in order: `fs-hardening`, `hyprland-desktop`, `live-system`, `ux-ergonomics`, starting with `fs-hardening`. |
| Q-2 | External drag-and-drop (`gpui-kit` 0.12.0) | Investigate upgrade/patch in `hyprland-desktop`. |
| Q-3 | Bulk rename style | Both in-app `RenameForm` and `$EDITOR` bulk rename in `ux-ergonomics`. |

## Decisions made for you

Override any row by telling me the ID and what you want instead.

| ID | Question | Chose | Why |
| --- | --- | --- | --- |
| A-1 | Feature name | `fs-hardening` | Kebab-case matches existing docs (`file-manager`, `quality-refactor`) and scopes to filesystem/command safety. |
| A-2 | Zip-bomb uncompressed cap | Default 4 GiB total per extract (`ARCHIVE_EXTRACT_MAX_BYTES`), overridable in tests. | Prevents runaway disk fill while allowing normal large archives. |
| A-3 | `"ask each"` conflict option | Drop `"ask each"` from text prompt; accept `replace`, `keep both`, `skip` until the modal dialog lands in `ux-ergonomics`. | Avoids a broken half-state that silently overwrites without backup. |
| A-4 | Clipboard process timeout | 2000 ms default in `process::run_feed` and `run_read`. | Long enough for normal Wayland clipboard handshakes, short enough to keep the UI responsive on a dead owner. |
| A-5 | Symlink copy behaviour | Recreate symlink (`symlink_metadata` + `symlink`) rather than dereferencing. | Matches `cp -a` / standard Linux file managers and prevents infinite loops on directory symlinks. |
| A-6 | Archive overwrite prompt | Reuse existing `paste_plan` conflict check (`replace` / `keep both` / `skip`) when target exists. | Consistent with paste and requires no new overlay before `ux-ergonomics`. |
