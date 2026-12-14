# file-manager: wave 8

Depends on: W7
Delivers: The shipped keymap and config text, the README, and the CI gate.
Shared interfaces: the catalog rows and the default chords from design "Data and interfaces".

- [x] W8-T1 Ship the default keymap, config, and README text | files: `crates/bower-config/src/defaults.rs`, `README.md` | test: `cargo test -p bower-config && cargo test -p bower-core catalog` | commit: `docs(config): ship the new defaults`
  - Why: R-96, R-100, R-126, R-134, R-135, N-19
  - Context: `defaults.rs`, the catalog rows, and the README config section. Design "Data and interfaces".
  - Steps:
    1. Add every new chord from the design table to `KEYMAP_TEXT`. Remove `file:copy`, `file:move`, `file:delete`, and `preview:toggle`.
    2. Add the new `[preview]`, `[elevation]`, `[operations]`, and `[general]` keys to `CONFIG_TEXT`. Drop the panel keys.
    3. Add `region.status_bg` to `THEME_TEXT` and drop `preview_bg`.
    4. Update `README.md` with the status bar, the oxeye preview, the archive navigation, the undo journal, the root mode, and the Wayland-only build.
    5. Test that the default keymap builds with no duplicate chord and the catalog holds every row.
  - Done when: both tests pass and the shipped files name no removed command.
  - Watch: A removed id in a user keymap warns once. The default chord stands.

- [x] W8-T2 Close the CI gate | files: `.github/workflows/ci.yml`, `deny.toml`, `crates/bower-ui/tests/perf.rs`, `crates/bower-fs/tests/perf.rs` | test: `cargo build -p bower-ui && cargo deny check && cargo test --workspace` | commit: `build: add the new crate and perf gates`
  - Why: N-14, N-18, N-20, N-21, N-22, D-126, R-134
  - Context: the CI gate, `deny.toml`, and `tests/perf.rs`. Design "Dependencies" and "Testing".
  - Steps:
    1. Add the new crates to the licence allow list, or confirm the existing entries cover MIT and Apache-2.0.
    2. Build the default Wayland feature set in the main job. Delete every trace of X11.
    3. Add the archive, undo, status, and 10 000 entry root listing gates to the perf tests. Keep the 500 ms and 2 s limits.
    4. Run the full workspace test and `cargo deny check`.
  - Done when: the whole gate passes on the Wayland build and the manual rows M-1 to M-8 stay open for a person.
  - Watch: A unit test does not close a manual row. The `feature-implement` skill keeps them open.

## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| W8-T1 | The `THEME_TEXT` keeps `region.preview_bg` with an ignored comment | The theme test resolves every shipped token, and the parser ignores the old key (R-144) |
| W8-T1 | The shipped keymap holds no `trash:*` chord until the catalog holds the rows | `build_keymap` rejects an unknown id, and a gap test found the missing rows (R-115) |
| W8-T2 | `deny.toml` stays unchanged | The existing MIT and Apache-2.0 entries cover `postcard`, `sha2`, `nix`, and their transitive crates |
| W8-T2 | N-22 stays in `crates/bower-core/tests/archive.rs` | The cap refusal needs the core preview rule, and a second copy is noise |
| W8 gap | Added `trash:browse`, `trash:restore`, and `trash:empty` after W8-T1 found the R-115 gap | The requirement names three commands, and the catalog held no rows for them |
| W8 gap | `PlanKind::RestoreTrash` and `PlanKind::EmptyTrash` run on the task engine, and the engine holds a one-shot notice queue | A trash call must not run on the UI thread (N-16), and a task cannot return a count |
| W8 gap | The trash path is `$XDG_DATA_HOME/Trash/files` with a `~/.local/share/Trash/files` fallback | The freedesktop default, and a missing folder gives one message |
