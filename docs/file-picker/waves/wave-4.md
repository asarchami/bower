# file-picker: wave 4

Depends on: W3, W1-T3
Delivers: The hidden binary modes, the diagnostic, the toolkit and directory helpers, and the README.
Shared interfaces: design.md sections "Data and interfaces", "Edge cases and errors", and "Wave order".

- [x] W4-T1 Add portal mode and diagnostic | files: crates/bower, crates/bower-portal | test: `cargo test -p bower portal` | commit: `feat(bower): add portal mode and diagnostic`
  - Files: `crates/bower/Cargo.toml`, `crates/bower/src/{cli.rs,main.rs,lib.rs}`, `crates/bower-portal/src/{boot.rs,check.rs,lib.rs}`, `crates/bower/tests/{portal_picker.rs,portal_check.rs}`
  - Why: R-225, R-228, R-232, N-46, N-47, C-47, D-220, D-233, D-235
  - Context: Read `design.md` sections "Approach" steps 4 and 16 and "Data and interfaces". Read `crates/bower/src/cli.rs`, `crates/bower/src/main.rs`, and `crates/bower/src/portal.rs`.
  - Steps:
    1. Add `bower-portal` as a dependency of `bower`.
    2. Add hidden `__portal` detection in `cli.rs` and `main.rs` before the regular parse, socket, and main window. Call the portal boot entry.
    3. Add `bower --portal-check`. Print active config path, install file paths, portal owner, active FileChooser backend, frontend version, unit state, session variables, and trace commands. Exit before the socket and window.
    4. Add the binary adapter for `Arc<dyn Storage>` and places with `xdg-user-dir`, `mounts`, `boot_places`, and `favorite_places`. Read theme and favorites through the binary adapter.
    5. Add tests for hidden dispatch and diagnostic output in a temporary XDG home.
  - Done when: Both test commands pass. `bower --portal-check` works with no window.
  - Watch: Keep one binary. Do not add a second binary target. Keep C-5 and initial D-17 for running app reads and writes.

- [x] W4-T2 Add toolkit and directory helpers and README | files: scripts/install-file-picker.sh, crates/bower/tests/portal_install.rs, README.md | test: `cargo test -p bower portal_install` | commit: `feat(install): add toolkit and directory helpers`
  - Why: R-230, R-231, R-232, R-233, C-48, AG-35, A-116, D-228, D-234
  - Context: Read `design.md` sections "Approach" steps 14 and 15 and "Edge cases and errors". Read `research.md` section 3 and `README.md` install and write-location sections.
  - Steps:
    1. Add `--route-toolkits` to write `environment.d/bower-portals.conf` with GTK and Qt lines and a backup. Print Firefox `about:config` steps.
    2. Add `--firefox-profile DIR` to write or update `DIR/user.js` with a backup. Do not scan profiles without this flag.
    3. Add `--default-files` to edit `mimeapps.list` around the existing default with a backup. Print the reversal command. Keep the `org.freedesktop.FileManager1` service unchanged.
    4. Extend uninstall to remove every written file and restore every backup. Extend tests for all routes, backup, rollback, and untouched keys.
    5. Update `README.md` with helper flags, written paths, diagnostic, and reversal commands.
  - Done when: The test command passes. `bash -n scripts/install-file-picker.sh` passes. Manual checks M-3 and M-5 cover live apps and reversal.
  - Watch: Never set global environment variables or `/etc` values. Keep existing MIME entries. Keep no profile change without the explicit flag.

## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| W4-T1 | Filtered Trash and inserted a Root row in the binary picker places. | `boot_places` keeps Trash for the main sidebar, while A-112 drops Trash and includes root for the picker. |
| W4-T1 | Fixed the W4 task lines' code-span and commit-subject format before implementation. | The original W4-T1 line had an unformatted commit subject and test field. |
| W4-T1 | Kept the W3 GPUI run loop, which exits after the last window closes. | D-Bus activation starts a new portal process for the next request; W3-T2 owned the window loop. |
| W4-T2 | Helper flags work alone or with `--install`; `--uninstall` needs the same `--firefox-profile DIR` to restore that profile file. | No profile is scanned without the explicit path, and the rollback command prints that path. |
