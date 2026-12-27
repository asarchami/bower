# sidebar: wave 3

Depends on: W2
Delivers: `sidebar:open-in-new-tab`, `sidebar:toggle-section`, generalized `J`/`K` reorder across all sections, `,,` on `InputContextMenu`, new sidebar icons & uniform enlarged sidebar surface tokens, and `Dispatcher::hints` `Mgr` fallback.
Shared interfaces: `docs/sidebar/design.md` (`Approach` steps 2–3, `Data and interfaces`)

- [x] W3-T1 Add `sidebar:open-in-new-tab`, `sidebar:toggle-section`, generalized `J`/`K` reorder, and `,,` context menu in `bower-core` | files: crates/bower-core/src/commands/sidebar_cmds.rs, crates/bower-core/src/commands/favorite_cmds.rs, crates/bower-core/src/commands/app_cmds.rs, crates/bower-core/src/commands/mod.rs, crates/bower-core/src/catalog.rs, crates/bower-core/tests/registry.rs, crates/bower-core/src/commands/tests/favorite.rs | test: cargo test -p bower-core | commit: feat(core): add open-in-new-tab, toggle-section, all-section reorder, and ,, key
  - Why: R-3, R-7, R-10, R-11, R-15, AG-1, A-5, A-7, D-5, D-6
  - Context: Read `crates/bower-core/src/commands/sidebar_cmds.rs`, `favorite_cmds.rs`, `app_cmds.rs` (lines 36–55), `commands/mod.rs` (lines 172–184), `catalog.rs`, `tests/registry.rs` (`ADDED_IDS`, lines 33–81, 142–164), and `commands/tests/favorite.rs` (lines 6–29).
  - Steps:
    1. In `sidebar_cmds.rs`:
       - Update `step_sidebar` (`SidebarCursorDown`/`Up`) to skip rows inside `collapsed_sections`.
       - Add `SidebarOpenInNewTab` (`"sidebar:open-in-new-tab"`, `"Open in new tab"`, `Group::Navigate`, `&["t", "Ctrl+Enter"]`): creates a new tab (using the same tab-creation path as `tab:new`) and navigates its focused pane to the selected `Place` (`Fixed`/`Device`/`Favorite` local dir, `FavoriteFile` parent dir with cursor on file, or `Server`/remote async `IoJob`); returns `Outcome::rejected` without leaving a broken empty tab if a local target fails to read.
       - Add `SidebarToggleSection` (`"sidebar:toggle-section"`, `"Toggle section"`, `Group::Navigate`, `&["z"]`): toggles `collapsed_sections` for the section of `sidebar.current()`, or expands all sections if all are collapsed (`A-7`), then moves cursor to a visible row.
    2. In `favorite_cmds.rs`, generalize `FavoriteMoveUp` (`K`) and `FavoriteMoveDown` (`J`) to call `sidebar::move_in_section` for any row (`Places`, `Devices`, `Remote`, `Favorite files`) and keep the cursor on the moved row; keep `FavoriteRemove` and `FavoriteRename` restricted to `Favorite` and `FavoriteFile` (`R-3`).
    3. In `app_cmds.rs`, update `InputContextMenu` default keys to `&[",,", "Ctrl+Shift+M"]`.
    4. Register `SidebarOpenInNewTab` and `SidebarToggleSection` in `sidebar_commands()` (`commands/mod.rs`), add matching rows to `catalog::ROWS` (`catalog.rs`) and `ADDED_IDS` (`tests/registry.rs`), and update `catalog::ROWS` for `input:context-menu` chords.
    5. Update `commands/tests/favorite.rs` for the 2 new `sidebar_commands()` entries and add unit tests for `sidebar:open-in-new-tab` (local dir, favorite file, remote server, missing local dir), `sidebar:toggle-section`, generalized `J`/`K` move, and `,,` keymap resolution alongside `,l`/`,M`.
  - Done when: `cargo test -p bower-core` passes including `tests/registry.rs` and `commands/tests/favorite.rs`.
  - Watch: `tests/registry.rs` asserts exact match between `catalog::rows()` and `docs/initial/design.md` + `ADDED_IDS`, and asserts `row.chords == command.default_keys()`. `commands/tests/favorite.rs` asserts `sidebar_commands().len()` and non-empty `default_keys()`.

- [x] W3-T2 Add sidebar icons (`videos`, `music`, `server`, `eject`) and uniform enlarged sidebar surface tokens | files: crates/bower-ui/src/icons.rs, crates/bower-ui/src/surface.rs | test: cargo test -p bower-ui icons && cargo test -p bower-ui surface && cargo test -p bower-ui --test theme | commit: feat(ui): add videos/music/server icons and uniform larger sidebar icon tokens
  - Why: R-2, R-5, R-8, R-13, N-2, D-4
  - Context: Read `crates/bower-ui/src/icons.rs`, `crates/bower-ui/src/surface.rs` (`builtin` `"sidebar"` around line 202 and `ResolvedShape`), and `crates/bower-ui/tests/theme.rs`. Confirmed `IconName` variants: `Clapperboard`, `Music`, `Server`, `Eject`.
  - Steps:
    1. In `crates/bower-ui/src/icons.rs`, add `"videos" => IconName::Clapperboard`, `"music" => IconName::Music`, `"server" => IconName::Server`, and `"eject" => IconName::Eject` to `place_icon` (and expose `pub fn eject_icon() -> IconName`).
    2. In `crates/bower-ui/src/surface.rs`, update built-in `"sidebar"` style:
       - Set `style.shape.icon_width = px(18.0)` (up from `16.0`) and add a resolved icon glyph size (e.g. `icon_size: f32` on `ResolvedShape` defaulting to `font.size`, set to `15.0` for `"sidebar"`), plus sidebar indicator/tooltip spacing tokens so `sidebar.rs` needs zero numeric literals.
       - Set `style.icon.insert("sidebar".to_string(), style.muted_fg)` (or resolve via `style.icon.get("sidebar").copied().unwrap_or(style.muted_fg)`) so all sidebar icons share one uniform colour while remaining theme-overridable (`D-4`).
    3. Update/add unit tests in `icons.rs` and `surface.rs`.
  - Done when: `cargo test -p bower-ui icons && cargo test -p bower-ui surface && cargo test -p bower-ui --test theme` all pass.
  - Watch: Do not add unknown surface names outside `KNOWN_SURFACES`. Keep all numeric sizes inside `surface.rs` so `tests/theme.rs` passes.

- [x] W3-T3 Include `Section::Mgr` fallback children in `Dispatcher::hints` | files: crates/bower-ui/src/dispatch.rs | test: cargo test -p bower-ui dispatch | commit: feat(ui): show Mgr fallback chord hints while focused in sidebar
  - Why: R-10, AG-1, D-5
  - Context: Read `crates/bower-ui/src/dispatch.rs` (`press` lines 49–71 and `hints` lines 84–93). `press` checks `[self.section, Section::Mgr]`, but `hints` only queries `self.section`.
  - Steps:
    1. Update `Dispatcher::hints(&self)` so when `self.section != Section::Mgr`, it collects children from `self.section` first and appends non-shadowed children from `Section::Mgr` for `self.pending`.
    2. Add unit tests verifying that in `Section::Sidebar`, pressing `,` enters `Step::Prefix`, `hints()` includes `,` -> `input:context-menu`, pressing `,` again returns `Step::Run(CommandId("input:context-menu"))`, and `,M` / `,U` / `,X` still resolve cleanly.
  - Done when: `cargo test -p bower-ui dispatch` passes.

## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| W3-T1 | Updated `crates/bower-core/src/commands/tests/app.rs` outside the listed files. | The `InputContextMenu` default chords changed, so the expected-chord test needed the new pair. |
| W3-T1 | Recorded `smells.function-length` on `sidebar_open_in_new_tab_server_creates_tab_and_submits_remote_read` in `crates/bower-core/src/commands/sidebar_cmds.rs:642`. | Existing test or implementation style extended by this task. |
| W3-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-core/src/commands/sidebar_cmds.rs:645`. | Existing test or implementation style extended by this task. |
| W3-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-core/src/commands/sidebar_cmds.rs:676`. | Existing test or implementation style extended by this task. |
| W3-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-core/src/commands/tests/favorite.rs:571`. | Existing test or implementation style extended by this task. |
| W3-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-core/src/commands/tests/sidebar_cmds.rs:204`. | Existing test or implementation style extended by this task. |
| W3-T1 | Recorded `duplication.block` on `duplicate` in `crates/bower-core/src/commands/tests/sidebar_cmds.rs:222`. | Existing test or implementation style extended by this task. |
| W3-T2 | Updated `crates/bower-ui/src/sidebar.rs` test literals and the icon-width expectation. | W2 added `SidebarState` fields and W3-T2 changed the sidebar icon width to 18; the existing sidebar tests needed to compile and match. |
| W3-T2 | Recorded `complexity.cyclomatic` on `place_icon` in `crates/bower-ui/src/icons.rs:11`. | Existing test or implementation style extended by this task. |
| W3-T2 | Recorded `smells.function-length` on `the_default_sidebar_keeps_the_surface_map_look` in `crates/bower-ui/src/sidebar.rs:514`. | Existing test or implementation style extended by this task. |
| W3-T2 | Recorded `complexity.cyclomatic` on `builtin` in `crates/bower-ui/src/surface.rs:253`. | Existing test or implementation style extended by this task. |
| W3-T2 | Recorded `smells.function-length` on `builtin` in `crates/bower-ui/src/surface.rs:253`. | Existing test or implementation style extended by this task. |
| W3-T2 | Recorded `smells.function-length` on `the_shipped_theme_keeps_the_current_view_defaults` in `crates/bower-ui/src/surface.rs:844`. | Existing test or implementation style extended by this task. |

