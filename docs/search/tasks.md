# search: tasks

**Progress:** 10/10 tasks across 8 waves

The eight waves run in order. Each wave leaves a buildable state. The
foundation wave adds the core matcher and file runner. The remaining waves add
commands, current search, recursive workers, and both surfaces.

- [x] W1 2/2 [wave-1.md](waves/wave-1.md) Wildcard matcher and raw file scan seam
- [x] W2 2/2 [wave-2.md](waves/wave-2.md) Ready search commands, menu rows, and prewarm config plumbing
- [x] W3 1/1 [wave-3.md](waves/wave-3.md) Current search state, worker, and actions
- [x] W4 1/1 [wave-4.md](waves/wave-4.md) Current dialog view and pointer path
- [x] W5 1/1 [wave-5.md](waves/wave-5.md) Current keys and traversal lifetime
- [x] W6 1/1 [wave-6.md](waves/wave-6.md) Recursive workers, prewarm, async open, and actions
- [x] W7 1/1 [wave-7.md](waves/wave-7.md) Recursive modal view, keys, and pointer path
- [x] W8 1/1 [wave-8.md](waves/wave-8.md) Live match preview and character highlight

## Manual checks

These rows need a live window. A unit test does not close them. The
`feature-implement` skill keeps them open until a person runs them.

| ID | Check | Requirement |
| --- | --- | --- |
| M-1 | Open `/` over a large folder. The top-center line is translucent, typing filters, `*` and `%` work, `Enter` moves the cursor, `n` and `p` traverse, and `Ctrl+Enter` marks every match. | R-201 to R-207, R-214, N-42, N-43 |
| M-2 | Open `<leader>/` below a folder. The large centered modal streams rows, typing filters them, `Up` and `Down` select, wheel scrolls, double click opens, and backdrop closes with no pane change. | R-208 to R-215, N-41, N-42 |
| M-3 | Run `/` and `<leader>/` from keys, palette, and every pane context menu. Recursive search is absent in an archive menu and rejected there with a notice. | R-216, R-209 |
| M-4 | Enter `~/Projects` and wait 500 ms. The warm scan starts once, CPU drops after it ends, and `<leader>/` shows rows at once. Check that `/` starts no warm scan by default and that the UI keeps drawing during scans and open reads. | R-217, N-44, A-94, A-95 |
