# quality-refactor: wave 3

Depends on: W2

Delivers: Public declarations documented, documentation coverage at least 85%, and the full test and lint gate green. The final codescan score is at least 90.0 with zero high-tier findings.

Shared interfaces: design "Approach" steps 11 and 12, "Testing", and "Risks". Requirements R-150, N-25 to N-28. Decisions A-46 and D-139.

- [x] W3-T1 Document public declarations and pass the final gate | files: `crates/bower-core/src/**`, `crates/bower-ui/src/**`, `crates/bower-fs/src/**`, `crates/bower-shared/src/**`, `crates/bower-config/src/**`, `crates/bower/src/**` | test: `cargo test --workspace && cargo test -p bower --features portal && cargo clippy --workspace --all-targets -- -D warnings && cargo fmt --all -- --check && python3 -c 'import json,subprocess as s; d=json.loads(s.check_output(["codescan","scan","--format","json"])); r=json.loads(s.check_output(["codescan","tool","list_findings","--json","{\"limit\":1000}"])); assert d["score"]["overall"]>=90 and d["documentation"]["percent"]>=85 and not any(x["tier"]=="high" for x in r["findings"])'` | commit: `docs(quality): document public declarations and close gate`
  - Why: R-150, N-25, N-26, N-27, N-28, A-46, D-139
  - Context: Design "Approach" steps 11 and 12, "Testing", and "Risks". The baseline scan on commit `f70b470` reports score 80.7, documentation 59.5%, and 73 high-tier findings.
  - Steps:
    1. Run the full test, portal test, clippy, format, and codescan commands to record the W2 state.
    2. Add doc comments to public declarations in the moved modules first.
    3. Document the remaining public declarations worst-first until coverage reaches 85%. Start with `bower-core` and `bower-config`.
    4. Fix any remaining high-tier finding with a behavior-preserving helper change.
    5. Run the full gate command again and record the score, coverage, and finding count.
  - Done when: the full gate command exits with status 0. The test count is equal to or higher than the baseline count. No test assertion is weaker.
  - Watch: Do not delete or skip a test. Do not add a crate or a runtime dependency. Do not change a public path, command id, chord, message, or data format.

## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| W3-T1 | Changed `PaneView::new` to take one `PaneViewInput` context struct and updated its bower-ui callers | This removes the last high-tier parameter finding and the clippy argument warning while keeping the `PaneView::new` path |
| W3-T1 | Documented all public declarations in `bower-core`, `bower-ui`, `bower-config`, and `bower`, and added the remaining docs up to 92.1% coverage | The 85% gate passes, and the largest crates reach full coverage |
| W3-T1 | Left the 10 medium-tier findings with public wrapper signatures in place | N-26 requires zero high-tier findings, and D-140 keeps the public paths stable |
