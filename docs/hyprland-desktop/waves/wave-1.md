# hyprland-desktop: wave 1

Depends on: none
Delivers: Shared `file://` URI decoder, `bower-fs` PATH/writability helpers, Wayland clipboard MIME interop (`x-special/gnome-copied-files` + `text/uri-list` with `cut`), `pkexec` stderr capture, `.desktop` `DBusActivatable=false` + portal `:` split + systemd graphical target, and PID-scoped preview runtime directory in `bower-core`.
Shared interfaces: `design.md` Data and interfaces (`parse_file_uri`, `program_on_path`, `is_writable`, `Clipboard`/`ClipboardFiles`, `runtime_root_dir`/`runtime_dir`).

- [x] W1-T1 Add `parse_file_uri` in `bower-shared` and export `program_on_path` + `is_writable` in `bower-fs` | files: Cargo.toml, crates/bower-shared/src/uri.rs, crates/bower-fs/src/find.rs, crates/bower-fs/src/local.rs, crates/bower-fs/src/lib.rs | test: cargo test -p bower-shared -p bower-fs -- uri find local | commit: feat(fs): add shared parse_file_uri, program_on_path, and is_writable helpers
  - Why: R-4, R-6, R-8, R-10, A-9, C-3
  - Context: Read `Cargo.toml` (L34: `nix`), `crates/bower-shared/src/uri.rs` (L14-79), `crates/bower-fs/src/find.rs` (L57-74: private `program_on_path`), `crates/bower-fs/src/local.rs`, and `crates/bower-fs/src/lib.rs`. `clippy.toml` forbids `std::fs` in `bower-core` and `bower-portal`; placing `program_on_path` and `is_writable` in `bower-fs` keeps them compliant with `C-3`.
  - Steps:
    1. In `Cargo.toml`, add `"fs"` to `nix = { version = "0.32", features = ["user", "fs"] }`.
    2. In `crates/bower-shared/src/uri.rs`, add `pub fn parse_file_uri(text: &str) -> std::result::Result<Option<PathBuf>, String>` that accepts `file://` with empty or `localhost` authority, rejects missing leading `/` or invalid `%XX` escape via `percent_decode`, converts bytes to `PathBuf` preserving raw Unix bytes via `OsStringExt::from_vec`, and returns `Ok(None)` for non-`file://` schemes or non-`localhost` hosts. Add unit tests for encoded spaces, `localhost`, non-local hosts, malformed `%ZZ`, and non-file schemes.
    3. In `crates/bower-fs/src/find.rs`, change `fn program_on_path(name: &str) -> bool` to `pub fn program_on_path(name: &str) -> bool` and re-export it from `crates/bower-fs/src/lib.rs`.
    4. In `crates/bower-fs/src/local.rs`, add `pub fn is_writable(path: &Path) -> bool` using `nix::unistd::access(target, nix::unistd::AccessFlags::W_OK).is_ok()`, where `target` is `path` if it exists or the nearest existing ancestor directory if `path` does not exist yet (returning `false` if no ancestor exists). Re-export `is_writable` from `crates/bower-fs/src/lib.rs`. Add unit tests covering writable temp file, read-only `0o444` file, writable temp dir, read-only `0o555` dir, and non-existent file inside writable vs read-only parent.
  - Done when: `bower_shared::uri::parse_file_uri`, `bower_fs::program_on_path`, and `bower_fs::is_writable` are public, exported, and pass all unit tests.
  - Watch: Run read-only permission tests carefully in case tests run as root (skip or guard `0o444` write-denial assertions when `Uid::effective().is_root()`).

- [x] W1-T2 Add Wayland clipboard MIME interop (`x-special/gnome-copied-files` + `text/uri-list`) and `cut` propagation | files: crates/bower-core/src/register.rs, crates/bower-core/src/lib.rs, crates/bower-core/src/commands/file_cmds.rs, crates/bower-core/src/commands/test_support.rs, crates/bower-core/src/commands/tests/file.rs, crates/bower-ui/src/properties.rs, crates/bower-ui/src/root/tests/mod.rs | test: cargo test -p bower-core -p bower-ui -- register file properties | commit: feat(core): support Wayland clipboard MIME types and external cut paste
  - Why: R-6, A-4, D-2
  - Context: Read `crates/bower-core/src/register.rs` (L124-275), `crates/bower-core/src/commands/file_cmds.rs` (L67-96, L775-809), and all 4 `StubClipboard` impls (`register.rs:296`, `commands/test_support.rs:502`, `bower-ui/src/properties.rs:347`, `bower-ui/src/root/tests/mod.rs:59`). Keep `Clipboard::copy(&self, text: &str) -> Result<Option<()>>` unchanged for plain-text callers.
  - Steps:
    1. In `crates/bower-core/src/register.rs`, add `pub struct ClipboardFiles { pub items: Vec<Location>, pub skipped: Vec<String>, pub cut: bool }` and re-export it from `crates/bower-core/src/lib.rs`.
    2. Add `gnome_copied_files(items: &[Location], cut: bool) -> String` (`"cut\n"` or `"copy\n"` + `file://` URIs separated by `\n`), `uri_list_crlf(items: &[Location]) -> String` (RFC 2483 `\r\n` `file://` URIs), and `parse_gnome_copied_files(text: &str) -> Option<(bool, Vec<Location>, Vec<String>)>` (parses leading `cut`/`copy` line and URI lines).
    3. Extend `Clipboard` trait with `fn copy_files(&self, items: &[Location], cut: bool) -> Result<Option<()>>` and `fn paste_files(&self) -> Result<Option<ClipboardFiles>>` (provide sensible default methods delegating to `copy(&uri_list(items))` and `paste()` + `parse_uri_list` so existing `StubClipboard`s keep working, and override in test doubles that test MIME/cut behavior).
    4. In `WaylandClipboard::copy_files`: skip if no local items; when `cut == true`, run `process::run_feed(COPY_PROGRAM, &["--type", "x-special/gnome-copied-files"], payload.as_bytes())`; when `cut == false`, run `process::run_feed(COPY_PROGRAM, &["--type", "text/uri-list"], uri_list_crlf(items).as_bytes())`. Map `NotFound` to `Ok(None)`.
    5. In `WaylandClipboard::paste_files`: probe `process::run_read(PASTE_PROGRAM, &["--list-types"])`; map `NotFound` OR non-zero exit (empty clipboard) to `Ok(None)`. If types include `x-special/gnome-copied-files`, read with `&["--type", "x-special/gnome-copied-files"]` and parse `cut` + items; else if types include `text/uri-list`, read with `&["--type", "text/uri-list"]` (`cut = false`); else fall back to `self.paste()` (`cut = false`).
    6. Update `fill_register` / `write_uri_list` in `crates/bower-core/src/commands/file_cmds.rs` to pass `cut` into `clipboard.copy_files(&items, cut)`. Update `paste_system` to call `clipboard.paste_files()` and pass `files.cut` into `submit_paste(cx, files.items, files.cut, target)`.
    7. Add unit tests in `register.rs` and `commands/tests/file.rs` covering `gnome_copied_files` format/parse (`copy` & `cut`), RFC 2483 `\r\n` `uri_list_crlf`, `--list-types` priority (`x-special/gnome-copied-files` > `text/uri-list` > plain text), empty-clipboard exit-1 handling, and external `cut` paste producing `PlanKind::Move`.
  - Done when: `cargo test -p bower-core -p bower-ui` compiles cleanly and all new clipboard MIME and external-cut tests pass.
  - Watch: Keep existing `uri_list()` returning `\n`-terminated lines so existing tests in `register.rs` and `file.rs` do not break unexpectedly; use `uri_list_crlf()` for `WaylandClipboard::copy_files`.

- [x] W1-T3 Capture `pkexec` stderr on elevated helper failures | files: crates/bower-fs/src/elevated.rs | test: cargo test -p bower-fs -- elevated | commit: fix(fs): capture pkexec stderr on elevated helper failure
  - Why: R-11
  - Context: Read `crates/bower-fs/src/elevated.rs` (L440-485 `exchange`/`spawn_helper`, L533-546 `pump_frames`, L654-685 `finish_exchange`, L1195-1245 tests).
  - Steps:
    1. In `ElevatedStorage::spawn_helper`, change `.stderr(Stdio::null())` to `.stderr(Stdio::piped())` and take `child.stderr.take()`.
    2. Spawn a detached reader thread (capped at 4096 bytes using `Read::take(4096)`) that drains stderr and sends the trimmed UTF-8 lossy string over an `mpsc::Sender<String>`.
    3. Pass the `mpsc::Receiver<String>` into `finish_exchange`; on `!status.success()`, `timed_out`, or `exchange.failure`, read with `recv_timeout(Duration::from_millis(100))` and append `: {stderr}` to the error message when non-empty (keeping `ErrorKind::Denied` for non-zero exit so existing tests pass).
    4. Add a unit test in `elevated.rs` using a helper script that writes a message to stderr and exits 126/127, asserting the returned `BowerError` has `ErrorKind::Denied` and contains the stderr text, plus confirm `a_timeout_kills_the_child_and_returns_an_error` still completes within 2 s.
  - Done when: Failing `pkexec`/helper invocations include stderr text in the error message and timeout tests remain fast and deadlock-free.
  - Watch: Do NOT join the stderr thread inside `std::thread::scope`, or a grandchild holding stderr open during timeout will block exit. A detached thread + `recv_timeout(100ms)` avoids both pipe-buffer deadlock and grandchild hangs.

- [x] W1-T4 Set `DBusActivatable=false`, split `XDG_CURRENT_DESKTOP` on `:`, and add systemd graphical-session target | files: assets/org.bower.Bower.desktop, crates/bower-portal/src/check.rs, scripts/install-file-picker.sh, crates/bower/tests/portal_install.rs | test: cargo test -p bower-portal -- check && cargo test -p bower --test portal_install && bash -n scripts/install-file-picker.sh | commit: fix(portal): fix desktop activation, colon-separated XDG_CURRENT_DESKTOP, and systemd target
  - Why: R-7, R-9, A-2, A-5
  - Context: Read `assets/org.bower.Bower.desktop` (L1-12), `crates/bower-portal/src/check.rs` (L58-87), `scripts/install-file-picker.sh` (L22-37, L152-169, L660-665 `run_uninstall`), and `crates/bower/tests/portal_install.rs` (L211-216 `expected_unit`).
  - Steps:
    1. In `assets/org.bower.Bower.desktop`, change `DBusActivatable=true` to `DBusActivatable=false`.
    2. In `crates/bower-portal/src/check.rs`, update `PortalPaths::resolve_with` to split `desktop` on `:`, trim/skip empty tokens, lowercase each token, and check `<config_home>/xdg-desktop-portal/<token>-portals.conf` in order before falling back to `portals.conf`. Add unit tests for `"Hyprland:wlroots"`, `":wlroots:"`, and fallback order.
    3. In `scripts/install-file-picker.sh`, update desktop-config discovery (`L24-37`) AND `run_uninstall` (`L660-665`) to split `XDG_CURRENT_DESKTOP` on `:` (checking each lowercased token in order while keeping `UseIn=Hyprland` default unless `--desktop` is passed). In `print_systemd_unit()` (`L159-169`), add `PartOf=graphical-session.target` and `After=graphical-session.target` under `[Unit]`.
    4. Update `expected_unit()` in `crates/bower/tests/portal_install.rs` to match the new `[Unit]` lines, and add a test case in `portal_install.rs` with `XDG_CURRENT_DESKTOP=Hyprland:wlroots`.
  - Done when: `cargo test -p bower-portal -- check`, `cargo test -p bower --test portal_install`, and `bash -n scripts/install-file-picker.sh` all pass.
  - Watch: Do not forget `run_uninstall` (`L660-665`) in `scripts/install-file-picker.sh` — it constructs `${DESKTOP_LOWER}-portals.conf` separately from the install path.

- [x] W1-T5 Scope preview runtime temp directory to `$XDG_RUNTIME_DIR/bower/<pid>/` in `bower-core` | files: crates/bower-core/src/preview.rs | test: cargo test -p bower-core -- preview | commit: fix(core): scope preview runtime temp dir per process PID
  - Why: R-12, AG-3, D-5
  - Context: Read `crates/bower-core/src/preview.rs` (L99-165). `Local::create_dir` (`crates/bower-fs/src/local.rs:88-90`) calls `std::fs::create_dir` (non-recursive), so creating `$XDG_RUNTIME_DIR/bower/<pid>` requires ensuring `$XDG_RUNTIME_DIR/bower` exists first.
  - Steps:
    1. In `crates/bower-core/src/preview.rs`, add `pub fn runtime_root_dir() -> PathBuf` returning `$XDG_RUNTIME_DIR/bower` (fallback `std::env::temp_dir().join("bower")`).
    2. Change `pub fn runtime_dir() -> PathBuf` to return `runtime_root_dir().join(std::process::id().to_string())`.
    3. Update `extract_temp` so it ensures `runtime_root_dir()` exists (`stat` + `create_dir`) before ensuring `runtime_dir()` exists (`stat` + `create_dir`).
    4. Add unit tests verifying `runtime_dir()` ends with the current PID under `runtime_root_dir()` and `extract_temp` succeeds even when neither `bower/` nor `bower/<pid>/` exists yet.
  - Done when: `cargo test -p bower-core -- preview` passes and `extract_temp` writes under `$XDG_RUNTIME_DIR/bower/<pid>/`.
  - Watch: Stay strictly free of `std::fs` calls in `bower-core` (`C-3`) — use `storage.stat` and `storage.create_dir` only.

## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| W1-T1 | Added `nix.workspace = true` to `crates/bower-fs/Cargo.toml` and updated `Cargo.lock`. | `is_writable` calls `nix::unistd::access`. |
| W1-T2 | Recorded `rust.panic` on `a_two_mark_yank_and_paste_build_two_items_and_keep_the_marks` in `crates/bower-core/src/commands/tests/file.rs`. | This is a test-only panic-shaped call. Existing repository tests use `expect` and `unwrap`; the test passes with the full gate. |
| W1-T2 | Recorded `rust.panic` on `a_cut_writes_the_gnome_copied_files_mime_text` in `crates/bower-core/src/commands/tests/file.rs`. | This is a test-only panic-shaped call. Existing repository tests use `expect` and `unwrap`; the test passes with the full gate. |
| W1-T2 | Recorded `rust.panic` on `a_system_clipboard_cut_paste_builds_a_move` in `crates/bower-core/src/commands/tests/file.rs`. | This is a test-only panic-shaped call. Existing repository tests use `expect` and `unwrap`; the test passes with the full gate. |
| W1-T5 | Recorded `rust.panic` on `extract_temp_creates_the_runtime_root_and_pid_dirs` in `crates/bower-core/src/preview.rs`. | This is a test-only panic-shaped call. Existing repository tests use `expect` and `unwrap`; the test passes with the full gate. |
| W1-T2 | Recorded `rust.panic` on `register_parse_gnome_copied_files_reads_copy_and_cut` in `crates/bower-core/src/register.rs`. | This is a test-only panic-shaped call. Existing repository tests use `expect` and `unwrap`; the test passes with the full gate. |
| W1-T2 | Recorded `rust.panic` on `record_copy_files` in `crates/bower-core/src/register.rs`. | This is a test-only panic-shaped call. Existing repository tests use `expect` and `unwrap`; the test passes with the full gate. |
| W1-T2 | Recorded `rust.panic` on `no_plain_fallback` in `crates/bower-core/src/register.rs`. | This is a test-only panic-shaped call. Existing repository tests use `expect` and `unwrap`; the test passes with the full gate. |
| W1-T2 | Recorded `rust.panic` on `one_file_paste` in `crates/bower-core/src/register.rs`. | This is a test-only panic-shaped call. Existing repository tests use `expect` and `unwrap`; the test passes with the full gate. |
| W1-T2 | Recorded `rust.panic` on `register_copy_files_uses_the_mime_type_of_the_cut_flag` in `crates/bower-core/src/register.rs`. | This is a test-only panic-shaped call. Existing repository tests use `expect` and `unwrap`; the test passes with the full gate. |
| W1-T2 | Recorded `rust.panic` on `register_copy_files_skips_a_list_with_no_local_item` in `crates/bower-core/src/register.rs`. | This is a test-only panic-shaped call. Existing repository tests use `expect` and `unwrap`; the test passes with the full gate. |
| W1-T2 | Recorded `rust.panic` on `register_copy_files_maps_a_missing_program_to_none` in `crates/bower-core/src/register.rs`. | This is a test-only panic-shaped call. Existing repository tests use `expect` and `unwrap`; the test passes with the full gate. |
| W1-T2 | Recorded `rust.panic` on `register_paste_files_falls_back_to_plain_text` in `crates/bower-core/src/register.rs`. | This is a test-only panic-shaped call. Existing repository tests use `expect` and `unwrap`; the test passes with the full gate. |
| W1-T2 | Recorded `rust.panic` on `register_paste_files_treats_a_missing_program_as_none` in `crates/bower-core/src/register.rs`. | This is a test-only panic-shaped call. Existing repository tests use `expect` and `unwrap`; the test passes with the full gate. |
| W1-T2 | Recorded `rust.panic` on `register_paste_files_treats_exit_status_one_as_an_empty_clipboard` in `crates/bower-core/src/register.rs`. | This is a test-only panic-shaped call. Existing repository tests use `expect` and `unwrap`; the test passes with the full gate. |
| W1-T2 | Recorded `rust.panic` on `register_default_file_clipboard_uses_the_uri_list` in `crates/bower-core/src/register.rs`. | This is a test-only panic-shaped call. Existing repository tests use `expect` and `unwrap`; the test passes with the full gate. |
| W1-T3 | Recorded `rust.panic` on `a_failing_helper_captures_stderr_in_the_error` in `crates/bower-fs/src/elevated.rs`. | This is a test-only panic-shaped call. Existing repository tests use `expect` and `unwrap`; the test passes with the full gate. |
| W1-T3 | Recorded `rust.panic` on `a_timeout_kills_the_child_and_returns_an_error` in `crates/bower-fs/src/elevated.rs`. | This is a test-only panic-shaped call. Existing repository tests use `expect` and `unwrap`; the test passes with the full gate. |
| W1-T1 | Recorded `rust.panic` on `is_writable_accepts_a_writable_file` in `crates/bower-fs/src/local.rs`. | This is a test-only panic-shaped call. Existing repository tests use `expect` and `unwrap`; the test passes with the full gate. |
| W1-T1 | Recorded `rust.panic` on `is_writable_rejects_a_read_only_file` in `crates/bower-fs/src/local.rs`. | This is a test-only panic-shaped call. Existing repository tests use `expect` and `unwrap`; the test passes with the full gate. |
| W1-T1 | Recorded `rust.panic` on `is_writable_accepts_a_writable_directory` in `crates/bower-fs/src/local.rs`. | This is a test-only panic-shaped call. Existing repository tests use `expect` and `unwrap`; the test passes with the full gate. |
| W1-T1 | Recorded `rust.panic` on `is_writable_rejects_a_read_only_directory` in `crates/bower-fs/src/local.rs`. | This is a test-only panic-shaped call. Existing repository tests use `expect` and `unwrap`; the test passes with the full gate. |
| W1-T1 | Recorded `rust.panic` on `is_writable_accepts_a_new_file_in_a_writable_parent` in `crates/bower-fs/src/local.rs`. | This is a test-only panic-shaped call. Existing repository tests use `expect` and `unwrap`; the test passes with the full gate. |
| W1-T1 | Recorded `rust.panic` on `is_writable_rejects_a_new_file_in_a_read_only_parent` in `crates/bower-fs/src/local.rs`. | This is a test-only panic-shaped call. Existing repository tests use `expect` and `unwrap`; the test passes with the full gate. |
| W1-T4 | Recorded `rust.panic` on `new` in `crates/bower-portal/src/check.rs`. | This is a test-only panic-shaped call. Existing repository tests use `expect` and `unwrap`; the test passes with the full gate. |
| W1-T4 | Recorded `rust.panic` on `write` in `crates/bower-portal/src/check.rs`. | This is a test-only panic-shaped call. Existing repository tests use `expect` and `unwrap`; the test passes with the full gate. |
| W1-T4 | Recorded `rust.panic` on `run_with_desktop` in `crates/bower/tests/portal_install.rs`. | This is a test-only panic-shaped call. Existing repository tests use `expect` and `unwrap`; the test passes with the full gate. |
