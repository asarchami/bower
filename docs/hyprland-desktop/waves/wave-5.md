# hyprland-desktop: wave 5

Depends on: W4
Delivers: Verified workspace passing all automated quality, security, and packaging gates (`N-1`), plus live Hyprland manual verification checklist recorded for desktop sign-off.
Shared interfaces: none.

- [x] W5-T1 Run full workspace verification gate, desktop/script validation, and finalize docs | files: docs/hyprland-desktop/requirements.md, docs/hyprland-desktop/tasks.md, docs/README.md | test: cargo test --workspace && cargo check -p bower --no-default-features && cargo clippy --workspace --all-targets -- -D warnings && cargo fmt --all -- --check && cargo deny check && bash -n scripts/install-file-picker.sh | commit: docs(hyprland-desktop): mark hyprland-desktop done after verification gate
  - Why: N-1, C-1, C-2, C-3
  - Context: Read `docs/hyprland-desktop/requirements.md`, `docs/hyprland-desktop/tasks.md`, and `docs/README.md`. Confirm `gpui-kit = "=0.12.0"` in `Cargo.toml` is unchanged (`C-2`) and `clippy.toml` `disallowed-methods` passes (`C-3`).
  - Steps:
    1. Run the full automated gate:
       - `cargo test --workspace`
       - `cargo check -p bower --no-default-features`
       - `cargo clippy --workspace --all-targets -- -D warnings`
       - `cargo fmt --all -- --check`
       - `cargo deny check`
       - `bash -n scripts/install-file-picker.sh`
       - `desktop-file-validate assets/org.bower.Bower.desktop` (if `desktop-file-validate` is installed)
    2. Inspect `git diff` to verify no secrets, no unintended file touches, and `gpui-kit = "=0.12.0"` untouched.
    3. Update `docs/hyprland-desktop/requirements.md` (`**Status:** done`), `docs/README.md` (`hyprland-desktop` status `done`), and check off all tasks in `docs/hyprland-desktop/tasks.md` and `waves/wave-*.md`.
  - Done when: Every automated gate command exits 0, `git diff` is clean of secrets/scope violations, and docs status reflects `done` (with live Hyprland manual checks noted below).
  - Watch: Do not edit any other feature folder under `docs/` (`A-7`, Global Scope rule).

## Live Hyprland manual checks

Run on a live Hyprland session after W5-T1 passes:

- [ ] `hyprctl clients` reports `class: org.bower.Bower` for the main window and `class: org.bower.Bower.Picker` for the portal picker (`R-1`).
- [ ] Running `bower /tmp` while Bower is open opens `/tmp` in the existing window and raises/focuses it via `xdg_activation_v1`; `bower --new-window /tmp` opens a second independent window (`R-2`, `R-4`).
- [ ] Calling `org.freedesktop.FileManager1.ShowItems` and `ShowItemProperties` via `busctl` opens/selects the path (or properties overlay with full metadata) and activates the window (`R-2`).
- [ ] Dragging a file from Bower into Firefox/Discord/another app transfers the file and leaves Bower's drag state clean; dragging a file from another app into a Bower pane copies it (`R-5`).
- [ ] Copying/cutting files between Bower and Nautilus/Dolphin/Thunar preserves `copy` vs `cut` semantics (`R-6`).
- [ ] `<leader>t` (`app:terminal`) opens `$TERMINAL` (or installed Wayland terminal) when `[terminal].command = ""` (`R-8`).
- [ ] Two concurrent Bower windows previewing archive files do not delete each other's temp files on startup or exit (`R-12`).

## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| W5-T1 | Fixed the clippy `collapsible_if` in `elevated.rs`, the needless borrows in `main.rs` and `portal_install.rs`, and the test `std::fs` calls in `drag.rs`. | The full workspace gate and the layer test require clean builds. |
