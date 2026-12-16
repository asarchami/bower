# mouse: wave 9

Depends on: W8
Delivers: Compress default name from the single entry name or the focused folder name, with `.tar.gz` as the default.
Shared interfaces: `commands/file_cmds.rs::compress_items`.

- [x] W9-T1 Use entry and folder names for compress defaults | files: crates/bower-core/src/commands/file_cmds.rs, crates/bower-core/src/commands/tests/file.rs | test: `cargo test -p bower-core compress` | commit: `feat(core): name compress defaults from the item or folder`
  - Why: R-197, D-192
  - Context: Read `compress_items` in `crates/bower-core/src/commands/file_cmds.rs` and its tests.
  - Steps:
    1. Find the focused pane directory before the name question.
    2. Use `<entry name>.tar.gz` when the item list holds one entry.
    3. Use `<focused folder name>.tar.gz` for several entries. Use `archive.tar.gz` when the folder has no name.
    4. Add tests for one file, one directory, several marked entries, and a root folder fallback.
  - Done when: Compress prompts with the new default names and the compress tests pass.

## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| W9-T1 | Use `.tar.gz` as the default archive suffix | `gz` is the requested default and the archive engine supports `.tar.gz` |
| W9-T1 | Use the focused folder name for several entries and `archive.tar.gz` as fallback | The folder name is meaningful and the fallback handles root |
