# sidebar: wave 1

Depends on: none
Delivers: `SidebarPersist` (`sidebar.toml` parse/format) in `bower-config` and default keymap entries (`,,`, `t`, `Ctrl+Enter`, `z`).
Shared interfaces: `docs/sidebar/design.md` (`Data and interfaces`)

- [x] W1-T1 Add `SidebarPersist` schema, parser, and formatter for `sidebar.toml` | files: crates/bower-config/src/sidebar.rs, crates/bower-config/src/lib.rs | test: cargo test -p bower-config sidebar | commit: feat(config): add sidebar.toml order and collapse persistence schema
  - Why: R-7, R-15, N-1, C-1, D-2
  - Context: Read `crates/bower-config/src/favorites.rs` and `crates/bower-config/src/servers.rs` for the `serde` + `toml_edit` style (`#[serde(default, deny_unknown_fields)]`, pure functions taking `&str` + `&Path`, no FS I/O) and `docs/sidebar/design.md` (`Data and interfaces`).
  - Steps:
    1. Create `crates/bower-config/src/sidebar.rs` with `SidebarPersist { pub places: Vec<String>, pub devices: Vec<String>, pub collapsed: Vec<String> }`, `parse_sidebar(text: &str, path: &Path) -> Result<SidebarPersist, ConfigError>`, and `sidebar_text(data: &SidebarPersist) -> Result<String, ConfigError>`.
    2. Deduplicate keys in `places`, `devices`, and `collapsed` (keeping first occurrence); reject unknown fields via `deny_unknown_fields`.
    3. Re-export `SidebarPersist`, `parse_sidebar`, and `sidebar_text` from `crates/bower-config/src/lib.rs`.
    4. Add unit tests covering round-trip, empty document, duplicate keys, comments, and malformed TOML errors.
  - Done when: `SidebarPersist` round-trips cleanly and `cargo test -p bower-config sidebar` passes.

- [ ] W1-T2 Add `,,` context-menu binding and sidebar keybindings to default `KEYMAP_TEXT` | files: crates/bower-config/src/defaults.rs | test: cargo test -p bower-config defaults | commit: feat(config): bind double-comma context menu and sidebar keys in defaults
  - Why: R-10, R-11, R-15, AG-1, A-5, D-5
  - Context: Read `crates/bower-config/src/defaults.rs` (`KEYMAP_TEXT`, lines 75–146) and its tests (lines 286–300, 654–725).
  - Steps:
    1. In `KEYMAP_TEXT` under `[mgr]`, add `",," = "input:context-menu"` alongside existing `Ctrl+Shift+M` (do NOT bind bare `","`).
    2. In `KEYMAP_TEXT` under `[sidebar]` (creating the `[sidebar]` table if absent), add `"t" = "sidebar:open-in-new-tab"`, `"C-Enter" = "sidebar:open-in-new-tab"`, and `"z" = "sidebar:toggle-section"`.
    3. Add or extend a test in `defaults.rs` asserting `KEYMAP_TEXT` parses cleanly and contains `",,"` without conflicting with `,l` / `,M` / `,U` / `,X`.
  - Done when: `cargo test -p bower-config defaults` passes and `KEYMAP_TEXT` stays valid TOML with no duplicate chords.
  - Watch: Do not bind bare `","` anywhere (`AG-1`); keep all existing `,x` bindings intact.
