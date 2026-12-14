# file-manager: wave 2

Depends on: W1
Delivers: A two-region window with a status bar, no preview panel, no `bower-preview` crate, and a palette that reads the focused pane.
Shared interfaces: `AppState::status() -> Option<StatusInfo>`, `PaletteContext`, and `palette::rows(commands, query, &ctx)` from design "Data and interfaces".

- [ ] W2-T1 Draw the status bar and drop the preview region | files: `crates/bower-ui/src/{shell,status,lib}.rs` | test: `cargo test -p bower-ui` | commit: `feat(ui): add the status bar`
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

- [ ] W2-T2 Remove the preview state and crate, and add `StatusInfo` | files: `crates/bower-core/src/{state,commands,catalog}.rs`, `crates/bower-ui/src/{root,pane}.rs`, `crates/bower-ui/src/preview.rs` (delete), `crates/bower-preview/**` (delete), `crates/bower-shared/src/icon.rs`, `Cargo.toml`, `crates/bower-core/Cargo.toml`, `crates/bower-ui/Cargo.toml` | test: `cargo test -p bower-ui -p bower-core` | commit: `refactor(preview): remove the in-window panel`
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

- [ ] W2-T3 Point the palette and the context menu at the focused pane | files: `crates/bower-ui/src/{palette,menu}.rs` | test: `cargo test -p bower-ui` | commit: `feat(ui): apply the palette context`
  - Why: R-131, R-132, R-143, N-23, D-105, D-106, D-107, D-130
  - Context: `palette::rows`, `menu.rs`, and `PaletteContext`, design "Cover the palette" and R-143.
  - Steps:
    1. Change `rows(commands, query, ctx)` to filter with `command.available(ctx)`.
    2. Change the context menu build to use the same `available` call.
    3. Keep the title and id scoring unchanged.
    4. Test an archive context, a local context, a Select row, and the same-frame update after a directory change.
  - Done when: an archive hides the write rows, a local pane shows them, and the menu and palette return the same ids.
  - Watch: `root.rs` passes the context from W2-T2. Do not add a second availability rule in the view.

