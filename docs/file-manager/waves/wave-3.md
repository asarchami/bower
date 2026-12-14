# file-manager: wave 3

Depends on: W2
Delivers: `preview:open` on `l` and `Right`, `pane:enter` on `Enter`, one oxeye child, and no `preview:toggle` command.
Shared interfaces: `ProcessSpec` with `SpawnMode`, `preview:open`, and the archive route from design "Route the open and preview keys".

- [x] W3-T1 Add `preview:open` and route the keys | files: `crates/bower-core/src/{process,preview,catalog,commands}.rs` | test: `cargo test -p bower-core preview` | commit: `feat(core): route the preview and enter keys`
  - Why: R-97, R-98, R-100, R-101, R-121, D-80, D-103
  - Context: `ProcessSpec` and `spawn` in `process.rs`, `pane:enter` in `commands.rs`, the catalog rows, design "Route the open and preview keys".
  - Steps:
    1. Add `SpawnMode { Detached, Wait }` to `ProcessSpec` and default the existing calls to `Detached`.
    2. Add `preview:open` with `l` and `Right`. A directory enters it, and another file stores a `Wait` request for `preview.program --preview <path>`. The archive branch lands in W5-T2.
    3. Change `pane:enter` to `Enter` only. On an archive file submit an `Extract` plan. On another file keep the opener rule.
    4. Add the catalog rows and remove the `l` chord from `pane:enter`.
    5. Test a file, a directory, an archive extract, a disabled preview, and a missing program.
  - Done when: the command tests return the right plan or request for each kind, and the catalog holds no `preview:toggle`.
  - Watch: `preview.enabled` false gives a message. No archive path reaches oxeye as a file.

- [x] W3-T2 Keep one preview child | files: `crates/bower-ui/src/root.rs` | test: `cargo test -p bower-ui preview_child` | commit: `feat(ui): keep one preview child`
  - Why: R-99, R-101, AG-13, D-81
  - Context: the `open_request` handling in `root.rs`, design "Route the open and preview keys" and D-81.
  - Steps:
    1. On a `Wait` spec, start the child and keep it in `PreviewChild`.
    2. Reject a new request while the child runs, with a notification.
    3. Wait on the child on a worker, then clear the handle.
    4. Kill the child when the window exits.
    5. Test one child, a second rejection, and a missing program with a stub program on `PATH`.
  - Done when: one child starts, a second request is rejected, and the handle clears after exit.
  - Watch: The wait runs on a worker, not on the render thread. A missing program starts no child.

- [x] W3-T3 Remove the old preview key | files: `crates/bower-config/src/defaults.rs` | test: `cargo test -p bower-config` | commit: `docs(config): remove the preview toggle key`
  - Why: R-96, R-97, C-18, N-19
  - Context: the `[mgr]` table of `KEYMAP_TEXT`, the `preview:toggle` row, and the old keymap warning in the loader.
  - Steps:
    1. Remove `"C-p" = "preview:toggle"` from the default keymap text.
    2. Add `preview:open` to no text row. The catalog row holds `l` and `Right`.
    3. Test that the default keymap builds and that an old `C-p` entry warns once.
  - Done when: the config tests pass and the default keymap names no `preview:toggle`.
  - Watch: Do not remove the config `[preview]` table. W1-T4 owns its keys.

## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| W3-T1 | Added `preview: &PreviewRules` to `CmdCtx` and updated all 14 construction sites | `preview:open` reads `[preview]` from config, and the core layer holds no config handle |
| W3-T1 | `preview:open` lives in the `mgr` section and `section_of` sends it to `Section::Mgr` | `l` must fire from a focused pane (R-97), and the old `preview:toggle` row lived in `mgr` |
| W3-T1 | `Enter` on an archive extracts beside the archive, `/tmp/a.zip` gives `/tmp/a` | It is the default of the `[archive]` rule, and one helper holds the rule for W5-T2 |
| W3-T2 | `PreviewChild` holds the child in `Arc<Mutex<Option<Child>>>`, and one worker polls `try_wait` every 10 ms | A blocking `wait` would hold the mutex, and the window could not kill the child at exit (AG-13) |
| W3-T2 | `Drop for PreviewChild` kills and reaps the child | The drop of the `Root` entity is the one exit path of the window (AG-13) |
| W3-T3 | Extended the file set to `crates/bower-core/src/keymap.rs` and added a core test command | The unknown-id loader lives in core, so the config crate alone cannot prove C-18 |
| W3-T3 | The removed-id check runs before the registry lookup | The catalog still holds `file:copy`, `file:move`, and `file:delete` until W4-T2 |
