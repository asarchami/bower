# theme: tasks

**Progress:** 10/12 tasks across 4 waves

The waves build the schema first. Then the default text and helper API run in parallel. Then the view audit runs in parallel by file. The last wave adds the source scan and updates the README.

- [x] W1 1/1 [wave-1.md](waves/wave-1.md) Theme schema, validation, and line lookup
- [x] W2 2/2 [wave-2.md](waves/wave-2.md) Default theme text and shared colour helpers
- [x] W3 1/7 [wave-3.md](waves/wave-3.md) View audit for tokens, borders, radius, and shadow
- [ ] W4 0/2 [wave-4.md](waves/wave-4.md) Source-scan test and README update

## Manual checks

These rows need a live window. A unit test does not close them.

| ID | Check | Requirement |
| --- | --- | --- |
| M-1 | Set `radius.panel = 8.0` and a visible `[shadow]` in `theme.toml`. Start Bower. Check panel corners, shadow, border widths, text contrast, and no corner bleed. Open the picker and check its borders and row radius. | R-242 to R-246, N-49 |
| M-2 | Put a negative radius and a `nan` blur in `theme.toml`. Start Bower. Check that the error names the file, line, and reason. Check that the default theme shows. | R-248 |
