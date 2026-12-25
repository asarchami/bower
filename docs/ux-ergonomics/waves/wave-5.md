# ux-ergonomics: wave 5

Depends on: W4
Delivers: Visual conflict-resolution modal (`Overlay::Conflict` with source vs target metadata, clickable buttons, hotkeys, and `Apply to all`) and dual-mode Bulk Rename modal (`Overlay::BulkRename` wiring `RenameForm` transforms + async Wayland GUI/terminal `$EDITOR` launch).
Shared interfaces: W2 (`Outcome::Conflict`, `ConflictPrompt`, `ConflictChoice`, `editor_rename`), W3 (`RenameForm` transforms).

- [ ] W5-T1 Wire visual `Overlay::Conflict` modal and dual-mode `Overlay::BulkRename` (`RenameForm` + `$EDITOR`) | files: crates/bower-ui/src/root/mod.rs, crates/bower-ui/src/root/commands.rs, crates/bower-ui/src/root/drag.rs, crates/bower-ui/src/root/overlay.rs, crates/bower-ui/src/root/keys.rs, crates/bower-ui/src/root/events.rs, crates/bower-ui/src/root/bulk_rename.rs, crates/bower-ui/src/root/tests/modals.rs | test: cargo test -p bower-ui -- modals drag && cargo test -p bower-ui --test theme | commit: feat(ui): add visual conflict-resolution modal and dual-mode bulk rename
  - Why: R-6, R-7, N-2, N-3, A-3, A-7, A-8, AG-1, D-3
  - Context: Read `crates/bower-ui/src/root/{mod,commands,drag,overlay,keys,events}.rs`, `crates/bower-ui/src/rename.rs`, and `crates/bower-core/src/editor_rename.rs`. Reuse existing `KNOWN_SURFACES` (`"overlay"`, `"input"`, `"pane"`) and `const` dimensions (`tests/theme.rs`).
  - Steps:
    1. **Visual Conflict Modal (`Overlay::Conflict`)**:
       - Add `conflict: Option<ConflictModalState>` (`prompt: ConflictPrompt`, `origin: CommandId`, `apply_all: bool`) on `Root` and `Overlay::Conflict` variant in `overlay.rs` + `keys.rs`.
       - In `commands.rs:apply_outcome` (`Outcome::Conflict(prompt)`) and `drag.rs:start_drag_conflict`, open `Overlay::Conflict` instead of plain-text `Overlay::Input`.
       - Render source vs target filename, size (`size_label`), and modified time (`stamp_label`), remaining count, clickable `Apply to all` toggle (`a`), and clickable `Replace` (`r`), `Keep Both` (`k`), `Skip` (`s`), `Cancel` (`Esc`) buttons with hover states (`N-3`).
       - Submitting a choice re-invokes the originating command (or drag drop) with the structured policy (`replace`/`keep-both`/`skip` + `:all` when `apply_all` is set).
    2. **Bulk Rename Modal (`Overlay::BulkRename` + `$EDITOR` worker in `root/bulk_rename.rs`)**:
       - Wire `file:bulk-rename` (and multi-mark `file:rename`) to open `Overlay::BulkRename` backed by `RenameForm` with inline row editing, find/replace (literal/regex), template counter (`{n}`, `{stem}`, `{ext}`), live `old -> new` preview, collision warning, and clickable `Apply`, `Open in $EDITOR`, and `Cancel` buttons with hover states.
       - Wire `file:editor-rename` (and the `Open in $EDITOR` button): write the selected filenames into a PID-scoped temp manifest via `self.storage.write` (`C-2`, zero `std::fs`), build the launch spec via `bower_core::editor_rename::editor_launch_spec` (GUI wait flags vs `resolve_terminal` wrapper, `A-7`), wait for editor exit on a background thread (`N-2`), read back the edited manifest via `storage.read_prefix` / `read_dir`, send `ExternalEvent::EditorRenameReady(Result<Plan, String>)` to `Root`, submit the undoable `Plan` (or show error notice on line mismatch / collision, `AG-1`), and remove the temp manifest.
    3. Add headless GPUI & pointer tests in `crates/bower-ui/src/root/tests/modals.rs` covering:
       - `Overlay::Conflict` rendering source vs target metadata, toggling `Apply to all` by click & key, and clicking `Replace`/`Keep Both`/`Skip`/`Cancel`.
       - `Overlay::BulkRename` live preview, template counter, collision block, and applying a rename plan via click.
       - `$EDITOR` bulk rename completion via `ExternalEvent::EditorRenameReady` submitting a cycle-safe plan and rejecting mismatched line counts.
  - Done when: `cargo test -p bower-ui -- modals drag` and `cargo test -p bower-ui --test theme` pass cleanly.
  - Watch: Do NOT call `window.activate_window()` when `EditorRenameReady` fails; clean up the temp manifest on both success and failure.
