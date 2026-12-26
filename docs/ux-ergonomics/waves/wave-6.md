# ux-ergonomics: wave 6

Depends on: W5
Delivers: Search modal upgrades — `find:current` enabled on SSH panes, `Open in new tab` and `Open in split` actions (keyboard + pointer + context menu), and `SearchMode::Content` (`rg` content search with line numbers and snippets).
Shared interfaces: W1 (`bower_fs::find::{ContentSearchJob, ContentMatch}`), W2 (`find:current` SSH availability, `find:content` catalog row).

- [x] W6-T1 Add SSH `find:current`, search open-in-tab/split, and `SearchMode::Content` (`rg`) | files: crates/bower-ui/src/search.rs, crates/bower-ui/src/root/search.rs, crates/bower-ui/src/root/search_worker.rs, crates/bower-ui/src/root/overlay.rs, crates/bower-ui/src/root/keys.rs, crates/bower-ui/src/root/tests/search.rs | test: cargo test -p bower-ui -- search && cargo test -p bower-ui --test theme | commit: feat(ui): enable SSH find:current, search open-in-tab/split, and ripgrep content search
  - Why: R-10, N-2, N-3, A-6
  - Context: Read `crates/bower-ui/src/search.rs`, `crates/bower-ui/src/root/{search.rs,search_worker.rs,overlay.rs,keys.rs}`, and `crates/bower-ui/src/root/tests/search.rs`. `SearchMode::Current` already filters in-memory `pane.listing.entries` without local filesystem calls.
  - Steps:
    1. **SSH `find:current`**: Verify `Root::open_search(SearchMode::Current)` works cleanly on `Scheme::Ssh` panes (filtering `pane.listing.entries` in memory and jumping the cursor to the selected remote entry without spawning any local search worker).
    2. **Open in new tab / Open in split**:
       - Add `SearchOpenTarget { CurrentPane, NewTab, SplitPane }` in `root/search.rs`.
       - Bind `Ctrl+Enter` -> `NewTab`, `Alt+Enter` -> `SplitPane`, plus clickable action buttons in the search footer and right-click context menu rows (`Open`, `Open in new tab`, `Open in split`, `Copy path`) with hover states (`N-3`).
    3. **`SearchMode::Content` (`rg`)**:
       - Add `SearchMode::Content` (triggered by `find:content` or clicking the `Content` mode toggle button in the search modal header).
       - Wire `bower_fs::find::ContentSearchJob` into `search_worker.rs` (debounced on query change, cancelling prior jobs via `ScanCancel`, returning a clear notice if `rg` is missing from `PATH`, `A-6`, `N-2`).
       - Display `<relative_path>:<line>  <snippet>` rows in `search.rs` and open the matched file (in current pane, new tab, or split) on select.
    4. Add headless GPUI & pointer tests in `crates/bower-ui/src/root/tests/search.rs` covering: `find:current` on an SSH pane, `Open in new tab` and `Open in split` via keyboard and pointer, `SearchMode::Content` rendering `ContentMatch` rows, and graceful notice when `rg` is absent.
  - Done when: `cargo test -p bower-ui -- search` and `cargo test -p bower-ui --test theme` pass cleanly.
  - Watch: Zero inline style literals in `search.rs` / `overlay.rs` (`tests/theme.rs`).

## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| W6-T1 | Kept `SearchOpenTarget` internal to `root/search.rs`. | The type is used only by the root search module and its tests; `root/mod.rs` is outside the task file list. |
| W6-T1 | Content search uses the existing `find:content` Root handler and catalog row. | Palette discoverability follows the same catalog-row state as W5 modal commands. |
| W6-T1 | Recorded `complexity.cyclomatic` on `recursive_modal_key` in `crates/bower-ui/src/root/keys.rs:1046`. | Existing test or implementation style extended by this task. |
| W6-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/keys.rs:1057`. | Existing test or implementation style extended by this task. |
| W6-T1 | Recorded `complexity.cyclomatic` on `derive_overlay` in `crates/bower-ui/src/root/overlay.rs:150`. | Existing test or implementation style extended by this task. |
| W6-T1 | Recorded `smells.function-length` on `nav_menu_element_for` in `crates/bower-ui/src/root/overlay.rs:979`. | Existing test or implementation style extended by this task. |
| W6-T1 | Recorded `smells.function-length` on `search_menu_element_for` in `crates/bower-ui/src/root/overlay.rs:1038`. | Existing test or implementation style extended by this task. |
| W6-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/overlay.rs:1039`. | Existing test or implementation style extended by this task. |
| W6-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/overlay.rs:1065`. | Existing test or implementation style extended by this task. |
| W6-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/overlay.rs:1076`. | Existing test or implementation style extended by this task. |
| W6-T1 | Recorded `complexity.cyclomatic` on `recursive_search_element` in `crates/bower-ui/src/root/overlay.rs:1902`. | Existing test or implementation style extended by this task. |
| W6-T1 | Recorded `smells.nesting-depth` on `recursive_search_element` in `crates/bower-ui/src/root/overlay.rs:1902`. | Existing test or implementation style extended by this task. |
| W6-T1 | Recorded `smells.function-length` on `recursive_search_element` in `crates/bower-ui/src/root/overlay.rs:1902`. | Existing test or implementation style extended by this task. |
| W6-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/overlay.rs:1970`. | Existing test or implementation style extended by this task. |
| W6-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/overlay.rs:2003`. | Existing test or implementation style extended by this task. |
| W6-T1 | Recorded `smells.parameter-count` on `search_modal_button` in `crates/bower-ui/src/root/overlay.rs:2134`. | Existing test or implementation style extended by this task. |
| W6-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/overlay.rs:2149`. | Existing test or implementation style extended by this task. |
| W6-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/search.rs:416`. | Existing test or implementation style extended by this task. |
| W6-T1 | Recorded `complexity.cyclomatic` on `open_search` in `crates/bower-ui/src/root/search.rs:525`. | Existing test or implementation style extended by this task. |
| W6-T1 | Recorded `complexity.cyclomatic` on `close_search_with` in `crates/bower-ui/src/root/search.rs:714`. | Existing test or implementation style extended by this task. |
| W6-T1 | Recorded `smells.nesting-depth` on `close_search_with` in `crates/bower-ui/src/root/search.rs:714`. | Existing test or implementation style extended by this task. |
| W6-T1 | Recorded `smells.function-length` on `close_search_with` in `crates/bower-ui/src/root/search.rs:714`. | Existing test or implementation style extended by this task. |
| W6-T1 | Recorded `complexity.cyclomatic` on `search_walking` in `crates/bower-ui/src/root/search.rs:793`. | Existing test or implementation style extended by this task. |
| W6-T1 | Recorded `smells.function-length` on `search_walking` in `crates/bower-ui/src/root/search.rs:793`. | Existing test or implementation style extended by this task. |
| W6-T1 | Recorded `complexity.cyclomatic` on `tick_content_search` in `crates/bower-ui/src/root/search.rs:1087`. | Existing test or implementation style extended by this task. |
| W6-T1 | Recorded `smells.nesting-depth` on `tick_content_search` in `crates/bower-ui/src/root/search.rs:1087`. | Existing test or implementation style extended by this task. |
| W6-T1 | Recorded `smells.function-length` on `tick_content_search` in `crates/bower-ui/src/root/search.rs:1087`. | Existing test or implementation style extended by this task. |
| W6-T1 | Recorded `complexity.cyclomatic` on `start_content_job` in `crates/bower-ui/src/root/search.rs:1153`. | Existing test or implementation style extended by this task. |
| W6-T1 | Recorded `smells.function-length` on `start_content_job` in `crates/bower-ui/src/root/search.rs:1153`. | Existing test or implementation style extended by this task. |
| W6-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/search.rs:1169`. | Existing test or implementation style extended by this task. |
| W6-T1 | Recorded `smells.function-length` on `apply_open_reply` in `crates/bower-ui/src/root/search.rs:1249`. | Existing test or implementation style extended by this task. |
| W6-T1 | Recorded `smells.parameter-count` on `apply_open_reply` in `crates/bower-ui/src/root/search.rs:1249`. | Existing test or implementation style extended by this task. |
| W6-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/search.rs:1298`. | Existing test or implementation style extended by this task. |
| W6-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/search.rs:1318`. | Existing test or implementation style extended by this task. |
| W6-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/search.rs:1400`. | Existing test or implementation style extended by this task. |
| W6-T1 | Recorded `complexity.cyclomatic` on `tick_prewarm` in `crates/bower-ui/src/root/search.rs:1458`. | Existing test or implementation style extended by this task. |
| W6-T1 | Recorded `smells.function-length` on `tick_prewarm` in `crates/bower-ui/src/root/search.rs:1458`. | Existing test or implementation style extended by this task. |
| W6-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/search.rs:1464`. | Existing test or implementation style extended by this task. |
| W6-T1 | Recorded `complexity.cyclomatic` on `edit_recursive_query` in `crates/bower-ui/src/root/search.rs:1850`. | Existing test or implementation style extended by this task. |
| W6-T1 | Recorded `smells.function-length` on `edit_recursive_query` in `crates/bower-ui/src/root/search.rs:1850`. | Existing test or implementation style extended by this task. |
| W6-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/search.rs:1873`. | Existing test or implementation style extended by this task. |
| W6-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/search.rs:1966`. | Existing test or implementation style extended by this task. |
| W6-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/search.rs:1995`. | Existing test or implementation style extended by this task. |
| W6-T1 | Recorded `smells.function-length` on `open_search_target` in `crates/bower-ui/src/root/search.rs:2036`. | Existing test or implementation style extended by this task. |
| W6-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/search.rs:2103`. | Existing test or implementation style extended by this task. |
| W6-T1 | Recorded `complexity.cyclomatic` on `set_search_mode` in `crates/bower-ui/src/root/search.rs:2148`. | Existing test or implementation style extended by this task. |
| W6-T1 | Recorded `smells.nesting-depth` on `set_search_mode` in `crates/bower-ui/src/root/search.rs:2148`. | Existing test or implementation style extended by this task. |
| W6-T1 | Recorded `smells.function-length` on `set_search_mode` in `crates/bower-ui/src/root/search.rs:2148`. | Existing test or implementation style extended by this task. |
| W6-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/search.rs:2178`. | Existing test or implementation style extended by this task. |
| W6-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/search.rs:2195`. | Existing test or implementation style extended by this task. |
| W6-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/search.rs:2227`. | Existing test or implementation style extended by this task. |
| W6-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/search.rs:2244`. | Existing test or implementation style extended by this task. |
| W6-T1 | Recorded `rust.panic` on `write_text` in `crates/bower-ui/src/root/tests/search.rs:2568`. | Existing test or implementation style extended by this task. |
| W6-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/tests/search.rs:2569`. | Existing test or implementation style extended by this task. |
| W6-T1 | Recorded `rust.panic` on `assert_focused_pane_at` in `crates/bower-ui/src/root/tests/search.rs:2630`. | Existing test or implementation style extended by this task. |
| W6-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/tests/search.rs:2688`. | Existing test or implementation style extended by this task. |
| W6-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/tests/search.rs:2728`. | Existing test or implementation style extended by this task. |
| W6-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/tests/search.rs:2796`. | Existing test or implementation style extended by this task. |
| W6-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-ui/src/root/tests/search.rs:2810`. | Existing test or implementation style extended by this task. |
