# file-picker: wave 3

Depends on: W2
Delivers: The D-Bus FileChooser service and the picker window view with pointer and accessibility paths.
Shared interfaces: design.md sections "Data and interfaces", "Mouse support", and "Edge cases and errors".

- [x] W3-T1 Add FileChooser service and Request objects | files: crates/bower-portal/src/service.rs, crates/bower-portal/src/channel.rs, crates/bower-portal/src/request_object.rs, crates/bower-portal/src/lib.rs, scripts/test-file-picker-portal.sh | test: `cargo test -p bower-portal service && bash -n scripts/test-file-picker-portal.sh` | commit: `feat(portal): serve file chooser backend with request objects`
  - Why: R-225, R-228, R-237, N-46, N-47, AG-33, AG-36, AG-38, D-222, D-231, D-232
  - Context: Read `design.md` sections "Approach" steps 5 and 6 and "Data and interfaces". Read `crates/bower/src/portal.rs` and `crates/bower/tests/common/mod.rs` for the zbus and private-bus patterns.
  - Steps:
    1. Add the `oneshot` waker channel for one pending method reply. Wake it from `Close`.
    2. Export `org.freedesktop.impl.portal.FileChooser` at the backend bus name and object path. Implement `OpenFile`, `SaveFile`, and `SaveFiles`.
    3. Validate the caller owner of `org.freedesktop.portal.Desktop` and the handle path. Reject a bad or duplicate handle with response `2`.
    4. Export the Request object at the exact handle path before the wait. Emit `Created`. Add `Close`.
    5. Leave the method reply pending until accept, cancel, or close. Reply `1` on cancel or close. Reply `2` on failed or bad input.
    6. Remove the Request object and request entry after the reply. Keep two concurrent requests separate.
    7. Add private-bus tests and the opt-in live frontend script.
  - Done when: Both test commands pass. The private-bus tests prove accept, cancel, `Close`, bad input, two requests, and object removal.
  - Watch: Do not block the zbus executor on a channel. Do not add a channel dependency. Drop a late result.

- [x] W3-T2 Add picker view and window boot | files: crates/bower-ui/src/picker/{mod.rs,view.rs,run.rs,tests.rs}, assets/i18n/en-US/bower.ftl | test: `cargo test -p bower-ui picker` | commit: `feat(ui): render picker view`
  - Why: R-229, R-234, R-235, R-236, N-46, N-48, C-44, C-46, AG-37, A-110, D-230, D-232
  - Context: Read `design.md` sections "Approach" steps 8 to 10, "Mouse support", and "Keyboard and accessibility". Read `crates/bower-ui/src/root/tests/search.rs` for label and pointer tests.
  - Steps:
    1. Add `PickerView` and draw the title, path bar, places, list, filter, choices, save name, New Folder, Cancel, Accept, overwrite row, and error line.
    2. Use theme tokens from `colour::token` and Fluent ids in `bower.ftl`. Replace no existing message id.
    3. Add stable ids, hover state, accessible role, name, and state for each clickable control and row.
    4. Call one `PickerAction` from each key path and pointer path. Cover left click, double click, right click, wheel, and rejected drop per the Mouse support table.
    5. Add `run` to open one GPUI window per request and keep a request-to-window map. Send Cancel on window close.
    6. Run storage reads and New Folder calls on the io worker. Send one outcome per request and drop late actions.
    7. Add view tests for labels, hover, pointer parity, focus walk, and close.
  - Done when: `cargo test -p bower-ui picker` passes. Manual check M-1 covers the live window.
  - Watch: No backdrop exists in a separate window. Do not attach a parent window. Keep no direct file call in the view.

## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| W3-T1 | Used `RequestId` strings and in-process channel types from `bower-portal::channel`; the W4 adapter converts them for the UI runner. | The design signature keeps the service free of GPUI and leaves channel wiring to boot. |
| W3-T2 | Kept `PickerRequestMessage` and the outcome `mpsc` in `bower-ui` instead of importing `bower-portal`. | `bower-portal` depends on `bower-ui`, so the reverse import would make a crate cycle. |
