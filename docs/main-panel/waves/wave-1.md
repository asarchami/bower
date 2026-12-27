# main-panel: wave 1

Depends on: none
Delivers: `ViewMode`, `DetailsColumn`, and `auto_hide_single_tab` in `bower-config`, plus XDG `.desktop` / `mimeapps.list` application discovery and launching in `bower-fs`.
Shared interfaces: `docs/main-panel/design.md` (`Data and interfaces`)

- [ ] W1-T1 Add `ViewMode`, `DetailsColumn`, and `auto_hide_single_tab` to `bower-config` | files: crates/bower-config/src/config.rs, crates/bower-config/src/defaults.rs, crates/bower-config/src/lib.rs | test: cargo test -p bower-config | commit: feat(config): add view_mode, details_columns, and auto_hide_single_tab
  - Why: R-2, R-3, R-10, AG-2, A-2, A-3, A-4
  - Context: Read `crates/bower-config/src/config.rs` (`SortName` L42–53, `LineMode` L56–69, `General` L102–152, test `the_default_text_parses_to_the_default_value` L503–506) and `crates/bower-config/src/defaults.rs` (`CONFIG_TEXT` L15–29).
  - Steps:
    1. In `config.rs`, add `#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)] #[serde(rename_all = "kebab-case")] pub enum ViewMode { Icons, #[default] Details, Columns }` and `pub enum DetailsColumn { Size, Modified, Permissions, Owner, Group, Type }`.
    2. Add `view_mode: ViewMode` (default `Details`), `details_columns: Vec<DetailsColumn>` (default `[Size, Modified]`), and `auto_hide_single_tab: bool` (default `false`) to `General` and `Default for General`.
    3. Update `defaults::CONFIG_TEXT` `[general]` with `view_mode = "details"`, `details_columns = ["size", "modified"]`, and `auto_hide_single_tab = false` so `the_default_text_parses_to_the_default_value` stays exact.
    4. Re-export `ViewMode` and `DetailsColumn` from `crates/bower-config/src/lib.rs` and add unit tests for parsing all variants and rejecting unknown values.
  - Done when: `cargo test -p bower-config` passes.
  - Watch: `General` uses `#[serde(default, deny_unknown_fields)]`, and `config.rs:503` asserts `Config::from_text(..., defaults::CONFIG_TEXT) == Config::default()`.

- [ ] W1-T2 Add XDG `.desktop` and `mimeapps.list` app discovery and launcher in `bower-fs` | files: crates/bower-fs/src/desktop_apps.rs, crates/bower-fs/src/lib.rs | test: cargo test -p bower-fs desktop_apps | commit: feat(fs): add XDG desktop application discovery and launcher for MIME types
  - Why: R-6, N-1, C-1, D-3
  - Context: Read `crates/bower-fs/src/mime.rs` (`detect_mime`) and `docs/main-panel/design.md` (`Approach` step 2, `Data and interfaces`).
  - Steps:
    1. Create `crates/bower-fs/src/desktop_apps.rs` with `pub struct DesktopApp { pub id: String, pub name: String, pub exec: String }` and pure fixture-testable `apps_for_mime_in(mime: &str, app_dirs: &[PathBuf], mimeapps_paths: &[PathBuf]) -> Vec<DesktopApp>`, plus `apps_for_mime(mime: &str) -> Vec<DesktopApp>` reading XDG data/config dirs.
    2. Parse `[Desktop Entry]` (`Name=`, `Exec=`, `MimeType=`, skipping `NoDisplay=true` / `Hidden=true`), apply `mimeapps.list` (`[Default Applications]` first, `[Added Associations]`, excluding `[Removed Associations]`), deduplicate by desktop id, and match exact MIME + wildcard `type/*`.
    3. Add `expand_exec(exec: &str, path: &Path) -> Vec<String>` expanding `%f`/`%F`/`%u`/`%U` (stripping other `%` field codes like `%i`/`%c`/`%k`) and `launch_desktop_app(app: &DesktopApp, path: &Path) -> Result<()>` spawning detached without blocking.
    4. Export `desktop_apps` types/functions from `crates/bower-fs/src/lib.rs` and add unit tests using `tempfile::tempdir()` fixtures.
  - Done when: `cargo test -p bower-fs desktop_apps` passes.
  - Watch: Handle quoted args in `Exec=` cleanly and never block the caller thread waiting on the launched GUI app.
