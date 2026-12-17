# theme-surfaces: design

The theme file gains one `[surface.<name>]` table for each named surface. Each table holds optional overrides for colour, font, border, radius, shape, and shadow. A missing key falls back to the current shared token or the current surface value. The change adds a typed schema, one resolver module, and a surface audit across the views.

## Current state

- `crates/bower-config/src/theme.rs`: holds `Theme` with `palette`, `region`, `row`, `icon`, `text`, `border`, `radius`, and `shadow`. `Theme::validate` checks values and gets a key line from `line_of_key`. The type has `serde(default, deny_unknown_fields)`.
- `crates/bower-config/src/defaults.rs`: `THEME_TEXT` holds the default file text. It has no surface tables.
- `crates/bower-ui/src/colour.rs`: `token` resolves a group colour. `radius` reads one of three global radii. `shadow` reads the one global shadow. `hex` handles alpha hex.
- `crates/bower-ui/src/root/overlay.rs`: `panel` builds one surface for many overlays. It reads `region.pane_bg`, `region.border`, `border.width`, `radius.panel`, and `colour::shadow`. It sets fixed `px(8.0)` and `px(6.0)` padding and a fixed `px(2.0)` gap.
- `crates/bower-ui/src/sidebar.rs`: sets fixed padding, gap, and text sizes `11.0` and `12.0`. It reads the shared border and marker tokens.
- `crates/bower-ui/src/shell.rs`, `root/render.rs`, `tabbar.rs`, `status.rs`, `tasks.rs`: read shared colour and shape tokens. They set fixed font sizes or spacing in several places.
- `crates/bower-ui/src/notification.rs`: reads `palette.rejected` and `palette.muted`. It sets fixed padding, gap, and text size.
- `crates/bower-ui/src/picker/view.rs`: sets fixed padding, gap, and text sizes for places, entries, path bar, fields, and buttons. It reads the shared colour, border, and radius helpers.
- `crates/bower-ui/tests/theme.rs`: scans view source for local colour and shape literals. It skips `colour.rs` and test-only code.

## Approach

1. Add surface types in `crates/bower-config/src/theme.rs`. Add `pub surface: BTreeMap<String, SurfaceStyle>` to `Theme`. Keep the current fields and add `serde(default, deny_unknown_fields)`.
2. Add the known surface name list in `theme.rs`. Reject an unknown key in `[surface]` with a `ConfigError` that names the surface and line.
3. Validate each surface override. Check colours with `resolve`. Check every number is finite. Check size, width, radius, padding, gap, and min width are positive or zero. Reject an empty font family.
4. Extend `line_of_key` for nested keys. A section header such as `[surface.palette]` or `[surface.palette.shadow]` sets the full section path. Find `font.size`, `border.width`, `shape.gap`, and other keys inside that path.
5. Add one default table for each known surface to `THEME_TEXT` in `crates/bower-config/src/defaults.rs`. Each value matches the current view constant and shared token.
6. Add `crates/bower-ui/src/surface.rs`. It owns the fallback merge for one surface. Views pass their current default value for each field. The module reads the surface override when present and returns the override value.
7. Change `root/overlay.rs::panel` to take a surface name. Each overlay call site passes its own name: `hint`, `palette`, `tasks`, `search`, `menu`, or `notices`. The notification area uses the `notices` surface.
8. Update each view to read its surface style: `sidebar`, `pane`, `tabbar`, `status`, and the six overlay names.
9. Update the picker view to read `picker_places`, `picker_entries`, `picker_path`, and `picker_controls`.
10. Extend the view source scan. It rejects a local panel font, size, padding, gap, border, radius, or shadow literal. It allows the surface resolver calls.
11. Add tests for schema, fallback merge, isolation between surfaces, default text, contrast, and the source scan. Run the full workspace test.

## Components

| Component | Responsibility | New / changed | Serves |
| --- | --- | --- | --- |
| `crates/bower-config/src/theme.rs` | Surface types, known names, validation, nested line lookup | changed | R-251, R-254 to R-258, R-261 |
| `crates/bower-config/src/defaults.rs` | One default surface table for each name | changed | R-259 |
| `crates/bower-ui/src/surface.rs` | Per-surface override and fallback merge | new | R-252 to R-257, R-260, R-262, N-53 |
| `crates/bower-ui/src/root/overlay.rs` | Named panels for six overlay surfaces | changed | R-258, R-262 |
| `crates/bower-ui/src/sidebar.rs`, `pane.rs`, `tabbar.rs`, `status.rs` | Read own surface style | changed | R-252 to R-262 |
| `crates/bower-ui/src/shell.rs`, `root/render.rs` | Read pane and region surface style | changed | R-252 to R-262 |
| `crates/bower-ui/src/notification.rs` | Read `notices` surface style | changed | R-252 to R-262 |
| `crates/bower-ui/src/picker/view.rs` | Read four picker surface styles | changed | R-252 to R-262 |
| `crates/bower-ui/tests/theme.rs` | Surface resolver use and local literal scan | changed | N-54, AG-43 |
| `README.md` | Show one surface override example | changed | R-251, R-259 |

## Data and interfaces

`~/.config/bower/theme.toml` accepts one table for each known surface:

```toml
[surface.palette]
bg = "palette.bg"
fg = "palette.fg"
radius = 0.0
font.family = "monospace"
font.size = 12.0
border.color = "palette.muted"
border.width = 1.0
border.focus_width = 2.0
shape.padding_x = 8.0
shape.padding_y = 6.0
shape.gap = 2.0
shape.min_width = 220.0

[surface.palette.shadow]
color = "#00000000"
offset_x = 0.0
offset_y = 0.0
blur = 0.0
spread = 0.0
```

`crates/bower-config/src/theme.rs` adds these types:

```rust
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SurfaceStyle {
    pub bg: Option<String>,
    pub fg: Option<String>,
    pub font: SurfaceFont,
    pub border: SurfaceBorder,
    pub radius: Option<f32>,
    pub shape: SurfaceShape,
    pub shadow: SurfaceShadow,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SurfaceFont {
    pub family: Option<String>,
    pub size: Option<f32>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SurfaceBorder {
    pub color: Option<String>,
    pub width: Option<f32>,
    pub focus_width: Option<f32>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SurfaceShape {
    pub padding_x: Option<f32>,
    pub padding_y: Option<f32>,
    pub gap: Option<f32>,
    pub min_width: Option<f32>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SurfaceShadow {
    pub color: Option<String>,
    pub offset_x: Option<f32>,
    pub offset_y: Option<f32>,
    pub blur: Option<f32>,
    pub spread: Option<f32>,
}
```

`Theme` gains `pub surface: BTreeMap<String, SurfaceStyle>`. The known names live in one const list. The list matches R-258.

`crates/bower-ui/src/surface.rs` holds the shared resolver:

```rust
pub fn bg(theme: &Theme, name: &str, default: Rgba) -> Rgba;
pub fn fg(theme: &Theme, name: &str, default: Rgba) -> Rgba;
pub fn font(theme: &Theme, name: &str, default_family: &str, default_size: f32) -> FontSpec;
pub fn border(theme: &Theme, name: &str, default: BorderSpec) -> BorderSpec;
pub fn radius(theme: &Theme, name: &str, default: Pixels) -> Pixels;
pub fn shape(theme: &Theme, name: &str, default: ShapeSpec) -> ShapeSpec;
pub fn shadow(theme: &Theme, name: &str, default: Vec<BoxShadow>) -> Vec<BoxShadow>;
```

`FontSpec` holds `family` and `size`. `BorderSpec` holds `color`, `width`, and `focus_width`. `ShapeSpec` holds `padding_x`, `padding_y`, `gap`, and `min_width`. A surface without a table returns the passed default. Each missing field returns its matching default. `shadow` merges each optional field with `Theme.shadow`, then calls the current `colour::shadow` logic.

### Surface sites

| Surface | Draw site | Current default radius source |
| --- | --- | --- |
| `sidebar` | `sidebar.rs` | `radius.row` |
| `pane` | `pane.rs`, `root/render.rs` | `radius.row` |
| `tabbar` | `tabbar.rs` | `radius.control` |
| `status` | `status.rs` | `radius.control` |
| `hint`, `palette`, `tasks`, `search`, `menu`, `notices` | `root/overlay.rs::panel` | `radius.panel` |
| `picker_places`, `picker_entries` | `picker/view.rs` places and rows | `radius.row` |
| `picker_path`, `picker_controls` | `picker/view.rs` path bar, fields, buttons, choices | `radius.control` |

The default surface values match the current constants in each file. Examples: overlay panels use padding `8.0` by `6.0`, gap `2.0`, and font size `12.0`. Sidebar rows use font size `12.0` and headings derive `11.0`. Status and pane body text use `text.size`. A default value test locks each table to the matching view default.

## Edge cases and errors

| Case | Behaviour | Serves |
| --- | --- | --- |
| Old theme has no `[surface]` table | Every surface reads its current default. The look stays the same. | R-260 |
| Surface table is empty | It is valid and gives no override. | R-251, R-260 |
| Unknown surface name | `ConfigError` names the file, line, and surface name. | R-261, AG-45 |
| Unknown field in a surface table | Serde rejects it with file and line. | R-261 |
| Missing field in a surface table | The matching default applies. | R-260 |
| Bad colour or dangling palette reference | `ConfigError` names the surface, key, and line. | R-261 |
| Negative padding, gap, min width, or radius | `ConfigError` names the surface, key, and line. | R-261 |
| Non-finite size, width, offset, blur, or spread | `ConfigError` names the surface, key, and line. | R-261 |
| Empty font family | `ConfigError` names `font.family` and its line. | R-261 |
| Surface shadow has one field only | Other shadow fields use `[shadow]` values. | R-257 |
| Surface overrides one value | Every other surface keeps its own value. | AG-46 |
| Surface font size is `1.0` | Heading size stays `1.0` and does not go to zero. | R-253 |

## Decisions

| ID | Decision | Why | Rejected | Serves |
| --- | --- | --- | --- | --- |
| D-251 | One optional-field table for each surface. | Each surface owns its full style and costs only used keys. | A fixed full struct repeats values in every table. | R-251, R-259 |
| D-252 | Nested `font`, `border`, `shape`, and `shadow` fields with flat `bg`, `fg`, and `radius`. | The names match the properties a panel sets. | Flat keys such as `border_width` grow long. | R-252 to R-257 |
| D-253 | Keep the fourteen surface names in one const list in `theme.rs`. | Validation catches typos in the config crate. | Free-form names hide typos. | R-258, R-261 |
| D-254 | Put the fallback merge in one `bower-ui` module. | Main window and picker share one rule. | Each view repeats the merge and drifts. | R-262, N-53 |
| D-255 | Merge each surface shadow field with `[shadow]`. | A panel can change one shadow value without repeating all values. | A full shadow table forces five copies. | R-257 |
| D-256 | List all fourteen surfaces in the default theme text. | The user sees every editable panel key. | A hidden built-in default is hard to discover. | R-259, A-127 |
| D-257 | Derive a heading size as one pixel below `font.size` with a floor of 1. | The current `12.0` row and `11.0` heading pair stays the default. | A fixed heading size ignores the panel font setting. | R-253 |
| D-258 | Change `panel` to take a surface name. | Every overlay panel gets a distinct style with one call. | Each call site rebuilds the panel style. | R-258, R-262 |
| D-259 | Use `shape.min_width` only where the current view has a minimum width. | Other panels keep their layout share or fill their slot. | A forced width breaks the window layout. | R-256 |
| D-260 | Reject an unknown surface name at load time. | A typo fails at once with a line number. | Ignoring the typo hides the mistake. | R-261, AG-45 |

## Testing

| Requirement | How it is proven | Command or check |
| --- | --- | --- |
| R-251, R-252, R-253, R-254, R-255, R-256, R-257 | One example table sets every field and the resolver returns each value. | `cargo test -p bower-config theme && cargo test -p bower-ui surface` |
| R-258, R-261 | Known names pass. An unknown name gives `ConfigError` with its line. Bad fields give `ConfigError`. | `cargo test -p bower-config theme` |
| R-259 | The default text holds fourteen tables and each table equals the matching view default. | `cargo test -p bower-config defaults` |
| R-260 | An old theme text reads current defaults for every surface. | `cargo test -p bower-ui surface && cargo test -p bower-config theme` |
| R-262, N-52, N-53 | Resolver tests cover fallback, override, shadow merge, and surface isolation. The default contrast gate covers each `fg` on its `bg`. | `cargo test -p bower-ui surface && cargo test -p bower-ui colour` |
| N-54 | The source scan rejects local panel style literals and accepts the resolver calls. | `cargo test -p bower-ui --test theme` |
| R-251 to R-262 | A live window shows different fonts, padding, borders, radii, and shadows per panel. | Manual check M-1 |

## Mouse support

The surface theme changes appearance only. It adds no pointer surface and no pointer action. Existing hover, click, double click, wheel, and drag behavior stays the same.

| Surface | Left click | Right click | Double click | Wheel | Drag |
| --- | --- | --- | --- | --- | --- |
| Main window regions and rows | Unchanged | Unchanged | Unchanged | Unchanged | Unchanged |
| Overlay panels and menus | Unchanged | Unchanged | Unchanged | Unchanged | Unchanged |
| Picker controls and rows | Unchanged | Unchanged | Unchanged | Unchanged | Unchanged |

## Risks

| Risk | Mitigation |
| --- | --- |
| A default surface value differs from the current constant | A defaults test compares each surface table with its view default. |
| A font size change breaks row height or clips text | Row heights derive from the surface font size. The live check covers a large size. |
| A rounded panel shows square child backgrounds in a corner | Keep panel padding at or above the radius. The live check covers a non-zero value. |
| A shadow applies to a non-floating panel | Only floating surface tables set a visible shadow. The default shadow stays clear. |
| An unknown surface name blocks load after a rename | The name list and error message sit in one file. A rename updates the list and tests. |
| A view misses a surface lookup | The source scan rejects local panel style literals. |
