# main-panel: wave 8

Depends on: W7
Delivers: Verification fixes: syncing `tab.focus` on `Ctrl+h`/`Ctrl+l` wrap, hidden-tabbar `,,` anchor, and `View settings` popover anchor.
Shared interfaces: `docs/main-panel/design.md` (`Mouse support`, `Testing`)

- [x] W8-T1 Sync `tab.focus` on region wrap | files: crates/bower-core/src/commands/nav_cmds.rs, crates/bower-core/src/commands/tests/nav.rs, crates/bower-ui/src/root/keys.rs | test: cargo test -p bower-core && cargo test -p bower-ui | commit: fix(core): sync tab.focus when Ctrl+h/Ctrl+l wraps onto a pane
  - Why: R-11, C-2
  - Done when: wrap tests pass.

- [x] W8-T2 Fix hidden-tabbar `,,` anchor and `View settings` popover anchor | files: crates/bower-ui/src/root/keys.rs, crates/bower-ui/src/root/frecency.rs, crates/bower-ui/src/root/render.rs, crates/bower-ui/src/root/tests/drag.rs, crates/bower-ui/src/root/tests/menu.rs, crates/bower-fs/src/local.rs, crates/bower-fs/src/sort.rs, crates/bower-fs/src/lib.rs | test: cargo test -p bower-ui && cargo test -p bower-ui --test theme && cargo clippy --workspace --all-targets -- -D warnings && cargo fmt --all -- --check | commit: fix(ui): fix hidden tabbar anchor and popover anchor
  - Why: R-5, R-13, C-2
  - Steps:
    1. Anchor `,,` correctly with a hidden tab bar.
    2. Anchor the `View settings` popover near its toolbar button.
  - Done when: workspace tests, theme scan, clippy, and rustfmt pass.
