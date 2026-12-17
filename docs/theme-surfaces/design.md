# theme-surfaces: design

Each named surface gets one optional style table. The style covers colours, icons, fonts, heading, border, radius, geometry, caret, separator, opacity, and shadow. A resolver in `bower-ui` merges the table over one built-in style. An old theme keeps its current look.

## Current state

- `crates/bower-config/src/theme.rs`: `Theme` holds `palette`, `region`, `row`, `icon`, `text`, `border`, `radius`, and `shadow`. `Theme::validate` checks values and reports a key line by `line_of_key`. `serde(default, deny_unknown_fields)` guards fields.
- `crates/bower-config/src/defaults.rs`: `THEME_TEXT` holds the default file. It has no `[surface]` table.
- `crates/bower-ui/src/colour.rs`: `token`, `radius`, `shadow`, and `hex` read the global groups. `shadow` builds `Vec<BoxShadow>` from `Theme.shadow`.
- `crates/bower-ui/src/root/overlay.rs`: `panel` draws one shared style for thirteen call sites. Hint, palette, favorite files, tasks, history, properties, checksum, menu, input, search bar, search modal, and notices share padding, gap, font size, border, radius, and shadow.
- `crates/bower-ui/src/sidebar.rs`, `pane.rs`, `root/render.rs`, `tabbar.rs`, `status.rs`, `notification.rs`, `tasks.rs`: hold local constants for text size, spacing, borders, heights, icon widths, and markers.
- `crates/bower-ui/src/picker/view.rs`: draws picker window, path bar, places, entries, filter, choices, save fields, dialog row, and messages with local constants.
- `crates/bower-ui/src/root/render.rs`: `set_hover_tokens` writes the kit list tokens from global `row` and `palette` values.
- `crates/bower-ui/tests/theme.rs`: scans view source for hex colours, `transparent_black`, fixed border widths, literal radius, and literal shadow calls. It skips `colour.rs` and test-only code.
- `text.family` has no draw call in the app. Views never call `font_family` or `font_weight`.

## Approach

1. The implementation adds `SurfaceStyle`, `SurfaceFont`, `SurfaceHeading`, `SurfaceBorder`, `SurfaceShape`, `SurfaceCaret`, `SurfaceSeparator`, and `SurfaceShadow` in `crates/bower-config/src/theme.rs`. Add `pub surface: BTreeMap<String, SurfaceStyle>` to `Theme`.
2. Add `KNOWN_SURFACES` with the 33 names below. Reject an unknown name in `[surface]` with a `ConfigError` that names the surface line.
3. Validate every surface key. Resolve each colour and icon value through `Theme::resolve`. Check numbers for finiteness and the ranges in the validation table. Reject an empty font family.
4. Use `toml_edit` spans for the surface key line. The lookup covers `[surface.palette] font.size`, `[surface.palette.font] size`, dotted `font.size =`, inline `font = { size = ... }`, and a bad `[surface.typo]` header.
5. Add one commented `[surface.palette]` example and the known name list to `THEME_TEXT` in `crates/bower-config/src/defaults.rs`. Set no active surface key. Parsing the default file keeps the current look.
6. Add `crates/bower-ui/src/surface.rs`. It holds one built-in style for each surface name. Built-in values read the current shared token where the view reads one, and use the current code literal where it does not. Fill every unused field with a safe palette or row token.
7. Add `resolve(theme, name) -> ResolvedSurface` in `surface.rs`. Each field takes the surface override when present, then the built-in value. Colours become `Rgba`. Font family and weight stay optional. Geometry becomes `Pixels`.
8. Move shadow assembly into `colour::shadow_tokens(&Theme, &ShadowTokens)`. `surface::resolve` merges a surface shadow field over `Theme.shadow`. The built-in shadow is that result for a floating surface and empty for every other surface. An explicit surface shadow field builds the merged shadow. It draws when the merged colour has alpha and the geometry is not zero.
9. Change `root/overlay.rs::panel` to `panel(&self, surface: &str)`. Map each call site to one surface name from the table. Pass the resolved style into the drawing code.
10. Update every view to call `surface::resolve` once per panel frame. Cache the resolved pane style for row height in list and search math. Apply the returned font, colours, border, radius, shape, heading, caret, separator, opacity, and shadow.
11. Extend `crates/bower-ui/tests/theme.rs`. Reject every local style literal in view code. Allow the resolver, `colour.rs`, and test-only code. Assert the resolver is called for each surface site.
12. Add tests for parsing, validation, defaults, fallback, isolation, shadow scope, contrast, source scan, and picker surfaces. Run the workspace test and the live check M-1.

## Components

| Component | Responsibility | New / changed | Serves |
| --- | --- | --- | --- |
| `crates/bower-config/src/theme.rs` | Surface types, name list, validation, nested line lookup | changed | R-251 to R-258, R-260, R-264 |
| `crates/bower-config/src/defaults.rs` | Commented example and surface name list | changed | R-262 |
| `crates/bower-ui/src/surface.rs` | Built-in styles and one resolver | new | R-251 to R-263, N-53 |
| `crates/bower-ui/src/colour.rs` | Shadow tokens builder and surface colour fallback | changed | R-252, R-258, R-260, N-52 |
| `crates/bower-ui/src/lib.rs` | Export the surface module | changed | R-263 |
| `crates/bower-ui/src/root/overlay.rs` | Named panels and overlay styles | changed | R-251 to R-263 |
| `crates/bower-ui/src/root/render.rs`, `shell.rs` | Window, pane empty column, pane header, prompt, status height, and kit list surfaces | changed | R-251 to R-263 |
| `crates/bower-ui/src/root/drag.rs` | Drag surface marks | changed | R-251 to R-263 |
| `crates/bower-ui/src/sidebar.rs` | Sidebar surface | changed | R-251 to R-263 |
| `crates/bower-ui/src/pane.rs`, `root/list.rs`, `root/search.rs` | Pane surface, drag marks, and cached row height | changed | R-251 to R-263 |
| `crates/bower-ui/src/tabbar.rs`, `status.rs`, `notification.rs`, `tasks.rs` | Tab, status, notices, and task surfaces | changed | R-251 to R-263 |
| `crates/bower-ui/src/picker/view.rs`, `picker/tests.rs` | Picker surfaces | changed | R-251 to R-263, A-131 |
| `crates/bower-ui/tests/theme.rs` | Full style-literal scan and resolver assertions | changed | R-263, N-54, AG-47 |
| `README.md` | One surface table example | changed | R-251, R-262 |

## Data and interfaces

`~/.config/bower/theme.toml` accepts one optional table for each known surface:

```toml
[surface.palette]
bg = "palette.bg"
fg = "palette.fg"
muted_fg = "palette.muted"
accent = "palette.accent"
rejected = "palette.rejected"
hidden_fg = "palette.muted"
hover_bg = "palette.hover"
active_bg = "palette.cursor"
marked_bg = "palette.marked"
opacity = 1.0
icon.dir = "palette.accent"
font.family = "monospace"
font.size = 12.0
font.weight = 400.0
heading.size = 11.0
heading.color = "palette.muted"
heading.margin_top = 4.0
heading.padding_top = 6.0
heading.border_color = "palette.muted"
heading.border_width = 1.0
border.color = "palette.muted"
border.width = 1.0
border.focus_color = "palette.accent"
border.focus_width = 2.0
radius = 0.0
shape.padding_x = 8.0
shape.padding_y = 6.0
shape.item_padding_x = 6.0
shape.item_padding_y = 2.0
shape.gap = 2.0
shape.item_gap = 8.0
shape.control_padding_x = 6.0
shape.control_padding_y = 2.0
shape.option_padding_x = 12.0
shape.option_padding_y = 2.0
shape.button_padding_x = 12.0
shape.button_padding_y = 4.0
shape.control_gap = 8.0
shape.option_gap = 1.0
shape.margin_x = 0.0
shape.margin_y = 0.0
shape.margin_top = 0.0
shape.height = 0.0
shape.min_width = 0.0
shape.min_height = 0.0
shape.row_height = 21.0
shape.icon_width = 16.0
shape.key_width = 60.0
shape.width_share = 0.55
caret.color = "palette.accent"
caret.width = 2.0
caret.height = 16.0
separator.color = "palette.muted"
separator.height = 1.0
separator.margin_x = 4.0
separator.margin_y = 2.0
shadow.color = "#00000000"
shadow.offset_x = 0.0
shadow.offset_y = 0.0
shadow.blur = 0.0
shadow.spread = 0.0
```

`crates/bower-config/src/theme.rs` adds these types:

```rust
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SurfaceStyle {
    pub bg: Option<String>,
    pub fg: Option<String>,
    pub muted_fg: Option<String>,
    pub accent: Option<String>,
    pub rejected: Option<String>,
    pub hidden_fg: Option<String>,
    pub hover_bg: Option<String>,
    pub active_bg: Option<String>,
    pub marked_bg: Option<String>,
    pub opacity: Option<f32>,
    pub icon: BTreeMap<String, String>,
    pub font: SurfaceFont,
    pub heading: SurfaceHeading,
    pub border: SurfaceBorder,
    pub radius: Option<f32>,
    pub shape: SurfaceShape,
    pub caret: SurfaceCaret,
    pub separator: SurfaceSeparator,
    pub shadow: SurfaceShadow,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SurfaceFont { pub family: Option<String>, pub size: Option<f32>, pub weight: Option<f32> }

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SurfaceHeading {
    pub size: Option<f32>, pub color: Option<String>, pub margin_top: Option<f32>,
    pub padding_top: Option<f32>, pub border_color: Option<String>, pub border_width: Option<f32>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SurfaceBorder {
    pub color: Option<String>, pub width: Option<f32>,
    pub focus_color: Option<String>, pub focus_width: Option<f32>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SurfaceShape {
    pub padding_x: Option<f32>, pub padding_y: Option<f32>,
    pub item_padding_x: Option<f32>, pub item_padding_y: Option<f32>,
    pub control_padding_x: Option<f32>, pub control_padding_y: Option<f32>,
    pub option_padding_x: Option<f32>, pub option_padding_y: Option<f32>,
    pub button_padding_x: Option<f32>, pub button_padding_y: Option<f32>,
    pub gap: Option<f32>, pub item_gap: Option<f32>,
    pub control_gap: Option<f32>, pub option_gap: Option<f32>,
    pub margin_x: Option<f32>, pub margin_y: Option<f32>, pub margin_top: Option<f32>,
    pub height: Option<f32>,
    pub min_width: Option<f32>, pub min_height: Option<f32>, pub row_height: Option<f32>,
    pub icon_width: Option<f32>, pub key_width: Option<f32>, pub width_share: Option<f32>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SurfaceCaret { pub color: Option<String>, pub width: Option<f32>, pub height: Option<f32> }

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SurfaceSeparator { pub color: Option<String>, pub height: Option<f32>, pub margin_x: Option<f32>, pub margin_y: Option<f32> }

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SurfaceShadow { pub color: Option<String>, pub offset_x: Option<f32>, pub offset_y: Option<f32>, pub blur: Option<f32>, pub spread: Option<f32> }
```

`Theme` gains `pub surface: BTreeMap<String, SurfaceStyle>`. `KNOWN_SURFACES` is a `&[&str]` const with 33 names.

`crates/bower-ui/src/surface.rs` exports:

```rust
pub struct ResolvedSurface { /* all fields concrete; font family and weight are Option */ }
pub struct ResolvedFont { pub family: Option<String>, pub size: f32, pub weight: Option<f32> }
pub struct ResolvedHeading { pub size: f32, pub color: Rgba, pub margin_top: Pixels, pub padding_top: Pixels, pub border_color: Rgba, pub border_width: Pixels }
pub struct ResolvedBorder { pub color: Rgba, pub width: Pixels, pub focus_color: Rgba, pub focus_width: Pixels }
pub struct ResolvedShape { pub padding_x: Pixels, pub padding_y: Pixels, pub item_padding_x: Pixels, pub item_padding_y: Pixels, pub control_padding_x: Pixels, pub control_padding_y: Pixels, pub option_padding_x: Pixels, pub option_padding_y: Pixels, pub button_padding_x: Pixels, pub button_padding_y: Pixels, pub gap: Pixels, pub item_gap: Pixels, pub control_gap: Pixels, pub option_gap: Pixels, pub margin_x: Pixels, pub margin_y: Pixels, pub margin_top: Pixels, pub height: Pixels, pub min_width: Pixels, pub min_height: Pixels, pub row_height: Pixels, pub icon_width: Pixels, pub key_width: Pixels, pub width_share: f32 }
pub struct ResolvedCaret { pub color: Rgba, pub width: Pixels, pub height: Pixels }
pub struct ResolvedSeparator { pub color: Rgba, pub height: Pixels, pub margin_x: Pixels, pub margin_y: Pixels }
pub struct ResolvedShadow { pub boxes: Vec<BoxShadow> }

pub fn resolve(theme: &Theme, name: &str) -> ResolvedSurface;
```

`resolve` reads `theme.surface.get(name)` and merges each `Some` value over the built-in style. A missing name gives the built-in style. `ResolvedSurface` also holds resolved `bg`, `fg`, `muted_fg`, `accent`, `rejected`, `hidden_fg`, `hover_bg`, `active_bg`, `marked_bg`, `radius`, `opacity`, and `icon` map. `font.family` and `font.weight` remain `None` when unset.

### Surface map

| Surface | Elements | Draw site | Built-in sources |
| --- | --- | --- | --- |
| `window` | Root frame, region labels | `shell.rs`, `root/render.rs` | `region.pane_bg`, `region.border`, `border.width`, shell padding, font 12 |
| `sidebar` | Column, headings, rows | `sidebar.rs` | padding 8/6, gap 2, font 12, heading 11, item gap 6, icon 16, `row` colours, `border` marker, `radius.row` |
| `pane` | List rows | `pane.rs` | `text.size`, row height `text.size + 9`, item gap 6, icon 14, `row` colours, `border`, `radius.row` |
| `pane_empty` | Empty column text | `root/render.rs` | padding 8/4, font 12, `row.name` |
| `pane_header` | Pane header row | `root/render.rs` | padding 8/2, font 12, `row.meta`, `border.width` |
| `prompt` | Prompt row | `root/render.rs` | height 20, padding 8, font 12, `palette.accent` |
| `tabbar` | Tab bar and chips | `tabbar.rs` | padding 8/4, gap 4, chip padding 8/2, font 12, `row` colours |
| `status` | Status bar | `status.rs`, `root/render.rs` | height `STATUS_HEIGHT`, padding 8, `text.size`, `row.meta`, `region.status_bg`, top `border` |
| `notices` | Notification area and rows | `notification.rs`, `root/render.rs` | panel defaults with padding 16/12, gap 4, font 12, `palette.rejected`, `palette.muted` |
| `hint` | Floating hint panel and rows | `root/overlay.rs` | panel defaults, share 0.5, item gap 10, key width 60, `row` colours |
| `palette` | Floating palette panel | `root/overlay.rs` | panel defaults, share 0.55, item padding 6, item gap 8, `row` colours |
| `favorite_files` | Favorite files panel | `root/overlay.rs` | panel defaults, share 0.55, item padding 6, item gap 8, `row` colours |
| `tasks` | Task panel, rows, cancel | `overlay.rs`, `tasks.rs` | panel defaults with padding 16/12, share 0.30, gap 4, font 12, cancel 11, `row` colours |
| `history` | Undo history panel | `root/overlay.rs` | panel defaults, share 0.55, item padding 6, active `row.cursor_bg` |
| `properties` | Properties panel | `root/overlay.rs` | panel defaults, share 0.55, item padding 6, active `row.cursor_bg` |
| `checksum` | Checksum panel | `root/overlay.rs` | panel defaults, share 0.55, item padding 6, active `row.cursor_bg` |
| `menu` | Context menu and separator | `root/overlay.rs` | panel defaults, min width 220, item padding 6/2, item gap 16, separator `border`, margins 4/2 |
| `input` | Confirm/text prompt panel and buttons | `root/overlay.rs` | panel defaults, share 0.45, font 12, button padding 12/4, active `row.cursor_bg` |
| `input_field` | Confirm/text field and caret | `root/overlay.rs` | min height 22, padding 8/4, `region.sidebar_bg`, accent `border`, caret 2x16 |
| `search_bar` | Current search bar panel and buttons | `root/overlay.rs` | panel defaults, share 0.55, `palette.bg` at opacity 0.92, button padding 12/4 |
| `search_field` | Search field and caret | `root/overlay.rs` | min height 22, padding 8/4, `region.sidebar_bg`, accent `border`, caret 2x16 |
| `search_modal` | Recursive search panel and rows | `root/overlay.rs` | panel defaults, share 0.72, item padding 6/2, item gap 8, `row` colours |
| `drag` | Accept, reject, and duplicate marks | `drag.rs`, `pane.rs`, `render.rs` | `row.marked_bg`, `palette.rejected`, `palette.accent` |
| `picker_window` | Picker frame and main column | `picker/view.rs` | `region.pane_bg`, `row.name`, font 12, column padding 8/6, gap 4 |
| `picker_path` | Breadcrumb bar, path field | `picker/view.rs` | padding 10/4, gap 4, `row.hover_bg`, field padding 6, min height 22, `border`, `radius.control` |
| `picker_places` | Places column, headings, rows | `picker/view.rs` | share 0.18, min width 120, padding 8/6, gap 2, item padding 8/2, item gap 6, `region.sidebar_bg`, font 11/12, icon 16, `border`, `radius.row` |
| `picker_entries` | Entry rows and empty area | `picker/view.rs` | row height `text.size + 9`, item padding 8/0, item gap 6, empty area padding 6/4 and min height 40, `text.size`, icon 14, `border`, `radius.row` |
| `picker_filter` | Filter combo and options | `picker/view.rs` | padding 6/2, gap 8, font 12, `border`, `radius.control`, option padding 12/2 |
| `picker_choices` | Choice section, controls, options | `picker/view.rs` | padding 6/2, gap 8, font 12, `border`, `radius.control`, option padding 14/2 |
| `picker_save` | Save name row and field | `picker/view.rs` | container padding 6/2, gap 8, field control padding 6/2, `border`, `radius.control` |
| `picker_new_folder` | New Folder row, field, button | `picker/view.rs` | container padding 6/2, gap 8, field control padding 6/0, button padding 8/2, `border`, `radius.control` |
| `picker_dialog` | Cancel/Accept row and buttons | `picker/view.rs` | row padding 10/6, gap 8, `region.sidebar_bg`, top `row.hover_bg`, button padding 12/4, `border`, `radius.control` |
| `picker_messages` | Error and overwrite rows | `picker/view.rs` | padding 10/4 or 6/4, gap 8, `border`, `radius.control`, hover `row.hover_bg` |

The built-in table reuses the current constants in the draw sites. A `surface.rs` test locks each built-in value to the current default theme and current view default. Fixed layout offsets (`top`, `right`, `bottom`, `left`) and flex alignment stay outside the surface schema.

## Validation

| Key group | Rule | Error |
| --- | --- | --- |
| surface name | In `KNOWN_SURFACES` | `ConfigError` names `surface.<name>` line |
| colour keys | Hex with alpha or `palette.<name>` reference | names the surface key line |
| `font.size`, `heading.size` | Finite and positive | names the surface key line |
| `font.weight` | Finite and positive | names the surface key line |
| `opacity` | Finite and between 0 and 1 | names the surface key line |
| `shape.width_share` | Finite and between 0 and 1 | names the surface key line |
| width, focus width, radius, spacing, margins, minimums, heights, caret sizes, separator size | Finite and zero or positive | names the surface key line |
| shadow offsets and spread | Finite | names the surface key line |
| shadow blur | Finite and zero or positive | names the surface key line |
| font family | Non-empty text when set | names `font.family` line |

Nested errors use the `toml_edit` path span. A serde unknown field wraps the message with the surface path and key.

## Edge cases and errors

| Case | Behaviour | Serves |
| --- | --- | --- |
| Old theme has no `[surface]` table | Every surface resolves its built-in style. The look stays the same. | R-259, AG-44 |
| Empty surface table | Valid and gives no override. | R-259 |
| Unknown surface name | `ConfigError` names the file, line, and surface name. | R-251, R-264, AG-45 |
| Unknown nested field | `ConfigError` names the surface, key, and line. | R-264 |
| Bad colour or missing palette reference | `ConfigError` names the surface, key, and line. | R-252, R-264 |
| Negative or non-finite number | `ConfigError` names the surface, key, and line. | R-257, R-258, R-264 |
| Empty font family | `ConfigError` names `font.family` line. | R-254, R-264 |
| Global `[radius]` changes | Surface radius changes where the current view reads that radius token. A surface with no current radius stays 0. | R-257, R-259 |
| Global `[shadow]` is visible | Only floating surfaces gain that shadow. Non-floating surfaces stay clear. | R-260, A-130 |
| A surface sets one shadow key | The shadow builds from `[shadow]` plus that key. It draws when merged alpha and geometry are not zero. | R-260 |
| Surface table changes one value | Every other surface stays unchanged. | AG-46 |
| Surface key is absent | Built-in value applies. | R-259 |
| Heading or font size is very small | Size validation rejects zero. A `1.0` size stays valid. | R-254 |
| Surface key appears as dotted, nested, or inline table | Line lookup finds the correct line. | R-264 |
| Picker row has no theme table | Picker uses its own built-in surface styles. | R-261, A-131 |
| Source scan meets the resolver | The scan allows the resolver and colour helper only. | R-263, N-54 |

## Decisions

| ID | Decision | Why | Rejected | Serves |
| --- | --- | --- | --- | --- |
| D-251 | One optional-field table for each of 33 surfaces. | Every surface owns its style and only writes changes. | A fixed struct repeats all values in every table. | R-251, R-261 |
| D-252 | Group keys by `font`, `heading`, `border`, `shape`, `caret`, `separator`, and `shadow`. | The group names match the visible properties. | Flat keys grow long and collide. | R-252 to R-258 |
| D-253 | Keep `KNOWN_SURFACES` in `theme.rs`. | The config crate rejects a typo at load time. | Free-form names hide mistakes. | R-251, R-264 |
| D-254 | One `surface.rs` module owns built-ins and merge. | Main window and picker share one rule. | Each view repeats the merge. | R-263, N-53 |
| D-255 | A view resolves one surface style per frame. | One lookup serves all elements in that panel. | Per-element lookups repeat work. | N-53 |
| D-256 | Merge each surface shadow field over `[shadow]`. Draw only when merged alpha and geometry are not zero. | One shadow key can change without five copies, and a clear default stays clear. | A full table forces five fields. | R-260 |
| D-257 | Built-in shadow appears only for floating surfaces. An explicit surface shadow field enables a merged shadow on any surface. | Old `[shadow]` must not add a shadow to non-floating surfaces. | Applying one shadow to every surface changes the look. | R-260, AG-44 |
| D-258 | Surface font family and weight are optional. | The current app sets neither. Applying them later stays explicit. | A default family changes the current look. | R-254, C-58 |
| D-259 | Global `text.family` stays valid and has no draw call. | The current app ignores it. Old files keep their look. | Applying it now changes every view. | C-58, AG-44 |
| D-260 | Radius built-ins use the token only where the current view calls it. | Tab bar and status have no radius today. | Using `radius.control` there changes old files. | R-257, R-259 |
| D-261 | Built-in defaults live in `surface.rs`. | Tests and views read one table. | Defaults in `defaults.rs` cannot see view constants. | A-129, N-53 |
| D-262 | `pane::row_height` reads the resolved pane style. | List and search wheel math follow the theme. | A fixed formula ignores the pane font. | R-257 |
| D-263 | `set_hover_tokens` reads the resolved pane surface. | Kit list hover and active colours follow the pane override. | Global row tokens leak into the pane. | R-252, R-263 |
| D-264 | The source scan rejects local view literals outside `surface.rs` and `colour.rs`. | A new view cannot bypass its surface table. | Partial scans miss new literal classes. | R-263, N-54, AG-47 |
| D-265 | The default text shows a commented example and names every surface. | The file stays small and shared fallbacks still apply. | Active full tables pin every value and block token changes. | R-262 |
| D-266 | Use `toml_edit` spans for nested surface errors. | Dotted, nested, and inline keys all keep a real line. | A simple line scan misses TOML forms. | R-264 |

## Testing

| Requirement | How it is proven | Command or check |
| --- | --- | --- |
| R-251, R-252, R-253, R-254, R-255, R-256, R-257, R-258 | One full surface table sets every key and the resolver returns each value. | `cargo test -p bower-config theme && cargo test -p bower-ui surface` |
| R-251, R-264 | Unknown surface names and bad nested keys give `ConfigError` with a line. | `cargo test -p bower-config theme` |
| R-259, R-260 | Old theme text resolves built-ins. Global shadow reaches floating surfaces only. A surface shadow field draws a merged shadow when alpha and geometry are not zero. | `cargo test -p bower-ui surface && cargo test -p bower-config theme` |
| R-261, A-131 | Every known surface resolves. Picker surfaces resolve to distinct styles. | `cargo test -p bower-ui surface && cargo test -p bower-ui picker` |
| R-262 | Default theme text holds the commented example and all known names. No active surface key. | `cargo test -p bower-config defaults` |
| R-263, N-54 | The scan finds no local style literal in view source and finds every resolver call. | `cargo test -p bower-ui --test theme` |
| N-52 | The default gate covers each surface `fg`, `muted_fg`, and heading colour on its `bg`. | `cargo test -p bower-ui surface` and `cargo test -p bower-ui colour` |
| N-53 | Resolver tests prove one map read and one merge. | `cargo test -p bower-ui surface` |
| R-251 to R-264 | A live window shows a distinct style for the main window, each overlay, and each picker area. | Manual check M-1 |

## Mouse support

The surface theme changes appearance only. It adds no pointer surface and no pointer action. Existing hover, click, double click, wheel, and drag behavior stays the same.

| Surface | Left click | Right click | Double click | Wheel | Drag |
| --- | --- | --- | --- | --- | --- |
| Main window regions, rows, and bars | Unchanged | Unchanged | Unchanged | Unchanged | Unchanged |
| Overlay panels, menus, and prompts | Unchanged | Unchanged | Unchanged | Unchanged | Unchanged |
| Picker areas and controls | Unchanged | Unchanged | Unchanged | Unchanged | Unchanged |

## Risks

| Risk | Mitigation |
| --- | --- |
| A built-in surface value differs from the current view | A `surface.rs` test compares every built-in with the current default view values. |
| A font size change breaks row height or clips text | Row height is a surface key. The live check covers a large size and matching row height. |
| A rounded panel shows square child backgrounds in a corner | Keep panel padding at or above the radius. The live check covers a non-zero value. |
| A global shadow adds a shadow to a non-floating surface | Built-in shadow is empty outside floating surfaces. A test covers the old file path. |
| A view ignores a surface override | The source scan checks resolver calls and rejects local view literals. |
| A renamed surface breaks old theme files | The known list stays in one file. An unknown name gives a clear line error. |
| Picker uses a different style rule | Both windows call the same `surface::resolve` helper. |

## Wave order

W1 -> W2 -> W3 -> W4 -> W5.

- W1 supplies the schema and validation that later tasks compile against.
- W2 supplies the default text and built-in surface styles.
- W3 supplies the resolver that all view tasks call.
- W4 changes disjoint view files in parallel.
- W5 updates the source scan and README after the views settle.
