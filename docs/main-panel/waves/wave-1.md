# main-panel: wave 1

Depends on: none
Delivers: `DetailsColumn`, `details_columns`, and `auto_hide_single_tab` in `bower-config`, plus XDG `.desktop` / `mimeapps.list` application discovery and launching in `bower-fs`.
Shared interfaces: `docs/main-panel/design.md` (`Data and interfaces`)

- [x] W1-T1 Add `DetailsColumn`, `details_columns`, and `auto_hide_single_tab` to `bower-config` | files: crates/bower-config/src/config.rs, crates/bower-config/src/defaults.rs, crates/bower-config/src/lib.rs | test: cargo test -p bower-config | commit: feat(config): add details_columns and auto_hide_single_tab
  - Why: R-3, R-10, AG-2, A-2, A-4
  - Steps:
    1. Add `DetailsColumn { Size, Modified, Permissions, Owner, Group, Type }` and `details_columns: Vec<DetailsColumn>` with default `[Size, Modified]`.
    2. Add `auto_hide_single_tab: bool` (default `false`) to `General` and `Default for General`.
    3. Update `defaults::CONFIG_TEXT` and add parsing/default tests.
  - Done when: `cargo test -p bower-config` passes.

- [x] W1-T2 Add XDG `.desktop` and `mimeapps.list` app discovery and launcher in `bower-fs` | files: crates/bower-fs/src/desktop_apps.rs, crates/bower-fs/src/lib.rs | test: cargo test -p bower-fs desktop_apps | commit: feat(fs): add XDG desktop application discovery and launcher for MIME types
  - Why: R-6, N-1, C-1
  - Steps:
    1. Create `crates/bower-fs/src/desktop_apps.rs` with `DesktopApp { id, name, exec }`, pure fixture-testable discovery, and XDG directory readers.
    2. Parse `.desktop` files and `mimeapps.list`, apply precedence, and expand `%f`/`%F`/`%u`/`%U`.
    3. Export the module and add fixture tests.
  - Done when: `cargo test -p bower-fs desktop_apps` passes.
