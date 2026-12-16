# Benchmarks

This directory holds dated performance baselines. Each baseline records the
commit, machine, build profile, commands, and measured results.

## Compare a change

1. Use the same machine and release build profile.
2. Run the existing performance gates in release mode.
3. Run the extended benchmark script with the same row counts and file sizes.
4. Add a new dated baseline file. Keep the older baseline unchanged.
5. Compare the new file with the previous baseline.

Use `--nocapture --test-threads=1` for timing output. Run one warm-up pass.

## Current gate caveat

`crates/bower-ui/tests/perf.rs` does not compile with the current
`RowSource` API under the `stress` feature. Fix a temporary copy with:

```rust
RowSource::new(RowInput {
    pane: &pane,
    linemode: LineMode::Name,
    marked: Vec::new(),
    sizes: HashMap::new(),
    at: pane.at.clone(),
})
```

## Baselines

| Date | Commit | File |
| --- | --- | --- |
| 2026-12-16 | `8b7ee36` | [baseline-2026-12-16.md](baseline-2026-12-16.md) |
