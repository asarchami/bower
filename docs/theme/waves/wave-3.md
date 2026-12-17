# theme: wave 3

Depends on: W2
Delivers: Every view reads colours, border widths, radius, and shadow from the theme helpers.
Shared interfaces: `docs/theme/design.md` sections Data and interfaces, Border site map, and Radius map.

- [x] W3-T1 Theme the window shell | files: crates/bower-ui/src/shell.rs | test: `cargo test -p bower-ui shell` | commit: `feat(ui): theme the window shell`
  - Why: R-242, R-243, D-244
  - Context: Read `crates/bower-ui/src/shell.rs` and the Border site map.
  - Steps:
    1. Remove the local `colour` fallback helper and the `hex` import. Read `pane_bg` and `border` with `colour::token`.
    2. Replace the fixed region left border width with `px(self.theme.border.width)`.
    3. Add a shell test that a theme border width of 3 gives a 3 px region border.
  - Done when: `shell.rs` holds no hex fallback and reads border width from the theme.
  - Watch: Do not add a radius or shadow to the window region.

- [x] W3-T2 Theme the root frame borders | files: crates/bower-ui/src/root/render.rs | test: `cargo test -p bower-ui root` | commit: `feat(ui): theme root frame borders`
  - Why: R-242, R-243
  - Context: Read `set_hover_tokens`, `pane_box`, and `region` in `crates/bower-ui/src/root/render.rs`.
  - Steps:
    1. Replace the local hex fallbacks in `set_hover_tokens` with `colour::token`.
    2. Replace the fixed pane border width in `pane_box` and the fixed region left border in `region` with `px(theme.border.width)`.
    3. Keep the hover and cursor values on the component theme tokens.
  - Done when: `root/render.rs` holds no hex literal and reads border widths from the theme. The W4 source scan sees no literal.
  - Watch: Do not edit `root/overlay.rs` or root test files in this task.

- [x] W3-T3 Theme floating panels with radius, shadow, and border width | files: crates/bower-ui/src/root/overlay.rs | test: `cargo test -p bower-ui root` | commit: `feat(ui): theme panels with radius and shadow`
  - Why: R-242 to R-245, D-242, D-245, D-247
  - Context: Read `panel` and the field and menu code in `crates/bower-ui/src/root/overlay.rs`. Read the Radius map.
  - Steps:
    1. In `panel`, set the border width from `border.width`, the corner radius from `colour::radius(&self.theme, "panel")`, and `.shadow(colour::shadow(&self.theme))`.
    2. Set the menu separator height from `border.width`.
    3. Use `border.width` for focused field and control outlines with the accent colour.
    4. Keep the search panel opacity at `0.92`.
  - Done when: Every `panel()` surface reads its border width, radius, and shadow from the theme. The W4 source scan sees the helper calls.
  - Watch: GPUI does not clip children to a rounded corner. Keep panel padding large enough for the radius.

- [ ] W3-T4 Theme picker controls and rows | files: crates/bower-ui/src/picker/view.rs, crates/bower-ui/src/picker/tests.rs | test: `cargo test -p bower-ui picker` | commit: `feat(ui): theme picker controls and rows`
  - Why: R-242 to R-244, N-51
  - Context: Read `crates/bower-ui/src/picker/view.rs` and the picker token tests. Read the Border site map and Radius map.
  - Steps:
    1. Replace every `transparent_black()` with the `palette.transparent` token.
    2. Set focused field and control outlines to `border.width`. Set the active places and entry row left bar to `border.focus_width`.
    3. Set row radius from `radius.row`. Set field, button, combo, and choice radius from `radius.control`.
    4. Add or extend picker tests for row fill tokens and the active marker token. Do not add a shadow to the picker window.
  - Done when: Picker colours, border widths, and radius come from the theme. The picker has no local colour literal.
  - Watch: The picker has no floating panel. Do not apply `shadow` there.

- [ ] W3-T5 Use theme tokens in notifications | files: crates/bower-ui/src/notification.rs | test: `cargo test -p bower-ui notification` | commit: `feat(ui): use theme tokens in notifications`
  - Why: R-242, AG-39
  - Context: Read `crates/bower-ui/src/notification.rs` and `colour::token`.
  - Steps:
    1. Remove the local `palette` helper and the `hex` import.
    2. Read `palette.rejected` and `palette.muted` through `colour::token`.
    3. Add a test that a missing theme gives the shared fallback pair.
  - Done when: Notification rows read their colours through the shared helper and hold no hex fallback.
  - Watch: Keep the row text and click behavior unchanged.

- [ ] W3-T6 Theme the status bar border | files: crates/bower-ui/src/status.rs | test: `cargo test -p bower-ui` | commit: `feat(ui): theme the status bar border`
  - Why: R-242, R-243, D-244
  - Context: Read `crates/bower-ui/src/status.rs` and the Border site map.
  - Steps:
    1. Set the top border width from `border.width`.
    2. Keep every colour on `colour::token`.
    3. Add a status bar test for a non-default border width.
  - Done when: `status.rs` holds no fixed border width or local colour literal.
  - Watch: Do not edit shared test files in this task.

- [ ] W3-T7 Theme sidebar and pane row markers | files: crates/bower-ui/src/sidebar.rs, crates/bower-ui/src/pane.rs | test: `cargo test -p bower-ui` | commit: `feat(ui): theme row markers`
  - Why: R-242 to R-244, D-244
  - Context: Read the row and heading code in `crates/bower-ui/src/sidebar.rs` and `crates/bower-ui/src/pane.rs`.
  - Steps:
    1. Replace `transparent_black()` in `sidebar.rs` with the `palette.transparent` token. Keep the pane row background marker.
    2. Set the active row left bar width from `border.focus_width`.
    3. Set heading and row border widths from `border.width`. Apply `radius.row` to rows where the list item supports a corner radius.
  - Done when: The sidebar and pane read marker width and colour from the theme.
  - Watch: Keep row height and text position unchanged.
