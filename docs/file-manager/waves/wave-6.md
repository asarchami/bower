# file-manager: wave 6

Depends on: W5
Delivers: chmod, chown, touch, properties, checksums, folder size, devices, execute, copy text, and follow-link.
Shared interfaces: the `Storage` metadata calls, `PlanKind::Checksum`, `PlanKind::FolderSize`, and the properties overlay.

- [ ] W6-T1 Add checksum, folder size, and UDisks2 | files: `crates/bower-fs/src/{checksum,size,device,lib}.rs`, `crates/bower-fs/Cargo.toml` | test: `cargo test -p bower-fs` | commit: `feat(fs): add checksum, size, and devices`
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

- [ ] W6-T2 Add the metadata and operation commands | files: `crates/bower-core/src/{commands,catalog,plan,task,state,undo}.rs`, `Cargo.toml`, `crates/bower-core/Cargo.toml` | test: `cargo test -p bower-core metadata` | commit: `feat(core): add metadata and operation commands`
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

- [ ] W6-T3 Draw the properties and checksum overlays | files: `crates/bower-ui/src/{root,properties,lib}.rs` | test: `cargo test -p bower-ui properties` | commit: `feat(ui): add the properties and checksum overlays`
  - Why: R-114, R-117, R-143
  - Context: the overlay model, the palette row, and design "Data and interfaces".
  - Steps:
    1. Add `properties.rs` with one row per marked entry, a cap of 20, and a count of the rest.
    2. Add the checksum overlay with a copy action.
    3. Add `Overlay::Properties` and `Overlay::Checksum` to the model and the key walk.
    4. Test one entry, 25 marks, a checksum row, and `Esc`.
  - Done when: both overlays draw and `Esc` returns to the pane.
  - Watch: Owner and group names resolve for display only. No file call runs on the render thread.

