# persistence: wave 2

Depends on: W1
Delivers: The binary file adapter, the UI persistence seam, and the documented write locations.
Shared interfaces: `design.md` Data and interfaces.

- [x] W2-T1 Add favorites and persist modules to the binary crate | files: crates/bower/src/favorites.rs, crates/bower/src/persist.rs, crates/bower/src/session.rs, crates/bower/src/lib.rs | test: `cargo test -p bower favorites` and `cargo test -p bower session` | commit: `feat(bower): persist favorites and session atomically`
  - Why: R-152 to R-155, R-157, N-30, D-143
  - Context: Read `design.md` Approach steps 2 to 5 and 9. Read `crates/bower/src/session.rs::save` and `crates/bower/src/atomic.rs`.
  - Steps:
    1. Add `favorites_path(data_home)` as `<base>/bower/favorites.toml`. Add `load_or_migrate(path, legacy)` and `save_rows(path, rows, home)`. Log one line on a bad file or a failed migration write. Keep imported rows in memory when the migration write fails.
    2. Shorten a path under `home` to `~/...` on save. Expand no path here because `favorite_places` owns expansion.
    3. Change `session::save` to call `write_atomic`. Keep `session_path`, `load`, `from_state`, and `to_state` behavior.
    4. Add `DiskPersist { session_path, favorites_path, home }` with `impl Persist for DiskPersist`. Print one line on a write error.
    5. Add tests for path resolution, migration, a bad file, home shortening, and atomic session save.
  - Done when: The tests prove load, migration, save, missing-file defaults, and one-line error reporting.

- [x] W2-T2 Add the `Persist` seam to the root view | files: crates/bower-ui/src/root/mod.rs, crates/bower-ui/src/root/render.rs, crates/bower-ui/src/root/commands.rs, crates/bower-ui/src/root/tests/mod.rs, crates/bower-ui/src/root/tests/persistence.rs | test: `cargo test -p bower-ui persistence` | commit: `feat(ui): save session and favorites through a persist hook`
  - Why: R-152, R-155, N-31, D-149, D-150, D-151
  - Context: Read `design.md` Approach step 5 and Components. Read `crates/bower-ui/src/root/mod.rs` for `WindowHandles` and `Root`, `render.rs::prepare_frame`, and `commands.rs::apply_outcome`.
  - Steps:
    1. Add `pub trait Persist: Send + Sync { fn session(&self, state: &AppState); fn favorites(&self, rows: &[(String, String)]); }`. Add `pub persist: Arc<dyn Persist>` and `pub session_restore: bool` to `WindowHandles`. Add a `session_saved: bool` field to `Root`.
    2. Add a no-op test implementation to `tests/mod.rs`. Update every `WindowHandles` test literal.
    3. In `apply_outcome`, after a handled `sidebar:favorite-add`, `sidebar:favorite-remove`, `sidebar:favorite-rename`, `sidebar:favorite-move-up`, or `sidebar:favorite-move-down`, call `persist.favorites(&favorite_rows(&state.sidebar))`.
    4. In `prepare_frame`, when `quit_requested` is true and `save_session_enabled` is true and `session_saved` is false, call `persist.session(&self.state)` and set the flag. Call the same helper from `Drop`.
    5. Add recording tests for a favorite command, a rejected favorite command, quit, drop after quit, and `restore=false`.
  - Done when: The UI tests record exactly one session save and no favorite save after a rejected command.

- [x] W2-T3 Document the artifact locations | files: README.md | test: `rg -n "XDG_DATA_HOME|favorites.toml|session.toml" README.md` | commit: `docs(readme): list bower write locations`
  - Why: R-158, C-29
  - Context: Read `README.md` sections Config files and the write-location paragraph.
  - Steps:
    1. Remove the `[favorites]` example from the `config.toml` section.
    2. Name the config, data, state, runtime, trash, and applications paths. Include `$XDG_DATA_HOME/bower/favorites.toml` and `$XDG_STATE_HOME/bower/session.toml`.
  - Done when: The `rg` command finds all three names and the README lists all write locations.
