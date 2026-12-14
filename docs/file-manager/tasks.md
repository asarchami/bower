# file-manager: tasks

**Progress:** 29/29 tasks across 8 waves

The eight waves run in order. Each wave leaves a buildable state. The
command table and `crates/bower-core/src/commands.rs` are the shared
files, so the operation waves follow one another.

- [x] W1 6/6 [wave-1.md](waves/wave-1.md) Foundation: shared types, storage calls, journal, config, palette interface, Wayland build
- [x] W2 3/3 [wave-2.md](waves/wave-2.md) The status bar replaces the preview panel, and the palette reads the focused pane
- [x] W3 3/3 [wave-3.md](waves/wave-3.md) `l` and `Right` launch oxeye, and `Enter` extracts an archive
- [x] W4 4/4 [wave-4.md](waves/wave-4.md) The register, selection, trash, and the durable undo journal
- [x] W5 4/4 [wave-5.md](waves/wave-5.md) The read-only archive backend and navigation
- [x] W6 3/3 [wave-6.md](waves/wave-6.md) Metadata, properties, checksums, folder size, devices, and execute
- [x] W7 4/4 [wave-7.md](waves/wave-7.md) `pkexec` elevation, root mode, and the failed-item retry
- [x] W8 2/2 [wave-8.md](waves/wave-8.md) Default keymap, README, and the CI gate

## Manual checks

These rows need a live window or a live polkit agent. A unit test does not
close them. The `feature-implement` skill keeps them open until a person
runs them.

| ID | Check | Requirement |
| --- | --- | --- |
| M-1 | Press `l` on a file in a Hyprland session. The oxeye overlay draws, and its close button returns to bower. | R-97, R-99, N-14 |
| M-2 | Press `l` on a second file while a preview runs. Bower rejects the request and keeps the first preview. | R-99 |
| M-3 | Run `pane:elevate`. The polkit agent prompts once, and a 10 000 entry root-only directory lists within 2 s. | R-103, R-104, N-18 |
| M-4 | Deny a task in a root-owned directory, accept the retry, and see the same items finish. | R-102, N-15 |
| M-5 | Open a zip with `l`, copy one entry out, press `Enter` on the zip, and see the extract. | R-98, R-121, R-122 |
| M-6 | Undo a trash after a restart. The file returns to its original path. | R-128, R-130 |
| M-7 | Copy a file in bower, paste it in another file manager, and paste that URI list back. | R-111, R-136 |
| M-8 | Build with no X11 packages installed. `cargo build -p bower-ui` succeeds. | R-134, C-17 |

## Defects found by the code audit

A code review after wave 8 found the defects below. Each one is fixed and has
a test. The commits follow the wave commits.

| Defect | Requirement | Fix | Commit |
| --- | --- | --- | --- |
| The task engine refused `Extract` and `Compress`, so `Enter` on an archive did nothing | R-98 | `task.rs` runs `bower_fs::archive::extract` and `compress` | `12d4f2c` |
| Undo did not put a replaced target back | R-141 | `undo_action` moves the backup to the target, and redo makes a new backup | `12d4f2c` |
| A failed trash fell back to `remove` | R-130 | `trash::send` has no `remove` fallback | `12d4f2c` |
| No live view drew the notification area | R-41, R-101, R-122 | `Root::render` draws `NotificationArea` | `a97326e` |
| The context menu had no live caller | R-143 | `input:context-menu` command, `Overlay::Menu`, and key handling | `a97326e` |
| The folder size never reached the size column or the status bar | R-126 | `RowSource` and `StatusFields` read `state.dir_sizes` | `a97326e` |
| The retry row waited for the next key | R-102 | a 100 ms task tick calls `refresh_overlays` while a task runs | `a97326e` |
| `tab:rename` lost its only reachable chord | N-19 | `Ctrl+w t r` default key | `a97326e` |
| The properties overlay showed one time | R-114 | `Entry` holds `atime` and `ctime`, and the row shows three times | `c2ce67b` |
| An archive directory copy out failed | R-122 | the router walks the directory and streams each file | `c2ce67b` |
| `file:duplicate` had no archive guard | R-132 | `archive_ok` false and `no_archive` | `eb22272` |
| Create operations appended no journal record | R-128 | `ask_create` appends a `Create` record | `eb22272` |
| Elevated undo used the base storage | R-128 | `undo_step` picks the elevated storage for an elevated record | `eb22272` |
| An empty pane showed `-` for its path | R-135 | `AppState::status` keeps the pane path and zero counts | `eb22272` |
| Multi-step history undo stopped at the first plan | R-129 | an ordered walk in `AppState` starts the next step on `Done` | `eb22272` |
| Redo of chmod, chown, and touch failed | R-137 | the journal item holds the new value | `36018be` |
| The metadata record copied mtime into atime | R-137 | `Entry::atime` fills `atime_ns` | `36018be` |
| Root-mode metadata used the user storage | R-139 | a root-mode pane uses `ElevatedStorage` | `36018be` |
| Metadata and device calls blocked the UI thread | N-16 | `TaskEngine::submit_blocking` runs them on a worker | `36018be` |
| A retry started one `pkexec` per item | N-15 | `Storage::run_batch` and one batched request | `36018be` |

## Known limits

- N-16: the archive preview temp extract reads and writes on the command
  thread. The 256 MB cap bounds the work.
- R-131: the catalog stubs from `initial` (`file:compress`, `file:rename`,
  `find:recursive`, `sidebar:toggle`, and others) report `is_ready` false, so
  the palette hides them. Every command that this feature adds is ready.
- N-14, N-18, and the manual rows M-1 to M-8 need a live session.

## Defects found in the live window

The operator ran the window and reported the defects below. Each one is fixed
and has a test.

| Defect | Requirement | Fix | Commit |
| --- | --- | --- | --- |
| `:` opened a palette with no row | R-131 | `palette::rows` drops one leading `:` before the score | `5fccc0c` |
| A `Space` mark changed the state and no row showed it | R-133 | `Root::pane_list` reads `state.marks` for each row | `5fccc0c` |
| `y` then `p` replaced the file | R-110 | a copy paste takes `ConflictPolicy::KeepBoth` | `5fccc0c` |
| A write into another directory stayed invisible | R-110 | the task tick rereads every pane after a done task | `5fccc0c` |
| An `Info` notice stayed forever | R-41 | `Notifier::expire` drops an old info notice and keeps an error | `5fccc0c` |
| `Esc` did not close a preview that bower owns | R-99 | bower kills its preview child on `Esc` | `5fccc0c` |
| A palette row named no group | R-131 | each row draws its group name | `f9bbac8` |
| A marked row broke the row layout | R-25 | the mark is a dot in a fixed column, and the row is one flex row | `a432652` |
| `Esc` did not clear the mark set | R-25 | `Esc` with no overlay drops the marks | `a432652` |
| No view flagged a cut or copy entry | R-109 | `RowSource` holds the register flag and the row shows `cut` or `copy` | `a432652` |
| The palette showed ten rows with no order | R-131 | an empty query lists File first, 16 rows show, and a header gives the count | `a432652` |
| `q` did not close a preview | R-99 | bower kills its preview child on `q` and on `Esc` | `a432652` |
| The cut or copy tag stayed hidden | R-109 | the tag sits next to the icon, the row takes the mark tint, and a new list carries the flag | `7210868` |
| `Esc` left the cut or copy state on | R-109 | `Esc` clears the register with the marks | `7210868` |
| A finished copy paste kept the register | R-110 | a done paste clears the register for copy and cut | `7210868` |
| The cut or copy state survives a directory change | R-109 | the register holds Locations, and a test covers back-and-forth navigation | `7210868` |

## Oxeye bugs

The operator saw two preview defects. They belong to oxeye, because oxeye owns
the layer-shell surface and the key handler. The report is in the oxeye tree at
`docs/bugs.md`:

- B-1: the overlay is transparent until the pointer enters it.
- B-2: `Esc` does not close the overlay while it holds the focus.
