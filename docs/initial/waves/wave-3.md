# Wave 3 — preview

The panel, the metadata rows, and the icon. Edges: W2.

- [ ] W3-T1 Add the `Meta` provider: name, kind, size, time, and permissions (design 8, R-17) | test: `cargo test -p bower-preview` reads a fixture file and a fixture directory | commit: `feat(preview): add the metadata provider`
- [ ] W3-T2 Add the kind icon map and the `PreviewBody::Message` fallback (R-58, R-23) | test: one icon per `Kind` and a failure returns `Message` with no panic | commit: `feat(preview): add the kind icons`
- [ ] W3-T3 Add the provider registry with priority order and the request key (design 8) | test: a lower priority number wins and a stale key drops | commit: `feat(preview): add the provider registry`
- [ ] W3-T4 Add `PreviewState` and the hover route from the focused pane only (R-72, design 8) | test: a hover in the pane without focus sends no request and a click moves the cursor | commit: `feat(core): route the preview from the focused pane`
- [ ] W3-T5 Add the preview panel view and `preview:toggle` (R-9, design 5, 8) | test: the panel draws five metadata rows and restores its width after a collapse | commit: `feat(ui): add the preview panel`
