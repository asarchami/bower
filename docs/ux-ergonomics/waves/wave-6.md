# ux-ergonomics: wave 6

Depends on: W5
Delivers: Search modal upgrades — `find:current` enabled on SSH panes, `Open in new tab` and `Open in split` actions (keyboard + pointer + context menu), and `SearchMode::Content` (`rg` content search with line numbers and snippets).
Shared interfaces: W1 (`bower_fs::find::{ContentSearchJob, ContentMatch}`), W2 (`find:current` SSH availability, `find:content` catalog row).

- [ ] W6-T1 Add SSH `find:current`, search open-in-tab/split, and `SearchMode::Content` (`rg`) | files: crates/bower-ui/src/search.rs, crates/bower-ui/src/root/search.rs, crates/bower-ui/src/root/search_worker.rs, crates/bower-ui/src/root/overlay.rs, crates/bower-ui/src/root/keys.rs, crates/bower-ui/src/root/tests/search.rs | test: cargo test -p bower-ui -- search && cargo test -p bower-ui --test theme | commit: feat(ui): enable SSH find:current, search open-in-tab/split, and ripgrep content search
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
