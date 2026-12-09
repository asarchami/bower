
## Blocked

- W2-T6. `ListDelegate` needs `items_count`, `render_item`, and
  `set_selected_index`, and `type Item` needs the `Selectable` row type of the
  kit. That trait lives in `gpui-base`, not `gpui-component`. Next step: read
  the `gpui-base` list API, then build `PaneRow`.
