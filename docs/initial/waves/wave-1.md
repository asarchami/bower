# Wave 1 — foundations

Shared types and the tree. Every later wave reads this wave.

- [x] W1-T1 Start the workspace: seven members, edition 2024, `rust-version`, release profile, `clippy.toml`, `rustfmt.toml`, `.gitignore` | test: `cargo metadata` lists seven members and `cargo fmt --check` passes | commit: `chore: start the workspace`
- [x] W1-T2 Add the `bower-shared` value types: `Location`, `Kind`, `Entry`, `Listing`, `Scheme`, `Perms`, `PlatformKey`, `BowerError` (design 3.1, 3.7) | test: `cargo test -p bower-shared` covers a normalized path, a hash, and an error display | commit: `feat(shared): add the value types`
- [x] W1-T3 Add the `bower-config` schema and defaults for the three files, plus `ConfigError` with a line number (design 3.6, 3.8) | test: a round-trip test reads and writes the three example files | commit: `feat(config): add the schema and the defaults`
- [x] W1-T4 Add the `Storage` trait and the local `read_dir`, `stat`, and `walk` calls (design 3.2) | test: `cargo test -p bower-fs` reads a `tempfile` tree and reports kinds and hidden flags | commit: `feat(fs): add the storage trait and the local read`
- [x] W1-T5 Add the `Command` trait, the registry vector, the chord parser, and the `Trie` (design 3.3, 9) | test: the parser reads `C-w v`, `gg`, `Space`, and an expanded `\f` | commit: `feat(core): add the command registry and the chord trie`
- [x] W1-T6 Add the layer test and the `std::fs` ban: `cargo metadata` for gpui, `clippy.toml` for `std::fs` (design 2, 15) | test: `cargo test -p bower-core --test layer` fails on a planted import | commit: `test(core): enforce the crate layers`
- [x] W1-T7 Run the DR-2 spike: one gpui window at scale 1.5 on Hyprland, and record the result in `docs/initial/spike-scaling.md` | test: the note holds a screenshot path and a pass or fail line | commit: `docs: record the scale factor spike`
- [x] W1-T8 Run `cargo deny check` and correct the licence table in design 24.3 where a row differs | test: `cargo deny check` passes and the table matches `cargo deny list` | commit: `chore: record the dependency licences`

## Wave close

- Gate: `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, and `cargo test --workspace` all pass. Result: pass, 45 tests.
- D-35 check: `gpui-kit` 0.12.0 still fails on stable Rust 1.94. The pin stays.
- DR-2 gate for W2-T5: answered by W1-T7. The layout work may start.
- Open follow-up: `bower-ui` adds `gpui-kit` and `gpui-pre-platform` in W2-T5, so the first UI build is also the first full gpui build.
