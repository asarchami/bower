# live-system: wave 1

Depends on: none
Delivers: `DiskSpace` + `Storage::disk_space`, real Linux `Local::{disk_space, free_space, mounts, watch}` with `Router`/`ElevatedRouter` delegation, UDisks2 background mount signal watcher `device::watch_mounts`, `Journal::load_with_limits`, and `ElevatedStorage::with_timeout`.
Shared interfaces: `design.md` Data and interfaces (`DiskSpace`, `Storage::disk_space`, `device::watch_mounts`, `Journal::load_with_limits`, `ElevatedStorage::with_timeout`).

- [x] W1-T1 Implement `DiskSpace`, `Local::{disk_space, free_space, mounts, watch}`, and `Router`/`ElevatedRouter` delegation | files: crates/bower-fs/Cargo.toml, Cargo.lock, crates/bower-fs/src/storage.rs, crates/bower-fs/src/local.rs, crates/bower-fs/src/router.rs, crates/bower-fs/src/lib.rs | test: cargo test -p bower-fs -- local router | commit: feat(fs): implement Local watch, mounts, and statvfs disk_space
  - Why: R-1, R-2, R-4, A-1, A-2, C-2, D-1, D-2
  - Context: Read `crates/bower-fs/Cargo.toml` (L14-25), `crates/bower-fs/src/storage.rs` (L47-95, L270-275), `crates/bower-fs/src/local.rs` (L238-251), and `crates/bower-fs/src/router.rs` (L234-244 `ElevatedRouter`, L357-367 `Router`). Root `Cargo.toml` already pins `notify = "9"` and `nix = { version = "0.32", features = ["user", "fs"] }`.
  - Steps:
    1. Add `notify.workspace = true` to `crates/bower-fs/Cargo.toml` (updating `Cargo.lock` with zero new crates).
    2. In `crates/bower-fs/src/storage.rs`, add `#[derive(Clone, Copy, Debug, PartialEq, Eq)] pub struct DiskSpace { pub free: u64, pub total: u64 }` and default trait method `fn disk_space(&self, _at: &Location) -> Result<Option<DiskSpace>> { Ok(None) }` on `Storage`; re-export `DiskSpace` from `crates/bower-fs/src/lib.rs`.
    3. Explicitly override `disk_space` in `Router` (`self.backend(&at.scheme).disk_space(at)`) and `ElevatedRouter` (`self.base.disk_space(at)`) in `crates/bower-fs/src/router.rs` so the default `Ok(None)` never swallows local disk space.
    4. In `crates/bower-fs/src/local.rs`:
       - Implement `Local::disk_space` using `nix::sys::statvfs::statvfs(&at.path)` (`free = (stat.blocks_available() as u64).saturating_mul(stat.fragment_size() as u64)`, `total = (stat.blocks() as u64).saturating_mul(stat.fragment_size() as u64)`), and implement `Local::free_space` returning `self.disk_space(at).map(|opt| opt.map(|s| s.free))`.
       - Implement `parse_mounts(text: &str) -> Vec<Mount>` + `Local::mounts` reading `/proc/self/mounts`, unescaping `\040`/`\011`/`\012`/`\134` in mount paths, filtering out pseudo-filesystems (`proc`, `sysfs`, `tmpfs`, `devtmpfs`, `cgroup`, `cgroup2`, `overlay`, `squashfs`, `devpts`, `mqueue`, `hugetlbfs`, `fuse.portal`, `autofs`, `tracefs`, `securityfs`, `pstore`, `efivarfs`, `bpf`, `debugfs`, `ramfs`, `rpc_pipefs`, `fusectl`, `configfs`, `binfmt_misc`, `nsfs`), deduplicating mount points, and populating `Mount { at, name, free }` (with `name` from the mount point's basename or `"/"` for root).
       - Implement `Local::watch(&self, at: &Location, sink: WatchSink) -> Result<WatcherHandle>` using `notify::recommended_watcher` in `RecursiveMode::NonRecursive`, mapping create/modify/remove/rename events to `WatchEvent::Changed(at.clone())`, `Rescan` flag to `WatchEvent::Rescan`, and watch errors to `WatchEvent::Lost`. Return `WatcherHandle::new(watcher)`.
    5. Add unit tests in `local.rs` and `router.rs` covering `disk_space`/`free_space` on a tempdir, `parse_mounts` (filtering pseudo-fs, escaped spaces, deduplication), `Local::watch` receiving `WatchEvent::Changed` when a file is created in a watched tempdir, and `Router::disk_space` delegation.
  - Done when: `cargo test -p bower-fs -- local router` passes with all new watch, mounts, and disk_space tests green.
  - Watch: Do NOT rely on `Storage::disk_space`'s default method in `Router` or `ElevatedRouter` — both must explicitly delegate.

- [x] W1-T2 Add UDisks2 background mount signal listener `device::watch_mounts` | files: crates/bower-fs/src/device.rs | test: cargo test -p bower-fs -- device | commit: feat(fs): add UDisks2 background mount signal watcher
  - Why: R-2, N-2, D-2
  - Context: Read `crates/bower-fs/src/device.rs` (L18-80). `zbus` 5.19 is already in `crates/bower-fs/Cargo.toml`. `InterfacesAdded` and `InterfacesRemoved` fire on `/org/freedesktop/UDisks2` (`org.freedesktop.DBus.ObjectManager`), while `PropertiesChanged` fires on child paths (`/org/freedesktop/UDisks2/block_devices/*`).
  - Steps:
    1. In `crates/bower-fs/src/device.rs`, add `pub fn watch_mounts(sink: impl Fn() + Send + Sync + 'static) -> Result<WatcherHandle>`:
       - Connect with `system_connection()` (keeping `CALL_TIMEOUT`) and verify UDisks2 is available via `org.freedesktop.DBus.NameHasOwner("org.freedesktop.UDisks2")` (returning `Err(ErrorKind::NotSupported)` if false or bus unavailable).
       - Build a `zbus::MatchRule` for `Type::Signal`, `path_namespace("/org/freedesktop/UDisks2")`, and `sender(UDISKS2_SERVICE)`, and create a `zbus::blocking::MessageIterator::for_match_rule(rule, &conn, None)`.
       - Spawn a background thread (`"bower-udisks-watch"`) iterating `MessageIterator`: when interface/member matches `ObjectManager::{InterfacesAdded, InterfacesRemoved}` or `Properties::PropertiesChanged`, call `sink()`.
       - Wrap `(Option<zbus::blocking::Connection>, Option<std::thread::JoinHandle<()>>)` in a guard struct whose `Drop` calls `conn.close()` FIRST and then `thread.join()`, returned inside `WatcherHandle::new(guard)`.
    2. Add a pure helper `is_mount_signal(interface: Option<&str>, member: Option<&str>) -> bool` and unit tests covering `InterfacesAdded`, `InterfacesRemoved`, `PropertiesChanged`, and unrelated signals.
  - Done when: `cargo test -p bower-fs -- device` passes cleanly.
  - Watch: NEVER call `conn.graceful_shutdown()` in `Drop` — it deadlocks while the background thread still holds `MessageIterator`. Call `conn.close()` first to wake `iter.next()`, then `thread.join()`.

- [x] W1-T3 Add `Journal::load_with_limits` and `ElevatedStorage::with_timeout` | files: crates/bower-fs/src/undo.rs, crates/bower-fs/src/elevated.rs | test: cargo test -p bower-fs -- undo elevated | commit: feat(fs): add parameterized journal limits and elevated timeout constructor
  - Why: R-6
  - Context: Read `crates/bower-fs/src/undo.rs` (L26-30, L240-264, L416-431) and `crates/bower-fs/src/elevated.rs` (L37, L379-400).
  - Steps:
    1. In `crates/bower-fs/src/undo.rs`, add `pub fn load_with_limits(state_home: Option<PathBuf>, max_records: usize, max_age_days: u64) -> Result<Journal>` and pass `max_records` / `max_age_days` into `keep_recent` using saturating `i64` arithmetic (`i64::try_from(max_age_days).unwrap_or(i64::MAX).saturating_mul(SECONDS_PER_DAY)`). Keep `Journal::load(state_home)` delegating to `load_with_limits(state_home, KEEP_RECORDS, MAX_AGE_DAYS as u64)`.
    2. Add unit tests in `undo.rs` proving `load_with_limits` trims to a custom `max_records` (e.g., 3) and handles `max_age_days = u64::MAX` without overflow.
    3. In `crates/bower-fs/src/elevated.rs`, add `pub fn with_timeout(timeout: Option<Duration>) -> Self` resolving `PKEXEC` and `current_exe()` (identical to `ElevatedStorage::new()`) and delegating to `Self::with_pkexec`, and make `ElevatedStorage::new()` delegate to `Self::with_timeout(Some(Duration::from_secs(DEFAULT_TIMEOUT_SECS)))`.
    4. Add a unit test in `elevated.rs` verifying `ElevatedStorage::with_timeout(None)` and `with_timeout(Some(Duration::from_secs(5)))` set the expected timeout without panicking.
  - Done when: `cargo test -p bower-fs -- undo elevated` passes cleanly.

## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| W1-T1 | Recorded `rust.panic` on `disk_space_and_free_space_report_a_local_directory`, `parse_mounts_skips_pseudo_file_systems_and_unescapes_paths`, and `watch_reports_a_created_file_in_a_watched_directory` in `crates/bower-fs/src/local.rs`. | These are test-only panic-shaped calls. Existing repository tests use `expect` and `unwrap`; the tests pass with the gate. |
| W1-T1 | Recorded `rust.panic` on `a_router_delegates_disk_space_to_the_local_backend` and `an_elevated_router_delegates_disk_space_to_the_base_router` in `crates/bower-fs/src/router.rs`. | These are test-only panic-shaped calls that match the repository test style. |
| W1-T2 | Recorded `rust.panic` on the new signal filter tests in `crates/bower-fs/src/device.rs`. | These are test-only panic-shaped calls that match the repository test style. |
| W1-T3 | Recorded `rust.panic` on `a_custom_limit_keeps_the_last_three_records` and `the_largest_age_limit_keeps_an_old_record` in `crates/bower-fs/src/undo.rs`. | These are test-only panic-shaped calls that match the repository test style. |
