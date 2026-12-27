# theming: requirements

**Status:** planned

Bower's theming has grown into 33 flat `[surface.*]` names, 61 `SurfaceStyle` fields, a 37-field `ResolvedShape` mixing user theme tokens with hardcoded layout constants, dead legacy keys (`region.preview_bg`, `text.family`, `shape.margin_*`), 10 redundant `picker_*` surfaces (with `picker_places` dead in production), and no light theme. This feature replaces that schema with a clean, standardized, hierarchical theming system shared by both the main app and the file picker, with built-in Dark and Light presets.

## Behaviours

| ID | Requirement |
| --- | --- |
| R-1 | `theme.toml` uses a hierarchical, strictly typed schema: base tokens (`[palette]`, `[typography]`, `[metrics]`, `[icons]`) inherited by named app sections (`[window]`, `[sidebar]`, `[sidebar.heading]`, `[main]`, `[main.tabbar]`, `[main.header]`, `[main.pane]`, `[main.status]`, `[overlay]`, `[overlay.menu]`, `[overlay.input]`, `[overlay.panel]`, `[overlay.tooltip]`, `[overlay.notice]`, and optional `[picker]`). |
| R-2 | Inheritance flows cleanly down the hierarchy: setting a property on a parent (e.g. `[overlay]` `radius`/`opacity`, or `[main]` `bg`/`font`) applies to all child sections unless a child overrides it; palette references (`"palette.<name>"`) resolve consistently everywhere. |
| R-3 | All dead, legacy, and redundant theme keys and flat surfaces are removed (`[region]`, `[row]`, `[surface.*]`, `preview_bg`, `shape.margin_*`, duplicate `search_field`/`favorite_files`/`checksum` and redundant `picker_*` surfaces); encountering a legacy top-level table reports a clear, actionable migration error naming the replacement. |
| R-4 | `[typography]` `family` and `size` actually apply app-wide (fixing the previously unread `text.family`), alongside explicit `small_size` and `heading_size` tokens (ending reuse of `heading.size` for captions/badges/free-space). |
| R-5 | `[icons]` exposes uniform `sidebar` icon colour, per-kind pane colours (`dir`, `file`, `symlink`, `broken`), and configurable `size` (plus per-section `icon_size` override, replacing the unexposed `ResolvedShape.icon_size` hack). |
| R-6 | Tooltips use a dedicated `[overlay.tooltip]` section (with working `gap` / padding / border / shadow) instead of hijacking `[hint]`, and status indicators (active-location marker, `Remote` dot, `Trash` dot, hover eject button) resolve from clean semantic section tokens with zero direct `token("palette", "transparent")` workarounds. |
| R-7 | `config.toml` adds `general.theme = "dark" | "light"` (default `"dark"`) selecting between two built-in WCAG-compliant presets, with `theme.toml` layering optional user overrides on top of the active preset (and empty/missing `theme.toml` working cleanly). |
| R-8 | A `view:toggle-theme` command switches between Dark and Light modes at runtime (accessible via palette, view-settings popover, and keyboard), and live `theme.toml` / `config.toml` hot-reload applies changes without restart. |
| R-9 | The file picker resolves the exact same main-app sections (`window`, `sidebar`, `main.header`, `main.pane`, `overlay.input`, `overlay.menu`, `overlay.tooltip`, `overlay.notice`) so it matches the main app automatically, with optional `[picker]` overrides only for picker-specific bars (filter/choices/save/dialog). |
| R-10 | Internal layout geometry (e.g. `Details` column widths, toolbar button size, indicator dot size) is separated from the user-facing theme schema into a dedicated `LayoutMetrics` module so `theme.toml` stays concise and easy for users. |

## Quality attributes

| ID | Requirement |
| --- | --- |
| N-1 | Both built-in Dark and Light presets pass WCAG AA (`>= 4.5:1`) contrast on every resolved section's foreground, muted, and heading text against its background. |
| N-2 | `crates/bower-ui/tests/theme.rs` continues to enforce zero hardcoded colour/font/spacing literals in view code and 100% draw-site coverage for every defined section. |
| N-3 | Typo safety: typed structs with `#[serde(default, deny_unknown_fields)]` reject unknown keys with exact 1-based TOML line numbers instead of silently ignoring typos in open maps. |

## Out of scope

| ID | Item |
| --- | --- |
| NG-1 | Automatic OS/portal color-scheme detection (`theme = "auto"` via `org.freedesktop.appearance.color-scheme`) — easy future addition on top of `ThemeMode`. |
| NG-2 | Built-in theme marketplace or multi-file theme packs beyond Dark/Light presets + `theme.toml` overrides. |
| AG-1 | Reintroducing a flat 30+ surface list or stuffing internal pixel geometry back into `theme.toml` just to satisfy `tests/theme.rs`. |
| AG-2 | Allowing the file picker to drift visually from the main app when a user edits `[palette]`, `[sidebar]`, or `[main]`. |

## Constraints

| ID | Constraint |
| --- | --- |
| C-1 | `bower-config` stays pure (no UI/GPUI types); `bower-ui` owns colour parsing, section resolution, and `LayoutMetrics`. |
| C-2 | Mouse parity (`AGENTS.md`): `view:toggle-theme` has both a pointer path (in the View settings popover) and keyboard/palette access, with hover state and pointer test. |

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
| A-5 | Legacy key migration error behaviour | Detect top-level `[region]`, `[row]`, `[text]`, `[border]`, `[radius]`, `[shadow]`, `[surface]` and return a clear `ConfigError` naming the new section | Prevents cryptic serde `unknown field` errors for existing users upgrading. |
