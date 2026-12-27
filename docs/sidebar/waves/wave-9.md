# sidebar: wave 9

Depends on: W8
Delivers: Follow-up fixes from live use — root/external `Devices` filter, persistent hover tooltip with favorite path delay, and context-menu reopen after cancel.
Shared interfaces: `docs/sidebar/design.md` (`Mouse support`, `Edge cases and errors`)

- [x] W9-T1 Keep only `/` and external mounts in `Devices` | files: crates/bower-core/src/sidebar.rs, crates/bower/src/main.rs, crates/bower-ui/src/root/tests/events.rs | test: cargo test -p bower-core sidebar && cargo test --workspace | commit: fix(sidebar): limit Devices to root and external mounts
  - Why: R-4, Q-2, AG-2
  - Context: Live mounts included `/var/log` and `/var/cache` from `/proc/self/mounts`.
  - Steps:
    1. Replace the system-path blacklist with a device-path whitelist: `/`, `/media`, `/run/media`, `/mnt`.
    2. Update core, boot, and live-event tests to cover root kept, system subpaths dropped, and external mounts kept.
  - Done when: `cargo test -p bower-core sidebar` and `cargo test --workspace` pass.
  - Watch: Keep `bower-core` free of filesystem I/O (`C-1`).

- [x] W9-T2 Keep hover tooltips visible and add delayed full-path tooltips for user favorites | files: crates/bower-ui/src/root/drag.rs, crates/bower-ui/src/root/root_mode.rs, crates/bower-ui/src/root/render.rs, crates/bower-ui/src/root/mod.rs, crates/bower-ui/src/root/tests/drag.rs | test: cargo test -p bower-ui --lib tooltip && cargo test -p bower-ui --test theme && cargo clippy --workspace --all-targets -- -D warnings | commit: fix(ui): keep sidebar tooltips visible and show favorite paths
  - Why: R-9, AG-2, C-2
  - Context: A view rebuild cleared the hover tooltip. The tooltip only showed truncated names.
  - Steps:
    1. Preserve hover row and tooltip state across `sync_sidebar_view` when the row stays visible; prune only hidden or removed rows.
    2. Add a 600 ms timer that turns a hovered `Favorite` or `FavoriteFile` row tooltip into its full path.
    3. Add unit tests for rebuild persistence and path tooltip timing.
  - Done when: `cargo test -p bower-ui --lib tooltip`, theme tests, and clippy pass.
  - Watch: Keep tooltip styling in `surface.rs` with no literal style values (`N-2`).

- [x] W9-T3 Make the context menu reopen cleanly after cancel | files: crates/bower-ui/src/root/overlay.rs, crates/bower-ui/src/root/keys.rs, crates/bower-ui/src/root/tests/menu.rs | test: cargo test -p bower-ui --lib context_menu_reopens | commit: fix(ui): reset context menu state on cancel
  - Why: R-10, C-2
  - Context: Canceling the menu must clear stale target and pending chord state, and `,,` must open the menu without running the command twice.
  - Steps:
    1. Extract menu state reset for `close_menu` and `clear_overlays`; clear menu target and pending dispatcher state.
    2. Return directly after `open_keyboard_menu` for `input:context-menu`.
    3. Add tests for reopen after Esc, outside click, and canceled menu action.
  - Done when: `cargo test -p bower-ui --lib context_menu_reopens` passes.
  - Watch: Keep pointer and keyboard menu paths identical (`C-2`).

## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| W9-T1 | Kept `/` and mounts under `/media`, `/run/media`, and `/mnt` only. | Matches the user's correction: main disk plus external drives. Drops `/var/log`, `/var/cache`, `/proc`, `/sys`, `/dev`, and `/run/user`. |
| W9-T1 | Updated existing mount tests to use `/mnt` paths. | Test fixtures represented external devices. |
| W9-T2 | Preserved hover and tooltip state across sidebar view rebuilds, pruning only hidden or removed rows. | Periodic rebuilds cleared the tooltip while the pointer stayed still. |
| W9-T2 | Added a 600 ms path tooltip timer for `Favorite` and `FavoriteFile` rows. | User asked for the full path after a short hover delay. Truncated names still show immediately. |
| W9-T3 | Reset menu target, anchor, and dispatcher pending state on close; open `,,` menu without the duplicate command run. | Prevents stale menu state after cancel and keeps pointer and keyboard opens on one path. |
| W9 clean-up | Recorded `smells.function-length` on the two extended long tests, `root::new`, and `complexity.cyclomatic` on `schedule_frames`. | These are existing repo tests/builders extended by the new mount assertions and tooltip timer field; new helpers stay under the limits. |
