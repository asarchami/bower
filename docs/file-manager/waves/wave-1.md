# file-manager: wave 1

Depends on: none
Delivers: The shared types, the new storage calls, the journal, the config, the palette interface, and a Wayland-only build.
Shared interfaces: design sections "Data and interfaces", "Dependencies", and "Wave order". Decisions A-18, D-84, D-99, D-117, D-126, D-129, and D-131.

- [x] W1-T1 Add `uid`, `gid`, and `Scheme::Archive` | files: `crates/bower-shared/src/{entry,location,lib}.rs`, `crates/bower-fs/src/testing.rs`, and every `Entry {` literal or `Scheme` match outside `crates/bower-fs/src/local.rs` | test: `cargo test -p bower-shared && cargo test --workspace --no-run` | commit: `feat(shared): add owner ids and the archive scheme`
  - Why: R-113, R-114, R-121, R-125
  - Context: `Entry` in `crates/bower-shared/src/entry.rs`, `Scheme` and `Location` display in `location.rs`, design "Data and interfaces".
  - Steps:
    1. Add `uid: u32` and `gid: u32` after `perms`.
    2. Add `Scheme::Archive { container: PathBuf }` and its display as `archive:<container>:<path>`.
    3. Give each test literal and fixture the owner `0` and keep the existing name and kind.
    4. Add a unit test for an archive display and for an `Entry` with owner ids.
  - Done when: `cargo check --workspace` passes and the two new tests pass.
  - Watch: `Scheme` is `Hash` and `Eq`. `PathBuf` keeps both. Do not add serde yet.

- [x] W1-T2 Add the storage calls for mode, owner, time, and trash | files: `crates/bower-fs/src/{storage,local}.rs`, `crates/bower-core/src/{task,commands}.rs` | test: `cargo test -p bower-fs && cargo test --workspace --no-run` | commit: `feat(fs): add metadata and trash calls`
  - Why: R-113, R-115, R-141
  - Context: the `Storage` trait in `storage.rs`, `Local` in `local.rs`, design "Data and interfaces".
  - Steps:
    1. Set the owner fields in the two `local.rs` `Entry` literals from the metadata.
    2. Add `set_perms`, `set_owner`, `set_times`, `trash_items`, `restore_trash`, and `empty_trash` with a default `ErrorKind::NotSupported` body.
    3. Implement them in `Local`. Use `std::os::unix::fs::chown`, `lchown` for a symlink, `std::fs::FileTimes` for the times, and the `trash` crate list and restore calls.
    4. Add a `TrashItem { path, original }` type next to `Mount`.
    5. Remove `Storage::scheme` and its overrides in `Local`, `task.rs`, and `commands.rs`.
    6. Cover a mode change, a time change, and a trash round trip on a temp directory.
  - Done when: the new `bower-fs` tests pass and no existing test changes its result.
  - Watch: `chown` on a symlink must use `lchown`. A restore across a mount returns the crate's error unchanged.

- [x] W1-T3 Build the undo journal | files: `crates/bower-fs/src/{undo,lib}.rs`, `Cargo.toml`, `crates/bower-fs/Cargo.toml` | test: `cargo test -p bower-fs undo` | commit: `feat(fs): add the undo journal`
  - Why: R-128, R-129, R-137, R-140, R-141, R-142
  - Context: design "Add the undo journal", the `JournalRecord`, `JournalItem`, `WireLocation`, and `OldMeta` types, D-84, D-99, D-100, D-116, D-117.
  - Steps:
    1. Add `postcard` to the workspace and to `bower-fs`. `serde` is already a workspace dependency.
    2. Create `undo.rs` with the record types, the append-only `journal.jsonl`, and the `u32` frame helpers.
    3. Load with one warning per bad line. Drop records older than 30 days or past 100, and set the next id above the highest kept id.
    4. Append one line and `sync_data`. Expose the backup directory `undo/backup/<id>/`.
    5. Test a write, a reload, a bad line, a prune, and an id after a prune.
  - Done when: `cargo test -p bower-fs undo` passes and no journal call runs on the UI thread in a test.
  - Watch: Paths are bytes. A record holds the scheme and the archive container. The helper never writes this file.

- [x] W1-T4 Add the config and theme keys | files: `crates/bower-config/src/{config,defaults,theme}.rs` | test: `cargo test -p bower-config` | commit: `feat(config): add preview, elevation, and undo keys`
  - Why: C-18, R-96, R-100, R-140, R-144, A-18, A-23, D-129, D-131
  - Context: `General`, `Preview`, `Theme`, and `defaults.rs`, design "Data and interfaces".
  - Steps:
    1. Make `General.ratio` a `Vec<f32>`. Accept two parts, and drop the third of a three-part file.
    2. Keep `preview_delay` as an ignored field.
    3. Replace the panel keys with `program`, `enabled`, `overlay_args`, and `archive_max_bytes`. Keep the old keys as ignored fields.
    4. Add `[elevation]` with `enabled` and `timeout_seconds`, and `[operations]` with `undo_limit` and `undo_max_age_days`.
    5. Add `region.status_bg` and keep `region.preview_bg` as an ignored field. Update the default text.
  - Done when: the config and theme tests pass, and one test loads an old three-part ratio and an old `[preview]` table.
  - Watch: `deny_unknown_fields` stays. Every old key is a field, not an exception.

- [x] W1-T5 Add the palette availability interface | files: `crates/bower-core/src/command.rs` | test: `cargo test -p bower-core palette` | commit: `feat(core): add the palette context`
  - Why: R-131, R-132, D-105, D-106, D-107
  - Context: `Command`, `Group`, and `in_palette` in `command.rs`, design "Cover the palette".
  - Steps:
    1. Add `PaletteContext { in_archive: bool }`.
    2. Add `available(&self, ctx) -> bool` with the `is_ready` and `archive_ok` rule.
    3. Add `archive_ok(&self) -> bool` default true.
    4. Change `in_palette` to hide `Group::Navigate` only and keep the `focus:` rule.
    5. Test a Select row, a Navigate row, an archive-rejected row, and a local row.
  - Done when: the four tests pass and no existing command changes its default chord.
  - Watch: `palette.rs` still calls `is_ready` until W2-T3. That is fine, and the build must stay green.

- [x] W1-T6 Make the build Wayland only | files: `crates/bower-ui/Cargo.toml`, `.github/workflows/{ci,release}.yml`, `README.md` | test: `cargo build -p bower-ui && ! grep -rq 'x11' .github crates/bower-ui/Cargo.toml` | commit: `build: drop the X11 backend`
  - Why: R-134, C-17, Q-12, D-82
  - Context: `default = ["x11"]`, the `build-x11` CI job, the `libx11-dev` package lines, and `README.md` lines 4, 11, and 28.
  - Steps:
    1. Set `default = ["wayland"]`, delete the `x11` feature, and rewrite the comments that name it.
    2. Delete the `build-x11` job and every `libx11-dev` line in both workflow files.
    3. Remove X11 from `README.md` line 4, the `libx11-dev` package, and the X11 build line.
    4. Add a comment that initial DR-6 is superseded.
  - Done when: the build succeeds and the grep finds no `x11` in CI or the manifest.
  - Watch: Do not edit `docs/initial/`. The new feature docs record the supersede.

## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| W1-T1 | Added `uid` and `gid` in `crates/bower-fs/src/local.rs` inside T1, though the file set excluded it | The trait literals must compile, and T1's gate is `cargo test --workspace --no-run` |
| W1-T3 | One journal line is one framed `postcard` record, not JSON text | Non-UTF-8 paths stay exact, and `postcard` is the named dependency (D-84) |
| W1-T2 | `TrashItem::path` is the item inside `<trash>/files/` | W4-T4 matches a mark under `files/` to its item |
| W1-T4 | A three-part ratio folds every part after the second into the main pane instead of dropping them | The existing sum check stays, and an old file loads (C-18, A-18) |
| W1-T4 | `region.status_bg` resolves to the `palette.sidebar` token | The theme test resolves every default token, and R-144 names no token |
| W1-T5 | Updated the `bower-ui` palette test `the_palette_hides_a_motion_command`: Select rows are visible and the count is 47 | R-131 shows Select and hides Navigate only, and the workspace test must pass |
| W1-T6 | Removed the explicit `--no-default-features --features wayland` README build line | Wayland is the default now, so the flag adds nothing |
