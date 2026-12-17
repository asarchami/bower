# theme: design

The theme stays one `theme.toml` file. The change adds three typed sections for border width, corner radius, and shadow. It moves every view colour to the token helper. It also adds alpha colours for shadows and clear markers. The shape of the change is a schema extension, one helper extension, and a view audit.

## Current state

- `crates/bower-config/src/theme.rs`: holds `Theme` with `palette`, `region`, `row`, `icon`, and `text`. `Theme::validate` rejects a bad hex colour, a dangling reference, and a bad text size. `is_hex` accepts only `#` with 3 or 6 hex digits. `validate` receives no source text, so semantic errors carry `line: None`.
- `crates/bower-config/src/defaults.rs`: `THEME_TEXT` holds the default file text. It has no border, radius, shadow, or transparent key.
- `crates/bower-ui/src/colour.rs`: `token` reads one colour and uses a fallback pair for a missing token. `hex` accepts a missing `#` and parses 3 or 6 hex digits. `contrast` checks four row pairs.
- `crates/bower-ui/src/shell.rs`: `render` holds local hex fallbacks for `pane_bg` and `border`. The region border uses a fixed width.
- `crates/bower-ui/src/root/render.rs`: `set_hover_tokens` holds local hex fallbacks for hover and cursor rows. Borders use fixed widths.
- `crates/bower-ui/src/notification.rs`: `palette` holds local `#b34141` and `#8a8a8a` fallbacks.
- `crates/bower-ui/src/root/overlay.rs`: `panel` uses `region.pane_bg`, `region.border`, and a fixed 1 px border. Floating panels have no radius or shadow. The menu separator uses a fixed 1 px height. The search panel applies fixed opacity `0.92`.
- `crates/bower-ui/src/picker/view.rs`: reads theme tokens for row fill, region border, focus colour, and icon colour. Border widths use fixed values. Rows and controls have no radius. Places and rows use `transparent_black()` for an empty marker.
- `crates/bower-ui/src/sidebar.rs`: uses a fixed 2 px left bar and `transparent_black()` for an empty marker. `pane.rs` uses a fixed 2 px left bar and the row background for an empty marker.
- `crates/bower-ui/src/status.rs`: reads colour tokens and uses a fixed top border width. `tabbar.rs` and `tasks.rs` read colour tokens only.
- `crates/bower-ui/src/menu.rs`, `keymap_editor.rs`, `rename.rs`, `properties.rs`, `input.rs`, `search.rs`, `hints.rs`, `dropzone.rs`, `palette.rs`, `favorite_files.rs`, `undo.rs`: hold data or models. `root/overlay.rs` draws their surfaces.
- `crates/bower/src/main.rs` and `crates/bower/src/lib.rs`: load `Theme` from `theme.toml` at startup. The portal adapter loads the same file for picker windows.
- `crates/bower-config/src/reload.rs`: `Reloader` calls `load_dir` and stores a full `Theme`. No window code creates a `Reloader` or calls `watch`.

## Approach

1. Extend `Theme` in `crates/bower-config/src/theme.rs` with `border`, `radius`, and `shadow`. Give each field a `Default`. Keep `serde(default, deny_unknown_fields)`.
2. Validate the new values in `Theme::validate`. Make every numeric key finite. Make width, focus width, radius, and blur zero or positive. Check the shadow colour with `resolve`.
3. Pass the source text into validation. Add a private `line_of_key(text, section, key) -> Option<usize>` scan. Put that line in every semantic `ConfigError`.
4. Extend the hex check to `#` with 3, 6, or 8 hex digits. Keep 4 digits invalid.
5. Add the new keys to `THEME_TEXT` in `crates/bower-config/src/defaults.rs`. Add `palette.transparent = "#00000000"`. Keep every default at the current look.
6. Extend `crates/bower-ui/src/colour.rs`. Parse alpha in `hex` with the same `#` grammar. Add `radius(theme, name) -> Pixels` and `shadow(theme) -> Vec<BoxShadow>`. Keep `token` and the fallback pair. Return a transparent colour for a missing `palette.transparent`.
7. Remove local hex fallbacks in `shell.rs`, `root/render.rs`, and `notification.rs`. Replace `transparent_black()` in `sidebar.rs` and `picker/view.rs` with `palette.transparent`. Keep the pane row background marker.
8. Apply border widths through the site map below. Use `border.width` for normal outlines, field focus outlines, and the menu separator. Use `border.focus_width` for the active row left bar.
9. Apply radius through the surface map below. Apply `radius.panel` and `shadow` in `root/overlay.rs::panel`. The notification area uses `panel`. The picker has no floating panel, so it gets no shadow.
10. Leave the fixed `0.92` opacity on the search panel. It is a blend rule, not a colour token. The search panel still reads its base colour from a token.
11. Add tests in `bower-config`, `bower-ui`, and the picker view. Add a source-scan test for view literals. Run the full workspace test.

## Components

| Component | Responsibility | New / changed | Serves |
| --- | --- | --- | --- |
| `crates/bower-config/src/theme.rs` | New sections, finite checks, line lookup, alpha hex | changed | R-243 to R-249 |
| `crates/bower-config/src/defaults.rs` | Default keys, transparent token | changed | R-246, R-250 |
| `crates/bower-config/src/reload.rs` | Test that a bad new value keeps the old theme | changed | R-248 |
| `crates/bower-ui/src/colour.rs` | Alpha hex, radius and shadow helpers, contrast pairs | changed | R-242, R-244, R-245, R-249, N-49, N-51 |
| `crates/bower-ui/src/shell.rs` | Token read, border width | changed | R-242, R-243 |
| `crates/bower-ui/src/root/render.rs` | Remove local fallbacks, border width | changed | R-242, R-243 |
| `crates/bower-ui/src/root/overlay.rs` | Panel radius, shadow, border width, separator height | changed | R-243 to R-245 |
| `crates/bower-ui/src/picker/view.rs` | Picker tokens, border widths, control and row radius | changed | R-242 to R-244 |
| `crates/bower-ui/src/notification.rs` | Token colour read | changed | R-242 |
| `crates/bower-ui/src/status.rs`, `sidebar.rs`, `pane.rs` | Token, border, focus marker, and radius audit | changed | R-242 to R-244 |
| `crates/bower-ui/tests/theme.rs` | Source scan for local view literals and helper use | new | R-242 to R-245, R-241, N-51, AG-39 |
| `README.md` | Document the new theme keys and the TOML-only source | changed | R-241, R-246 |

## Data and interfaces

`~/.config/bower/theme.toml` adds three sections and one palette key:

```toml
[palette]
transparent = "#00000000"

[border]
width       = 1.0
focus_width = 2.0

[radius]
panel       = 0.0
control     = 0.0
row         = 0.0

[shadow]
color       = "#00000000"
offset_x    = 0.0
offset_y    = 0.0
blur        = 0.0
spread      = 0.0
```

`crates/bower-config/src/theme.rs` adds these types:

```rust
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct BorderTokens {
    pub width: f32,
    pub focus_width: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RadiusTokens {
    pub panel: f32,
    pub control: f32,
    pub row: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ShadowTokens {
    pub color: String,
    pub offset_x: f32,
    pub offset_y: f32,
    pub blur: f32,
    pub spread: f32,
}
```

`Theme` gains `pub border: BorderTokens`, `pub radius: RadiusTokens`, and `pub shadow: ShadowTokens`. Each type gets a `Default` with the values above. `colour.rs` gains:

```rust
pub fn radius(theme: &Theme, name: &str) -> Pixels;
pub fn shadow(theme: &Theme) -> Vec<BoxShadow>;
```

`radius` returns 0 for an unknown name. `shadow` returns an empty `Vec` when the colour has zero alpha or every offset and size is 0. Views call `.shadow(colour::shadow(&self.theme))`. Border widths use `px(theme.border.width)` and `px(theme.border.focus_width)`.

### Border site map

| Site | Token | Current value |
| --- | --- | --- |
| Region and pane outlines | `border.width` | 1 px |
| Focused field and control outline | `border.width` plus accent colour | 1 px |
| Menu separator height | `border.width` | 1 px |
| Active row left bar in sidebar, pane, and picker | `border.focus_width` | 2 px |
| Dividers in the status bar, sidebar heading, and picker rows | `border.width` | 1 px |

### Radius map

| Group | Surfaces |
| --- | --- |
| `radius.panel` | `root/overlay.rs::panel`, the notification area |
| `radius.control` | Fields, buttons, combo boxes, choice controls, filter controls, save name field |
| `radius.row` | Sidebar rows, pane rows, picker places and entry rows |

### Contrast pairs

The default theme contrast gate covers these pairs. They sit under `row.name` or the named text token.

- `row.name` on `region.pane_bg`, `row.cursor_bg`, `row.hover_bg`, and `row.marked_bg`.
- `row.meta` and `row.hidden` on `region.pane_bg`, `row.cursor_bg`, and `row.hover_bg`.
- `palette.accent`, `palette.rejected`, and `palette.muted` on `region.pane_bg`.

## Edge cases and errors

| Case | Behaviour | Serves |
| --- | --- | --- |
| Old file lacks new sections and `palette.transparent` | Serde defaults fill the values. A missing transparent token reads as clear. | R-247 |
| Width, focus width, radius, or blur is negative | `ConfigError` names the key, file, and line. | R-248 |
| A numeric key is `nan` or `inf` | `ConfigError` names the key, file, and line. | R-248 |
| Shadow colour is not hex or a palette reference | `ConfigError` names `shadow.color` and its line. | R-248 |
| Alpha hex has a bad length or digit | `ConfigError` reports the bad colour and its line. | R-249 |
| Bad theme at startup | The app prints the error and uses the default theme. | R-248 |
| Border width is 0 | The border has no width. | R-243 |
| Shadow colour has zero alpha or all sizes and offsets are 0 | `shadow` returns an empty `Vec` and paints no shadow. | R-245, R-246 |
| Unknown radius name | `radius` returns 0 px. | R-244 |
| Old file has `region.preview_bg` | The key loads and does nothing. | C-52 |
| A wrong field name inside a new section | Serde rejects the field with file and line. | R-248 |
| A panel has a radius larger than its padding | GPUI draws square child backgrounds into the corner notch. Keep padding at or above the radius. | AG-42 |

## Decisions

| ID | Decision | Why | Rejected | Serves |
| --- | --- | --- | --- | --- |
| D-241 | New sections use typed structs. Current sections stay maps. | Typed fields catch a typo and accept numbers. | A second map of strings needs number parsing. | R-243 to R-248 |
| D-242 | One `[shadow]` table for all floating surfaces. | One preset is enough now and stays small. | A map of named shadows adds keys no view uses yet. | R-245, A-118 |
| D-243 | Radius keys are `panel`, `control`, and `row`. | These keys cover the current surfaces and the picker. | Per-widget keys grow with every view. | R-244, A-119 |
| D-244 | Border width has one normal value and one focus marker value. | Current views use 1 px outlines and 2 px active row bars. | Per-side widths add keys with no current use. | R-243, A-122 |
| D-245 | Shadow returns `Vec<BoxShadow>` from a shared helper. | `Styled::shadow` takes a vector. | A single `BoxShadow` does not pass to `Styled::shadow`. | R-245 |
| D-246 | Border colours stay in `region.border` and `palette.accent`. Clear markers use `palette.transparent`. | Existing theme files keep their colour model. | A new colour group breaks old overrides. | R-242, R-243, C-52 |
| D-247 | Default radius is 0 and default shadow is transparent with zero sizes. | The update must keep the current look. | A visible default radius changes every view. | R-246, A-117 |
| D-248 | Semantic validation finds the key line by a linear source scan. | The post-parse checks in `Theme::validate` hold no source span. | A new parser dependency grows the build. | R-248, N-50 |
| D-249 | Theme load stays at startup. | No window code starts `Reloader` today. | Wiring live reload expands this feature. | NG-58, A-123 |
| D-250 | A missing `palette.transparent` reads as clear, not the fallback pair. | An old theme file has no transparent key and still needs a clear marker. | The fallback foreground paints a solid row bar. | R-242, R-247 |

## Testing

| Requirement | How it is proven | Command or check |
| --- | --- | --- |
| R-243, R-244, R-245 | Default text parses. New sections read values. Shadow colour accepts a palette reference. | `cargo test -p bower-config theme` |
| R-246, R-247 | An old theme text loads with border width 1, focus width 2, radius 0, and a clear shadow. | `cargo test -p bower-config theme` |
| R-248 | Bad width, radius, blur, and shadow colour give `ConfigError` with a line. `Reloader` keeps the old theme. | `cargo test -p bower-config theme && cargo test -p bower-config reload` |
| R-249 | `#rrggbbaa` parses to alpha. A missing `#` and 4 digits fail. | `cargo test -p bower-ui colour` |
| R-242 | Shell, root, and notification use no local fallback. The source scan finds no view literal. | `cargo test -p bower-ui --test theme` |
| R-242, R-244 | Picker tokens fill rows and places. Radius helpers return values for all three names. | `cargo test -p bower-ui picker && cargo test -p bower-ui colour` |
| R-244, R-245, N-49 | A live window shows rounded corners, a shadow, readable text, and no corner bleed. | Manual check M-1 |
| R-248 | A bad live theme prints file, line, and reason, then shows the default theme. | Manual check M-2 |
| R-250 | The default text holds every new key and `palette.transparent`. | `cargo test -p bower-config defaults` |
| N-49 | The default theme passes the expanded contrast pair list. | `cargo test -p bower-ui colour` |
| N-50 | A theme text with 5 000 palette entries loads. | `cargo test -p bower-config theme` |
| R-241 | The README names the TOML file as the source. The app has no theme editor. | `grep -q "theme.toml" README.md` |
| N-51 | One helper module owns colour, radius, and shadow parsing. The source scan finds no second parser. | `cargo test -p bower-ui --test theme` |

## Mouse support

The theme changes appearance only. It adds no pointer surface and no pointer action. Existing hover, click, double click, wheel, and drag behavior stays the same.

| Surface | Left click | Right click | Double click | Wheel | Drag |
| --- | --- | --- | --- | --- | --- |
| Main window regions and rows | Unchanged | Unchanged | Unchanged | Unchanged | Unchanged |
| Floating panels and menus | Unchanged | Unchanged | Unchanged | Unchanged | Unchanged |
| Picker controls and rows | Unchanged | Unchanged | Unchanged | Unchanged | Unchanged |

## Risks

| Risk | Mitigation |
| --- | --- |
| A rounded panel shows square child backgrounds in a corner | Default radius is 0. Keep panel padding at or above the radius. The live check covers a non-zero value. |
| A shadow on each row slows a large list | Shadow applies to floating panels only. Rows get no shadow. |
| A theme file with bad new keys blocks startup | The loader prints the error and uses the default theme. |
| Alpha parsing changes an old colour | The 3 and 6 digit forms follow the current path. New tests cover both. |
| A view misses a colour audit | The source-scan test rejects hex literals, `transparent_black()`, and fixed border widths in view files. |

## Wave order

W1 -> W2 -> W3 -> W4.

- W1 supplies the schema that every later task compiles against.
- W2 supplies the default text and helper API that W3 calls.
- W3 changes view files in parallel. No two tasks share a source file.
- W4 runs the source scan over the finished views and updates the README.
