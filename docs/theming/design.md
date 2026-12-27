# theming: design

This feature replaces Bower's flat 33-surface theme system with a standardized 3-tier hierarchical theming architecture (`ThemeMode` preset -> Base tokens -> Named app sections) shared directly by both the main app and the file picker. It removes all dead/redundant surfaces and fields, wires `typography.family` app-wide, adds built-in WCAG-verified Dark and Light presets (`general.theme`), adds `view:toggle-theme`, and moves internal view-layout geometry out of the user theme schema into `LayoutMetrics`.

## Current state

- `crates/bower-config/src/theme.rs` (~64 KB): 9 top-level tables (`palette`, `region`, `row`, `icon`, `text`, `border`, `radius`, `shadow`, `surface`), 33 flat `KNOWN_SURFACES`, 61-field `SurfaceStyle`, open `BTreeMap`s that hide typos, dead `region.preview_bg` (D-131), unread `text.family`, and dead `shape.margin_{x,y,top}`.
- `crates/bower-config/src/defaults.rs`: `THEME_TEXT` hardcodes dark hex values in `[palette]` and comments out 61 flat `[surface.palette]` keys.
- `crates/bower-config/src/config.rs`: no `general.theme` mode field.
- `crates/bower-ui/src/surface.rs` (~1,600 lines): 70-leaf `ResolvedSurface` with a 37-field `ResolvedShape` (13 fields hardcoded in `surface.rs` and unexposed in `theme.rs`: `details_*_width`, `icon_size`, `toolbar_button_size`, `add_button_size`, `label_column_width`, `indicator_size`, `indicator_gap`, `tooltip_gap`), plus `shared_picker_font_source()` recursion.
- `crates/bower-ui/src/picker/view.rs`: resolves 10 `picker_*` surfaces (`picker_places` is dead in production because `SidebarView` resolves `"sidebar"`), plus `"input_field"` and `"hint"` directly.
- `crates/bower-ui/src/sidebar.rs`, `root/render.rs`, `root/overlay.rs`: tooltips hijack `"hint"` (leaving `sidebar.tooltip_gap` dead), `Devices`/`SSH`/`Tasks` reuse `heading.size` for captions, `drag_ghost_element` hijacks `"input_field"` with `.opacity(0.72)`, and `sidebar.rs`/`picker/view.rs` call `token("palette", "transparent")` directly.
- `crates/bower-ui/tests/theme.rs`: enforces zero local style literals and 1:1 `SURFACE_DRAW_SITES` coverage.

## Approach

1. **Hierarchical theme schema & Dark/Light presets (`bower-config`)**:
   - Add `ThemeMode { #[default] Dark, Light }` and `general.theme: ThemeMode` to `crates/bower-config/src/config.rs` and `defaults::CONFIG_TEXT`.
   - Replace `crates/bower-config/src/theme.rs` with the clean hierarchical `Theme` struct (all fields `Option<...>` so `theme.toml` is purely an override layer over the selected built-in Dark or Light preset, `A-2`):
     - **Base tokens**: `palette: PaletteOverrides` (10 typed fields: `bg`, `surface`, `fg`, `muted`, `accent`, `danger`, `hover`, `active`, `marked`, `border`), `typography: TypographyOverrides` (`family`, `size`, `small_size`, `heading_size`), `metrics: MetricsOverrides` (`border_width`, `focus_width`, `radius_panel`, `radius_control`, `radius_row`, `shadow`), `icons: IconOverrides` (`size`, `dir`, `file`, `symlink`, `broken`, `sidebar`).
     - **Named app sections (15 total, 5 top-level groups)**:
       - `[window]`
       - `[sidebar]` -> `[sidebar.heading]`
       - `[main]` -> `[main.tabbar]`, `[main.header]`, `[main.pane]`, `[main.status]`
       - `[overlay]` -> `[overlay.menu]`, `[overlay.input]`, `[overlay.panel]`, `[overlay.tooltip]`, `[overlay.notice]`
       - `[picker]` (optional overrides for picker-only filter/choices/save/dialog bars)
     - Every section uses one concise `SectionStyle` struct (~18 fields: `bg`, `fg`, `muted`, `accent`, `danger`, `hover_bg`, `active_bg`, `marked_bg`, `border_color`, `border_width`, `focus_color`, `focus_width`, `radius`, `opacity`, `font_family`, `font_size`, `font_weight`, `icon_size`, `shadow`) — zero `option_padding_*`/`margin_*`/`key_width` clutter!
   - Add `Theme::preset(mode: ThemeMode) -> ResolvedThemeTokens` (or `preset_dark()` / `preset_light()` in `bower-config`), and in `Theme::from_text` inspect top-level TOML keys first: if any legacy table (`region`, `row`, `text`, `border`, `radius`, `shadow`, `surface`) is present, return a clear `ConfigError` pointing to the new hierarchical section (`A-5`, `R-3`).
   - Replace `defaults::THEME_TEXT` with a short, readable, commented override template (`A-2`) so switching `general.theme` between `"dark"` and `"light"` immediately works without stale dark hex values shadowing the Light preset.
2. **Core toggle command (`bower-core`)**:
   - Add `theme_mode: ThemeMode` to `RuntimeConfig` and `AppState` (`crates/bower-core/src/state.rs`).
   - Add `ViewToggleTheme` (`"view:toggle-theme"`, `"Toggle light/dark theme"`, `Group::View`, `&[]`) in `crates/bower-core/src/commands/view_cmds.rs`, register in `commands/mod.rs`, `catalog.rs`, `tests/registry.rs`, and `commands/tests/view.rs`.
3. **Hierarchical resolver & `LayoutMetrics` split (`bower-ui`)**:
   - Create `crates/bower-ui/src/layout_metrics.rs` holding internal view-layout constants (`LayoutMetrics`: row/panel paddings, gaps, `Details` column widths, toolbar/add button sizes, indicator dot size/gap, tooltip gap, overlay width shares, min widths/heights, caret dimensions). Views read layout geometry from `LayoutMetrics::for_text_size(style.font.size)` instead of polluting `theme.toml` (`R-10`, `AG-1`).
   - Replace `crates/bower-ui/src/surface.rs` with a concise, typed `SectionId` enum (15 variants) and `resolve(theme: &Theme, mode: ThemeMode, section: SectionId) -> ResolvedSection`:
     - Resolves in strict inheritance order: `Preset(mode)` -> `Base tokens (palette/typography/metrics/icons)` -> `Parent section` (e.g. `Overlay`, `Main`, `Sidebar`) -> `Child section` (e.g. `OverlayTooltip`, `MainPane`, `SidebarHeading`).
     - Applies `typography.family` and `typography.size` app-wide (`R-4`), exposes `small_size` and `heading_size`, exposes `clear` (transparent `Rgba`) on `ResolvedSection` (`R-6`), and removes all `shared_picker_font_source` recursion.
   - Update `crates/bower-ui/src/colour.rs` contrast tests to verify WCAG `>= 4.5` on **both** Dark and Light presets across all 15 `SectionId`s (`N-1`).
4. **Migrate all main-app & file-picker draw sites (`bower-ui`, `bower`)**:
   - Map old 33 flat names -> 15 `SectionId`s:
     - `window`, `picker_window` -> `SectionId::Window`
     - `sidebar`, `picker_places` -> `SectionId::Sidebar` (+ `SectionId::SidebarHeading`)
     - `tabbar` -> `SectionId::MainTabbar`
     - `pane_header`, `picker_path` -> `SectionId::MainHeader`
     - `pane`, `pane_empty`, `drag`, `picker_entries` -> `SectionId::MainPane`
     - `status`, `prompt` -> `SectionId::MainStatus`
     - `menu` -> `SectionId::OverlayMenu`
     - `input`, `input_field`, `search_bar`, `search_field` -> `SectionId::OverlayInput`
     - `palette`, `favorite_files`, `tasks`, `history`, `properties`, `checksum`, `hint`, `search_modal` -> `SectionId::OverlayPanel`
     - all tooltips (sidebar, pane, toolbar, tab `+`, picker) -> `SectionId::OverlayTooltip`
     - `notices`, `picker_messages` -> `SectionId::OverlayNotice`
     - `picker_filter`, `picker_choices`, `picker_save`, `picker_new_folder`, `picker_dialog` -> `SectionId::Picker` (inheriting `MainHeader`/`OverlayInput` defaults)
   - Remove direct `token("palette", "transparent")` and `self.colour("region", "sidebar_bg")` bypasses; replace `drag_ghost_element` `"input_field"` hijack with `SectionId::OverlayTooltip` / `SectionId::MainPane`.
   - Wire `view:toggle-theme` into `ViewSettings` popover (`root/overlay.rs`) so users can toggle Dark/Light with one click or keyboard (`C-2`, `A-4`).
   - Pass `ThemeMode` into both main `Root` and `PickerView` (`crates/bower/src/main.rs`, `crates/bower-portal`, `crates/bower-ui/src/picker/`) so hot-reload and boot use the active preset identically in both windows (`R-9`).
5. **Update strict theme lint (`crates/bower-ui/tests/theme.rs`)**:
   - Update `SURFACE_DRAW_SITES` to check all 15 `SectionId`s and keep `views_hold_no_local_style_literal` scanning all view files (excluding `colour.rs`, `surface.rs`, `layout_metrics.rs`).

## Components

| Component | Responsibility | New / changed | Serves |
| --- | --- | --- | --- |
| `crates/bower-config/src/config.rs`, `defaults.rs` | `ThemeMode` (`Dark`/`Light`), `general.theme`, clean commented `THEME_TEXT` | changed | R-7, A-2 |
| `crates/bower-config/src/theme.rs` | Hierarchical typed `Theme`, `SectionStyle`, Dark/Light presets, legacy-key migration errors | changed | R-1..R-5, R-7, N-3, A-5 |
| `crates/bower-core/src/state.rs`, `commands/view_cmds.rs`, `catalog.rs`, `tests/registry.rs` | `RuntimeConfig.theme_mode`, `AppState.theme_mode`, `view:toggle-theme` command | changed | R-7, R-8 |
| `crates/bower-ui/src/layout_metrics.rs` | Internal view-layout constants (`LayoutMetrics`) decoupled from `theme.toml` | new | R-10, AG-1, C-1 |
| `crates/bower-ui/src/surface.rs`, `colour.rs` | 15-variant `SectionId`, hierarchical `resolve()`, Dark & Light WCAG `>= 4.5` tests | changed | R-1..R-6, N-1 |
| `crates/bower-ui/src/*.rs` & `root/*.rs` | Migrate all main-app draw sites to `SectionId` + `LayoutMetrics`; add `Toggle theme` to `ViewSettings` | changed | R-1..R-8, R-10, C-2 |
| `crates/bower-ui/src/picker/*.rs`, `crates/bower/src/main.rs` | Unify picker onto main-app `SectionId`s + optional `SectionId::Picker`; wire `ThemeMode` | changed | R-7, R-9, AG-2 |
| `crates/bower-ui/tests/theme.rs` | Enforce zero style literals and 100% `SectionId` draw-site coverage | changed | N-2 |

## Data and interfaces

Shared across waves:

```rust
// crates/bower-config/src/config.rs
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ThemeMode { #[default] Dark, Light }

// crates/bower-config/src/theme.rs
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Theme {
    #[serde(skip)]
    pub mode: ThemeMode,
    pub palette: PaletteOverrides,
    pub typography: TypographyOverrides,
    pub metrics: MetricsOverrides,
    pub icons: IconOverrides,
    pub window: SectionStyle,
    pub sidebar: SidebarTheme,   // SectionStyle + heading: SectionStyle
    pub main: MainTheme,         // SectionStyle + tabbar/header/pane/status
    pub overlay: OverlayTheme,   // SectionStyle + menu/input/panel/tooltip/notice
    pub picker: SectionStyle,    // optional picker-only overrides
}

// crates/bower-ui/src/surface.rs
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SectionId {
    Window,
    Sidebar, SidebarHeading,
    Main, MainTabbar, MainHeader, MainPane, MainStatus,
    Overlay, OverlayMenu, OverlayInput, OverlayPanel, OverlayTooltip, OverlayNotice,
    Picker,
}
pub fn resolve(theme: &Theme, section: SectionId) -> ResolvedSection;
```

Example minimal user `theme.toml` (only overrides what the user cares about):

```toml
# Overrides the active Dark or Light preset (set general.theme in config.toml)
[palette]
accent = "#7aa2f7"

[typography]
family = "JetBrains Mono"
size = 13.0

[overlay]
radius = 6.0
opacity = 0.96
```

## Mouse support

| Surface | Left | Right | Double | Wheel | Drag |
| --- | --- | --- | --- | --- | --- |
| `ViewSettings` popover `Theme: Dark / Light` row | Toggle `ThemeMode` (`view:toggle-theme`) | No-op (popover row) | Same as left | Scroll if overflowing | No-op |

Hover state: `Theme` row in `ViewSettings` uses `OverlayMenu.hover_bg` and updates immediately when clicked. No other new interactive surfaces are added; all existing main-app and file-picker pointer surfaces preserve their behavior under the unified `SectionId` styling.

## Edge cases and errors

| Case | Behaviour | Serves |
| --- | --- | --- |
| User has old `theme.toml` with `[region]`, `[row]`, or `[surface.*]` | `Theme::from_text` returns a `ConfigError` with line number and migration hint (e.g. "`[surface]` was replaced by hierarchical sections `[sidebar]`, `[main.*]`, `[overlay.*]`"); app keeps last good theme and shows error notice | R-3, A-5 |
| Missing or empty `theme.toml` | Loads cleanly with all-`None` overrides on top of the active Dark or Light preset | R-7, A-2 |
| Typo in `[palette]`, `[icons]`, or `[overlay.menu]` | Rejected at parse time via `deny_unknown_fields` with exact 1-based line number | N-3 |
| Invalid `"palette.<missing>"` reference or bad hex | Rejected by semantic validation with dotted path and 1-based line number | N-3 |
| Switching `general.theme` in `config.toml` while running | Hot-reload updates both `ThemeMode` and `Theme` live without restart | R-8 |
| File picker launched when `general.theme = "light"` | Picker loads `config.general.theme` + `theme.toml` and renders in Light mode identical to main app | R-9, AG-2 |

## Decisions

| ID | Decision | Why | Rejected | Serves |
| --- | --- | --- | --- | --- |
| D-1 | 15 typed `SectionId`s in 5 groups (`window`, `sidebar`, `main.*`, `overlay.*`, `picker`) instead of 33 flat strings | Eliminates duplicates, enables clean parent->child inheritance, compile-time checked in Rust | Flat `[surface.<name>]` map | R-1, R-2, R-3 |
| D-2 | File picker resolves main-app `SectionId`s directly + optional `[picker]` | Guarantees visual parity automatically and deletes `picker_places` dead code and `shared_picker_font_source` hack | Maintaining 10 mirrored `picker_*` surfaces | R-9, AG-2 |
| D-3 | Separate `LayoutMetrics` struct in `bower-ui` from user-facing `Theme` in `bower-config` | Keeps `theme.toml` concise and stops view features from bloating the theme schema | Adding more `details_*_width`/`toolbar_button_size` fields to `SurfaceShape` | R-10, AG-1 |
| D-4 | `theme.toml` is a pure override layer (`Option<T>`) over built-in Dark/Light presets | Switching Dark <-> Light works immediately even when `theme.toml` exists | Baking dark hex values into `defaults::THEME_TEXT` | R-7, A-2 |
| D-5 | Built-in `Light` preset crafted for WCAG `>= 4.5` (soft paper `#f6f7f9` bg, `#eceef2` sidebar, `#1b1f24` fg, `#57606a` muted, `#9a6700` warm accent, `#cf222e` danger) | Crisp, low-glare daylight look that harmonizes with the existing dark palette and passes every contrast gate | Pure `#ffffff` harsh white or inverted dark hexes | R-7, N-1 |
| D-6 | Carry `#[serde(skip)] pub mode: ThemeMode` on `Theme` (set by `load_dir` from `config.general.theme` and toggled by `view:toggle-theme`) | Zero constructor churn across all 9 UI views and file picker; `surface::resolve(theme, section)` stays 2-arg and automatically propagates Dark/Light everywhere | Threading a separate `ThemeMode` argument into every view struct and `resolve()` call | R-7, R-8, R-9 |

## Testing

| Requirement | How it is proven | Command or check |
| --- | --- | --- |
| R-1, R-2, R-3, R-7, N-3 | Unit tests in `bower-config` (hierarchical parse, Dark/Light presets, `general.theme`, legacy-key migration errors, unknown-field line numbers) | `cargo test -p bower-config` |
| R-8 | Unit tests in `bower-core` (`view:toggle-theme`, `RuntimeConfig.theme_mode`, `registry.rs`, `view.rs`) | `cargo test -p bower-core` |
| R-1..R-10, N-1, C-2 | Unit & pointer tests in `bower-ui` (hierarchical inheritance, Dark & Light WCAG `>= 4.5` across all 15 `SectionId`s, `typography.family`, `OverlayTooltip`, `ViewSettings` theme toggle, picker parity) | `cargo test -p bower-ui` |
| N-2 | Theme literal & `SectionId` draw-site scan | `cargo test -p bower-ui --test theme` |
| R-4, R-6, R-7, R-8, R-9 | Manual live-window check (Dark & Light in main app + file picker, `typography.family` change, `[overlay]` inheritance, tooltip styling, legacy `theme.toml` notice) | Manual checklist in `tasks.md` |

## Risks

| Risk | Mitigation |
| --- | --- |
| Large blast radius: ~59 `surface::resolve(...)` call sites across `bower-ui` | Keep `SectionId` + `ResolvedSection` API clean and migrate module-by-module in parallel waves |
| Existing `bower-ui` unit tests construct old `[surface.*]` TOML snippets | Update theme test fixtures in the same wave as each migrated view module |
| Light preset contrast failures on subtle hover/active/marked states | Add automated WCAG `>= 4.5` test across all 15 `SectionId`s for BOTH Dark and Light presets in W2 |

## Wave order

W1 -> W2 -> W3 -> W4 -> W5 -> W6.
- **W1** (`bower-config`, 1 cohesive task): `ThemeMode` + `general.theme` in `config.rs`/`defaults.rs`, new hierarchical `theme.rs` with Dark/Light presets and legacy-key migration errors, clean commented `THEME_TEXT`.
- **W2** (`bower-core`, 1 task): `theme_mode` on `RuntimeConfig`/`AppState`, `view:toggle-theme` command, `catalog.rs`, `tests/registry.rs`, `commands/tests/view.rs`.
- **W3** (`bower-ui` core theme engine, 1 task): `layout_metrics.rs`, new hierarchical `surface.rs` (`SectionId`, `ResolvedSection`), updated `colour.rs` with Dark + Light WCAG `>= 4.5` contrast gates.
- **W4** (`bower-ui` standalone views + picker, 3 parallel tasks): standalone views (`sidebar.rs`, `pane.rs`, `tabbar.rs`, `status.rs`, `tasks.rs`, `notification.rs`, `shell.rs`), `picker/view.rs` + `picker/run.rs`, and `root/overlay.rs` (incl. `ViewSettings` Dark/Light toggle).
- **W5** (`bower-ui` `root/` remaining + `bower` binary, 2 parallel tasks): `root/{render,drag,keys,list,frecency,bulk_rename,search,events,mod}.rs` and `crates/bower/src/main.rs` + `crates/bower-portal` (`ThemeMode` boot/reload wiring).
- **W6** (`tests/theme.rs` & verification gate, 1 task): Update `crates/bower-ui/tests/theme.rs` for `SectionId` draw sites + `layout_metrics.rs`, run full workspace tests, clippy, fmt, and `codescan`.
