# favorites: design

This feature changes the add-favorite command titles and routing, fixes the
sidebar order of folder favorites, and adds favorite drop targets.

## Current state

- `crates/bower-core/src/commands/favorite_cmds.rs` holds `FavoriteAdd`
  (`sidebar:favorite-add`, title `Add a favorite`, focused pane directory)
  and `FavoriteFileAdd` (`file:favorite-add`, title `Add file favorite`,
  rejects `Kind::Dir`).
- `crates/bower-core/src/sidebar.rs::add_favorite` pushes one `Favorite` place
  at the end of `places`. `sync_favorite_files` appends file favorite rows at
  the end, so a later folder add lands after file rows and renders under the
  `★ Favorite files` heading until a restart.
- `crates/bower-core/src/catalog.rs` and the command metadata hold the two
  titles. The palette lists every ready command that `in_palette()` allows.
- `crates/bower-ui/src/root/drag.rs` maps `DragTarget::SidebarRow` to
  `place_zone` and rejects `FavoriteFile` and `FavoriteFilesMore`. Sidebar
  headings take no pointer event. `crates/bower-ui/src/sidebar.rs` has one
  `element_with` hook for place rows only.

## Approach

1. **Unified add.** `FavoriteFileAdd` reads `cursor_entry`. A `Kind::Dir`
   entry uses `favorite_prompt_dir`, the directory name, and
   `sidebar::add_favorite`. A non-directory entry uses `favorite_prompt_file`,
   the file name, and `sidebar::add_favorite_file`. Its title becomes
   `Add to Favorites`. `FavoriteAdd` gets title `Add current directory to
   Favorites` and `in_palette()` returns false. Update the catalog rows and
   the tests that name the titles and palette count (R-220, R-221, D-216).
2. **Folder favorite order.** `add_favorite` inserts the new `Favorite` place
   before the first `FavoriteFile` or `FavoriteFilesMore` place, or at the end
   when neither exists. The visible file rows stay contiguous after folder
   favorites (R-222, D-217).
3. **Favorite drop targets.** Add `DragTarget::SidebarFavorites { anchor }`
   for a heading click area. Treat `FavoriteFile` and `FavoriteFilesMore`
   rows as favorite drop targets too. Both use an accepting answer with no
   move plan. `drag_release` routes these targets to one helper that reads the
   kind through `storage.stat`, adds each unique item to the matching list
   with its item name, and calls the favorites persistence hook once when any
   row adds (R-223, R-224, N-45, D-218).
4. **Sidebar heading pointer path.** Add `SidebarView.heading_highlight`,
   `drag_over_heading`, and a second `element_with` hook for heading rows.
   Root render attaches the heading id and pointer move handler, and the drag
   look paints the heading with `drag_colour`. `drag_sidebar_heading` sets the
   target and clears on leave like row targets (R-224, C-41).

## Data and interfaces

```rust
// crates/bower-ui/src/root/drag.rs
enum DragTarget {
    // existing variants
    SidebarFavorites { anchor: usize },
}
impl Root {
    pub fn drag_sidebar_heading(&mut self, anchor: usize, at: (f32, f32), mods: DragMods, now: Instant) -> bool;
}
```

`FavoriteAdd::in_palette` returns false. `FavoriteFileAdd` accepts both
kinds. `SidebarView::element_with` receives two hooks: one for a place row
and one for a heading anchor row.

## Edge cases and errors

| Case | Behaviour | Serves |
| --- | --- | --- |
| Drop item is already a favorite of its kind | Skip it with no duplicate row. If no item adds, show one error notice and save nothing. | R-223 |
| Drop mixes files and directories | Add each item to the matching list in one drop and save once. | R-223, A-100 |
| `storage.stat` fails for a dropped item | Show the storage error and skip that item. | N-45 |
| Drop on fixed or folder favorite row | Keep the existing copy or move plan into the directory. | R-224 |
| Palette opens with file favorites present | Show `Add to Favorites` once and hide `Add current directory to Favorites`. | R-220, R-221 |
| `Add to Favorites` on a directory | Add a folder favorite with the directory name. | R-220, R-221 |
| Folder favorite adds after file favorites | Insert before visible file rows. | R-222 |

## Decisions

| ID | Decision | Why | Rejected | Serves |
| --- | --- | --- | --- | --- |
| D-216 | Keep the existing two command ids and chords. | Saved keymaps and command references keep working. | Add a third command id and remove the old ids. | R-220, R-221, A-98 |
| D-217 | Insert folder favorites before visible file favorites in `places`. | One insertion rule fixes the visual section without a rebuild. | Re-sort all places on every render. | R-222 |
| D-218 | Route a favorite drop through `storage.stat` and one save call. | The drop uses the storage seam and saves mixed kinds once. | Add kinds to the drag session or save per item. | R-223, R-224, N-45 |
| D-219 | Use the item name on a favorite drop and show no input row. | A drag release has no prompt step. | Open an input row after a drop. | A-99 |

## Testing

| Requirement | How it is proven | Command or check |
| --- | --- | --- |
| R-220, R-221 | Command title, palette count, hidden directory command, and directory/file add tests. | `cargo test -p bower-core favorite && cargo test -p bower-ui palette && cargo test -p bower-ui hints` |
| R-222 | Sidebar order test with a file favorite already present. | `cargo test -p bower-core favorite && cargo test -p bower-ui search && cargo test -p bower-ui` |
| R-223, R-224, N-45 | Drag tests for heading, file favorite row, more row, mixed kinds, duplicates, and folder row copy. | `cargo test -p bower-ui drag && cargo test -p bower-ui` |
