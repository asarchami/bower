# file-manager: wave 2

Depends on: W1
Delivers: A two-region window with a status bar, no preview panel, no `bower-preview` crate, and a palette that reads the focused pane.
Shared interfaces: `AppState::status() -> Option<StatusInfo>`, `PaletteContext`, and `palette::rows(commands, query, &ctx)` from design "Data and interfaces".

- [x] W2-T1 Draw the status bar and drop the preview region | files: `crates/bower-ui/src/{shell,status,lib}.rs` | test: `cargo test -p bower-ui` | commit: `feat(ui): add the status bar`
  - Why: R-96, R-135, N-24, R-144, A-31, D-110
  - Context: `ShellLayout`, `RegionId`, and `ShellView` in `shell.rs`, design "Replace the panel with a status bar" and "Data and interfaces".
  - Steps:
    1. Remove `RegionId::Preview` and the preview width.
    2. Add `RegionId::Status` as a fixed-height row below the sidebar and the main pane.
    3. Create `status.rs` with a `StatusView` that draws the fields of `AppState::status()`.
    4. Remove `pub mod preview` from `lib.rs` and add `pub mod status`.
    5. Test two horizontal regions, one status row, an empty pane, a 0-mark bar, and the bar after a cursor move and a mark change.
  - Done when: the shell tests draw the sidebar, the main pane, and the status row, and no preview region remains.
  - Watch: The status row takes no focus. It reads memory and calls no file system.

- [x] W2-T2 Remove the preview state and crate, and add `StatusInfo` | files: `crates/bower-core/src/{state,commands,catalog}.rs`, `crates/bower-ui/src/{root,pane}.rs`, `crates/bower-ui/src/preview.rs` (delete), `crates/bower-preview/**` (delete), `crates/bower-shared/src/icon.rs`, `Cargo.toml`, `crates/bower-core/Cargo.toml`, `crates/bower-ui/Cargo.toml` | test: `cargo test -p bower-ui -p bower-core` | commit: `refactor(preview): remove the in-window panel`
  - Why: R-96, R-135, R-144, A-19, D-79, D-110
  - Context: `Root.preview`, `preview_registry`, `refresh_preview`, `PreviewState`, `FocusId::Preview`, and `SELECT_ENTRY`, design "Delete the preview crate".
  - Steps:
    1. Delete `PreviewState`, `preview:toggle`, `Root.preview`, `preview_registry`, and `refresh_preview`. Drop `FocusId::Preview` from the focus order.
    2. Move `kind_icon` to `bower-shared/src/icon.rs` and point `pane.rs` at it.
    3. Add `StatusInfo` and `AppState::status()`. Fill it from the cursor entry, the mark set, the listing, and the pane path.
    4. Delete `bower-ui/src/preview.rs` and the `bower-preview` crate. Remove both from the workspace and the two manifests.
    5. Make `root.rs` build a `PaletteContext` and pass it to `palette::rows`. Keep the call compatible with W2-T3.
  - Done when: the workspace builds without `bower-preview`, and the state test has no `FocusId::Preview`.
  - Watch: The theme keeps `preview_bg` as an ignored field (R-144). Do not edit `theme.rs` here.

- [x] W2-T3 Point the palette and the context menu at the focused pane | files: `crates/bower-ui/src/{palette,menu}.rs` | test: `cargo test -p bower-ui` | commit: `feat(ui): apply the palette context`
  - Why: R-131, R-132, R-143, N-23, D-105, D-106, D-107, D-130
  - Context: `palette::rows`, `menu.rs`, and `PaletteContext`, design "Cover the palette" and R-143.
  - Steps:
    1. Change `rows(commands, query, ctx)` to filter with `command.available(ctx)`.
    2. Change the context menu build to use the same `available` call.
    3. Keep the title and id scoring unchanged.
    4. Test an archive context, a local context, a Select row, and the same-frame update after a directory change.
  - Done when: an archive hides the write rows, a local pane shows them, and the menu and palette return the same ids.
  - Watch: `root.rs` passes the context from W2-T2. Do not add a second availability rule in the view.

## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| W2-T2 | Extended the file set to `shell.rs`, `examples/shell.rs`, `keymap.rs`, `tests/registry.rs`, `tests/layer.rs`, `accessibility.rs`, `focus.rs`, and `palette.rs` (one count) | Removing the preview region and the crate breaks them, and the wave must stay green |
| W2-T2 | The registry test subtracts `file:copy`, `file:move`, `file:delete`, and `preview:toggle` from the initial design table instead of editing `docs/initial/design.md` | AGENTS.md forbids editing another feature folder |
| W2-T2 | Deleted eight tests that assert the removed preview panel and its request key | The panel is gone (R-96), and each test named the removed type |
| W2-T2 | Removed `C-p = preview:toggle` from the default keymap text in `defaults.rs` | The default keymap must build, and W3-T3 keeps the remaining preview-toggle work |
| W2-T2 | `AppState::status()` reads the focused pane of the active tab | The bar follows the list that the window draws |
| W2-T2 | `press` answers `bool`, and `hover` and `key_of` leave | `PreviewKey` left with the preview crate |
| W2-T1 | Wired the status bar into `root.rs` render as the bottom row, though the wave file named only `shell.rs` | The real window draws from `root.rs`, so the bar needs that row (R-135) |
| W2-T1 | `ShellLayout::new` takes `&[f32]`, and a short slice uses 0.18 and 0.82 | The config ratio is a `Vec` now (W1-T4), and an old file still loads |
| W2-T3 | `Palette::new` and `set_query` take the context, and the palette stores no context field | Rows must read the focused pane on the same frame (N-23) |
