# theme-surfaces: wave 4

Depends on: W3
Delivers: Every view draws its surface style from `surface::resolve`, including every picker area.
Shared interfaces: `docs/theme-surfaces/design.md` sections Data and interfaces, Surface map, and Decisions D-262 and D-263.

- [x] W4-T1 Theme root frame, shell, drag marks, pane header, prompt, and all overlay surfaces | files: crates/bower-ui/src/root/overlay.rs, crates/bower-ui/src/root/render.rs, crates/bower-ui/src/root/drag.rs, crates/bower-ui/src/shell.rs | test: `cargo test -p bower-ui root && cargo test -p bower-ui shell` | commit: `feat(ui): theme root and overlay surfaces`
  - Why: R-251 to R-263, D-258, D-260, D-263
  - Context: Read `root/overlay.rs`, `root/render.rs`, `root/drag.rs`, `shell.rs`, and the design Surface map rows for `window`, `pane_empty`, `pane_header`, `prompt`, `drag`, and all overlay surfaces.
  - Steps:
    1. Change `panel` to take a surface name. Map every call site and the notification area to its design name.
    2. Resolve each surface once per panel frame. Apply its colours, font, heading, border, radius, shape, caret, separator, opacity, and shadow. Apply `notices` and `tasks` padding once at 16/12.
    3. Apply `pane_empty` to the empty column and `drag` to drag marks. Apply the `status` height from the surface in the status bar container. Update `set_hover_tokens` to read the resolved `pane` surface.
    4. Update `root` tests for surface names, independent overrides, shadow scope, and the default look.
  - Done when: `cargo test -p bower-ui root && cargo test -p bower-ui shell` passes and every mapped surface reads its named style.
  - Watch: Do not edit `sidebar.rs`, `pane.rs`, `tasks.rs`, or picker files in this task.

- [ ] W4-T2 Theme the sidebar surface | files: crates/bower-ui/src/sidebar.rs | test: `cargo test -p bower-ui sidebar` | commit: `feat(ui): theme sidebar surface`
  - Why: R-251 to R-263, N-52, N-53
  - Context: Read `sidebar.rs` and the `sidebar` row of the Surface map.
  - Steps:
    1. Resolve the `sidebar` surface once per frame.
    2. Apply its colours, heading, font, border marker, radius, item spacing, and icon width.
    3. Add tests for a sidebar override and the default look.
  - Done when: `cargo test -p bower-ui sidebar` passes and `sidebar.rs` holds no local style literal.
  - Watch: Keep row height and text position unchanged for the default theme.

- [ ] W4-T3 Theme the pane surface | files: crates/bower-ui/src/pane.rs, crates/bower-ui/src/root/list.rs, crates/bower-ui/src/root/search.rs | test: `cargo test -p bower-ui pane && cargo test -p bower-ui root` | commit: `feat(ui): theme pane surface`
  - Why: R-251 to R-263, N-52, N-53, D-262
  - Context: Read `pane.rs`, `root/list.rs`, `root/search.rs`, and the `pane` and `drag` rows of the Surface map.
  - Steps:
    1. Resolve the `pane` surface for rows, markers, icons, spacing, and radius. Use the `drag` surface for pane drop marks.
    2. Resolve the pane style once in each caller and pass it to the row height math. Update `root/list.rs` and `root/search.rs` callers.
    3. Add tests for a pane override, row height, and the default look.
  - Done when: `cargo test -p bower-ui pane && cargo test -p bower-ui root` passes and `pane.rs` holds no local style literal.
  - Watch: Each caller resolves the pane style once. Do not resolve per rendered row.

- [ ] W4-T4 Theme tab bar and status surfaces | files: crates/bower-ui/src/tabbar.rs, crates/bower-ui/src/status.rs | test: `cargo test -p bower-ui tabbar && cargo test -p bower-ui status` | commit: `feat(ui): theme tab and status surfaces`
  - Why: R-251 to R-263, N-52, N-53
  - Context: Read `tabbar.rs`, `status.rs`, and the `tabbar` and `status` rows of the Surface map.
  - Steps:
    1. Resolve each surface once per frame.
    2. Apply colours, font, border, radius, padding, gap, and chip or bar height values.
    3. Add override and default look tests for both surfaces.
  - Done when: `cargo test -p bower-ui tabbar && cargo test -p bower-ui status` passes.
  - Watch: The default tab bar and status bar keep no corner radius.

- [ ] W4-T5 Theme notices and tasks surfaces | files: crates/bower-ui/src/notification.rs, crates/bower-ui/src/tasks.rs | test: `cargo test -p bower-ui notification && cargo test -p bower-ui tasks` | commit: `feat(ui): theme notice and task surfaces`
  - Why: R-251 to R-263, N-52, N-53
  - Context: Read `notification.rs`, `tasks.rs`, and the `notices` and `tasks` rows of the Surface map.
  - Steps:
    1. Resolve `notices` and `tasks` once per frame.
    2. Apply colours, font, heading, padding, gap, border, radius, and shadow. Move the duplicated notice and task padding into the 16/12 surface default and remove the inner copy.
    3. Add tests for override and default look.
  - Done when: `cargo test -p bower-ui notification && cargo test -p bower-ui tasks` passes.
  - Watch: Keep click behavior and row text unchanged. Keep the combined 16/12 notice and task padding.

- [ ] W4-T6 Theme every picker surface | files: crates/bower-ui/src/picker/view.rs, crates/bower-ui/src/picker/tests.rs | test: `cargo test -p bower-ui picker` | commit: `feat(ui): theme picker surfaces`
  - Why: R-251 to R-263, N-52, N-53, A-131, D-251, D-254
  - Context: Read `picker/view.rs`, `picker/tests.rs`, and the `picker_*` rows of the Surface map.
  - Steps:
    1. Resolve all ten picker surfaces once per frame, including `picker_new_folder`.
    2. Apply each style to its elements. Use `picker_entries` row height. Apply caret and border values to fields and buttons. Keep `picker_entries` item padding at 8/0 and empty area at 6/4.
    3. Update `picker/tests.rs` style assertions and add override, isolation, and default look tests.
  - Done when: `cargo test -p bower-ui picker` passes and every picker area reads its own surface.
  - Watch: Do not add a shadow to the picker window unless the user sets a `picker_window` shadow key.

## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| W4-T1 | Draw a border on window, pane header, pane empty column, and prompt only when the surface sets a border colour or width. | Those views draw no border today, so the old theme keeps its look (R-259, AG-44). |
| W4-T1, W4-T6 | Keep fixed layout offsets and flex shrink guards in named module constants. | The scan rejects style call literals, but layout offsets stay outside the theme (N-54). |
| W4-T5 | Pass one resolved notices or tasks style into the rows view. | One panel frame resolves its surface one time (N-53). |
