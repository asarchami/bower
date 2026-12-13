# Docs index

Feature docs for this repository. `docs/<feature>/` holds one feature.
`docs/initial/` holds the first feature in a new repository.

| Feature | Status | Requirements | Design | Tasks |
| --- | --- | --- | --- | --- |
| initial | done | [requirements.md](initial/requirements.md) | [design.md](initial/design.md) | [tasks.md](initial/tasks.md) |
| overlays | done | [requirements.md](overlays/requirements.md) | [design.md](overlays/design.md) | [tasks.md](overlays/tasks.md) |
| palette | done | [requirements.md](palette/requirements.md) | [design.md](palette/design.md) | [tasks.md](palette/tasks.md) |
| pane-menu | done | [requirements.md](pane-menu/requirements.md) | [design.md](pane-menu/design.md) | [tasks.md](pane-menu/tasks.md) |

Status copies the status line in `requirements.md`. All 86 tasks of `initial`
carry `[x]`, and `docs/initial/tasks.md` section 12 keeps the open manual rows.
The defect table in that file holds D-1 and D-2 as open.

## Plan summary

| Wave | Work | Tasks | File |
| --- | --- | --- | --- |
| W1 | Foundations: shared types, storage, config, command registry | 8 | [wave-1.md](initial/waves/wave-1.md) |
| W2 | Pane, layout, focus | 8 | [wave-2.md](initial/waves/wave-2.md) |
| W3 | Preview | 5 | [wave-3.md](initial/waves/wave-3.md) |
| W4 | File operations and tasks | 7 | [wave-4.md](initial/waves/wave-4.md) |
| W5 | Sidebar, tabs, session | 7 | [wave-5.md](initial/waves/wave-5.md) |
| W6 | Keymap, palette, hints | 6 | [wave-6.md](initial/waves/wave-6.md) |
| W7 | Drag and drop, desktop | 7 | [wave-7.md](initial/waves/wave-7.md) |
| W8 | Archives, rename form, search | 8 | [wave-8.md](initial/waves/wave-8.md) |
| W9 | Hardening and release | 30 | [wave-9.md](initial/waves/wave-9.md) |
| W10 | Overlay mounts: hint panel, palette, task list | 7 | [wave-10.md](overlays/waves/wave-10.md) |
| W11 | Input row plumbing | 5 | [wave-11.md](overlays/waves/wave-11.md) |
| W12 | The `:` key opens the command line | 1 | [wave-12.md](overlays/waves/wave-12.md) |
| W13 | Palette window, one panel flag | 2 | [wave-13.md](overlays/waves/wave-13.md) |

86 tasks in `initial` and 15 in `overlays`. Every task of `initial` carries
`[x]`. Every task of `overlays` carries `[x]`: W10-T1 to W10-T7, W11-T1 to
W11-T5, W12-T1, and W13-T1 to W13-T2. The manual checklist in
`docs/initial/tasks.md` section 12 holds the open items.
