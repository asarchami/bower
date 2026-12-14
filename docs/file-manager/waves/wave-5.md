# file-manager: wave 5

Depends on: W4
Delivers: A read-only archive backend, navigation inside `zip`, `tar`, and `tar.gz`, copy out, and archive preview and open.
Shared interfaces: `Scheme::Archive`, `ArchiveStorage`, `Router`, and the `archive:browse` route from design "Add the archive backend".

- [ ] W5-T1 Build the read-only archive backend | files: `crates/bower-fs/src/{archive,router,lib}.rs`, `crates/bower-fs/Cargo.toml`, `crates/bower/src/main.rs` | test: `cargo test -p bower-fs archive && cargo check -p bower` | commit: `feat(fs): read archives as a storage backend`
  - Why: R-121 to R-125, R-138, AG-16, D-90, D-102
  - Context: `archive.rs`, `Location`, `Scheme::Archive`, and the `Storage` trait. Design "Add the archive backend".
  - Steps:
    1. Add `ArchiveStorage`. Implement `read_dir`, `stat`, `read_prefix`, and `read`. Return `NotSupported` for every write call.
    2. Build one entry tree per archive open. Reject a `..` or an absolute name.
    3. Add `Router` with `Local` and `ArchiveStorage`. Leave the elevated slot for W7. Stream a cross-scheme `copy`.
    4. Construct `Router` at boot in place of `Local::new()`. Map `zip`, `tar`, and `tar.gz`. A damaged archive gives `ErrorKind::Parse`.
    5. Test a listing, a nested directory, a read, a path escape, a damaged file, and a copy out.
  - Done when: the archive tests pass and no write call changes an archive.
  - Watch: One level only. A nested archive is a file. A symlink entry is not followed.

- [ ] W5-T2 Route archive navigation and the archive commands | files: `crates/bower-core/src/{commands,catalog,preview,plan,task}.rs` | test: `cargo test -p bower-core archive` | commit: `feat(core): navigate archives`
  - Why: R-97, R-98, R-121, R-122, R-123, R-124, R-125, R-138, N-22, D-103, D-120
  - Context: `pane:enter`, `pane:parent`, `archive:browse`, `preview:open`, and the plan builder.
  - Steps:
    1. Add `archive:browse` with `,b`. It enters the cursor archive at its root. Reject a nested archive with a message.
    2. Add the archive branch to `preview:open`. Keep `pane:enter` extracting it. Make `pane:parent` at an archive root return to the container file in its folder.
    3. Build an archive open or preview request with a runtime temp path and the `archive_max_bytes` cap.
    4. Start `app:shell` and `app:terminal` in the container folder.
    5. Reject paste, create, rename, trash, cut, chmod, chown, touch, compress, extract, open-with, copy-uri, recursive find, and execute with a message.
    6. Test the root, a directory, the parent rule, a rejected write, the shell folder, and an entry over the cap.
  - Done when: the archive command tests pass and every write command returns a message.
  - Watch: The archive backend is read only. Do not special-case a write in the view.

- [ ] W5-T3 Show the archive path in the chrome | files: `crates/bower-ui/src/{root,status,tabbar,dropzone,native_drag}.rs` | test: `cargo test -p bower-ui archive` | commit: `feat(ui): name the archive path`
  - Why: R-124, R-125, R-135
  - Context: the tab title, the pane header, `StatusInfo`, and the status bar.
  - Steps:
    1. Add the archive name and the inner path to the tab title.
    2. Add the same path to the status bar.
    3. Read the path from the pane location, not from a second cache.
    4. Consume the archive preview temp path, remove it when the preview exits, and clean the rest on start.
    5. Reject a drop into an archive pane and a native drag out of an archive. An in-window drag copies out.
    6. Test a tab title, a status row, the temp cleanup, and both drag rejects.
  - Done when: both strings name the archive and the inner path, and the temp is gone after the preview exits.
  - Watch: The path form comes from `Location` display. Do not build a second string in the view.

- [ ] W5-T4 Add archive fixtures and the large archive gate | files: `crates/bower-fs/tests/archive.rs`, `crates/bower-core/tests/archive.rs` | test: `cargo test -p bower-fs -p bower-core archive` | commit: `test(archive): add fixtures and gates`
  - Why: N-20, N-22, R-121 to R-124
  - Context: the temp-dir fixtures, the archive writer in `archive.rs`, and the 10 000 entry gate.
  - Steps:
    1. Add a `zip`, a `tar`, and a `tar.gz` fixture with a directory, a file, and a symlink.
    2. Add a 10 000 entry archive and time the root listing.
    3. Add a damaged archive and an entry over the preview cap.
    4. Assert the copy-out bytes and the no-write rule.
  - Done when: the fixtures pass and the 10 000 entry listing is under 500 ms.
  - Watch: Keep the fixtures small on disk. Generate the large archive at test time.

