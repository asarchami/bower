# theme-surfaces: tasks

**Progress:** 12/12 tasks across 5 waves

The waves build the surface schema first. Then the default text and built-in styles run in parallel. Then the resolver lands. The view updates run in parallel by file. The last wave updates the source scan and README.

- [x] W1 1/1 [wave-1.md](waves/wave-1.md) Surface schema, known names, validation, and line lookup
- [x] W2 2/2 [wave-2.md](waves/wave-2.md) Default text and built-in surface styles
- [x] W3 1/1 [wave-3.md](waves/wave-3.md) Shared surface resolver and shadow builder
- [x] W4 6/6 [wave-4.md](waves/wave-4.md) View updates for every surface, including the picker
- [x] W5 2/2 [wave-5.md](waves/wave-5.md) Source scan and README update

## Manual checks

These rows need a live window. A unit test does not close them.

| ID | Check | Requirement |
| --- | --- | --- |
| M-1 | Set a distinct value for every surface field in `theme.toml`. Start Bower. Check the main window, every overlay panel, and every picker area against the default look. Check a shadow appears only on a floating surface or a surface with a visible explicit shadow key. Check text contrast and panel spacing. | R-251 to R-264, N-52 |
