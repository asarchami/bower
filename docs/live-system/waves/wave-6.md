# live-system: wave 6

Depends on: W5
Delivers: Verified workspace passing all automated quality, security, and layer gates (`N-1`), plus live desktop manual checklist recorded for sign-off.
Shared interfaces: none.

- [ ] W6-T1 Run full workspace verification gate and finalize `live-system` docs | files: docs/live-system/requirements.md, docs/live-system/tasks.md, docs/README.md | test: cargo test --workspace && cargo check -p bower --no-default-features && cargo clippy --workspace --all-targets -- -D warnings && cargo fmt --all -- --check && cargo deny check | commit: docs(live-system): mark live-system done after verification gate
  - Why: N-1, C-1, C-2, C-3
  - Context: Read `docs/live-system/requirements.md`, `docs/live-system/tasks.md`, and `docs/README.md`. Confirm zero new crates were added to `Cargo.toml` (`C-2`) and `clippy.toml` `disallowed-methods` passes (`C-3`).
  - Steps:
    1. Run the full automated gate:
       - `cargo test --workspace`
       - `cargo check -p bower --no-default-features`
       - `cargo clippy --workspace --all-targets -- -D warnings`
       - `cargo fmt --all -- --check`
       - `cargo deny check`
    2. Inspect `git diff main..HEAD` to confirm no secrets, no unintended file touches, and no edits to other feature folders under `docs/`.
    3. Update `docs/live-system/requirements.md` (`**Status:** done`), `docs/README.md` (`live-system` status `done`), and check off all tasks in `docs/live-system/tasks.md` and `waves/wave-*.md`.
  - Done when: Every automated gate command exits 0, `git diff` is clean of secrets/scope violations, and docs status reflects `done` (with live desktop manual checks below).
  - Watch: Never edit another feature folder under `docs/`.

## Live desktop manual checks

Run on a live Hyprland desktop session after W6-T1 passes:

- [ ] Creating, renaming, or deleting a file in a terminal refreshes the open Bower pane automatically within ~200 ms without losing cursor/marks (`R-1`).
- [ ] Plugging in and unplugging a USB drive adds and removes the mount row live in both the main sidebar (preserving favorite files) and an open portal file picker (`R-2`).
- [ ] Right-clicking a sidebar mount row offers `Open`, `Mount`, `Unmount`, and `Eject`, and unmounting/ejecting a USB drive works (`R-3`).
- [ ] `StatusView` displays accurate free/total disk space for the focused pane (`R-4`) and displays `truncated (100k+)` in a 100k+ entry directory (`R-7`).
- [ ] Editing `theme.toml`, `keymap.toml`, or `config.toml` (`general.ratio`, `general.linemode`, `general.confirm_delete`, etc.) applies live without restarting Bower, and saving invalid TOML shows an error notice while keeping the previous valid config (`R-5`, `R-6`).
- [ ] Navigating into a slow FUSE/NFS mount or huge local directory keeps the window responsive and never freezes GPUI rendering (`R-8`).
- [ ] Opening a file matched by a `mime = "..."` rule in `[opener]` invokes the configured opener instead of `xdg-open` (`R-9`).
