# Wave 3 — preview

The panel, the metadata rows, and the icon. Edges: W2.

- [x] W3-T1 Add the `Meta` provider: name, kind, size, time, and permissions (design 8, R-17) | test: `cargo test -p bower-preview` reads a fixture file and a fixture directory | commit: `feat(preview): add the metadata provider`
- [x] W3-T2 Add the kind icon map and the `PreviewBody::Message` fallback (R-58, R-23) | test: one icon per `Kind` and a failure returns `Message` with no panic | commit: `feat(preview): add the kind icons`
- [x] W3-T3 Add the provider registry with priority order and the request key (design 8) | test: a lower priority number wins and a stale key drops | commit: `feat(preview): add the provider registry`
- [x] W3-T4 Add `PreviewState` and the hover route from the focused pane only (R-72, design 8) | test: a hover in the pane without focus sends no request and a click moves the cursor | commit: `feat(core): route the preview from the focused pane`
- [x] W3-T5 Add the preview panel view and `preview:toggle` (R-9, design 5, 8) | test: the panel draws five metadata rows and restores its width after a collapse | commit: `feat(ui): add the preview panel`

## Notes

- W3-T1. `bower-core` reads `bower-preview`, because `PreviewState` holds a
  `PreviewBody` (D-36). The edge runs one way.
- W3-T1 to W3-T3 write one file each. The module names and the signatures sat
  in design section 8.1 before the wave started.
- W3-T3. `PreviewKey` gained `PartialEq`, so the queue compares two keys with
  `==`.
- W3-T5. `Command::default_keys` returns `&[]`. `Sequence` holds a
  `Box<[Chord]>`, so a default chord cannot be a `&'static [Sequence]`. The
  keymap file holds `Ctrl+p` (design 9.1). W6 changes the type or parses the
  table at start.
- W3-T5. The shell mounts the panel in the right region. The command and the
  shell layout join when the app builds the registry at start (W6).

## Wave close

- Gate: `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D
  warnings`, and `cargo test --workspace` all pass. Result: pass, 118 tests.
- C-6 check: `cargo deny check` passes. The licence allow list gained the
  permissive licences of the `gpui-kit` tree. `deny.toml` ignores the eight
  unmaintained notices of that tree with a comment, and the yanked `serde`
  crates moved to 1.0.230.
- D-35 check: `cargo +stable check -p bower-ui --lib` still fails on stable
  1.94.1 with `trim_prefix_suffix` in `gpui-pre-macros`. The pin stays.
