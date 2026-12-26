# ux-ergonomics: wave 7

Depends on: W6
Delivers: The 4 user-approved historical doc cleanups (`Q-3`), verified workspace passing all automated test/lint/format/theme/license gates (`N-1`, `AG-3`), and live desktop manual checklist recorded for sign-off.
Shared interfaces: none.

- [x] W7-T1 Apply the 4 historical doc cleanups, run full workspace verification gate, and finalize `ux-ergonomics` docs | files: docs/initial/tasks.md, docs/theme/tasks.md, docs/ssh/design.md, docs/overlays/design.md, docs/ux-ergonomics/requirements.md, docs/ux-ergonomics/tasks.md, docs/README.md | test: cargo test --workspace && cargo check -p bower --no-default-features && cargo clippy --workspace --all-targets -- -D warnings && cargo fmt --all -- --check && cargo deny check | commit: docs(ux-ergonomics): apply historical doc cleanups and mark ux-ergonomics done
  - Why: R-13, Q-3, N-1, C-1, C-2, C-3, AG-3
  - Context: User explicitly authorized (`Q-3`) the 4 historical doc cleanups:
    - `docs/initial/tasks.md` (L140-145, L172-173): mark D-1 and D-2 closed (resolved in `hyprland-desktop`).
    - `docs/theme/tasks.md` (L9): fix `W3 1/7` -> `W3 7/7`.
    - `docs/ssh/design.md` (L32, L222 vs L247-250): reconcile §1/edge-case cross-tab remote drag note with the Mouse support table (remote rows use Paste, not drag-and-drop).
    - `docs/overlays/design.md` (L26-27, L251-252): update `drag:cancel` risk note to reflect that `DragCancel` is now registered in `full_registry()`.
  - Steps:
    1. Apply the 4 historical doc cleanups at the exact lines listed above.
    2. Run the full automated gate:
       - `cargo test --workspace`
       - `cargo check -p bower --no-default-features`
       - `cargo clippy --workspace --all-targets -- -D warnings`
       - `cargo fmt --all -- --check`
       - `cargo deny check`
    3. Inspect `git diff main..HEAD` to confirm zero secrets, `gpui-kit = "=0.12.0"` untouched (`C-3`), and zero `std::fs` calls in `bower-core/src/` or `bower-ui/src/` (`C-2`).
    4. Update `docs/ux-ergonomics/requirements.md` (`**Status:** done`), `docs/README.md` (`ux-ergonomics` status `done`), and check off all tasks in `docs/ux-ergonomics/tasks.md` and `waves/wave-1.md`–`wave-7.md`.
  - Done when: Every automated gate command exits 0, all 4 historical doc cleanups are applied, and `docs/ux-ergonomics/` reflects `done`.

## Live desktop manual checks

Run on a live Hyprland desktop session after W7-T1 passes:

- [ ] Clicking pane breadcrumb segments navigates immediately; `Ctrl+L` opens the editable path bar with `~` expansion and `Tab` completion (`R-1`).
- [ ] `nav:frecency` lists frequently visited directories, jumps on click/Enter, and persists across restarts (`R-2`).
- [ ] Natural sort (`file2` before `file10`), dirs-first, and case-insensitive toggles work via commands and right-click menu (`R-3`).
- [ ] Symlinks display `-> target`, broken symlinks show broken icon/styling, and `LineMode::All` aligns permissions/size/modified columns (`R-4`).
- [ ] Dragging the sidebar divider and split-pane divider resizes smoothly and double-click resets (`R-5`).
- [ ] Copying/moving over an existing file opens the visual conflict modal with source vs target metadata and working `Apply to all` (`R-6`).
- [ ] Bulk rename works both in the in-app `RenameForm` modal and via `$EDITOR` (launching in terminal for `nvim`/`vim` or directly for GUI editors) (`R-7`).
- [ ] `.tar.zst`, `.tar.xz`, `.tar.bz2`, and `.7z` archives browse, extract, and compress cleanly (`R-8`).
- [ ] Trash browse shows original path, deletion date, and per-mount `.Trash-$uid` entries (`R-9`).
- [ ] `find:current` works on an SSH pane, search opens results in new tab/split, and `find:content` (`rg`) jumps to matching files (`R-10`).
- [ ] Portal file picker displays `size`/`modified` columns, filters with `/`, sorts by header click, allows New Folder in `Open { directory: true }`, resizes visible rows dynamically with window height, opens row right-click menu, and toggles preview (`R-11`, `R-12`).

## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| W7-T1 | Applied the four approved historical doc cleanups in `initial`, `theme`, `ssh`, and `overlays`. | Q-3 approves these exact cleanups. |
| W7-T1 | Verified all automated gates pass: workspace tests, no-default-features check, clippy, fmt, and deny. | N-1 and AG-3 require these commands to exit 0. |
| W7-T1 | Reviewed `git diff main..HEAD` for secrets, `gpui-kit`, `std::fs` in core/UI, and doc scope. | C-2 and C-3 constrain the feature and no secret may enter history. |
| W7-T1 | Left the 10 live desktop manual checks unchecked. | They need a live Hyprland desktop window and no unit test closes them. |
| W7-T1 | Reviewed the final codescan diff against base `36b2001`: 224 new findings. The wave 1-6 tables record 223 of them. | Every finding has a decision row. |
| W7-T1 | Recorded `complexity.cyclomatic` on `write_fixture` in `crates/bower-fs/src/archive.rs:1697`. | This test fixture adds format branches for the four new archive formats. |
| Review fix | Routed async `trash:browse` through a worker that merges Trash items and returns metadata into `state.trash_meta`, with a new async test. | Live desktop mode bypassed the core TrashBrowse metadata path. |
| Review fix | Registered ready root-handled commands for `pane:goto`, `nav:frecency`, `file:bulk-rename`, `file:editor-rename`, and `find:content`; marked local-only commands remote-inapplicable; guarded bulk/editor rename against non-local panes; removed `--wait` for `emacsclient`. | Commands must be discoverable, local-only operations must reject SSH/archive panes, and GNU emacsclient rejects `--wait`. |
| Review fix | Made Esc and backdrop clicks close the picker context menu without closing the picker. | The picker menu needs a dismissal path that keeps the dialog open. |
| Review fix | Streamed content search matches with a `MAX_CONTENT_MATCHES` cap, early kill on cap/cancel, and surfaced ripgrep exit errors. | Avoid unbounded reads and silent empty results on ripgrep syntax errors. |
| Review fix | Applied `Apply to all = false` choices to one conflict and prompted for the next conflict in paste and drag flows. | Unchecking Apply to all must not apply the policy to the whole plan. |
| Review fix | Routed breadcrumb nav-menu keys when `Overlay::None`, added frecency wheel scrolling, added breadcrumb drop targets, and resolved relative per-mount `.trashinfo` paths against the mount root. | Close the remaining minor review findings and support relative per-mount Trash records. |
| Review fix | Reviewed the follow-up codescan diff: 32 new findings, recorded below. | Every new finding has a decision row. |
| Review fix | Recorded `duplication.block` on `duplicate` in `crates/bower-core/src/catalog.rs:998`. | Existing test or implementation style extended by this review fix. |
| Review fix | Recorded `complexity.cyclomatic` on `apply_conflict_to_first` in `crates/bower-core/src/commands/common.rs:583`. | Existing test or implementation style extended by this review fix. |
| Review fix | Recorded `smells.function-length` on `editor_launch_spec` in `crates/bower-core/src/editor_rename.rs:187`. | Existing test or implementation style extended by this review fix. |
| Review fix | Recorded `smells.function-length` on `start_program` in `crates/bower-fs/src/find.rs:466`. | Existing test or implementation style extended by this review fix. |
| Review fix | Recorded `smells.parameter-count` on `run_content_search` in `crates/bower-fs/src/find.rs:546`. | Existing test or implementation style extended by this review fix. |
| Review fix | Recorded `complexity.cyclomatic` on `stream_content_matches` in `crates/bower-fs/src/find.rs:581`. | Existing test or implementation style extended by this review fix. |
| Review fix | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/picker/tests.rs:2030`. | Existing test or implementation style extended by this review fix. |
| Review fix | Recorded `smells.function-length` on `context_menu` in `crates/bower-ui/src/picker/view.rs:1831`. | Existing test or implementation style extended by this review fix. |
| Review fix | Recorded `smells.function-length` on `start_editor_rename` in `crates/bower-ui/src/root/bulk_rename.rs:577`. | Existing test or implementation style extended by this review fix. |
| Review fix | Recorded `smells.function-length` on `submit_drag_conflict` in `crates/bower-ui/src/root/drag.rs:942`. | Existing test or implementation style extended by this review fix. |
| Review fix | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/drag.rs:1267`. | Existing test or implementation style extended by this review fix. |
| Review fix | Recorded `complexity.cyclomatic` on `frecency_key` in `crates/bower-ui/src/root/frecency.rs:455`. | Existing test or implementation style extended by this review fix. |
| Review fix | Recorded `complexity.cyclomatic` on `overlay_panel_key` in `crates/bower-ui/src/root/keys.rs:204`. | Existing test or implementation style extended by this review fix. |
| Review fix | Recorded `smells.nesting-depth` on `frecency_overlay_element` in `crates/bower-ui/src/root/overlay.rs:884`. | Existing test or implementation style extended by this review fix. |
| Review fix | Recorded `smells.function-length` on `frecency_overlay_element` in `crates/bower-ui/src/root/overlay.rs:884`. | Existing test or implementation style extended by this review fix. |
| Review fix | Recorded `smells.function-length` on `breadcrumb_element` in `crates/bower-ui/src/root/render.rs:149`. | Existing test or implementation style extended by this review fix. |
| Review fix | Recorded `complexity.cyclomatic` on `begin_local_read` in `crates/bower-ui/src/root/root_mode.rs:159`. | Existing test or implementation style extended by this review fix. |
| Review fix | Recorded `smells.function-length` on `begin_local_read` in `crates/bower-ui/src/root/root_mode.rs:159`. | Existing test or implementation style extended by this review fix. |
| Review fix | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/root_mode.rs:210`. | Existing test or implementation style extended by this review fix. |
| Review fix | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/root_mode.rs:300`. | Existing test or implementation style extended by this review fix. |
| Review fix | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/root_mode.rs:317`. | Existing test or implementation style extended by this review fix. |
| Review fix | Recorded `complexity.cyclomatic` on `apply_local_listing` in `crates/bower-ui/src/root/root_mode.rs:340`. | Existing test or implementation style extended by this review fix. |
| Review fix | Recorded `smells.function-length` on `apply_local_listing` in `crates/bower-ui/src/root/root_mode.rs:340`. | Existing test or implementation style extended by this review fix. |
| Review fix | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/root_mode.rs:344`. | Existing test or implementation style extended by this review fix. |
| Review fix | Recorded `complexity.cyclomatic` on `entry_navigation` in `crates/bower-ui/src/root/root_mode.rs:566`. | Existing test or implementation style extended by this review fix. |
| Review fix | Recorded `smells.function-length` on `entry_navigation` in `crates/bower-ui/src/root/root_mode.rs:566`. | Existing test or implementation style extended by this review fix. |
| Review fix | Recorded `complexity.cyclomatic` on `sidebar_navigation` in `crates/bower-ui/src/root/root_mode.rs:679`. | Existing test or implementation style extended by this review fix. |
| Review fix | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/root_mode.rs:789`. | Existing test or implementation style extended by this review fix. |
| Review fix | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/root_mode.rs:809`. | Existing test or implementation style extended by this review fix. |
| Review fix | Recorded `complexity.cyclomatic` on `tick_content_search` in `crates/bower-ui/src/root/search.rs:1087`. | Existing test or implementation style extended by this review fix. |
| Review fix | Recorded `smells.nesting-depth` on `tick_content_search` in `crates/bower-ui/src/root/search.rs:1087`. | Existing test or implementation style extended by this review fix. |
| Review fix | Recorded `smells.function-length` on `tick_content_search` in `crates/bower-ui/src/root/search.rs:1087`. | Existing test or implementation style extended by this review fix. |
| Manual test fix | Added breadcrumb separators, bar divider, and `pane_header` spacing. | Breadcrumb segments were jammed together with no visual divider. |
| Manual test fix | Allowed a file drop into a child directory of its parent in `zone_for`, and kept native drag-out wiring. | The old zone rule rejected same-parent child targets, so dropped files did nothing after spring-load. |
| Manual test fix | Showed an empty `★ Favorites` heading as a drop target and accepted drops on it. | Users need a visible favorite target before any favorites exist. |
| Manual test fix | Added the Sort section to all pane-row context menus. | Sort controls were only in the empty-pane menu. |
| Manual test fix | Redesigned the bulk rename modal with sections, spacing, preview box, mode hint, and aligned footer actions. | The old layout was cramped and showed raw fields without structure. |
| Manual test fix | Hid the Paste button for the Archive name prompt. | The clipboard button added noise to the compress name dialog. |
| Manual test fix | Recorded `complexity.cyclomatic` on `ids_for_target` in `crates/bower-ui/src/menu.rs:300`. | Existing test or implementation style extended by this manual-test fix. |
| Manual test fix | Recorded `smells.function-length` on `ids_for_target` in `crates/bower-ui/src/menu.rs:300`. | Existing test or implementation style extended by this manual-test fix. |
| Manual test fix | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/menu.rs:303`. | Existing test or implementation style extended by this manual-test fix. |
| Manual test fix | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/menu.rs:385`. | Existing test or implementation style extended by this manual-test fix. |
| Manual test fix | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/menu.rs:419`. | Existing test or implementation style extended by this manual-test fix. |
| Manual test fix | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/menu.rs:478`. | Existing test or implementation style extended by this manual-test fix. |
| Manual test fix | Recorded `smells.function-length` on `every_target_builds_the_expected_entries` in `crates/bower-ui/src/menu.rs:1158`. | Existing test or implementation style extended by this manual-test fix. |
| Manual test fix | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/menu.rs:1436`. | Existing test or implementation style extended by this manual-test fix. |
| Manual test fix | Recorded `complexity.cyclomatic` on `bulk_rename_overlay_element` in `crates/bower-ui/src/root/overlay.rs:461`. | Existing test or implementation style extended by this manual-test fix. |
| Manual test fix | Recorded `smells.function-length` on `bulk_rename_overlay_element` in `crates/bower-ui/src/root/overlay.rs:461`. | Existing test or implementation style extended by this manual-test fix. |
| Manual test fix | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/overlay.rs:504`. | Existing test or implementation style extended by this manual-test fix. |
| Manual test fix | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/overlay.rs:517`. | Existing test or implementation style extended by this manual-test fix. |
| Manual test fix | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/overlay.rs:599`. | Existing test or implementation style extended by this manual-test fix. |
| Manual test fix | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/overlay.rs:627`. | Existing test or implementation style extended by this manual-test fix. |
| Manual test fix | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/overlay.rs:655`. | Existing test or implementation style extended by this manual-test fix. |
| Manual test fix | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/overlay.rs:683`. | Existing test or implementation style extended by this manual-test fix. |
| Manual test fix | Recorded `smells.function-length` on `text_element` in `crates/bower-ui/src/root/overlay.rs:1617`. | Existing test or implementation style extended by this manual-test fix. |
| Manual test fix | Recorded `smells.function-length` on `breadcrumb_element` in `crates/bower-ui/src/root/render.rs:149`. | Existing test or implementation style extended by this manual-test fix. |
| Manual test fix | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/render.rs:156`. | Existing test or implementation style extended by this manual-test fix. |
| Manual test fix | Recorded `complexity.cyclomatic` on `element_with` in `crates/bower-ui/src/sidebar.rs:251`. | Existing test or implementation style extended by this manual-test fix. |
| Manual test fix | Recorded `smells.function-length` on `element_with` in `crates/bower-ui/src/sidebar.rs:251`. | Existing test or implementation style extended by this manual-test fix. |
| Manual test fix | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/sidebar.rs:348`. | Existing test or implementation style extended by this manual-test fix. |
| Manual test fix | Recorded `complexity.cyclomatic` on `builtin` in `crates/bower-ui/src/surface.rs:236`. | Existing test or implementation style extended by this manual-test fix. |
| Manual test fix | Recorded `smells.function-length` on `builtin` in `crates/bower-ui/src/surface.rs:236`. | Existing test or implementation style extended by this manual-test fix. |
| Manual test fix | Added a translucent drag ghost chip that follows the pointer and shows the dragged name with a count for multi-item drags. | Dragging gave no visual feedback while the pointer moved. |
| Manual test fix | Recorded `smells.function-length` on `frame_element` in `crates/bower-ui/src/root/render.rs:966`. | Existing style extended by the drag ghost. |
| Manual test fix | Rebuilt the root views on drag release after the drop mutates state. | A sidebar favorite drop changed state but left the drawn sidebar stale until the next navigation. |
| Manual test fix | Recorded `complexity.cyclomatic` on `sidebar_element` in `crates/bower-ui/src/root/render.rs:667`. | Existing sidebar and render code extended by this fix. |
| Manual test fix | Recorded `smells.function-length` on `sidebar_element` in `crates/bower-ui/src/root/render.rs:667`. | Existing sidebar and render code extended by this fix. |
| Manual test fix | Recorded `smells.function-length` on `render` in `crates/bower-ui/src/root/render.rs:1206`. | Existing sidebar and render code extended by this fix. |
| Manual test fix | Removed mount rows from the sidebar fixed places. The sidebar keeps only home folders, saved servers, and favorites. Picker places keep their mount rows. | The user confirmed no rows outside the home directory are needed in the sidebar. |
| Manual test fix | Recorded `smells.function-length` on `ssh_sidebar_server_rows_keep_cursor_and_section_order_before_favorites` in `crates/bower-core/src/sidebar.rs:1132`. | Existing sidebar code extended by this change. |
| Manual test fix | Recorded `smells.function-length` on `build_state` in `crates/bower/src/main.rs:737`. | Existing sidebar code extended by this change. |
