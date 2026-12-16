# mouse: wave 5

Depends on: W4
Delivers: Clickable overlay rows, task cancel click, backdrop close, and notice dismissal.
Shared interfaces: `design.md` Approach steps 5 and 6.

- [x] W5-T1 Add overlay and notice pointer clicks | files: crates/bower-ui/src/root/overlay.rs, crates/bower-ui/src/root/mod.rs, crates/bower-ui/src/root/render.rs, crates/bower-ui/src/root/keys.rs, crates/bower-ui/src/notification.rs, crates/bower-ui/src/root/tests | test: `cargo test -p bower-ui overlays` and `cargo test -p bower-ui notification` | commit: `feat(ui): add overlay and notice pointer clicks`
  - Why: R-179, R-180, R-184, AG-26, D-170, D-171
  - Context: Read `design.md` Approach steps 5 and 6. Read `root/overlay.rs::overlay_layer` and each overlay element, plus `notification.rs::NotificationArea::element`.
  - Steps:
    1. Change the overlay backdrop helper to take `Context<Root>` and install a left mouse-down handler that closes the top overlay. Wrap the panel with a handler that stops pointer propagation so clicks inside do not close it.
    2. Route the window context to the overlay element builders. Add click handlers to palette rows, history rows, task rows, the task cancel label, favorite-file rows, and menu rows. Palette, history, and favorite rows run the same action as `Enter`. Task row click selects it, and the cancel label runs `task:cancel`. Properties and checksum rows keep no primary click action.
    3. Add notice row click handlers. A click calls `Notifier::dismiss(index)` for the clicked notice and notifies the root. Keep action text display-only for V1.
    4. Add tests for palette click, history click, task row select, cancel label cancel, favorite-file click, backdrop close for each overlay, inside click no close, notice dismiss, and keyboard/pointer parity.
  - Done when: Overlay and notification tests pass and a click inside a panel never closes it.
