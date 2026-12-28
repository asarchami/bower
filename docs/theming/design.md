# theming: design

This feature replaces Bower's flat 33-surface theme system with a hierarchical theme architecture. The layers are `ThemeMode` preset, base tokens, and named app sections. The main app and file picker share the same sections. The feature removes dead surfaces and fields, wires typography app-wide, adds Dark and Light presets, adds `view:toggle-theme`, and moves layout geometry into `LayoutMetrics`.

## Current state

- `crates/bower-config/src/theme.rs` has 9 top-level tables: `palette`, `region`, `row`, `icon`, `text`, `border`, `radius`, `shadow`, and `surface`. It also has 33 flat `KNOWN_SURFACES`, 61-field `SurfaceStyle`, open `BTreeMap`s, dead `region.preview_bg`, unread `text.family`, and dead `shape.margin_{x,y,top}`.
- `crates/bower-config/src/defaults.rs` has `THEME_TEXT` with dark hex values in `[palette]` and 61 commented flat `[surface.*]` keys.
- `crates/bower-config/src/config.rs` has no `general.theme` field. `crates/bower-config/src/lib.rs` `load_dir` does not set a mode on `Theme`.
- `crates/bower-ui/src/surface.rs` has a 70-leaf `ResolvedSurface` and a 37-field `ResolvedShape`. The shape mixes 13 internal fields (`details_*_width`, `icon_size`, `toolbar_button_size`, `add_button_size`, `label_column_width`, `indicator_size`, `indicator_gap`, `tooltip_gap`) with user style. It also has `shared_picker_font_source` recursion.
- `crates/bower-ui/src/picker/view.rs` resolves 10 `picker_*` surfaces. `picker_places` is dead in production because `SidebarView` resolves `"sidebar"`. The picker also reads `"input_field"` and `"hint"` directly.
- `crates/bower-ui/src/sidebar.rs`, `root/render.rs`, and `root/overlay.rs` use `"hint"` for tooltips. `sidebar.tooltip_gap` is dead. `Devices`, `SSH`, and `Tasks` reuse `heading.size` for captions. `drag_ghost_element` uses `"input_field"` with `.opacity(0.72)`. `sidebar.rs` and `picker/view.rs` call `token("palette", "transparent")`.
- `crates/bower-ui/src/root/mod.rs` has `Root::colour` as a token shortcut. `crates/bower/src/main.rs` `load_settings` and `crates/bower/src/lib.rs` `PortalAdapter::load` call `Theme::from_path` without a mode. `Root` has no theme persistence path.
- `crates/bower-ui/tests/theme.rs` enforces zero local style literals and 1:1 `SURFACE_DRAW_SITES` coverage. It also asserts that the picker calls `colour::token`, which R-6 removes.

## Approach

1. **Hierarchical schema and presets (`bower-config`)**:
   - Add `ThemeMode { Dark, Light }` and `general.theme: ThemeMode` in `config.rs`. Add `theme = "dark"` to `defaults::CONFIG_TEXT`.
   - Add `update_general_theme_text(text, mode) -> Result<String, ConfigError>` in `config.rs`. It uses `toml_edit::DocumentMut` to preserve comments and formatting. `crates/bower/src/persist.rs` writes the result with one atomic write (`A-6`).
   - Replace `theme.rs` with `Theme` overrides over a complete built-in preset. All fields are `Option<T>`. The resolver applies a preset first, then user base tokens, then user parent and child section overrides.
   - Use typed overrides: `PaletteOverrides` (10 colours), `TypographyOverrides`, `MetricsOverrides`, `IconOverrides`, and `ShadowOverrides`. `SectionStyle` has about 20 optional fields. It includes `hidden` for hidden-file dimming. `SectionStyle` also has `bg`, `fg`, `muted`, `danger`, `hover_bg`, `active_bg`, `marked_bg`, border and focus fields, `radius`, `opacity`, font fields, `icon_size`, and `shadow`.
   - Group structs hold a flattened `SectionStyle` and child sections. Serde does not allow `deny_unknown_fields` with `flatten`. Leaf structs use `deny_unknown_fields`. Group structs use a `toml_edit` allowlist check with exact line errors (`N-3`).
   - `Theme::from_text` inspects top-level keys and old `[palette]` keys before serde. It returns a migration error with the replacement (`A-5`, `R-3`). Palette values must be hex. Section colours accept hex or `"palette.<name>"`. Palette entries cannot reference other palette entries, so cycles cannot occur.
   - Validate finite and positive sizes, `0.0..=1.0` opacity, positive font weights, non-negative border and radius values, non-negative shadow blur, and finite shadow offsets. Validate every section colour and shadow colour reference.
   - Add `Theme::with_mode`, `Theme::preset(mode) -> Theme`, and `Theme::resolve_colour`. `Theme::preset` returns a fully populated value. Replace `defaults::THEME_TEXT` with a short commented override template (`A-2`). `load_dir` sets `theme.mode = config.general.theme`.
2. **Core toggle and persistence (`bower-core`, `bower-ui`, `bower`)**:
   - Add `theme_mode: ThemeMode` to `AppState` only. Do not duplicate it in `RuntimeConfig`. The boot path sets it from `config.general.theme`.
   - Add `ViewToggleTheme` (`"view:toggle-theme"`, `"Toggle light/dark theme"`, `Group::View`, `&[]`) in `commands/view_cmds.rs`. Register it in `commands/mod.rs`, `catalog.rs`, `tests/registry.rs`, and `commands/tests/view.rs`.
   - Add `Persist::theme_mode(&self, mode) -> Result<(), String>` with a default `Ok(())`. `Root` syncs `self.theme.mode` and `self.state.theme_mode` on every toggle. `Root` calls `Persist::theme_mode` and shows one error notice when the write fails (`A-6`).
   - `DiskPersist` gains `config_path`. `AppPersist::theme_mode` reads the file, calls `update_general_theme_text`, and calls `write_atomic`. A missing file writes a minimal `[general]` table.
3. **Resolver and `LayoutMetrics` (`bower-ui`)**:
   - Create `crates/bower-ui/src/layout_metrics.rs`. `LayoutMetrics::for_text_size(text_size)` holds all old `ResolvedShape` geometry.
   - `LayoutMetrics` also holds view layout roles. The roles cover panel and row paddings, gaps, details widths, and toolbar and add sizes. They also cover indicator size and gap, tooltip gap, caret and separator dimensions, status height, and overlay width shares. Other roles cover search bar top, resize gutter width, and picker row and chrome heights.
   - Role methods prevent one section style from forcing one padding on many panels. W3 defines the complete interface. W4 and W5 do not edit `layout_metrics.rs`.
   - Replace `surface.rs` with 15 `SectionId` variants. `Sidebar`, `Main`, and `Overlay` are parent containers. `Window`, `Sidebar`, `SidebarHeading`, `MainTabbar`, `MainHeader`, `MainPane`, `MainStatus`, `OverlayMenu`, `OverlayInput`, `OverlayPanel`, `OverlayTooltip`, `OverlayNotice`, and `Picker` are drawable. `Sidebar` is both a parent and a draw site.
   - Resolve in this order: preset section defaults, user base tokens, user parent section, user child section. The preset includes a complete palette, typography, metrics, icons, and section defaults. Parent `opacity` is an absolute inherited value, not a product.
   - `ResolvedSection` carries `bg`, `fg`, `muted`, `hidden`, `accent`, `danger`, `hover_bg`, `active_bg`, `marked_bg`, `clear`, `opacity`, `radius`, `font`, `small_size`, `heading_size`, `icon_size`, and typed `icons`.
   - `ResolvedSection` also carries `border`, `caret`, `separator`, and `shadow`. `caret` takes its colour from `accent`. `separator` takes its colour from `border_color`. Both take dimensions from `LayoutMetrics`.
   - `icons` is typed, not a map. Kinds other than `dir`, `file`, `symlink`, and `broken` use the `file` colour.
   - Presets use the current dark palette except `danger = "#f07178"` and `border = "#343a42"`. Light uses the D-5 values. Both presets pass the full N-1 matrix.
   - Presets set `Sidebar` background to `surface`. They set `MainHeader`, `MainStatus`, and `SidebarHeading` foreground to `muted`.
4. **Migrate views and picker (`bower-ui`, `bower`)**:
   - Map old names to sections as follows. `window` and `picker_window` use `Window`. `sidebar` and `picker_places` use `Sidebar` and `SidebarHeading`.
   - `tabbar` uses `MainTabbar`. `pane_header` and `picker_path` use `MainHeader`. `pane`, `pane_empty`, `drag`, and `picker_entries` use `MainPane`. `status` and `prompt` use `MainStatus`, with `prompt` text on `accent`.
   - `menu` uses `OverlayMenu`. `input`, `input_field`, `search_bar`, and `search_field` use `OverlayInput`. `palette`, `favorite_files`, `tasks`, `history`, `properties`, `checksum`, `hint`, and `search_modal` use `OverlayPanel`.
   - `notices` and `picker_messages` use `OverlayNotice`. Picker filter, choices, save, new folder, and dialog use `Picker`. The `Picker` parent is `OverlayInput`.
   - Tooltips use `OverlayTooltip`. `SidebarHeading` carries sidebar heading text. Node sections use `LayoutMetrics` role geometry. Remove `Root::colour` and all direct `token` calls from views.
   - Sidebar status cues map as follows. The active-location marker uses `Sidebar.border.focus_color` and `focus_width`. `Remote` and `Trash` dots use `Sidebar.accent`. The hover eject button uses `Sidebar.fg` on hover and `Sidebar.clear` otherwise. The `SSH` badge uses `Sidebar.accent` and `small_size`.
   - `drag_ghost_element` uses `OverlayTooltip` and its resolved opacity (`A-10`). Remove the literal `.opacity(0.72)`.
   - Add a `Light theme` row at the end of the View settings popover. `checked` is true when the mode is Light. The row uses `OverlayMenu.hover_bg` and dispatches `view:toggle-theme` (`C-2`, `A-4`).
   - `main.rs` `load_settings` and `lib.rs` `PortalAdapter::load` set `theme.mode = config.general.theme`. The boot state sets `AppState.theme_mode`. The portal picker reads config at launch (`NG-3`, `A-8`).
5. **Tests and scan (`bower-ui`)**:
   - Update `tests/theme.rs` to scan `SectionId` draw sites. Test coverage of the 13 drawable variants. Test inheritance for `Sidebar`, `Main`, and `Overlay`.
   - Add a scan that rejects direct `colour::token` and `Root::colour` in view code. Exclude `layout_metrics.rs` with `colour.rs` and `surface.rs`.
   - Replace the picker token assertion with a no-direct-token assertion. Replace the `named_panel` assertion with direct `panel_element` radius and shadow assertions.

## Components

| Component | Responsibility | New / changed | Serves |
| --- | --- | --- | --- |
| `crates/bower-config/src/config.rs`, `defaults.rs` | `ThemeMode`, `general.theme`, comment-preserving theme update text, clean `THEME_TEXT` | changed | R-7, A-2, A-6 |
| `crates/bower-config/src/theme.rs` | Typed `Theme`, `SectionStyle`, presets, migration errors, key allowlist | changed | R-1..R-5, R-7, N-3, A-5, A-9 |
| `crates/bower-core/src/state.rs`, `commands/view_cmds.rs`, `catalog.rs`, tests | `AppState.theme_mode`, `view:toggle-theme` command | changed | R-7, R-8 |
| `crates/bower-ui/src/layout_metrics.rs` | Complete internal geometry for all views and picker | new | R-10, AG-1, C-1 |
| `crates/bower-ui/src/surface.rs`, `colour.rs` | `SectionId`, `ResolvedSection`, Dark and Light contrast tests | changed | R-1..R-6, N-1, N-2 |
| `crates/bower-ui/src/root/mod.rs`, `commands.rs`, `overlay.rs` | Toggle sync, persistence hook, `Light theme` row | changed | R-8, C-2, A-6 |
| `crates/bower-ui/src/*.rs`, `root/*.rs` | Migrate all draw sites to `SectionId` and `LayoutMetrics` | changed | R-1..R-8, R-10 |
| `crates/bower-ui/src/picker/*.rs` | Unify picker on main sections and `Picker` | changed | R-7, R-9, AG-2 |
| `crates/bower/src/persist.rs`, `main.rs`, `lib.rs` | Atomic `general.theme` write, boot mode wiring | changed | R-7, R-8, A-6 |
| `crates/bower-ui/tests/theme.rs` | Literal scan, token scan, `SectionId` draw-site coverage | changed | N-2 |

## Data and interfaces

```rust
// crates/bower-config/src/config.rs
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ThemeMode { #[default] Dark, Light }

pub struct General {
    // existing fields
    pub theme: ThemeMode,
}

pub fn update_general_theme_text(text: &str, mode: ThemeMode) -> Result<String, ConfigError>;

// crates/bower-config/src/theme.rs
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Theme {
    #[serde(skip)]
    pub mode: ThemeMode,
    pub palette: PaletteOverrides,       // 10 Option<String>
    pub typography: TypographyOverrides, // family, size, small_size, heading_size
    pub metrics: MetricsOverrides,       // border/focus widths, 3 radii, shadow
    pub icons: IconOverrides,            // size, dir, file, symlink, broken, sidebar
    pub window: SectionStyle,
    pub sidebar: SidebarTheme,           // flatten SectionStyle + heading
    pub main: MainTheme,                 // flatten SectionStyle + tabbar/header/pane/status
    pub overlay: OverlayTheme,           // flatten SectionStyle + menu/input/panel/tooltip/notice
    pub picker: SectionStyle,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SectionStyle {
    pub bg: Option<String>,
    pub fg: Option<String>,
    pub muted: Option<String>,
    pub hidden: Option<String>,
    pub accent: Option<String>,
    pub danger: Option<String>,
    pub hover_bg: Option<String>,
    pub active_bg: Option<String>,
    pub marked_bg: Option<String>,
    pub border_color: Option<String>,
    pub border_width: Option<f32>,
    pub focus_color: Option<String>,
    pub focus_width: Option<f32>,
    pub radius: Option<f32>,
    pub opacity: Option<f32>,
    pub font_family: Option<String>,
    pub font_size: Option<f32>,
    pub font_weight: Option<f32>,
    pub icon_size: Option<f32>,
    pub shadow: Option<ShadowOverrides>,
}

// Theme::preset returns a fully populated Theme for one mode.
pub fn preset(mode: ThemeMode) -> Theme;

// Group structs use #[serde(flatten)] on the base SectionStyle.
pub struct SidebarTheme { #[serde(flatten)] pub base: SectionStyle, pub heading: SectionStyle }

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

pub struct ResolvedSection {
    pub bg: Rgba, pub fg: Rgba, pub muted: Rgba, pub hidden: Rgba,
    pub accent: Rgba, pub danger: Rgba, pub clear: Rgba,
    pub hover_bg: Rgba, pub active_bg: Rgba, pub marked_bg: Rgba,
    pub opacity: f32, pub radius: Pixels,
    pub font: ResolvedFont, pub small_size: f32, pub heading_size: f32,
    pub icon_size: f32, pub icons: ResolvedIcons,
    pub border: ResolvedBorder, pub caret: ResolvedCaret,
    pub separator: ResolvedSeparator, pub shadow: ResolvedShadow,
}
```

W3 exposes `resolve_section` for waves 4 and 5. W6 renames `resolve_section` to `resolve` and deletes the old string bridge.

Example minimal user `theme.toml`:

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
| `ViewSettings` popover `Light theme` row | Toggle `ThemeMode` (`view:toggle-theme`) and persist it | No-op (popover row) | Same as left | Scroll if overflowing | No-op |

Hover state: the `Light theme` row uses `OverlayMenu.hover_bg` and the existing cursor highlight. The pointer test covers click and hover on this row. The popover has no right-click context menu because it is a transient popover. The pane context menu has no theme row because the toggle is a global preference, not an item or pane action (`C-2`). Keyboard access is the popover `Enter` path, the command palette, and an optional `keymap.toml` binding (`A-7`).

## Edge cases and errors

| Case | Behaviour | Serves |
| --- | --- | --- |
| Old top-level table (`region`, `row`, `icon`, `text`, `border`, `radius`, `shadow`, `surface`) | `Theme::from_text` returns a `ConfigError` with line and replacement hint. Examples are `[icon]` to `[icons]`, `[text]` to `[typography]`, and `[surface.*]` to named sections. The app keeps the last good theme and shows one notice. | R-3, A-5 |
| Old palette key (`sidebar`, `cursor`, `rejected`, `transparent`) | Error names the replacement token (`surface`, `active`, `danger`) or says to remove `transparent` and use `clear` | R-3, A-5 |
| Missing or empty `theme.toml` | Loads cleanly with all-`None` overrides over the active preset | R-7, A-2 |
| Typo in `[palette]`, `[icons]`, `[overlay.menu]`, or `[sidebar]` | Rejected with the exact 1-based line. Leaf structs use serde. Group structs use the `toml_edit` allowlist. | N-3 |
| Palette entry uses `"palette.*"` | Rejected. Palette entries must be hex. | N-3 |
| Invalid section palette reference or bad hex | Rejected by semantic validation with dotted path and 1-based line | N-3, R-2 |
| Toggle write failure | New mode stays in memory. Bower shows one error notice. | A-6 |
| Toggle then restart or launch picker | The saved `general.theme` selects the same preset | R-8, R-9 |
| External `general.theme` edit in main window | Reload updates `AppState.theme_mode` and `Theme.mode` | R-8 |
| Picker open while user edits theme | The open picker keeps its launch theme. The next picker uses the new files. | NG-3, A-8 |
| Picker launched while `general.theme = "light"` | Picker loads config and theme and renders in Light mode | R-9, AG-2 |
| Drag ghost opacity | Uses the `OverlayTooltip` opacity value. No view literal remains. | A-10 |

## Decisions

| ID | Decision | Why | Rejected | Serves |
| --- | --- | --- | --- | --- |
| D-1 | 15 typed `SectionId`s in 5 groups with parent inheritance | Removes duplicates and enables compile-time section use | Flat string map | R-1, R-2, R-3 |
| D-2 | Picker uses main sections plus optional `Picker` under `OverlayInput` | Keeps picker parity and removes `picker_*` duplication | 10 mirrored picker surfaces | R-9, AG-2 |
| D-3 | Separate `LayoutMetrics` in `bower-ui` with role geometry | Keeps `theme.toml` concise | More shape fields in the theme | R-10, AG-1 |
| D-4 | `theme.toml` is a pure override layer | Switching presets works with an existing override file | Dark hex values in `THEME_TEXT` | R-7, A-2 |
| D-5 | Dark palette: `bg #14161a`, `surface #0f1115`, `fg #e8e6e3`, `muted #9aa0a6`, `accent #d7a86e`, `danger #f07178`, `hover #1b1e24`, `active #382f24`, `marked #2a2f37`, `border #343a42`. Light palette: `bg #f6f7f9`, `surface #eceef2`, `fg #1b1f24`, `muted #57606a`, `accent #7a5200`, `danger #a40e26`, `hover #e6e9ef`, `active #d8dee6`, `marked #f0e2bf`, `border #c4c9d1`. | Both palettes pass the full N-1 matrix | Current dark `danger` fails on `active` | R-7, N-1 |
| D-6 | `Theme` carries `#[serde(skip)] pub mode: ThemeMode` | Views keep a two-argument `resolve(theme, section)` call and inherit the mode | Threading `ThemeMode` into every view | R-7, R-8, R-9 |
| D-7 | Toggle persists through `Persist::theme_mode` and one atomic config write | The choice survives restart and reaches the next picker process | Session-only toggle | R-8, R-9, A-6 |
| D-8 | Draw-site coverage applies to 13 drawable sections. Parent sections have inheritance tests. | `Main` and `Overlay` have no direct draw site | Forcing fake draw sites for parent containers | N-2 |
| D-9 | Section `hidden` remains separate from `muted` | Hidden-file dimming keeps its own override and default | Mapping hidden files to muted | R-1, R-2 |
| D-10 | `LayoutMetrics` has one complete W3 interface | Parallel W4 and W5 readers do not collide on edits | Letting each wave add fields | R-10, AG-1 |

## Testing

| Requirement | How it is proven | Command or check |
| --- | --- | --- |
| R-1..R-5, R-7, N-3 | `bower-config` tests for hierarchy, inheritance, presets, migration, key allowlist, validation, update text, and `general.theme` | `cargo test -p bower-config` |
| R-8 | `bower-core` tests for toggle state and registry. `bower-ui` tests for persistence callback and reload sync. | `cargo test -p bower-core` and `cargo test -p bower-ui root` |
| R-1..R-10, N-1, C-2 | `bower-ui` tests for inheritance, typed icons, Dark and Light contrast matrix, picker parity, and popover click and hover | `cargo test -p bower-ui` |
| N-2 | Theme scan for literals, token reads, draw sites, and parent inheritance | `cargo test -p bower-ui --test theme` |
| R-7, R-8, A-6 | `bower` tests for boot mode wiring, atomic theme text write, and `Persist::theme_mode` | `cargo test -p bower` |
| R-4, R-6, R-7, R-8, R-9 | Live-window check for both modes, picker launch, live reload, toggle persistence, tooltip style, and legacy notice | Manual checklist in `tasks.md` |

## Risks

| Risk | Mitigation |
| --- | --- |
| Large view and test blast radius | Keep `SectionId` and `ResolvedSection` stable. Migrate by disjoint file sets in W4 and W5. |
| Old `[surface.*]` fixtures in many unit tests | Each view task updates its own fixtures. W6 removes the bridge and rebuilds the scan. |
| Light preset contrast fails on hover or active backgrounds | D-5 values pass the full matrix. W3 adds the matrix test for both presets before view migration. |
| `deny_unknown_fields` and `flatten` conflict | Leaf structs keep serde checks. Group structs use the `toml_edit` allowlist. W1 tests both cases. |
| Theme write loses comments | `update_general_theme_text` edits one TOML value with `toml_edit` and keeps the rest of the text. |
| Picker hot reload is absent | Scope is explicit in `NG-3` and `A-8`. W5 tests boot with Light mode. |

## Wave order

W1 -> W2 -> W3 -> W4 -> W5 -> W6.

- **W1** (`bower-config`, 1 task): `ThemeMode`, `general.theme`, update text helper, hierarchical `Theme`, presets, migration, validation, and `THEME_TEXT`.
- **W2** (`bower-core`, 1 task): `AppState.theme_mode` and `view:toggle-theme`.
- **W3** (`bower-ui` core, 1 task): complete `LayoutMetrics`, `SectionId` resolver, Dark and Light contrast matrix, and temporary string bridge.
- **W4** (`bower-ui`, 3 parallel tasks): standalone views, picker, and overlays plus toggle sync, persistence hook, and row.
- **W5** (`bower-ui` root and `bower`, 2 parallel tasks): remaining root views and hot reload, then binary boot wiring and atomic persistence.
- **W6** (`bower-ui`, 1 task): remove the bridge, update the scan, and run the full verification gate.
