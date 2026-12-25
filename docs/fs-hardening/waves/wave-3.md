# fs-hardening: wave 3

Depends on: W2
Delivers: Resolved conflict policies for local and remote paste (no unresolved `"ask each"`), archive extract/compress target conflict prompts, symlink-to-file `pane:enter` + cleaned `pane:follow-link`, working `file:open-with` without shell injection, and POSIX single-quote escaping in `open_entry`.
Shared interfaces: `Local::stat` corrected `link_to` (W2-T1) and `TaskEngine` `ConflictPolicy::Ask` guard (W2-T2).

- [x] W3-T1 Remove `"ask each"` and resolve remote paste conflicts before submission | files: crates/bower-core/src/commands/common.rs | test: cargo test -p bower-core -- commands::tests | commit: fix(core): remove unresolved ask-each policy and resolve remote paste conflicts
  - Why: R-4, A-3, AG-2
  - Context: Read `crates/bower-core/src/commands/common.rs` (L285-455). `conflict_policy_of` currently returns `Some(ConflictPolicy::Ask)` for `"ask each"`, allowing unresolved `Ask` plans to reach `TaskEngine`. `submit_remote_paste` sends `ConflictPolicy::Ask` straight into background `build_plan`.
  - Steps:
    1. In `conflict_policy_of`, remove the `"ask each"` / `"ask-each"` match arm so only `"replace"`, `"keep both"`/`"keep-both"`, and `"skip"` are accepted (update prompt/error text if it mentions `"ask each"`).
    2. In `submit_remote_paste`, if `call.policy == ConflictPolicy::Ask`, prompt via `cx.ask("If the target already holds a name (replace / keep both / skip)", "replace")?` and parse via `conflict_policy_of` before dispatching `submit_remote_plan` (for `PlanKind::Copy`, `paste_policy` already returns `KeepBoth`, so no prompt is needed).
    3. Update/add unit tests in `crates/bower-core/src/commands/` verifying `"ask each"` is rejected by `conflict_policy_of`, and remote `Move` paste prompts for a resolved policy before submitting.
  - Done when: `cargo test -p bower-core -- commands` passes and no code path in `common.rs` can submit a `PlanItem` with `ConflictPolicy::Ask`.
  - Watch: Check `crates/bower-core/src/commands/tests/` for any test that previously asserted `conflict_policy_of("ask each") == Some(ConflictPolicy::Ask)` and update it to assert `None`.

- [x] W3-T2 Add target conflict checks to `extract_items` and `compress_items` | files: crates/bower-core/src/commands/file_cmds.rs | test: cargo test -p bower-core -- file | commit: fix(core): check target conflicts before archive extract and compress
  - Why: R-8, A-6
  - Context: Read `crates/bower-core/src/commands/file_cmds.rs` (L455-565) and `crates/bower-core/src/commands/common.rs` (`conflict_policy_of`, `keep_both_name` in `plan.rs`). Both `extract_items` and `compress_items` currently hardcode `ConflictPolicy::Replace` without checking whether the target directory or archive file already exists.
  - Steps:
    1. In `extract_items`, check whether any `extract_target(&source)` already exists via `cx.storage.stat(&to).is_ok()`. If so, prompt via `cx.ask("The target holds an entry with this name", "replace")?` and apply `Replace`, `KeepBoth` (via `plan::keep_both_name`), or `Skip` (if all items skip, return `Outcome::Handled` without submitting an empty plan).
    2. In `compress_items`, after computing `archive = folder.join(name)`, check `cx.storage.stat(&archive).is_ok()`. If it exists, prompt via `cx.ask` and apply `Replace`, `KeepBoth` (recompute free archive name preserving `.tar.gz`/`.zip`/`.tar` suffix), or `Skip`.
    3. Add unit tests verifying both `extract_items` and `compress_items` prompt on existing target, respect `skip` and `keep both`, and proceed without prompt when target is absent.
  - Done when: `cargo test -p bower-core -- file` passes with conflict tests for extract and compress.
  - Watch: For `compress_items`, `cx.ask` is already called once for `"Archive name"`. Make sure a second prompt only fires when the chosen archive path already exists (if `cx.answer` matches the conflict prompt, handle both cleanly — or distinguish by prompt text via `Answer.prompt`).

- [x] W3-T3 Fix symlink-to-file `enter_pane`, POSIX `shell_path`, `extract_archive` conflict, and `relative_link_target` | files: crates/bower-core/src/commands/nav_cmds.rs, crates/bower-core/src/commands/operation_cmds.rs | test: cargo test -p bower-core -- nav operation | commit: fix(core): fix symlink Enter, apostrophe opener, and follow-link target
  - Why: R-8, R-9, R-11, AG-3, D-3, C-3
  - Context: Read `crates/bower-core/src/commands/nav_cmds.rs` (L200-355) and `crates/bower-core/src/commands/operation_cmds.rs` (L285-330). `enter_pane` routes all `Kind::Symlink` to `move_pane`. `open_entry` rejects `'`. `relative_link_target` in `operation_cmds.rs` worked around the old `Local::stat` bug.
  - Steps:
    1. In `nav_cmds.rs`, replace `shell_path` with proper POSIX single-quote escaping (`format!("'{}'", path.replace('\'', "'\\''"))` when not plain) and remove the `if path.contains('\'')` rejection in `open_entry`.
    2. In `enter_pane`, when `kind == Kind::Symlink`, resolve the symlink chain via `cx.storage.stat(&cur)` following `entry.link_to` up to 16 hops:
       - If final target is `Kind::Dir`, call `move_pane(cx, at)`.
       - If final target is `Kind::File`, follow the normal file open path (archive extract if archive, else `open_entry(cx, &at, false)`).
       - If `stat` fails (`NotFound`) or hops exceed 16 (loop), return `Outcome::rejected("the symlink target is missing or loops")`.
    3. In `extract_archive`, check `cx.storage.stat(&to).is_ok()` and prompt with `conflict_policy_of` (`replace`/`keep both`/`skip`) before submitting.
    4. In `operation_cmds.rs`, update `pane:follow-link` / `relative_link_target` now that `Local::stat` returns parent-relative `link_to` directly (remove the obsolete `strip_prefix(&link.path)` workaround, keeping fallback compatibility if any test fake sets a raw relative path).
    5. Add unit tests for: `open_entry` on `O'Reilly's book.pdf` (both `xdg-open` and `[opener]` template), `enter_pane` on symlink-to-file, symlink-to-dir, broken symlink, and symlink loop, plus `pane:follow-link` on relative symlinks.
  - Done when: `cargo test -p bower-core -- nav operation` passes with all new tests.
  - Watch: Do not call `std::fs` directly in `bower-core` (C-3); resolve symlinks strictly through `cx.storage.stat`.

- [x] W3-T4 Wire `FileOpenWith::run` safely and POSIX-quote `opener_action` | files: crates/bower-core/src/commands/create_cmds.rs | test: cargo test -p bower-core -- create | commit: fix(core): dispatch file:open-with safely without shell injection
  - Why: R-10, AG-3, D-4
  - Context: Read `crates/bower-core/src/commands/create_cmds.rs` (L215-255) and `crates/bower-core/src/commands/tests/create.rs`. `FileOpenWith::run` currently ignores `cx.answer` and always returns `Outcome::NeedsInput`. `opener_action` substitutes unquoted `{path}`.
  - Steps:
    1. In `FileOpenWith::run`, verify there is a cursor entry (`cursor_entry(cx.state)`), read `let cmd = cx.ask("Open with", "")?;`, trim it, and reject empty input.
    2. Build a `ProcessSpec` in `cx.state.open_request`:
       - If `cmd` contains `{path}`, substitute POSIX single-quoted path (`'...'` with `'\''`) and run `sh -c <substituted>`.
       - Otherwise run `sh -c "<cmd> \"$1\"" sh <raw_path>` so user flags like `code --wait` work while `<raw_path>` is passed as positional `$1` with zero shell interpolation.
       - Set `cwd` to the entry's parent directory and `mode: SpawnMode::Detached`; return `Outcome::Handled`.
    3. In `opener_action`, POSIX single-quote `path` before passing to `OpenAction::of`.
    4. Add unit tests in `crates/bower-core/src/commands/tests/create.rs` verifying: first call returns `NeedsInput`, submitting `"mpv --loop"` populates `state.open_request` and returns `Handled` (no loop), filenames with `'`, `"`, `$(whoami)` are never shell-interpolated, and empty input is rejected.
  - Done when: `cargo test -p bower-core -- create` passes.
  - Watch: Keep `archive_ok() == false` on `FileOpenWith` (R-138).

## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| W3-T1 | Added the conflict-policy tests to the existing `commands/tests/ssh_route.rs` file | The command test module lives there, and the task block does not name a separate test file. |
| W3-T2 | Added the archive conflict tests to `commands/tests/file.rs` | The archive command tests live in that file. |
| W3-T2 | Encoded a custom archive name in the compress conflict prompt | `CmdCtx` carries one answer per run, so the prompt text preserves the chosen custom name across the two prompts. |
| W3-T3 | Added the nav and follow-link tests to `commands/tests/nav.rs` and `commands/tests/operation.rs` | The command tests live in those files. |
| W3-T3 | Made the existing `operation_cmds::quote_path` visible to sibling commands | W3-T4 reuses the helper, so `create_cmds` holds no duplicate quoting function. |
| W3-T4 | Added the `file:open-with` tests to `commands/tests/create.rs` | The create command tests live in that file. |
| W3-T4 | Kept the existing `opener_action` signature | The four-argument public function is the opener contract. Codescan parameter-count reports it after the body edit. |
