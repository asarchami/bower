# quality-refactor: requirements

**Status:** planned
**Feature:** quality-refactor
**Builds on:** [initial](../initial/requirements.md), [overlays](../overlays/requirements.md), [file-manager](../file-manager/requirements.md)

Bower passes its tests, but codescan scores the workspace at 80.7/100. The score is below the default threshold of 90.0. The main causes are large files, duplicated blocks, complex functions, long parameter lists, and missing public docs. This feature refactors the internal structure and keeps all current user-visible behavior.

## Behaviours

| ID | Requirement |
| --- | --- |
| R-145 | Split `crates/bower-core/src/commands.rs` into cohesive submodules under `commands/`. Keep every existing public command path and re-export. |
| R-146 | Split `crates/bower-ui/src/root.rs` into cohesive submodules under `root/`. Keep the `Root`, `WindowHandles`, `Overlay`, and public helper interfaces. |
| R-147 | Remove duplicated production code in the archive reader and the root overlay builders. Extract duplicated test helpers into shared test support. |
| R-148 | Replace long parameter lists in the production helpers of this feature with context or request structs. |
| R-149 | Split long functions at named hotspots in commands, task, fs, UI, and binary startup into smaller helpers with unchanged behavior. |
| R-150 | Add doc comments to public declarations in the refactored modules so codescan documentation coverage reaches at least 85%. |

## Quality attributes

| ID | Requirement |
| --- | --- |
| N-25 | `codescan scan_project` reports a composite score of at least 90.0 and a PASS verdict. |
| N-26 | The final scan reports zero high-tier findings in the workspace. |
| N-27 | `cargo test --workspace`, `cargo test -p bower --features portal`, `cargo clippy --workspace --all-targets -- -D warnings`, and `cargo fmt --all -- --check` pass. |
| N-28 | No test assertion weakens or disappears during the refactor. |

## Out of scope

| ID | Item |
| --- | --- |
| NG-21 | New user-visible commands, keys, settings, or files. |
| NG-22 | Changes to public data formats, config keys, session files, archive rules, or the undo journal. |
| NG-23 | A new crate or a new runtime dependency. |
| AG-18 | A behavior change that an existing requirement of `initial`, `overlays`, or `file-manager` forbids. |
| AG-19 | A file system call in `bower-core` or `bower-ui`, or a gpui dependency outside `bower-ui`. |
| AG-20 | Deleted or skipped tests used to lower the quality score. |

## Constraints

| ID | Constraint |
| --- | --- |
| C-24 | The docs live in `docs/quality-refactor/` on `feat/quality-refactor`. |
| C-25 | All requirements R-1 to R-144, N-1 to N-24, AG-1 to AG-17, and C-1 to C-23 stay in force. |
| C-26 | External paths such as `bower_core::commands::*`, `bower_core::*` re-exports, and `bower_ui::root::*` stay valid. |
| C-27 | The workspace member list stays unchanged. |
| C-28 | The baseline is codescan 0.5.0 on commit `f70b470`. |

## Decisions made for you

Override any row by telling me the ID and what you want instead.

| ID | Question | Chose | Why |
| --- | --- | --- | --- |
| A-41 | Feature name | `quality-refactor` | It names the goal and matches the branch and docs folder. |
| A-42 | Scope | The top hotspots, shared test helpers, public docs, and the codescan gate | The scan identifies these items as the main score blockers. |
| A-43 | Score target | 90.0 PASS | This value is the default codescan threshold and the baseline fails it. |
| A-44 | Test movement | Move inline tests into per-topic modules and shared support | The same assertions stay, and the duplicated fixture blocks shrink. |
| A-45 | Module layout | Submodules under `commands/` and `root/` | Rust keeps the old public paths through `pub use`, and each file gets one concern. |
| A-46 | Documentation target | Public declarations in touched modules, with at least 85% overall coverage | This target closes the largest weighted gap without unrelated churn. |
| A-47 | Dependency policy | No new crate and no new runtime dependency | The refactor changes structure only. |
