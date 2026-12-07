
## Wave close

- Gate: `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, and `cargo test --workspace` all pass. Result: pass, 45 tests.
- D-35 check: `gpui-kit` 0.12.0 still fails on stable Rust 1.94. The pin stays.
- DR-2 gate for W2-T5: answered by W1-T7. The layout work may start.
- Open follow-up: `bower-ui` adds `gpui-kit` and `gpui-pre-platform` in W2-T5, so the first UI build is also the first full gpui build.
