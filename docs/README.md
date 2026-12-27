# Docs index

Feature docs for this repository. `docs/<feature>/` holds one feature.
`docs/initial/` holds the first feature in a new repository.

| Feature | Status | Requirements | Design | Tasks |
| --- | --- | --- | --- | --- |
| initial | done | [requirements.md](initial/requirements.md) | [design.md](initial/design.md) | [tasks.md](initial/tasks.md) |
| overlays | done | [requirements.md](overlays/requirements.md) | [design.md](overlays/design.md) | [tasks.md](overlays/tasks.md) |
| file-manager | done | [requirements.md](file-manager/requirements.md) | [design.md](file-manager/design.md) | [tasks.md](file-manager/tasks.md) |
| quality-refactor | done | [requirements.md](quality-refactor/requirements.md) | [design.md](quality-refactor/design.md) | [tasks.md](quality-refactor/tasks.md) |
| persistence | done | [requirements.md](persistence/requirements.md) | [design.md](persistence/design.md) | [tasks.md](persistence/tasks.md) |
| mouse | done | [requirements.md](mouse/requirements.md) | [design.md](mouse/design.md) | [tasks.md](mouse/tasks.md) |
| search | done | [requirements.md](search/requirements.md) | [design.md](search/design.md) | [tasks.md](search/tasks.md) |
| favorites | done | [requirements.md](favorites/requirements.md) | [design.md](favorites/design.md) | [tasks.md](favorites/tasks.md) |
| file-picker | done | [requirements.md](file-picker/requirements.md) | [design.md](file-picker/design.md) | [tasks.md](file-picker/tasks.md) |
| theme | done | [requirements.md](theme/requirements.md) | [design.md](theme/design.md) | [tasks.md](theme/tasks.md) |
| theme-surfaces | done | [requirements.md](theme-surfaces/requirements.md) | [design.md](theme-surfaces/design.md) | [tasks.md](theme-surfaces/tasks.md) |
| ssh | done | [requirements.md](ssh/requirements.md) | [design.md](ssh/design.md) | [tasks.md](ssh/tasks.md) |
| fs-hardening | done | [requirements.md](fs-hardening/requirements.md) | [design.md](fs-hardening/design.md) | [tasks.md](fs-hardening/tasks.md) |
| hyprland-desktop | done | [requirements.md](hyprland-desktop/requirements.md) | [design.md](hyprland-desktop/design.md) | [tasks.md](hyprland-desktop/tasks.md) |
| live-system | done | [requirements.md](live-system/requirements.md) | [design.md](live-system/design.md) | [tasks.md](live-system/tasks.md) |
| ux-ergonomics | done | [requirements.md](ux-ergonomics/requirements.md) | [design.md](ux-ergonomics/design.md) | [tasks.md](ux-ergonomics/tasks.md) |
| sidebar | done | [requirements.md](sidebar/requirements.md) | [design.md](sidebar/design.md) | [tasks.md](sidebar/tasks.md) |
| main-panel | done | [requirements.md](main-panel/requirements.md) | [design.md](main-panel/design.md) | [tasks.md](main-panel/tasks.md) |
| theming | planned | [requirements.md](theming/requirements.md) | [design.md](theming/design.md) | [tasks.md](theming/tasks.md) |

Status copies the status line in `requirements.md`. All 86 tasks of `initial`
carry `[x]`, and `docs/initial/tasks.md` section 12 keeps the open manual rows.
The defect table in that file holds D-1 and D-2 as open.

## Benchmarks

Performance baselines live in `docs/benchmarks/`.

| Date | Commit | File |
| --- | --- | --- |
| 2026-12-16 | `8b7ee36` | [baseline-2026-12-16.md](benchmarks/baseline-2026-12-16.md) |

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
| W14 | Centered palette, ready rows, useful rows | 3 | [wave-14.md](overlays/waves/wave-14.md) |
| W15 | Two-pane draw, swap, the `p` layer | 3 | [wave-15.md](overlays/waves/wave-15.md) |
| W16 | The tabs group, close other tabs | 4 | [wave-16.md](overlays/waves/wave-16.md) |
| W17 | File-picker: core types, URI helper, script core | 3 | [wave-1.md](file-picker/waves/wave-1.md) |
| W18 | File-picker: portal mapping and UI model | 2 | [wave-2.md](file-picker/waves/wave-2.md) |
| W19 | File-picker: service and picker view | 2 | [wave-3.md](file-picker/waves/wave-3.md) |
| W20 | File-picker: binary modes, helpers, README | 2 | [wave-4.md](file-picker/waves/wave-4.md) |
| W21 | Theme: schema, validation, and line lookup | 1 | [wave-1.md](theme/waves/wave-1.md) |
| W22 | Theme: default text and shared helpers | 2 | [wave-2.md](theme/waves/wave-2.md) |
| W23 | Theme: view audit | 7 | [wave-3.md](theme/waves/wave-3.md) |
| W24 | Theme: source scan and README | 2 | [wave-4.md](theme/waves/wave-4.md) |
| W25 | Theme surfaces: schema, names, and validation | 1 | [wave-1.md](theme-surfaces/waves/wave-1.md) |
| W26 | Theme surfaces: default text and built-in styles | 2 | [wave-2.md](theme-surfaces/waves/wave-2.md) |
| W27 | Theme surfaces: shared resolver | 1 | [wave-3.md](theme-surfaces/waves/wave-3.md) |
| W28 | Theme surfaces: view surfaces | 6 | [wave-4.md](theme-surfaces/waves/wave-4.md) |
| W29 | Theme surfaces: source scan and README | 2 | [wave-5.md](theme-surfaces/waves/wave-5.md) |
| W30 | SSH: shared location, storage contract, server store | 3 | [wave-1.md](ssh/waves/wave-1.md) |
| W31 | SSH: SFTP protocol and core session state | 2 | [wave-2.md](ssh/waves/wave-2.md) |
| W32 | SSH: connection pool, sidebar, commands | 3 | [wave-3.md](ssh/waves/wave-3.md) |
| W33 | SSH: read backend, tasks, cross-tab routing | 3 | [wave-4.md](ssh/waves/wave-4.md) |
| W34 | SSH: write backend and window worker | 2 | [wave-5.md](ssh/waves/wave-5.md) |
| W35 | SSH: router, surfaces, boot persistence | 3 | [wave-6.md](ssh/waves/wave-6.md) |
| W36 | SSH: owner metadata and live verification | 2 | [wave-7.md](ssh/waves/wave-7.md) |
| W37 | SSH: sidebar section, session connect, error copy | 3 | [wave-8.md](ssh/waves/wave-8.md) |

86 tasks in `initial` and 25 in `overlays`. Every task carries `[x]`. The
manual checks in `docs/overlays/design.md` and the manual checklist in
`docs/initial/tasks.md` section 12 hold the items that need a live window.

`file-picker` has 9 tasks across 4 waves and 5 manual checks.
`theme` has 12 tasks across 4 waves and 2 manual checks.
`theme-surfaces` has 12 tasks across 5 waves and 1 manual check.
`ssh` has 21 tasks across 8 waves and 11 manual checks.
