# initial — tasks

**Status:** planned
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
| Tasks | 63 |
| Done | 21 |
| Next | W4-T1 |

## 3. Wave index

- [x] W1 8/8 tasks — foundations [wave-1.md](waves/wave-1.md)
- [x] W2 8/8 tasks — pane, layout, focus [wave-2.md](waves/wave-2.md)
- [x] W3 5/5 tasks — preview [wave-3.md](waves/wave-3.md)
- [ ] W4 0/7 tasks — file operations and tasks [wave-4.md](waves/wave-4.md)
- [ ] W5 0/7 tasks — sidebar, tabs, session [wave-5.md](waves/wave-5.md)
- [ ] W6 0/6 tasks — keymap, palette, hints [wave-6.md](waves/wave-6.md)
- [ ] W7 0/7 tasks — drag and drop, desktop [wave-7.md](waves/wave-7.md)
- [ ] W8 0/8 tasks — archives, rename form, search [wave-8.md](waves/wave-8.md)
- [ ] W9 0/7 tasks — hardening and release [wave-9.md](waves/wave-9.md)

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

- [ ] The window reads the compositor scale at start, and the row text matches the font size.
- [ ] A drag from Nautilus drops into a pane and copies the files.
- [ ] A drag from a pane to Nautilus hands the files over.
- [ ] A drop on the tab bar lands in the tab directory.
- [ ] The portal answers an `OpenDirectory` request from a file chooser.
- [ ] `bower ~/Projects` adds one tab in the running window.
- [ ] A second start with no display falls back to a second window and a
  notification.
- [ ] A syntax error in `theme.toml` keeps the last good theme and shows a
  message.
- [ ] A 100 000 entry directory scrolls with no visible stutter.
- [ ] The screen reader reads the three region names and the row text.
- [ ] The keymap editor records a chord, and the hint panel shows the new
  chord with no restart.

## 13. Next task

W4-T1: the plan builder and the conflict policy.
