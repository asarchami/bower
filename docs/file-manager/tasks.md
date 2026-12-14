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
