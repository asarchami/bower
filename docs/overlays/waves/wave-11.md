# overlays: wave 11

Depends on: W10
Delivers: a command that needs an argument asks for it in the palette, and the
typed answer runs the command (R-70, R-27).
Shared interfaces: [design.md](../design.md) step 6 of the approach, and D-61.

- [x] W11-T1 Add the answer field and the ask helper | files: crates/bower-core/src/command.rs | test: `cargo test -p bower-core` | commit: `feat(core): add the answer field and the ask helper`
  - Why: R-70, D-61
  - Context: `CmdCtx` at `crates/bower-core/src/command.rs:101`, and `InputSpec` at `crates/bower-core/src/command.rs:51`. Each caller of `CmdCtx` sits in `crates/bower-ui/src/root.rs` and in the test helpers of `crates/bower-core/src/commands.rs`.
  - Steps:
    1. Add `pub answer: Option<&'a str>` to `CmdCtx`.
    2. Add `fn ask<'a>(cx: &'a CmdCtx, prompt: &str, initial: &str) -> Result<&'a str, Outcome>`. An empty field gives `Err(Outcome::NeedsInput(...))`.
    3. Fill `answer: None` at every `CmdCtx { .. }` literal.
  - Done when: `cargo test -p bower-core` passes, and a test reads an answer and a `NeedsInput` from the helper.
  - Watch: the borrow of `cx.state` and the borrow of `cx.answer` must not overlap. Read the answer first, then take the state.

- [x] W11-T2 Run a typed ask from its answer | files: crates/bower-core/src/commands.rs | test: `cargo test -p bower-core` | commit: `feat(core): run an ask command with the answer`
  - Why: R-28, R-37, R-70
  - Context: `ask_create` at `crates/bower-core/src/commands.rs:427`, and `create_entry` at `crates/bower-core/src/commands.rs:400`. The other asks sit at lines 689 (tab name), 884 and 950 (favorite name), 1064 (shell), and 1487 (filter).
  - Steps:
    1. Change each ask site to call `ask`, and continue with the answer.
    2. `file:create-*` calls `create_entry` with the answer and pushes one notice.
    3. `app:shell` calls `process::spec_of` with the answer, and `file:filter` sets the pattern from the answer.
  - Done when: a test runs `file:create-file` with an answer and reads the new file on the test tree. A test without an answer reads `NeedsInput`.
  - Watch: a blank answer is a rejection with a message, not a panic.

- [x] W11-T3 Run the plan after the confirm answer | files: crates/bower-core/src/commands.rs | test: `cargo test -p bower-core` | commit: `feat(core): run the plan after the confirm answer`
  - Why: R-27, R-70
  - Context: the plan path at `crates/bower-core/src/commands.rs:175`, and the rows in `crates/bower-ui/src/input.rs:76`.
  - Steps:
    1. Read the confirm answer of `file:delete` and of the conflict ask. `yes` and `replace` run the plan, and `no`, `keep both`, `skip`, and `ask each` pick their policy.
    2. Return `NeedsInput` only while the answer is empty.
  - Done when: a test runs `file:delete` with the answer `yes` and reads the task submitted. A test with no answer reads `NeedsInput`.
  - Watch: the command builds the plan twice. The second build reads the confirmed policy, so no ask stays in the plan.

- [x] W11-T4 Mount the palette input row | files: crates/bower-ui/src/root.rs | test: `cargo test -p bower-ui` | commit: `feat(ui): mount the palette input row`
  - Why: R-70, R-84
  - Context: `input::from_spec` and `to_outcome` at `crates/bower-ui/src/input.rs:105`. The `Outcome::NeedsInput` arm at `crates/bower-ui/src/root.rs:276`.
  - Steps:
    1. Add `input: Option<InputRow>` and `input_origin: Option<CommandId>` to `Root`.
    2. On `Outcome::NeedsInput`, build the row through `from_spec` and keep the command id.
    3. Draw the row above the prompt line, take a printable key and `Backspace`, and run the command again with `answer: Some(&text)` on `Enter`.
    4. `input:cancel` clears the row and runs nothing.
  - Done when: a test opens `file:create-dir`, types a name, presses `Enter`, and reads the new directory.
  - Watch: the second run must reach the same command id. Keep the id, not only the row.

- [x] W11-T5 Pass the command line arguments | files: crates/bower-ui/src/root.rs | test: `cargo test -p bower-ui` | commit: `feat(ui): pass a command line argument`
  - Why: R-42, R-70
  - Context: `palette::parse_line` at `crates/bower-ui/src/palette.rs:100`.
  - Steps:
    1. Pass the parsed arguments to the command run, and give them as the `answer` text of the run.
    2. A line that names no command pushes one notice.
  - Done when: `:file:create-dir alpha` creates the directory `alpha`.
