# file-picker: wave 1

Depends on: none
Delivers: The core picker contract, the shared file URI encoder, and the install script core.
Shared interfaces: design.md sections "Data and interfaces" and "Components".

- [x] W1-T1 Add core picker types and pure rules | files: crates/bower-core/src/picker.rs, crates/bower-core/src/lib.rs | test: `cargo test -p bower-core picker && cargo test -p bower-core layer` | commit: `feat(core): add picker request and filter models`
  - Why: R-226, R-227, R-235, R-238, C-44, C-49, A-107, A-113, A-114, A-115, D-221, D-229
  - Context: Read `design.md` sections "Data and interfaces" and "Edge cases and errors". Read `plan::keep_both_name` in `crates/bower-core/src/plan.rs`.
  - Steps:
    1. Add `picker.rs` with the constants and types from the design block.
    2. Add `filter_matches`, `mime_matches`, `initial_choice_value`, `valid_file_name`, and `unique_file_name`.
    3. Add the small MIME suffix table for common families. Support `type/*` wildcards. Treat an unknown type as `application/octet-stream`.
    4. Export the module from `lib.rs`.
    5. Add unit tests for glob case, MIME wildcards, combo and boolean defaults, bad names, suffix order, and caps.
  - Done when: Both test commands pass. The core crate keeps no file system call.
  - Watch: Reuse `keep_both_name` for `name (1).ext`. Add no MIME crate. Filters stay advisory.

- [x] W1-T2 Add shared byte path URI encoder | files: crates/bower-shared/src/uri.rs, crates/bower-core/src/register.rs, crates/bower-ui/src/native_drag.rs | test: `cargo test -p bower-shared uri && cargo test -p bower-core register && cargo test -p bower-ui native_drag` | commit: `feat(shared): add shared file uri encoder`
  - Why: R-226, R-227, AG-38, D-221
  - Context: Read `crates/bower-shared/src/uri.rs`, `crates/bower-core/src/register.rs`, and `crates/bower-ui/src/native_drag.rs`.
  - Steps:
    1. Add `percent_encode_path` and `file_uri` to the shared URI module.
    2. Replace the two private encoders in core and UI with the shared helper.
    3. Add byte tests for spaces, non-UTF-8 names, and the `file:///` path form.
  - Done when: The three test commands pass. One encoder serves the tree.
  - Watch: Keep `/` unescaped. Escape every other byte outside the unreserved set.

- [x] W1-T3 Add install script core and tests | files: scripts/install-file-picker.sh, crates/bower/tests/portal_install.rs | test: `cargo test -p bower portal_install && bash -n scripts/install-file-picker.sh` | commit: `feat(script): install portal backend files and config`
  - Why: R-230, C-48, AG-35, D-224, D-225
  - Context: Read `design.md` sections "Approach" steps 11 to 13 and "Data and interfaces". Read `install.sh` for the XDG fallback rule.
  - Steps:
    1. Add the script flags `--check`, `--install`, `--uninstall`, and `--no-restart`.
    2. Resolve the binary from `BOWER_BIN`, then `command -v bower`, then `$HOME/.local/bin/bower`. Fail with one message when no absolute path exists.
    3. Write the `.portal` file, the D-Bus service file, and the systemd user unit.
    4. Select the active user portal configuration: a desktop-specific file when present, else `portals.conf`. Edit only the FileChooser key and keep other lines and comments.
    5. Keep one backup per changed file. Make install idempotent. Make uninstall remove files and restore backups.
    6. Restart the portal unit unless `--no-restart` is present. Print rollback steps on a restart failure.
    7. Add tests with a temporary HOME and XDG tree and a fake `systemctl`.
  - Done when: Both test commands pass. Install reruns keep one copy and one key.
  - Watch: Never write global `/etc` files. Never set a global environment variable. Keep other portal keys and one backup.

