# file-picker: wave 2

Depends on: W1
Delivers: D-Bus request and result mapping and the pure picker model and actions.
Shared interfaces: design.md sections "Data and interfaces" and "Mouse support".

- [x] W2-T1 Add portal request and result mapping | files: Cargo.toml, crates/bower-portal/Cargo.toml, crates/bower-portal/src/{lib.rs,request.rs,result.rs} | test: `cargo test -p bower-portal` | commit: `feat(portal): map file chooser requests and results`
  - Why: R-225, R-226, R-227, R-237, R-238, AG-33, AG-34, AG-38, C-43, C-49, D-221, D-227, D-231
  - Context: Read `design.md` sections "Data and interfaces" and "Edge cases and errors". Read the backend FileChooser XML in `/usr/share/dbus-1/interfaces/`.
  - Steps:
    1. Add `bower-portal` to the workspace with the design dependencies. Do not add a binary target.
    2. Decode method options for each mode. Decode `filters` and `current_filter` as `(name, patterns)` with `(u, s)` entries. Decode `choices` as `id, label, options, initial`.
    3. Decode `current_folder` and `current_file` as NUL-terminated byte arrays. Decode `files` as NUL-terminated byte arrays. Keep the raw path bytes.
    4. Ignore unknown keys. Apply caps and file name checks before a request reaches the UI. Return `RequestError` on bad input.
    5. Build each result map. Return `writable=false` for `OpenFile`. Omit `current_filter` for `SaveFiles`. Keep `SaveFiles` URI order.
    6. Return an error when no local URI remains. Drop a non-local path.
    7. Add tests for every option, default, cap, bad name, unknown key, result shape, and non-UTF-8 byte.
  - Done when: `cargo test -p bower-portal` passes. The crate has no extra dependency.
  - Watch: `current_filter` is a full filter, not an id. `SaveFile` returns exactly one URI. Save modes create no file.

- [x] W2-T2 Add picker model and actions | files: crates/bower-ui/src/picker/{mod.rs,model.rs,actions.rs,keys.rs} | test: `cargo test -p bower-ui picker` | commit: `feat(ui): add picker model and actions`
  - Why: R-229, R-234, R-235, R-236, N-48, C-44, C-46, A-109, A-110, A-111, A-112, A-113, A-114, A-115, D-230, D-235, D-236
  - Context: Read `design.md` sections "Data and interfaces", "Mouse support", "Keyboard and accessibility", and "Edge cases and errors". Read `Storage` in `crates/bower-fs/src/storage.rs` and `DirHistory` in `crates/bower-core/src/history.rs`.
  - Steps:
    1. Add the picker module and the `PickerModel`, `PickerFocus`, and `PickerAction` types.
    2. Implement folder open, history, and name sort with directories first. Add the hidden filter, file filter, marks, range mark, and select all.
    3. Add choices, save name, path edit, New Folder, overwrite row, and error line.
    4. Map every key and pointer gesture to one `PickerAction`. Keep the `Tab` focus order from the design.
    5. Add screen-reader label functions for each region, row, and control. Keep the marked and cursor state words.
    6. Add tests with fake entries and storage calls for each action, filter, choice, save flow, path error, and label.
  - Done when: `cargo test -p bower-ui picker` passes. The UI makes no direct file call.
  - Watch: Support multiple folders when `multiple` and `directory` are true. Keep Accept disabled on an empty save name. Drop late actions after close.

## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| W2-T1, W2-T2 | Added `PickerRequest.current_folder` for every mode under D-237. | `Open` and `SaveFiles` had no folder field, so R-238 could not start from `current_folder`. |
| W2-T1 | The service fills `parent_window` from its method argument after decode. | The design decode signature has no `parent_window` parameter. |
| W2-T2 | Added `pub mod picker` in `crates/bower-ui/src/lib.rs` and completed the task after the child timed out. | The task file list omitted the module export needed by `cargo test -p bower-ui picker`. |
