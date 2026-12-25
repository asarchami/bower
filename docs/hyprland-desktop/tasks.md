# hyprland-desktop: tasks

**Progress:** 10/13 tasks across 5 waves

Waves land shared URI/FS helpers and independent crate fixes first, then consumer updates across disjoint crates, then live `ExternalEvent` wiring, then native Wayland external drag-and-drop, and finally the full workspace verification gate.

- [x] W1 5/5 [wave-1.md](waves/wave-1.md) Shared URI/FS helpers, clipboard MIME interop, `pkexec` stderr, `.desktop`/portal config split, and PID-scoped preview dir
- [x] W2 5/5 [wave-2.md](waves/wave-2.md) `$TERMINAL` auto-detect, portal `writable` + picker `app_id`/guard, CLI `--new-window`/`%U` + `user_dirs` + `Instance` acceptor, preview cleanup, and `native_drag` prep
- [ ] W3 0/1 [wave-3.md](waves/wave-3.md) Main `app_id`, `WAYLAND_DISPLAY` guard, unified `ExternalEvent` bridge, and idle-safe `Root` event handling + `activate_window()`
- [ ] W4 0/1 [wave-4.md](waves/wave-4.md) Native Wayland Drag-IN (`ExternalPaths`) and Drag-OUT (`external_drag_payload`) with headless GPUI pointer/drag tests
- [ ] W5 0/1 [wave-5.md](waves/wave-5.md) Full workspace verification gate, validation checks, and live Hyprland manual checklist
