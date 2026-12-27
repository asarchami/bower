# main-panel: wave 9

Depends on: W8
Delivers: Fixes from the second `feature-verify` pass: scroll-aware `,,` menu anchors, `Ctrl+j` path-bar cancellation, keyboard parity for sorting and property copy, popover hover tokens, and R-7 timestamp wording plus task-file scope lists.
Shared interfaces: `docs/main-panel/design.md` (`Mouse support`, `Testing`)

- [x] W9-T1 Fix scroll-aware pane menu anchors, `Ctrl+j` path-bar exit, and C-2 keyboard parity gaps | files: crates/bower-ui/src/root/keys.rs, crates/bower-ui/src/root/overlay.rs, crates/bower-ui/src/root/list.rs, crates/bower-ui/src/root/mod.rs, crates/bower-ui/src/root/commands.rs, crates/bower-ui/src/pane.rs, crates/bower-ui/src/properties.rs, crates/bower-ui/src/root/render.rs, crates/bower-core/src/commands/view_cmds.rs, crates/bower-core/src/catalog.rs, crates/bower-core/src/commands/mod.rs, crates/bower-core/tests/registry.rs, crates/bower-core/src/commands/tests/view.rs, crates/bower-ui/src/root/tests/drag.rs, crates/bower-ui/src/root/tests/menu.rs, crates/bower-ui/src/root/tests/nav_ux.rs, crates/bower-fs/src/desktop_apps.rs, crates/bower-fs/src/sort.rs | test: cargo test -p bower-ui && cargo test -p bower-core && cargo test -p bower-ui --test theme && cargo clippy --workspace --all-targets -- -D warnings && cargo fmt --all -- --check | commit: fix(ui): anchor pane menus with scroll and close C-2 keyboard gaps
  - Why: R-3, R-5, R-12, R-13, C-2
  - Done when: listed verification commands pass.

- [x] W9-T2 Reconcile R-7 timestamp wording and task-file scope records | files: docs/main-panel/requirements.md, docs/main-panel/design.md, docs/main-panel/tasks.md, docs/main-panel/waves/wave-1.md, docs/main-panel/waves/wave-2.md, docs/main-panel/waves/wave-3.md, docs/main-panel/waves/wave-6.md, docs/main-panel/waves/wave-7.md, docs/main-panel/waves/wave-8.md | test: grep -q 'Changed' docs/main-panel/requirements.md && grep -q 'W9-T1' docs/main-panel/tasks.md | commit: docs(main-panel): reconcile timestamp wording and task file scope
  - Why: R-7, C-2, AG-2
  - Done when: R-7 uses `Modified/Accessed/Changed` and task files reconcile.
