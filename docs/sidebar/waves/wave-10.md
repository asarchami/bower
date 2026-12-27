# sidebar: wave 10

Depends on: W9
Delivers: Keyboard `,,` context-menu card attached to the selected sidebar row.
Shared interfaces: `docs/sidebar/design.md` (`Keyboard context menu card`)

- [x] W10-T1 Make the keyboard sidebar context menu a card over the selected row | files: crates/bower-ui/src/root/{keys,list,mod,overlay}.rs, crates/bower-ui/src/sidebar.rs, crates/bower-ui/src/root/tests/menu.rs, docs/sidebar/{requirements,design}.md | test: cargo test -p bower-ui --lib keyboard_sidebar_menu_forms_a_card && cargo test --workspace && cargo test -p bower-ui --test theme && cargo clippy --workspace --all-targets -- -D warnings | commit: feat(ui): attach keyboard sidebar menu card to the selected row
  - Why: R-10, C-2, AG-2
  - Context: The keyboard sidebar menu opened at fixed offsets 24 px right and 96 px down. The user asked for an Option B card: it covers the selected line, starts at that line top, matches its width, and shows the item as the first highlighted line above the actions.
  - Steps:
    1. Record measured sidebar row bounds from `ScrollHandle::bounds_for_item` and pass them to keyboard menu geometry.
    2. Flags `menu_keyboard` and `menu_width` separate keyboard cards from pointer menus and right-click menus.
    3. Render the card header, divider, and action rows in `menu_element` for keyboard sidebar menus.
    4. Add a live-window test that checks card left, top, and width against the selected row and checks the item header exists.
  - Done when: the card test, workspace tests, theme tests, and clippy pass.
  - Watch: Keep all colours and spacing from resolved surface tokens (`N-2`).

## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| W10-T1 | Used `ScrollHandle::bounds_for_item` plus the current scroll offset for exact row geometry. | The fixed `24`/`96` offsets were wrong in live windows and placed the card right and below the row. |
| W10-T1 | Added `menu_keyboard` and `menu_width` state. | Right-click menus keep their pointer anchor and no header. Only `,,` sidebar menus form the item card. |
| W10-T1 | The card header is a non-clickable highlighted item row; the keyboard cursor starts on the first action. | Matches the approved wireframe: the selected item line is a header, not an action. |
| W10 clean-up | Recorded `smells.function-length` on `root::new` and `refresh_overlays`, plus `duplication.block` between `panel_element` and the sidebar tooltip panel and the moved picker block. | Existing builders and shared style shells gained one field or line; the new menu helpers stay under the limits. |
