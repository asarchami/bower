# initial — tasks

**Status:** done
**Feature:** initial
**Name:** bower
**Requirements:** [requirements.md](requirements.md)
**Design:** [design.md](design.md)

## 1. How to run this plan

Start each session with this file. Read the wave file of the first unchecked
task. Read no other doc first.

- The wave order follows the dependency edges in the design.
- A wave starts after every edge of an earlier wave closes.
- Flip the checkbox in the same commit as the task work.
- Update the count on the wave line in the same commit.
- Do not repeat a task that carries `[x]`. Read the file, not your memory.

## 2. Status

| Item | Value |
| --- | --- |
| Waves | 9 |
| Tasks | 85 |
| Done | 85 |
| Next | W9-T13 |

## 3. Wave index

- [x] W1 8/8 tasks — foundations [wave-1.md](waves/wave-1.md)
- [x] W2 8/8 tasks — pane, layout, focus [wave-2.md](waves/wave-2.md)
- [x] W3 5/5 tasks — preview [wave-3.md](waves/wave-3.md)
- [x] W4 7/7 tasks — file operations and tasks [wave-4.md](waves/wave-4.md)
- [x] W5 7/7 tasks — sidebar, tabs, session [wave-5.md](waves/wave-5.md)
- [x] W6 6/6 tasks — keymap, palette, hints [wave-6.md](waves/wave-6.md)
- [x] W7 7/7 tasks — drag and drop, desktop [wave-7.md](waves/wave-7.md)
- [x] W8 8/8 tasks — archives, rename form, search [wave-8.md](waves/wave-8.md)
- [x] W9 29/29 tasks — hardening and release [wave-9.md](waves/wave-9.md)

## 4. Wave rules

- Two tasks in one wave touch two different files. A shared file moves one
  task to the next wave.
- `bower-ui/src/gpui_prelude.rs` holds every gpui call (DR-1). It is one
  file, so only W2-T7 writes it.
- Each task names one test step and one commit step.
- A task with a manual test step writes its note into section 12.
- A wave closes when every checkbox in its file carries `[x]`.

## 5. Interface lock

Design section 3 holds the shared types. They land in W1. Every later wave
reads them.

These interfaces are frozen after W1:

- `Location`, `Entry`, `Kind`, `Listing`, `Scheme`, `Perms`, `BowerError`
- the `Storage` trait
- `CommandId`, `Chord`, `Sequence`, `Command`, `CmdCtx`, `Outcome`
- `Pane`, `Tab`, `AppState`, `Node`, `FocusId`
- `Plan`, `PlanKind`, `PlanItem`, `ConflictPolicy`, `TaskView`, `Priority`
- the three config schemas and the theme token set
- the command registry table in design section 9.1

## 6. Pause rule

A change to a shared type pauses every other wave. The steps are:

1. Stop the other waves.
2. Change the type and the design text in one commit.
3. Rebuild the tree and run `cargo test --workspace`.
4. Restart the other waves from their first unchecked task.

A new command id is also a shared change. It needs a row in design section 9.1
in the same commit (D-29).

## 7. Dispatch

Parallel work uses `pi-subagents`. One child writes one file set. Two children
never write one file.

- Give the child the task text, its file set, and its test step.
- Report a failed launch and stop. Do not switch to another tool.
- A deployment step names one target and one path. Do not apply a whole tree.

## 8. Progress rules

- One task, one commit. The commit flips the checkbox.
- A wave line carries `n/m tasks`. The count agrees with the wave file.
- A blocked task keeps `[ ]` and gains a note under its line.
- Section 2 `Next` names the first unchecked task.

## 9. Test and commit rules

- Run the task test before the commit.
- Run `cargo fmt --check` and `cargo clippy --workspace -- -D warnings` before
  the commit.
- A commit message follows Conventional Commits. Example:
  `feat(fs): add the sort keys`.
- A failing test blocks the commit. Do not commit a skipped test.
- A doc edit reads the file first, then writes it. Never write with
  `open(path, "w")` inside the same expression that reads `path`. That form
  truncates the file before the read, and it cost the wave 2 index once.

## 10. Feature-doc rules

- The docs live in `docs/initial/`. No other docs tree.
- `docs/README.md` is the index and holds one row for this feature.
- The status line here copies `requirements.md`.
- A requirement change updates `design.md` and this file in the same commit.

## 11. Watch list

| Item | Watch |
| --- | --- |
| DR-1 | A `gpui` or `gpui-kit` API change stops W2. |
| DR-2 | The W1-T7 spike answers the scale factor question before W2-T5. |
| DR-6 | Both feature sets build in CI from W1-T1. |
| DR-13 | The focus ring test holds the sidebar path open. |
| C-6 | `cargo deny` runs before each wave close. |
| C-1, D-35 | The toolchain channel is the pinned nightly in `rust-toolchain.toml`. Revisit when `gpui-kit` builds on stable: drop the pin, remove `rust-toolchain.toml`, and set C-1 back to stable. Check once per wave close, and record the check in the wave file. |

## 12. Manual checklist

Run this list on Hyprland with fractional scaling at 1.5, then at 2.0.

The first run of W9-T7 used the developer machine: a Wayland session with
Xwayland, scale 1.0, and no fractional-scale tool. A box carries `[x]` only
when the check ran and passed. A check that no session can judge carries a
note that names the defect or the missing condition.

- [ ] The window reads the compositor scale at start, and the row text matches the font size.
  - Not run. The session holds scale 1.0, so a fractional check needs the
    Hyprland run. The view draws in logical pixels and the kit reads the
    scale (R-54).
- [ ] A drag from Nautilus drops into a pane and copies the files.
  - Not run. No desktop file manager automation exists here. The drop model
    and the zone answer hold unit tests.
- [ ] A drag from a pane to Nautilus hands the files over.
  - Not run. Defect D-3 below: the gpui kit in the pin holds no native drag
    hook, so the payload is ready and unused.
- [ ] A drop on the tab bar lands in the tab directory.
  - Not run. The zone model holds a test.
- [ ] The portal answers an `OpenDirectory` request from a file chooser.
  - Pass at the service level: `cargo test -p bower --features portal` calls
    `org.freedesktop.Application.Open` on a private bus and the handler
    receives the decoded path. A real file chooser was not run.
- [ ] `bower ~/Projects` adds one tab in the running window.
  - Fail. Defect D-1 below: the second process sends the path and exits 0,
    and the running window reads no socket.
- [ ] A second start with no display falls back to a second window and a
  notification.
  - Fail. Defect D-2 below: a start with no display waits and reports
    nothing.
- [x] A syntax error in `theme.toml` keeps the last good theme and shows a
  message.
  - Pass by `cargo test -p bower-config`: the reload keeps the last good
    value and reports the line.
- [ ] A 100 000 entry directory scrolls with no visible stutter.
  - Partial. `cargo test --features stress -p bower-ui --test perf` holds the
    frame budget on the row model and prints 0.0038 ms per frame. The live
    frame was not measured.
- [ ] The screen reader reads the three region names and the row text.
  - Not run. No accessibility session was started. The five region names and
    the four focus stops hold a test.
- [ ] The keymap editor records a chord, and the hint panel shows the new
    chord with no restart.
  - Partial. The editor model and the hint rows hold tests. Defect D-3
    below: the window mounts no hint panel and no palette.

### Defects found by the checklist

| ID | Defect | State |
| --- | --- | --- |
| D-1 | `Instance::accept_one` exists, and no window loop calls it, so a second `bower <path>` exits 0 and opens no tab (R-52). | Open. A poll in the window loop. |
| D-2 | A start with no display waits forever and prints no error, so a headless start looks like a start (design 13). | Open. A backend check before `open_window`. |
| D-3 | The window mounts the shell, the tab bar, the pane list, the preview, the sidebar, and the prompt bar. It mounts no hint panel, no palette, and no task panel (R-39, R-66, R-67). | Open. One mount per view. |
| D-4 | The pane rows, the chips, and the preview set no text colour, so dark text sat on the dark surface (R-45). | Fixed by W9-T11, with a contrast test. |
| D-5 | A command changed the pane and the list kept the rows of the boot read (R-4). | Fixed by W9-T12. |
| D-6 | The preview held one fixed message and the icon read `broken` (R-17, R-58). | Fixed by W9-T13. |
| D-7 | The sidebar held no place, and a file on `pane:enter` did nothing (R-6, R-36). | Fixed by W9-T14. |
| D-8 | The view rebuild ran inside `render`, and an entity build there starts a second render, so `l` on a directory froze the window. | Fixed by W9-T16: the rebuild runs in the key listener, and the scroll uses `Nearest`. |
| D-9 | The opener child inherited the app terminal, so `xdg-open` blocked on the `text/plain` handler and the window waited. | Fixed by W9-T16: the child holds no pipe and its own process group. |
| D-10 | Every key press created a new list entity, so the window stopped for a moment on each move. | Fixed by W9-T17: the delegate updates in place, and 1000 keys on 100 000 rows take under 100 ms. |
| D-11 | A `Ctrl+h` move gave no visible sign on the sidebar, because the view drew no focus mark. | Fixed by W9-T19: an accent bar marks the focused cursor row. |
| D-12 | The mouse did nothing on the sidebar, and a pane click left the app cursor in place. | Fixed by W9-T19: one press path serves the mouse and the keyboard (D-47). |
| D-13 | `j` and `k` moved the pane cursor while the focus sat on the sidebar, because the dispatcher always read the `mgr` section. | Fixed by W9-T20: the section follows the focus, and a pane command refuses a sidebar focus (D-48). |
| D-14 | The boot rows held the dot files while `show_hidden` was off, so the dot key hid them first. | Fixed by W9-T21: `Pane::new` sorts and filters on the boot read, and the dot key reveals the hidden rows. |
| D-15 | The dot key ran no toggle, and the hidden rows came back after a directory change. | Fixed by W9-T22: the root holds the gpui focus, and `Pane::move_to` sorts and filters each new read. |
| D-16 | A punctuation key reached no command, because the platform names the key `period` and the keymap holds `.`. | Fixed by W9-T23: one table maps the keysym names to their characters. |
| D-17 | The dot key still ran nothing, because the event names a printable key through `key_char` and the listener read the platform key name. | Fixed by W9-T24: a printable key reads `key_char`, and `BOWER_KEY_LOG=1` prints the key line. |
| D-18 | A fresh build and a stale window looked the same, so a reader could not tell which binary drew the frame. | Fixed by W9-T25: the first line names the version and the build time. |
| D-19 | The dot key answered `view:toggle-hidden lands in a later wave`, because `full_registry` chained six command lists and not the view list. | Fixed by W9-T26: every list is chained, and a registry test fails on the stub text. |
| D-20 | The row icons drew nothing, because the window registered no asset source and an SVG path resolved to nothing. | Fixed by W9-T27: the window registers `gpui_kit_assets::Assets`. |
| D-21 | A file row drew no icon, because the default asset set holds no file-code, file-image, or file-music asset. | Fixed by W9-T28: the window registers `AllAssets`. |
| D-22 | The pane kept the accent bar after a region move, because the in-place update swapped the rows and not the focus flag. | Fixed by W9-T28: the update swaps the flag, and `is_window_active` feeds it. |
| D-23 | The pane hover read near white, and the sidebar row gave no hover mark. | Fixed by W9-T29: the row wrapper covers the kit hover, the sidebar tracks the pointer, and `row.hover_bg` is a soft tint. |
| D-24 | A row showed two colours and a border, because a wrapper painted the middle and the kit painted the edges. | Fixed by W9-T30: one element per row, and the kit tokens carry the app tints. |
| D-11 | The mouse did nothing on the sidebar, and a `Ctrl+h` move drew no sign on the row (R-8, R-13, R-72). | Fixed by W9-T19: a row press takes the focus and the row cursor, and the cursor row draws an accent bar. |
| D-12 | A press on a pane row moved no app cursor and no focus (R-72). | Fixed by W9-T19: the root reads the kit selection and moves the cursor and the focus. |

| ID | Defect | Where the fix goes |
| --- | --- | --- |
| D-1 | `Instance::accept_one` exists, and no window loop calls it, so a second `bower <path>` exits 0 and opens no tab (R-52). | A poll in the window loop, or a pump thread that sends an event. |
| D-2 | A start with no display waits forever and prints no error, so a headless start looks like a start (design 13). | A backend check before `open_window`, with a message and a non-zero exit. |
| D-3 | The window mounts the shell, the tab bar, the pane list, the preview, and the prompt bar. It mounts no hint panel, no palette, and no task panel, and the gpui drag hook of the pin is absent (R-39, R-66, R-67). | One mount per view, with the same handle pattern as the pane list. |

## 13. Next task

W9-T4: the notification area.
