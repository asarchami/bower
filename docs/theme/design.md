# theme: design

The theme stays one `theme.toml` file. The change adds three typed sections for border width, corner radius, and shadow. It moves every view colour to the token helper. It also adds alpha colours for shadows. The shape of the change is a schema extension, one colour helper extension, and a view audit.

## Current state

- `crates/bower-config/src/theme.rs`: holds `Theme` with `palette`, `region`, `row`, `icon`, and `text`. `Theme::validate` rejects a bad hex colour and a missing palette reference. `is_hex` accepts only 3 or 6 hex digits.
- `crates/bower-config/src/defaults.rs`: `THEME_TEXT` holds the default file text.
- `crates/bower-ui/src/colour.rs`: `token` reads one colour and uses a fallback pair for a missing token. `hex` parses 3 or 6 hex digits. `contrast` runs the WCAG test.
- `crates/bower-ui/src/shell.rs`: `render` holds local hex fallbacks for `pane_bg` and `border`. The region border uses a fixed width.
- `crates/bower-ui/src/root/render.rs`: `set_hover_tokens` holds local hex fallbacks for hover and cursor rows. Borders use fixed widths.
- `crates/bower-ui/src/root/overlay.rs`: `panel` uses `region.pane_bg`, `region.border`, and a fixed 1 px border. Floating panels have no radius or shadow.
- `crates/bower-ui/src/picker/view.rs`: reads theme tokens for row fill, region border, focus colour, and icon colour. Border widths and radius use fixed values.
- `crates/bower-ui/src/status.rs`, `tasks.rs`, `tabbar.rs`, `sidebar.rs`, `pane.rs`, `notification.rs`, `menu.rs`, `keymap_editor.rs`: read colour tokens. Some use fixed border widths.
- `crates/bower/src/main.rs` and `crates/bower/src/lib.rs`: load `Theme` from `theme.toml` at startup. The portal adapter loads the same file for picker windows.
- `crates/bower-config/src/reload.rs`: `Reloader` calls `load_dir` and stores a full `Theme`. The new schema takes part in its validation.

## Approach

1. Extend `Theme` in `crates/bower-config/src/theme.rs` with `border`, `radius`, and `shadow`. Give each field a `Default`. Keep `serde(default, deny_unknown_fields)`.
2. Validate the new values in `Theme::validate`. Check non-negative width, radius, and blur. Check the shadow colour with `resolve`.
3. Extend the hex check to `#rrggbbaa`. Keep `#rgb` and `#rrggbb` valid. Use the same check for palette values and shadow colour.
4. Add the new keys to `THEME_TEXT` in `crates/bower-config/src/defaults.rs`. Keep every default at the current look.
5. Extend `crates/bower-ui/src/colour.rs`. Parse alpha in `hex`. Add `radius(theme, name) -> Pixels` and `shadow(theme) -> BoxShadow`. Keep `token` and the fallback pair.
6. Remove local hex fallbacks in `shell.rs` and `root/render.rs`. Read every colour through `colour::token`.
7. Apply `theme.border.width` and `theme.border.focus_width` to surface and focus borders. Use `px()` at the call site.
8. Apply `radius` to panels, controls, and rows. Apply `shadow` to floating surfaces only: palette, hints, task panel, search panels, and menus.
9. Audit `picker/view.rs` and every other view. Replace a fixed colour, width, radius, or shadow value with a token or helper.
10. Add tests in `bower-config`, `bower-ui`, and the picker view. Run the full workspace test.

## Components

| Component | Responsibility | New / changed | Serves |
| --- | --- | --- | --- |
| `crates/bower-config/src/theme.rs` | New sections, validation, alpha hex | changed | R-243 to R-249 |
| `crates/bower-config/src/defaults.rs` | Default keys and values | changed | R-246, R-250 |
| `crates/bower-ui/src/colour.rs` | Alpha hex, radius and shadow helpers | changed | R-242, R-244, R-249, N-51 |
| `crates/bower-ui/src/shell.rs` | Token read, border width | changed | R-242, R-243 |
| `crates/bower-ui/src/root/render.rs` | Remove local fallbacks | changed | R-242 |
| `crates/bower-ui/src/root/overlay.rs` | Panel radius, shadow, border width | changed | R-243 to R-245 |
| `crates/bower-ui/src/picker/view.rs` | Picker token, border, and radius use | changed | R-242 to R-245 |
| `crates/bower-ui/src/status.rs`, `tasks.rs`, `tabbar.rs`, `sidebar.rs`, `pane.rs`, `notification.rs`, `menu.rs`, `keymap_editor.rs` | Token, border, and radius audit | changed | R-242 to R-244 |

## Data and interfaces

`~/.config/bower/theme.toml` adds three sections:

```toml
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
pub fn shadow(theme: &Theme) -> BoxShadow;
```

The shared waves build to these names. Border widths use `theme.border.width` and `theme.border.focus_width` directly through `px()`.

## Edge cases and errors

| Case | Behaviour | Serves |
| --- | --- | --- |
| Old file lacks the new sections | Serde defaults fill the values. The look stays as today. | R-247 |
| Width, focus width, radius, or blur is negative | `ConfigError` names the key, file, and line. | R-248 |
| Shadow colour is not hex or a palette reference | `ConfigError` names `shadow.color`. | R-248 |
| Alpha hex has a bad length or digit | `ConfigError` reports the bad colour. | R-249 |
| Border width is 0 | The border has no width. | R-243 |
| Shadow colour is fully transparent or all sizes are 0 | No visible shadow. | R-245, R-246 |
| Old file has `region.preview_bg` | The key loads and does nothing. | C-52 |
| A wrong field name inside a new section | Serde rejects the field with file and line. | R-248 |

## Decisions

| ID | Decision | Why | Rejected | Serves |
| --- | --- | --- | --- | --- |
| D-241 | New sections use typed structs. Current sections stay maps. | Typed fields catch a typo and accept numbers. | A second map of strings needs number parsing. | R-243 to R-248 |
| D-242 | One `[shadow]` table for all floating surfaces. | One preset is enough now and stays small. | A map of named shadows adds keys no view uses yet. | R-245, A-118 |
| D-243 | Radius keys are `panel`, `control`, and `row`. | These keys cover the current surfaces and the picker. | Per-widget keys grow with every view. | R-244, A-119 |
| D-244 | Border width has one normal value and one focus value. | Current views use one line width and one focus width. | Per-side widths add keys with no current use. | R-243 |
| D-245 | Shadow is one GPUI `BoxShadow` from `Theme`. | GPUI paints it as a shadow primitive. | A simulated border or gradient needs more code. | R-245 |
| D-246 | Border colours stay in `region.border` and `palette.accent`. | Existing theme files keep their colour model. | A new colour group breaks old overrides. | R-243, C-52 |
| D-247 | Default radius is 0 and default shadow is absent. | The update must keep the current look. | A visible default radius changes every view. | R-246, A-117 |

## Testing

| Requirement | How it is proven | Command or check |
| --- | --- | --- |
| R-243, R-244, R-245 | Default text parses. New sections read values. | `cargo test -p bower-config theme` |
| R-246, R-247 | An old theme text loads with old visual values. | `cargo test -p bower-config theme` |
| R-248 | Bad width, radius, blur, and shadow colour each give `ConfigError`. | `cargo test -p bower-config theme` |
| R-249 | `#rrggbbaa` parses to alpha. Bad alpha fails. | `cargo test -p bower-ui colour` |
| R-242 | Shell and root use no local hex fallback. Picker token fill test passes. | `cargo test -p bower-ui picker` |
| R-244, R-245 | A test reads the radius and shadow helpers. A live window shows a rounded shadow panel. | `cargo test -p bower-ui colour` |
| R-250 | The default text holds every new key. | `cargo test -p bower-config defaults` |
| N-49 | The default theme contrast gate passes. | `cargo test -p bower-ui colour` |
| N-51 | One helper module owns colour, radius, and shadow parsing. | `cargo test --workspace` |

The live window check uses a theme file with `radius.panel = 8.0` and a visible `[shadow]` colour. It opens the palette and the picker. The panel corners show the radius and the panel casts the shadow.

## Risks

| Risk | Mitigation |
| --- | --- |
| A rounded region clips child content | Default radius stays 0. A live check covers a non-zero value. |
| A shadow on each row slows a large list | Shadow applies to floating panels only. Rows get no shadow. |
| A theme file with bad new keys blocks startup | The loader keeps the default theme and prints the error. |
| Alpha parsing changes an old colour | 3 and 6 digit forms follow the current path. New tests cover both. |
| A view misses a colour audit | A repo search for hex colours and fixed border widths stays empty in views. |
