# theming: wave 7

Depends on: W6
Delivers: Fixes from `feature-verify` — resets `hover_token_set` on `view:toggle-theme` so GPUI list hover/active tokens update immediately in Light/Dark mode, applies `style.icon_size` to pane and picker entry icons, and replaces remaining `heading_size` caption uses with `small_size`.
Shared interfaces: `docs/theming/design.md` (`Approach` steps 3–4)

- [x] W7-T1 Reset `hover_token_set` on theme toggle, apply `icon_size` to pane/picker icons, and replace leftover `heading_size` caption uses | files: crates/bower-ui/src/root/commands.rs, crates/bower-ui/src/pane.rs, crates/bower-ui/src/picker/view.rs, crates/bower-ui/src/root/overlay.rs, crates/bower-ui/src/root/drag.rs | test: cargo test -p bower-ui && cargo test -p bower-ui --test theme && cargo clippy --workspace --all-targets -- -D warnings && cargo fmt --all -- --check | commit: fix(ui): refresh hover tokens on theme toggle, apply pane/picker icon_size, and use small_size
  - Why: R-4, R-5, R-8
  - Context: Read `crates/bower-ui/src/root/commands.rs:167-176` (`sync_theme_toggle`), `crates/bower-ui/src/root/events.rs:314-316` (`apply_config_reload`), `crates/bower-ui/src/pane.rs:1101-1106` (`PaneDelegate::row_icon`), `crates/bower-ui/src/picker/view.rs:1739-1744` (`PickerView::entry_row`), `crates/bower-ui/src/root/overlay.rs:2212,2229` (`task_panel_element`), and `crates/bower-ui/src/root/drag.rs:568,573` (`sidebar_available_width`).
  - Steps:
    1. In `crates/bower-ui/src/root/commands.rs` (`sync_theme_toggle`), set `self.hover_token_set = false;` when `view:toggle-theme` flips `self.theme.mode` (matching `apply_config_reload` in `events.rs:316`), so `prepare_frame` refreshes GPUI's global `list_hover`/`list_active`/`list_active_border` tokens on the very next frame. Add a unit test asserting `hover_token_set` resets to `false` on `view:toggle-theme`.
    2. In `crates/bower-ui/src/pane.rs` (`PaneDelegate::row_icon`) and `crates/bower-ui/src/picker/view.rs` (`PickerView::entry_row`), apply `.text_size(px(style.icon_size))` to the entry icon element so `[icons] size` and `[main.pane] icon_size` overrides resize pane and picker icons (`R-5`). Add unit tests verifying a custom `[icons] size` / `[main.pane] icon_size` reaches both pane and picker entry icon styles.
    3. In `crates/bower-ui/src/root/overlay.rs:2212,2229` (`CANCEL_ACTION`) and `crates/bower-ui/src/root/drag.rs:568,573` (`sidebar_available_width`), replace `style.heading_size` with `style.small_size` (`R-4`).
  - Done when: `cargo test -p bower-ui && cargo test -p bower-ui --test theme && cargo clippy --workspace --all-targets -- -D warnings && cargo fmt --all -- --check` all pass.
  - Watch: Do not introduce any literal `px(...)`, colour, or spacing values (`tests/theme.rs`).

## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| W7-T1 | Added a picker `entry_icon_cell` helper for the icon cell | It applies `style.icon_size` and keeps `entry_row` shorter than before this task. |
| W7-T1 | Left pre-existing codescan findings in `picker/view.rs` and `root/overlay.rs` | `entry_row` and `task_panel_element` exceed the same limits at the wave base. The task touches the files but does not increase those limits. |
