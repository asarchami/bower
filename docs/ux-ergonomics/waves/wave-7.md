# ux-ergonomics: wave 7

Depends on: W6
Delivers: The 4 user-approved historical doc cleanups (`Q-3`), verified workspace passing all automated test/lint/format/theme/license gates (`N-1`, `AG-3`), and live desktop manual checklist recorded for sign-off.
Shared interfaces: none.

- [x] W7-T1 Apply the 4 historical doc cleanups, run full workspace verification gate, and finalize `ux-ergonomics` docs | files: docs/initial/tasks.md, docs/theme/tasks.md, docs/ssh/design.md, docs/overlays/design.md, docs/ux-ergonomics/requirements.md, docs/ux-ergonomics/tasks.md, docs/README.md | test: cargo test --workspace && cargo check -p bower --no-default-features && cargo clippy --workspace --all-targets -- -D warnings && cargo fmt --all -- --check && cargo deny check | commit: docs(ux-ergonomics): apply historical doc cleanups and mark ux-ergonomics done
  - Why: R-13, Q-3, N-1, C-1, C-2, C-3, AG-3
  - Context: User explicitly authorized (`Q-3`) the 4 historical doc cleanups:
    - `docs/initial/tasks.md` (L140-145, L172-173): mark D-1 and D-2 closed (resolved in `hyprland-desktop`).
    - `docs/theme/tasks.md` (L9): fix `W3 1/7` -> `W3 7/7`.
    - `docs/ssh/design.md` (L32, L222 vs L247-250): reconcile §1/edge-case cross-tab remote drag note with the Mouse support table (remote rows use Paste, not drag-and-drop).
    - `docs/overlays/design.md` (L26-27, L251-252): update `drag:cancel` risk note to reflect that `DragCancel` is now registered in `full_registry()`.
  - Steps:
    1. Apply the 4 historical doc cleanups at the exact lines listed above.
    2. Run the full automated gate:
       - `cargo test --workspace`
       - `cargo check -p bower --no-default-features`
       - `cargo clippy --workspace --all-targets -- -D warnings`
       - `cargo fmt --all -- --check`
       - `cargo deny check`
    3. Inspect `git diff main..HEAD` to confirm zero secrets, `gpui-kit = "=0.12.0"` untouched (`C-3`), and zero `std::fs` calls in `bower-core/src/` or `bower-ui/src/` (`C-2`).
    4. Update `docs/ux-ergonomics/requirements.md` (`**Status:** done`), `docs/README.md` (`ux-ergonomics` status `done`), and check off all tasks in `docs/ux-ergonomics/tasks.md` and `waves/wave-1.md`–`wave-7.md`.
  - Done when: Every automated gate command exits 0, all 4 historical doc cleanups are applied, and `docs/ux-ergonomics/` reflects `done`.

## Live desktop manual checks

Run on a live Hyprland desktop session after W7-T1 passes:

- [ ] Clicking pane breadcrumb segments navigates immediately; `Ctrl+L` opens the editable path bar with `~` expansion and `Tab` completion (`R-1`).
- [ ] `nav:frecency` lists frequently visited directories, jumps on click/Enter, and persists across restarts (`R-2`).
- [ ] Natural sort (`file2` before `file10`), dirs-first, and case-insensitive toggles work via commands and right-click menu (`R-3`).
- [ ] Symlinks display `-> target`, broken symlinks show broken icon/styling, and `LineMode::All` aligns permissions/size/modified columns (`R-4`).
- [ ] Dragging the sidebar divider and split-pane divider resizes smoothly and double-click resets (`R-5`).
- [ ] Copying/moving over an existing file opens the visual conflict modal with source vs target metadata and working `Apply to all` (`R-6`).
- [ ] Bulk rename works both in the in-app `RenameForm` modal and via `$EDITOR` (launching in terminal for `nvim`/`vim` or directly for GUI editors) (`R-7`).
- [ ] `.tar.zst`, `.tar.xz`, `.tar.bz2`, and `.7z` archives browse, extract, and compress cleanly (`R-8`).
- [ ] Trash browse shows original path, deletion date, and per-mount `.Trash-$uid` entries (`R-9`).
- [ ] `find:current` works on an SSH pane, search opens results in new tab/split, and `find:content` (`rg`) jumps to matching files (`R-10`).
- [ ] Portal file picker displays `size`/`modified` columns, filters with `/`, sorts by header click, allows New Folder in `Open { directory: true }`, resizes visible rows dynamically with window height, opens row right-click menu, and toggles preview (`R-11`, `R-12`).

## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| W7-T1 | Applied the four approved historical doc cleanups in `initial`, `theme`, `ssh`, and `overlays`. | Q-3 approves these exact cleanups. |
| W7-T1 | Verified all automated gates pass: workspace tests, no-default-features check, clippy, fmt, and deny. | N-1 and AG-3 require these commands to exit 0. |
| W7-T1 | Reviewed `git diff main..HEAD` for secrets, `gpui-kit`, `std::fs` in core/UI, and doc scope. | C-2 and C-3 constrain the feature and no secret may enter history. |
| W7-T1 | Left the 10 live desktop manual checks unchecked. | They need a live Hyprland desktop window and no unit test closes them. |
| W7-T1 | Reviewed the final codescan diff against base `36b2001`: 224 new findings. The wave 1-6 tables record 223 of them. | Every finding has a decision row. |
| W7-T1 | Recorded `complexity.cyclomatic` on `write_fixture` in `crates/bower-fs/src/archive.rs:1697`. | This test fixture adds format branches for the four new archive formats. |
