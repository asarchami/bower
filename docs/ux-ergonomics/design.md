# ux-ergonomics: design

This feature delivers everyday file-manager and file-picker ergonomics across Bower's main window, `bower-fs`, `bower-core`, and `bower-ui`: clickable breadcrumbs + `Ctrl+L` path bar + frecency jump, natural/dirs-first/case-insensitive sorting, symlink target & broken-link styling + multi-column metadata, draggable sidebar/split resize handles, a visual conflict-resolution modal, dual-mode bulk rename (in-app `RenameForm` + `$EDITOR`), 4 new archive formats (`.tar.zst`, `.tar.xz`, `.tar.bz2`, `.7z`), `.trashinfo` metadata & per-mount `.Trash-$uid` browsing, SSH `find:current` + open-in-tab/split + `rg` content search, and full file-picker parity (metadata columns, `/` filter, sort, New Folder in directory mode, dynamic row counts, context menu, and preview).

## Current state

- `crates/bower-ui/src/root/render.rs` (L291-337, L455-499, L712-758): local panes have no header/breadcrumb bar; sidebar (`self.sidebar_share`) and split panes (`relative(ratio)`) have no draggable resize handles.
- `crates/bower-fs/src/sort.rs` (L14-64) & `crates/bower-config/src/config.rs` (L96-119): `sort_entries(entries, key, reverse)` uses case-sensitive byte order with no dirs-first, natural sort, or case-insensitive toggles.
- `crates/bower-ui/src/pane.rs` (L174-182, L383-450) & `status.rs` (L24-114): renders `entry.name_lossy()` and one `LineMode` column; no `-> target` or broken-symlink styling.
- `crates/bower-ui/src/root/overlay.rs` (L52-77) & `crates/bower-core/src/commands/common.rs` (L286-435): conflict resolution uses plain text `Overlay::Input` (`"replace"`).
- `crates/bower-ui/src/rename.rs` (L15-128) & `crates/bower-core/src/commands/file_cmds.rs` (L205-282): `RenameForm` is built but unwired; `file:rename` uses single-line `cx.ask`.
- `crates/bower-fs/src/archive.rs` (L29-52) & `Cargo.toml` (L35-55): supports `.zip`, `.tar`, `.tar.gz`/`.tgz` only; `zstd` and `bzip2` are transitive via `zip`, `xz2` and `sevenz-rust2` are not yet in `Cargo.toml`.
- `crates/bower-fs/src/trash.rs` (L84-289) & `file_cmds.rs` (L381-424): ignores `DeletionDate=`, `TrashItem` lacks deletion date, and `TrashBrowse` reads only `$XDG_DATA_HOME/Trash/files`.
- `crates/bower-core/src/command.rs` (L369-370), `crates/bower-fs/src/find.rs` (L136-329), `crates/bower-ui/src/root/search.rs`: `remote_inapplicable` blocks `find:current` on SSH; `FileListJob` already uses NUL-delimited `--print0`/`--null` while legacy `argv`/`spawn` still use line mode; search modal has no open-in-tab/split or content search.
- `crates/bower-ui/src/picker/{model,actions,view,keys}.rs`: `PickerEntry` omits `size`/`modified`; `LIST_ROWS = 20` and `PLACE_ROWS = 10` are hardcoded; New Folder is gated on `is_save_mode()` (excluding `Open { directory: true }`); no `/` quick-filter, sort, context menu, or preview exists.

## Approach

1. **Sorting, Archives, Trash, and Search backend (`bower-fs` + `Cargo.toml` + `deny.toml`)**:
   - **Sort (`bower-fs/src/sort.rs`)**: Add `SortOptions { pub dirs_first: bool, pub natural: bool, pub case_insensitive: bool }` + `sort_entries_with(entries, key, reverse, opts)` (keeping `sort_entries` wrapper). Implement natural numeric-run comparison (`file2 < file10`) and case-folded comparison (`R-3`).
   - **Archives (`Cargo.toml`, `deny.toml`, `bower-fs/src/archive.rs`, `file_cmds.rs`)**: Add `zstd`, `bzip2`, `xz2`, `sevenz-rust2` to workspace deps (verify `cargo deny check`). Extend `ArchiveFormat` with `TarZst`, `TarXz`, `TarBz2`, `SevenZ` across `format_of`, `list`, `extract_with`, `compress_with`, `ArchiveStorage`, and `split_archive_suffix` (`R-8`, `Q-2`, `A-4`, `AG-3`).
   - **Trash (`bower-fs/src/storage.rs`, `trash.rs`, `local.rs`)**: Add `pub deleted_at: Option<SystemTime>` to `TrashItem`; parse `DeletionDate=` (RFC 3339 / `YYYY-MM-DDTHH:MM:SS`) in `trash.rs`; discover per-mount `<mount>/.Trash-$uid` (and `<mount>/.Trash/$uid`) directories alongside `$XDG_DATA_HOME/Trash` when listing trash (`R-9`).
   - **Search (`bower-fs/src/find.rs`, `bower-core/src/command.rs`)**: Remove `"find:current"` from `remote_inapplicable` (`command.rs:369`); switch legacy `argv`/`parse_line` in `find.rs` to NUL-delimited `--print0`/`--null`; add `ContentSearchJob` running `rg --vimgrep --null --no-heading --color never` returning `(PathBuf, u32, String)` match rows (`R-10`, `A-6`).
2. **Core models, config, frecency, conflict modal contract, bulk rename, and `drag:cancel` (`bower-config`, `bower-core`, `bower`)**:
   - **Config (`bower-config/src/{config,defaults}.rs`)**: Add `dirs_first: bool`, `natural_sort: bool`, `case_insensitive: bool` to `General` (`A-1`), and `LineMode::All` (`A-5`).
   - **Core commands & state (`bower-core/src/{layout,state,command,plan,catalog,frecency,editor_rename,lib,commands/*}.rs`)**:
     - Wire `SortOptions` into `Pane`, `PaneDefaults`, `RuntimeConfig`, and view toggle commands (`view:toggle-dirs-first`, `view:toggle-natural-sort`, `view:toggle-case-insensitive`) (`R-3`).
     - Add structured `ConflictPrompt` / `ConflictChoice` and `Outcome::Conflict(ConflictPrompt)` (leaving 3-field `InputSpec` unchanged so unrelated `InputSpec` tests stay green, `R-6`, `A-8`).
     - Add `pane:goto`, `nav:frecency`, `file:bulk-rename`, `file:editor-rename`, `find:content`, and register `DragCancel` (`drag:cancel`) in `full_registry` + `catalog.rs` + `tests/registry.rs:ADDED_IDS` (`R-1`, `R-2`, `R-7`, `R-10`, `R-13`).
     - Add pure `$EDITOR` rename planner (`editor_rename::plan_editor_rename`) enforcing 1-to-1 line count, collision rejection, and two-phase temp renames for cycles, plus GUI-vs-terminal `$EDITOR` launch spec builder (`R-7`, `A-3`, `A-7`, `AG-1`).
     - Add Trash listing enrichment attaching `original` + `deleted_at` metadata for Trash panes (`R-9`).
   - **Frecency store (`bower-core/src/frecency.rs`, `bower/src/frecency.rs`, `bower/src/persist.rs`, `bower-ui/src/root/mod.rs`)**: Pure `FrecencyStore` in `bower-core`, `Persist::frecency` trait hook on `bower_ui::root::Persist`, and atomic TOML persistence in `DiskPersist::frecency` (`$XDG_STATE_HOME/bower/frecency.toml`, 200-entry cap, 30-day half-life decay, `R-2`, `A-2`, `C-2`).
3. **Main-window UI ergonomics (`bower-ui/src/{pane,status,rename,menu,icons}.rs`, `root/{render,overlay,drag,keys,events,search,list,mod}.rs`)**:
   - **Breadcrumbs, `Ctrl+L` path bar, and frecency overlay**: Render a clickable breadcrumb header above every pane (`root/render.rs`) with visible `›` separators, comfortable spacing, a bottom divider, hover highlight, and right-click menu (`Copy path`, `Open in new tab`); `Ctrl+L` switches it to an editable path input with `~` expansion and background `Tab` completion (`R-1`, `N-2`). Add `Overlay::Frecency`, titled "Recent folders" in the palette, with wheel scrolling and keyboard/pointer selection (`R-2`).
   - **Symlinks & multi-column metadata**: Fix `icons::entry_icon` to return `IconName::FileX` when `Kind::Symlink && link_to.is_none()` (matching `kind_icon("broken")`), render `-> <target>` suffix on symlinks in `PaneView` and `StatusView`, style broken symlinks with distinct broken icon + muted/warning foreground, and render aligned `permissions | size | modified` columns in `LineMode::All` (`R-4`, `A-5`). All new UI surfaces reuse existing `KNOWN_SURFACES` (`overlay`, `pane`, `input`, `menu`, `preview`, `picker`, `palette`, `status`) and `const` dimensions to satisfy `tests/theme.rs` (`A-8`).
   - **Draggable resize handles**: Add 4 px draggable gutters between sidebar & main column and between split panes (`root/render.rs` + `root/drag.rs`), clamping sidebar to `[0.10, 0.45]` and split ratio to `[0.15, 0.85]` with hover accent highlight (`R-5`).
   - **Drag feedback and drop targets**: Draw a translucent chip with the dragged name (and `(+N)` for multi-item drags) under the pointer while a drag runs (`root/render.rs`). A file may drop into a child directory of its parent. A directory rejects drops inside its own path. Show an empty `★ Favorites` sidebar heading as a drop target; a dropped file adds a file favorite and a dropped directory adds a folder favorite. Add the Sort section to file, folder, archive, and executable row menus. Hide the Paste button on the Archive name prompt (`R-1`, `R-3`, `R-5`, `R-7`, `R-9`).
   - **Conflict modal & Bulk Rename modal**: Add `Overlay::Conflict` (source vs target metadata cards, clickable buttons, `Apply to all` checkbox, hotkeys `r`/`k`/`s`/`a`/`Esc`, `R-6`) and `Overlay::BulkRename` wiring `RenameForm` with regex/template/counter mode, a sectioned layout with row list, transform fields, preview box, mode hint, and right-aligned footer actions plus `$EDITOR` launch (`R-7`).
   - **Search modal upgrades**: Add `Open in new tab` (`Ctrl+Enter` / button / context menu) and `Open in split` (`Alt+Enter` / button / context menu) on search results, plus `Content` mode tab/toggle for `rg` results (`R-10`).
4. **File Picker parity (`bower-ui/src/picker/{model,actions,view,keys,run}.rs`)**:
   - Store `size: u64` and `modified: Option<SystemTime>` on `PickerEntry` and render aligned columns (`R-11`).
   - Add `/` quick-filter input bar and clickable column sort headers (`Name`, `Size`, `Modified`, click toggles reverse) (`R-11`).
   - Enable New Folder (`Ctrl+Shift+N` + button + focus order) in `Open { directory: true }` in addition to Save modes (`R-11`).
   - Compute visible list/place row counts from `window.viewport_size().height` instead of hardcoded `LIST_ROWS = 20` / `PLACE_ROWS = 10` (`R-12`, `AG-2`).
   - Add a right-click context menu on picker rows (`Open`, `New Folder`, `Copy Path`, `Toggle Preview`) and a toggleable side preview panel reusing `bower_core::preview` rules (`R-12`, `N-2`).
5. **Historical doc cleanups (`Q-3`)**:
   - Mark `D-1` and `D-2` closed in `docs/initial/tasks.md`, fix `W3 1/7` -> `W3 7/7` in `docs/theme/tasks.md`, reconcile drag-and-drop note in `docs/ssh/design.md`, and note `drag:cancel` registration in `docs/overlays/design.md` (`R-13`).

## Components

| Component | Responsibility | New / changed | Serves |
| --- | --- | --- | --- |
| `Cargo.toml`, `deny.toml`, `crates/bower-fs/src/{sort,archive,trash,storage,local,find}.rs` | Natural/dirs-first/CI sort, 4 new archive formats, `.trashinfo` `DeletionDate` + per-mount trash, NUL `find` + `rg` content search | changed | R-3, R-8, R-9, R-10, AG-3 |
| `crates/bower-config/src/{config,defaults}.rs` | `dirs_first`, `natural_sort`, `case_insensitive`, `LineMode::All` | changed | R-3, R-4 |
| `crates/bower-core/src/{layout,state,command,lib,commands/*}.rs` | `SortOptions`, `ConflictPrompt`/`ConflictChoice`, `$EDITOR` rename planner, `drag:cancel` registry, `find:current` on SSH, `pane:goto`/`nav:frecency`/`find:content` | changed | R-1, R-2, R-3, R-6, R-7, R-9, R-10, R-13 |
| `crates/bower/src/{frecency,persist,main}.rs` | Atomic frecency store & wiring | new + changed | R-2 |
| `crates/bower-ui/src/{pane,status,icons,rename,menu,search}.rs`, `root/{render,overlay,drag,keys,search,events,mod}.rs` | Breadcrumbs + `Ctrl+L` bar, frecency overlay, symlink/multi-column view, resize handles, conflict modal, bulk rename modal, search tab/split/content | changed | R-1, R-2, R-3, R-4, R-5, R-6, R-7, R-10 |
| `crates/bower-ui/src/picker/{model,actions,view,keys,run}.rs` | `size`/`modified` columns, `/` filter, sort headers, New Folder in dir-open, dynamic row count, context menu, preview panel | changed | R-11, R-12 |
| `docs/{initial/tasks,theme/tasks,ssh/design,overlays/design}.md` | 4 user-approved historical doc cleanups (`Q-3`) | changed | R-13 |

## Data and interfaces

Shared across waves:

```rust
// crates/bower-fs/src/sort.rs
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SortOptions {
    pub dirs_first: bool,
    pub natural: bool,
    pub case_insensitive: bool,
}

// crates/bower-fs/src/storage.rs
pub struct TrashItem {
    pub path: Location,
    pub original: Option<Location>,
    pub deleted_at: Option<SystemTime>,
}

// crates/bower-core/src/plan.rs
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConflictPrompt {
    pub source: Location,
    pub target: Location,
    pub source_size: Option<u64>,
    pub source_mtime: Option<SystemTime>,
    pub target_size: Option<u64>,
    pub target_mtime: Option<SystemTime>,
    pub remaining: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ConflictChoice {
    pub policy: ConflictPolicy,
    pub apply_all: bool,
}
```

## Edge cases and errors

| Case | Behaviour | Serves |
| --- | --- | --- |
| `Ctrl+L` path bar given `~`, relative path, or nonexistent path | Expands `~` to `$HOME`, resolves relative to current pane dir, shows clear error notice if missing | R-1 |
| `$EDITOR` bulk rename returns mismatched line count or duplicate target | Aborts before any filesystem write with clear error notice (`AG-1`) | R-7, AG-1 |
| `$EDITOR` bulk rename swaps two files (`a -> b`, `b -> a`) | Two-phase temp rename (`a -> .bower-tmp`, `b -> a`, `.bower-tmp -> b`) in one undoable `Plan` | R-7, A-3 |
| Corrupt or password-protected `.7z`/`.tar.xz`/`.tar.zst`/`.tar.bz2` | Returns `ErrorKind::Parse` / `ErrorKind::Denied` without panic or partial target files | R-8 |
| Per-mount `.Trash-$uid` unreadable or absent | Skipped silently; `$XDG_DATA_HOME/Trash` still loads | R-9 |
| `rg` not installed when invoking `find:content` | Rejects cleanly with notice naming `rg` | R-10, A-6 |
| Picker window resized very small (e.g. 240 px tall) | Dynamic row calculation clamps to minimum 4 visible rows so list stays usable | R-12, AG-2 |

## Mouse support

Every new interactive surface follows `AGENTS.md` Mouse parity (same command as keyboard, hover state, context menu where fitting, and headless GPUI pointer tests):

| Surface | Left | Right | Double | Wheel | Drag |
| --- | --- | --- | --- | --- | --- |
| Pane breadcrumb segment | Navigate pane to that ancestor (`pane:goto`); hover highlight; segments separated by muted `›` dividers | Context menu (`Copy path`, `Open in new tab`) | Enter `Ctrl+L` editable path bar | None | Drop target copies/moves into that ancestor |
| Breadcrumb empty space | Enter `Ctrl+L` editable path bar; hover highlight | Context menu (`Copy path`) | Same as left | None | None |
| Sidebar / split resize gutter | Focus none; hover accent cursor/color | None (layout divider, not a command target) | Reset ratio to default (`general.ratio[0]` / `0.5`) | None | Drag left/right (or up/down) to resize ratio live (R-5) |
| Sidebar `★ Favorites` heading | Empty heading drops a dragged file into favorite files and a dragged directory into favorite folders | None | None | None | Drop target adds favorites (R-2, R-7) |
| Conflict modal buttons & `Apply to all` | Click `Replace`/`Keep Both`/`Skip`/`Cancel` or toggle `Apply to all`; hover highlight | None (modal dialog) | None | None | None |
| Bulk rename modal rows & controls | Select row, edit transform, click `Apply`/`$EDITOR`/`Cancel`; hover highlight | None (modal dialog) | Focus inline name edit | Scroll rename list | None |
| Frecency / Search result rows | Select/open row; hover highlight | Context menu (`Open`, `Open in new tab`, `Open in split`, `Copy path`) | Open row | Scroll results | None |
| Dragged pane row | Translucent chip follows the pointer with the dragged name | None | None | None | Drag to a pane, directory, favorite heading/row, or tab chip; `Shift` moves and plain drop copies |
| Picker sort headers & `/` filter | Click header sorts / toggles reverse; click `/` focuses filter; hover highlight | None (column header) | None | None | None |
| Picker file/dir rows | Select row; hover highlight | Context menu (`Open`, `New Folder`, `Copy Path`, `Toggle Preview`) (R-12) | Open dir / accept file | Scroll list | None |
| Picker preview panel | Read-only preview; hover none | None (read-only preview) | None | Scroll text preview | None |

## Decisions

| ID | Decision | Why | Rejected | Serves |
| --- | --- | --- | --- | --- |
| D-1 | Keep all 8 subsystems in `ux-ergonomics` organized into 7 clean dependency waves | Matches user's explicit choice (`Q-1`) while keeping each wave small and parallelizable | Splitting into two branches | Q-1 |
| D-2 | Use `zstd`, `bzip2`, `xz2`, and `sevenz-rust2` directly in `bower-fs` | Full read/write support across all 7 formats with `deny.toml`-compatible licenses | Shelling out to external `7z`/`xz`/`zstd` binaries | R-8, Q-2, A-4 |
| D-3 | Represent conflict prompts as structured `ConflictPrompt`/`ConflictChoice` instead of text parsing | Enables visual source-vs-target metadata comparison and `Apply to all` cleanly | Extending `"replace"` text input | R-6 |
| D-4 | Compute picker visible rows from `window.viewport_size().height` with a 4-row minimum floor | Eliminates clipping and dead whitespace across Hyprland tiling/floating sizes | Tuning hardcoded `LIST_ROWS = 20` | R-12, AG-2 |
| D-5 | Persist frecency in `$XDG_STATE_HOME/bower/frecency.toml` using existing atomic writer | Zero new DB dependencies, human-readable, crash-safe | Adding SQLite | R-2, A-2 |
| D-6 | Draw breadcrumb separators as muted `›` glyphs with `pane_header` item padding, gap, and a bottom divider | Jams of zero-padding monospace segments looked broken; theme tokens keep it configurable | Hardcoded pixel spacing or a second path bar | R-1, N-3 |
| D-7 | Show a translucent drag chip that follows the pointer and allow file drops into child directories of the parent | Users need feedback that a drag is active; only dropping a directory inside its own path must reject | Rejecting every target under the source parent | R-5, R-6 |
| D-8 | Show an empty `★ Favorites` heading and add Sort to every pane-row menu; omit Paste on Archive name input | Users need a visible favorite target before favorites exist and sort controls where rows are clicked; the compress name prompt needs no clipboard button | Hiding Sort in PaneEmpty only or requiring a pre-existing favorite | R-3, R-7 |
| D-9 | Structure Bulk Rename as header, row card, transform fields, preview box, and right-aligned footer | The first modal drew stacked raw fields with no hierarchy | Leaving the modal as one flat column | R-7, N-3 |

## Testing

| Requirement | How it is proven | Command or check |
| --- | --- | --- |
| R-3, R-8, R-9, R-10 | Unit tests in `bower-fs` (natural/dirs-first/CI sort, `.tar.zst`/`.tar.xz`/`.tar.bz2`/`.7z` round-trips, `.trashinfo` `DeletionDate` + per-mount trash, NUL `find` + `rg` content parser) | `cargo test -p bower-fs` |
| R-1, R-2, R-3, R-6, R-7, R-9, R-10, R-13 | Unit tests in `bower-core` & `bower` (`SortOptions`, `ConflictPrompt`/`Apply to all`, `$EDITOR` cycle/collision planner, `find:current` on SSH, `drag:cancel` in `full_registry`, frecency decay & atomic persistence) | `cargo test -p bower-core -p bower-config -p bower` |
| R-1, R-2, R-4, R-5, R-6, R-7, R-10, R-11, R-12, N-3 | Headless GPUI & pointer tests in `bower-ui` (breadcrumbs click/hover/menu, `Ctrl+L` + Tab completion, symlink `-> target`/broken styling, resize gutter drag, conflict modal click/apply-all, bulk rename modal, search open-in-tab/split/content, picker columns/filter/sort/New Folder/dynamic rows/menu/preview) | `cargo test -p bower-ui` |
| N-1, AG-3 | Full workspace gate + `cargo deny check` | `cargo test --workspace && cargo check -p bower --no-default-features && cargo clippy --workspace --all-targets -- -D warnings && cargo fmt --all -- --check && cargo deny check` |

## Risks

| Risk | Mitigation |
| --- | --- |
| `xz2` / `sevenz-rust2` transitive license rejected by `deny.toml` | Run `cargo deny check` in Wave 1 immediately after adding deps; update `deny.toml` only for standard OSI licenses (MIT/Apache-2.0/BSD/Zlib/ISC) or switch to pure-Rust `lzma-rs`. |
| Feature breadth (>15 tasks across 7 waves) increases merge/review surface | Strictly isolate parallel waves by file ownership, keep every wave independently green on `cargo test --workspace`, and run `feature-verify` at the end. |
| Picker tests asserting hardcoded `LIST_ROWS = 20` or `new_folder_key_stays_inactive_outside_save_modes` | Explicitly update affected picker tests in the picker waves while preserving all non-directory `Open` assertions. |

## Wave order

W1 → W2 → W3 → W4 → W5 → W6 → W7.
- **W1** (`bower-fs` + `Cargo.toml` + `bower-config`): `SortOptions` (natural/dirs-first/CI), 4 new archive formats (`.tar.zst`, `.tar.xz`, `.tar.bz2`, `.7z`), `.trashinfo` `DeletionDate` + per-mount `.Trash-$uid`, NUL `find` + `rg` content search, and `[general]` config keys + `LineMode::All`.
- **W2** (`bower-core` + `bower` persistence): `SortOptions` & view toggles, `ConflictPrompt`/`ConflictChoice`, `$EDITOR` bulk rename planner, `find:current` on SSH, `drag:cancel` in `full_registry`, frecency store, and trash metadata enrichment.
- **W3** (`bower-ui` views): Symlink `-> target` + broken styling + `LineMode::All` multi-column `PaneView`/`StatusView`, `RenameForm` regex/template/counter transforms, and search/menu updates.
- **W4** (`bower-ui` main-window navigation & layout): Breadcrumbs + `Ctrl+L` editable path bar with `~`/Tab completion, frecency overlay, and draggable sidebar/split resize handles.
- **W5** (`bower-ui` main-window modals & search): Visual conflict-resolution modal, Bulk Rename modal (`RenameForm` + `$EDITOR`), and search open-in-tab/split + `rg` content mode.
- **W6** (`bower-ui` file picker parity): `size`/`modified` columns, `/` quick-filter, sort headers, New Folder in `Open { directory: true }`, dynamic row counts, right-click context menu, and preview panel.
- **W7** (Historical doc cleanups + full verification gate): Apply the 4 user-approved doc cleanups (`Q-3`), run the full workspace gate (`N-1`), and record live desktop manual checks.
