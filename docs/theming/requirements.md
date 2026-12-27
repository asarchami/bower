# theming: requirements

**Status:** planned

Bower theming uses 33 flat `[surface.*]` names and 61 `SurfaceStyle` fields. A 37-field `ResolvedShape` mixes user tokens with layout constants. Dead legacy keys are `region.preview_bg`, `text.family`, and `shape.margin_*`. Ten redundant `picker_*` surfaces exist, and `picker_places` is dead in production. Bower also has no light theme.

This feature replaces that schema with a hierarchical theming system. The main app and file picker share it. It includes built-in Dark and Light presets.

## Behaviours

| ID | Requirement |
| --- | --- |
| R-1 | `theme.toml` uses a hierarchical, strictly typed schema: base tokens (`[palette]`, `[typography]`, `[metrics]`, `[icons]`) inherited by named app sections (`[window]`, `[sidebar]`, `[sidebar.heading]`, `[main]`, `[main.tabbar]`, `[main.header]`, `[main.pane]`, `[main.status]`, `[overlay]`, `[overlay.menu]`, `[overlay.input]`, `[overlay.panel]`, `[overlay.tooltip]`, `[overlay.notice]`, and optional `[picker]`). |
| R-2 | Inheritance flows cleanly down the hierarchy: setting a property on a parent (e.g. `[overlay]` `radius`/`opacity`, or `[main]` `bg`/`font`) applies to all child sections unless a child overrides it; palette references (`"palette.<name>"`) resolve consistently everywhere. |
| R-3 | All dead, legacy, and redundant theme keys and flat surfaces are removed (`[region]`, `[row]`, `[icon]`, `[text]`, `[border]`, `[radius]`, `[shadow]`, `[surface.*]`, old `[palette]` names, `preview_bg`, `shape.margin_*`, duplicate `search_field`/`favorite_files`/`checksum` and redundant `picker_*` surfaces); encountering a legacy table or old palette key reports a clear, actionable migration error naming the replacement. |
| R-4 | `[typography]` `family` and `size` actually apply app-wide (fixing the previously unread `text.family`), alongside explicit `small_size` and `heading_size` tokens (ending reuse of `heading.size` for captions/badges/free-space). |
| R-5 | `[icons]` exposes uniform `sidebar` icon colour, per-kind pane colours (`dir`, `file`, `symlink`, `broken`), and configurable `size` (plus per-section `icon_size` override, replacing the unexposed `ResolvedShape.icon_size` hack). |
| R-6 | Tooltips use a dedicated `[overlay.tooltip]` section with `LayoutMetrics` gap/padding and resolved border/shadow instead of hijacking `[hint]`. Status indicators (active-location marker, `Remote` dot, `Trash` dot, hover eject button) resolve from clean section tokens with zero direct `token("palette", "transparent")` workarounds. |
| R-7 | `config.toml` adds `general.theme = "dark" | "light"` (default `"dark"`) selecting between two built-in WCAG-compliant presets, with `theme.toml` layering optional user overrides on top of the active preset (and empty/missing `theme.toml` working cleanly). |
| R-8 | A `view:toggle-theme` command switches between Dark and Light modes at runtime (accessible via palette, view-settings popover, and keyboard), persists `general.theme` to `config.toml` through one atomic write, and live `theme.toml` / `config.toml` hot-reload applies changes to the main window without restart. |
| R-9 | A launched file picker resolves the exact same main-app sections (`window`, `sidebar`, `main.header`, `main.pane`, `overlay.input`, `overlay.menu`, `overlay.tooltip`, `overlay.notice`) so it matches the main app automatically, with optional `[picker]` overrides only for picker-specific bars (filter/choices/save/dialog). |
| R-10 | Internal layout geometry (e.g. `Details` column widths, toolbar button size, indicator dot size, caret and separator dimensions) is separated from the user-facing theme schema into a dedicated `LayoutMetrics` module so `theme.toml` stays concise and easy for users. |

## Quality attributes

| ID | Requirement |
| --- | --- |
| N-1 | Both built-in Dark and Light presets pass WCAG AA (`>= 4.5:1`) contrast for `fg`, `muted`, `hidden`, `accent`, and `danger` against `bg`, `hover_bg`, `active_bg`, and `marked_bg` on every drawable section. Heading text passes through `SidebarHeading` `fg` or through a section `fg`/`accent`. |
| N-2 | `crates/bower-ui/tests/theme.rs` enforces zero hardcoded colour/font/spacing literals in view code, zero direct `colour::token` reads in view code, 100% draw-site coverage for every drawable `SectionId`, and explicit inheritance tests for the parent-only sections. |
| N-3 | Typo safety: leaf structs use `#[serde(default, deny_unknown_fields)]`. Group structs with `#[serde(flatten)]` use a `toml_edit` key allowlist, because serde rejects `deny_unknown_fields` with `flatten`. Rejected keys report exact 1-based TOML line numbers. |

## Out of scope

| ID | Item |
| --- | --- |
| NG-1 | Automatic OS/portal color-scheme detection (`theme = "auto"` via `org.freedesktop.appearance.color-scheme`) — easy future addition on top of `ThemeMode`. |
| NG-2 | Built-in theme marketplace or multi-file theme packs beyond Dark/Light presets + `theme.toml` overrides. |
| NG-3 | Live hot-reload inside an already-open portal picker window. The picker reads `config.toml` and `theme.toml` at launch, so the next picker uses the new mode and overrides. |
| AG-1 | Reintroducing a flat 30+ surface list or stuffing internal pixel geometry back into `theme.toml` just to satisfy `tests/theme.rs`. |
| AG-2 | Allowing a launched file picker to drift visually from the main app when both read the same `[palette]`, `[sidebar]`, or `[main]` settings. |

## Constraints

| ID | Constraint |
| --- | --- |
| C-1 | `bower-config` stays pure (no UI/GPUI types); `bower-ui` owns colour parsing, section resolution, and `LayoutMetrics`. |
| C-2 | Mouse parity (`AGENTS.md`): `view:toggle-theme` has both a pointer path (in the View settings popover) and keyboard/palette access, with hover state and pointer test. It has no context-menu row because it is a global preference, not an item or pane action. |

## Answered by you

| ID | Question | Answer |
| --- | --- | --- |
| Q-1 | Clean break vs legacy `theme.toml` compatibility shim? | Clean break: replace old `[region]`/`[row]`/`[surface.*]` with the new hierarchical schema and show a clear error message on legacy keys. |
| Q-2 | How should Light/Dark theme selection work? | `general.theme = "dark" | "light"` in `config.toml` (default `"dark"`) + a quick toggle command, with `theme.toml` layering optional overrides on top of the active built-in preset. |

## Decisions made for you

Override any row by telling me the ID and what you want instead.

| ID | Question | Chose | Why |
| --- | --- | --- | --- |
| A-1 | Feature and branch name | `theming` (`feat/theming`) | Distinct from historical `theme` and `theme-surfaces` docs; matches `docs/theming/`. |
| A-2 | Shipped `defaults::THEME_TEXT` format | Minimal, clean, commented override template (not duplicating every default value) | Makes `theme.toml` easy to read and ensures switching Dark <-> Light works out of the box without stale dark hex values in `theme.toml` overriding the Light preset. |
| A-3 | Palette colour token names | Typed 10-colour palette: `bg`, `surface`, `fg`, `muted`, `accent`, `danger`, `hover`, `active`, `marked`, `border` | Clear, standard UI semantics; removes `transparent` (built-in constant in `bower-ui`) and renames `sidebar`/`cursor`/`rejected` to reusable names. |
| A-4 | Where `view:toggle-theme` appears in UI | Command palette + View settings popover (header button) | Keeps the breadcrumb toolbar uncluttered while giving 1-click mouse parity (`C-2`). |
| A-5 | Legacy key migration error behaviour | Detect every old top-level table (`region`, `row`, `icon`, `text`, `border`, `radius`, `shadow`, `surface`) and old palette keys (`sidebar`, `cursor`, `rejected`, `transparent`) before serde, then return a clear `ConfigError` with the replacement section or token | Prevents cryptic serde `unknown field` errors for existing users upgrading. |
| A-6 | Persist a runtime `view:toggle-theme` change | Update `general.theme` in `config.toml` through a comment-preserving `toml_edit` edit and one atomic write. A write failure keeps the new mode in memory and shows one error notice. | Keeps the choice after restart and makes the next portal picker process use the same mode. |
| A-7 | Default key chord for `view:toggle-theme` | No default chord. The command is in the registry and the user can bind it in `keymap.toml`. | Avoids a global chord conflict while the palette and popover provide keyboard and pointer access. |
| A-8 | Picker live reload | Out of scope (`NG-3`). Picker windows read config and theme at launch. | Picker windows are short-lived per portal request, and a second reload pipeline adds contract and process work beyond this feature. |
| A-9 | App-wide typography defaults | `family = "monospace"`, `size = 13.0`, `small_size = 11.0`, `heading_size = 11.0` | Keeps the shipped `[text]` defaults and ends the `heading.size` reuse for captions and badges. |
| A-10 | Drag ghost style and opacity | Use `SectionId::OverlayTooltip` style and its resolved `opacity`. Remove the literal `.opacity(0.72)`. | Removes the `"input_field"` hijack and gives users one place to control the floating style. |
