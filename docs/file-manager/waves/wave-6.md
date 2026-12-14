# file-manager: wave 6

Depends on: W5
Delivers: chmod, chown, touch, properties, checksums, folder size, devices, execute, copy text, and follow-link.
Shared interfaces: the `Storage` metadata calls, `PlanKind::Checksum`, `PlanKind::FolderSize`, and the properties overlay.

- [x] W6-T1 Add checksum, folder size, and UDisks2 | files: `crates/bower-fs/src/{checksum,size,device,lib}.rs`, `crates/bower-fs/Cargo.toml` | test: `cargo test -p bower-fs` | commit: `feat(fs): add checksum, size, and devices`
  - Why: R-116, R-117, R-126, D-89, D-114
  - Context: design "Add the operations", `Storage`, `walk`, and `zbus`.
  - Steps:
    1. Add `checksum.rs` with a SHA-256 stream and a progress sink.
    2. Add `size.rs` with a walk that does not follow symlinks.
    3. Add `device.rs` with UDisks2 mount, unmount, and eject calls. A missing service gives a message.
    4. Add `sha2` and `zbus` to `bower-fs`.
    5. Test known bytes, a known tree total, a symlink loop, and a missing UDisks2 service.
  - Done when: the three test groups pass and a mount point with no service changes nothing.
  - Watch: `eject` unmounts first. Do not add a helper mount path.

- [x] W6-T2 Add the metadata and operation commands | files: `crates/bower-core/src/{commands,catalog,plan,task,state,undo}.rs`, `Cargo.toml`, `crates/bower-core/Cargo.toml` | test: `cargo test -p bower-core metadata` | commit: `feat(core): add metadata and operation commands`
  - Why: R-113, R-114, R-117, R-119, R-120, R-126, R-127, R-137
  - Context: the command table, `PlanKind`, `dir_sizes`, and the journal record.
  - Steps:
    1. Add `nix` with the `user` feature to `bower-core`. Add `file:chmod`, `file:chown`, and `file:touch` with one input row each and the octal or symbolic parse.
    2. Add `file:properties`, `file:checksum`, and `file:folder-size`. Add `PlanKind::Checksum` and `PlanKind::FolderSize`.
    3. Add `file:copy-path`, `file:copy-name`, `file:copy-uri`, `pane:follow-link`, and `file:execute`. A copy-path with many marks writes one path per line, and copy-uri percent-encodes the path.
    4. Add `device:mount`, `device:unmount`, and `device:eject`.
    5. Record the old mode, owner, group, and times in the journal for undo. Add the task labels.
    6. Test a multi-mark properties view, a checksum, a folder size, a link target, and an execute refusal.
  - Done when: the metadata tests pass and every new command has a default chord.
  - Watch: The item list is the mark set. Execute runs only a regular file with the execute bit.

- [x] W6-T3 Draw the properties and checksum overlays | files: `crates/bower-ui/src/{root,properties,lib}.rs` | test: `cargo test -p bower-ui properties` | commit: `feat(ui): add the properties and checksum overlays`
  - Why: R-114, R-117, R-143
  - Context: the overlay model, the palette row, and design "Data and interfaces".
  - Steps:
    1. Add `properties.rs` with one row per marked entry, a cap of 20, and a count of the rest.
    2. Add the checksum overlay with a copy action.
    3. Add `Overlay::Properties` and `Overlay::Checksum` to the model and the key walk.
    4. Test one entry, 25 marks, a checksum row, and `Esc`.
  - Done when: both overlays draw and `Esc` returns to the pane.
  - Watch: Owner and group names resolve for display only. No file call runs on the render thread.

## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| W6-T1 | The folder size sums non-directory entries and counts a symlink without entering it | A symlink loop cannot recur (R-126) |
| W6-T1 | The missing UDisks2 test uses a test-only `mount_at` with an unreachable bus address | A global environment change would race with `tempfile` |
| W6-T2 | `atime_ns` copies `mtime_ns` | `Storage::stat` carries no access time |
| W6-T2 | `state.dir_sizes` is a `HashMap<Location, u64>` | `Location` has no `Ord`, and `bower-shared` is outside the task |
| W6-T2 | The parent added the two `PlanKind` labels in `bower-ui/src/tasks.rs` and the palette count | The worker could not edit `bower-ui`, and the workspace must build |
| W6-T2 | `file:execute` accepts one item and refuses a root-mode pane | A root program is the largest privilege risk (D-95, R-139) |
| W6-T3 | The checksum overlay opens on a non-empty `state.checksums` list | The core state holds no checksum flag, and `Esc` clears the list |
| W6-T3 | The properties rows show the numeric owner and group id when no name table is present | The view makes no lookup on the render thread, and R-114 asks for the owner and group |
| W6-T3 | The copy key of the checksum overlay is `y` | No design row names another key |
