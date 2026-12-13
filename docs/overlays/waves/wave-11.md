# overlays: wave 11

Depends on: W10
Delivers: a command that needs an argument asks for it in the palette, and the
typed answer runs the command (R-70, R-27).
Shared interfaces: [design.md](../design.md) step 6 of the approach, and D-61.

- [x] W11-T1 Add the answer field and the ask helper | files: crates/bower-core/src/commands.rs | test: `cargo test -p bower-core` | commit: `test(core): read the ask helper answer and its request`
  - Why: R-70, D-61
  - Context: `CmdCtx` and `ask` at `crates/bower-core/src/command.rs:101-150`. The helper `run_answered` at `crates/bower-core/src/commands.rs:3728` builds one `CmdCtx`.
  - Steps:
    1. Add `the_ask_helper_answers_its_prompt_and_asks_without_one` beside `run_answered`.
    2. Build a `CmdCtx` with `answer: Some(&Answer::new("Tab name", "work"))` and read `Ok("work")` from `ask` with that prompt.
    3. Read `Err(Outcome::NeedsInput(..))` from `ask` with another prompt.
  - Done when: a test reads an answer and a `NeedsInput` from the helper.
  - Watch: `ask` compares the whole prompt string (D-61), so a short prompt reads `NeedsInput`.

- [x] W11-T2 Run a typed ask from its answer | files: crates/bower-core/src/commands.rs | test: `cargo test -p bower-core` | commit: `test(core): run a create file with the answered name`
  - Why: R-28, R-70
  - Context: `ask_create` at `crates/bower-core/src/commands.rs:461`, and `run_answered` at `:3728`. `each_create_command_asks_for_a_name` at `:3247` reads the `NeedsInput` half.
  - Steps:
    1. Add `a_create_file_runs_with_the_answered_name`.
    2. Build `pane_state(dir.path(), &[])`, and run `FileCreateFile` through `run_answered` with the prompt `New file name` and the text `new.txt`.
    3. Read `Outcome::Handled` and `dir.path().join("new.txt").is_file()`.
  - Done when: a test runs `file:create-file` with an answer and reads the new file on the test tree.
  - Watch: `run_answered` builds its own `Local::new()` storage. The pane location must be the tempdir, or the file lands elsewhere.

- [x] W11-T3 Run the plan after the confirm answer | files: crates/bower-core/src/commands.rs | test: `cargo test -p bower-core` | commit: `test(core): run a delete with the confirm answer`
  - Why: R-27, R-70
  - Context: the plan path at `crates/bower-core/src/commands.rs:176`, `FileDelete::run` at `:348`, and `run_answered` at `:3728`. `a_delete_asks_for_a_confirm_and_submits_no_task` at `:3171` reads the `NeedsInput` half.
  - Steps:
    1. Add a `tasks: &TaskEngine` parameter to `run_answered`, and pass the engine from its three callers.
    2. Add `a_delete_runs_with_the_confirm_answer` with `pane_state(dir.path(), &["a.txt", "b.txt"])`.
    3. Run `FileDelete` with the prompt `Delete these entries?` and the text `yes`, and read one task from `tasks.snapshot()`.
  - Done when: a test runs `file:delete` with the answer `yes` and reads the task submitted.
  - Watch: `run_answered` owns the engine today, so the test cannot read the snapshot. Pass the engine in, and keep the three callers green.

- [x] W11-T4 Mount the palette input row | files: crates/bower-ui/src/root.rs | test: `cargo test -p bower-ui` | commit: `feat(ui): mount the palette input row`
  - Why: R-70, R-84
  - Context: `input::from_spec` and `to_outcome` at `crates/bower-ui/src/input.rs:105`. The `Outcome::NeedsInput` arm at `crates/bower-ui/src/root.rs:276`.
  - Steps:
    1. Add `input: Option<InputSpec>`, `input_text: String`, and `input_origin: Option<CommandId>` to `Root`.
    2. On `Outcome::NeedsInput`, copy `spec.initial` into `input_text`, store the spec, and keep the command id.
    3. Draw the row as the top overlay (D-59), take a printable key and `Backspace`, and run the command again with `answer: Some(&text)` on `Enter`.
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

## Evidence

Closed on `feat/overlays`. The command `cargo test --workspace` answers `481
passed (23 suites)`. Wave 11 runs one task at a time, because W11-T1 to W11-T3
edit the test module of `commands.rs`.

| Task | Proof | State |
| --- | --- | --- |
| W11-T1 | `the_ask_helper_answers_its_prompt_and_asks_without_one` reads `Ok("work")` from `ask` and `Err(Outcome::NeedsInput(..))` from a second prompt. | closed |
| W11-T2 | `a_create_file_runs_with_the_answered_name` runs `file:create-file` through `run_answered` and reads `new.txt` on the temp tree. | closed |
| W11-T3 | `a_delete_runs_with_the_confirm_answer` runs `file:delete` with `yes` and reads one submitted task. | closed |
| W11-T4 | `the_answered_input_row_creates_the_directory` | closed |
| W11-T5 | `the_colon_line_passes_its_argument` | closed |

The code holds `Answer`, `CmdCtx::ask`, and the `answer` field at
`crates/bower-core/src/command.rs:54-150`. The input row sits at
`crates/bower-ui/src/root.rs:149-151` and `:324-332`.

W11-T4 stores `InputSpec` and `input_text`, and it does not call `from_spec`
(D-67). `InputRow`, `from_spec`, and `to_outcome` keep only their unit tests.

## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| W11-T1 | Kept the `docs/initial/design.md` catalog row for `app:command-line` ahead of the code. `cargo test -p bower-core` answers one failure, `the_rows_match_the_design_table`, until W12-T1 adds the catalog row. | The failure is at the start commit `e72f5a5`, before this wave. W12-T1 owns the row, and a copy of it in wave 11 runs the same edit twice. |
| W11-T3 | Changed `run_answered` for four callers, not the three named in the task block, and each caller builds its own `TaskEngine`. | W11-T2 added the fourth caller, `a_create_file_runs_with_the_answered_name`. The caller that owns the engine reads the snapshot (R-27). |
