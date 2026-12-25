# live-system: tasks

**Progress:** 13/13 tasks across 6 waves

Waves land `bower-fs` live primitives first, then core state/MIME/UI surfaces in parallel, then command/status/portal wiring, then live `Root` + `main.rs` hot-reload/watchers, then off-UI-thread local `read_dir`, and finally the full workspace verification gate.

- [x] W1 3/3 [wave-1.md](waves/wave-1.md) `bower-fs` live primitives: `DiskSpace`, `Local::{disk_space, free_space, mounts, watch}`, UDisks2 `watch_mounts`, `Journal::load_with_limits`, and `ElevatedStorage::with_timeout`
- [x] W2 4/4 [wave-2.md](waves/wave-2.md) `RuntimeConfig`/`StatusInfo`/`sidebar::load_into` fix, `bower-fs::mime`, mount context menu + `Dispatcher::set_bindings`, and picker `RefreshPlaces`
- [x] W3 3/3 [wave-3.md](waves/wave-3.md) Core command config + `[opener]` MIME wiring, `StatusView` disk space/truncated badge, and `bower-portal` live mounts
- [x] W4 1/1 [wave-4.md](waves/wave-4.md) `Root` + `main.rs`/`session.rs` live wiring: `Reloader` hot-reload, debounced FS watch, UDisks2 sidebar refresh, `general.ratio`, and boot config
- [x] W5 1/1 [wave-5.md](waves/wave-5.md) Generalized off-UI-thread local/archive `read_dir` + `disk_space` fetch with stale-generation tests
- [x] W6 1/1 [wave-6.md](waves/wave-6.md) Full workspace verification gate and live desktop manual checklist
