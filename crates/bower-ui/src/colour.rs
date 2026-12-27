//! Theme colours for the views (design section 3.8, R-45, D-42).
//!
//! The new resolver uses the typed `Theme` palette and section colours.
//! `token`, `radius`, and `shadow` remain as thin legacy helpers until W6
//! removes the old call sites.

use bower_config::Theme;
use bower_config::theme::ShadowOverrides;

use crate::gpui_prelude::{BoxShadow, Pixels, Rgba, px, rgb, rgba};

/// The built-in clear colour (R-6, A-3).
pub const CLEAR: Rgba = Rgba {
    r: 0.0,
    g: 0.0,
    b: 0.0,
    a: 0.0,
};

/// The fallback surface of a token that the theme lacks.
///
/// The value matches `palette.bg` of the Dark preset.
const FALLBACK_BG: &str = "#14161a";

/// The fallback text colour of a token that the theme lacks.
///
/// The value matches `palette.fg` of the Dark preset.
const FALLBACK_FG: &str = "#e8e6e3";

/// The built-in clear colour (R-6).
pub fn clear() -> Rgba {
    CLEAR
}

/// Read a `#rgb`, `#rrggbb`, or `#rrggbbaa` colour from the theme.
///
/// The `#` is mandatory. A bad value gives the fallback colour.
pub fn hex(value: &str) -> Rgba {
    let Some(digits) = value.strip_prefix('#') else {
        return rgb(0x001b1b1f);
    };
    if !matches!(digits.len(), 3 | 6 | 8) || !digits.chars().all(|c| c.is_ascii_hexdigit()) {
        return rgb(0x001b1b1f);
    }
    let channel = |text: &str| u32::from_str_radix(text, 16).unwrap_or(0);
    match digits.len() {
        3 => {
            let r = channel(&digits[0..1]) * 17;
            let g = channel(&digits[1..2]) * 17;
            let b = channel(&digits[2..3]) * 17;
            rgb((r << 16) | (g << 8) | b)
        }
        6 => {
            let r = channel(&digits[0..2]);
            let g = channel(&digits[2..4]);
            let b = channel(&digits[4..6]);
            rgb((r << 16) | (g << 8) | b)
        }
        _ => {
            let r = channel(&digits[0..2]);
            let g = channel(&digits[2..4]);
            let b = channel(&digits[4..6]);
            let a = channel(&digits[6..8]);
            rgba((r << 24) | (g << 16) | (b << 8) | a)
        }
    }
}

/// Resolve a hex colour or a `"palette.<name>"` reference.
///
/// A bad reference gives the fallback colour.
pub fn resolve(theme: &Theme, value: &str, fallback: Rgba) -> Rgba {
    theme
        .resolve_colour(value)
        .map(|colour| hex(&colour))
        .unwrap_or(fallback)
}

/// Read one legacy theme token as a colour (R-45, D-42).
///
/// This is a migration bridge for the flat schema. It maps the old groups and
/// names to the typed palette, section, and icon tokens. A missing token gives
/// the fallback pair. A `palette.transparent` read gives the built-in clear
/// colour.
pub fn token(theme: &Theme, group: &str, name: &str) -> Rgba {
    match group {
        "palette" => token_palette(theme, name),
        "region" => token_region(theme, name),
        "row" => token_row(theme, name),
        "icon" => token_icon(theme, name),
        _ => fallback_token(name),
    }
}

/// The aliases from an old `[palette]` token name to the typed palette.
const PALETTE_ALIASES: [(&str, &str); 13] = [
    ("bg", "palette.bg"),
    ("surface", "palette.surface"),
    ("sidebar", "palette.surface"),
    ("fg", "palette.fg"),
    ("muted", "palette.muted"),
    ("accent", "palette.accent"),
    ("danger", "palette.danger"),
    ("rejected", "palette.danger"),
    ("hover", "palette.hover"),
    ("active", "palette.active"),
    ("cursor", "palette.active"),
    ("marked", "palette.marked"),
    ("border", "palette.border"),
];

/// Map one old `[palette]` token name to the typed palette.
fn token_palette(theme: &Theme, name: &str) -> Rgba {
    if name == "transparent" {
        return CLEAR;
    }
    PALETTE_ALIASES
        .iter()
        .find(|(alias, _)| *alias == name)
        .map_or_else(
            || fallback_token(name),
            |(_, reference)| palette_token(theme, reference, name),
        )
}

/// Map one old `[region]` token name to the typed palette.
fn token_region(theme: &Theme, name: &str) -> Rgba {
    let reference = match name {
        "pane_bg" | "status_bg" => "palette.bg",
        "sidebar_bg" | "preview_bg" => "palette.surface",
        "border" => "palette.border",
        _ => return fallback_token(name),
    };
    palette_token(theme, reference, name)
}

/// Map one old `[row]` token name to the typed palette.
fn token_row(theme: &Theme, name: &str) -> Rgba {
    let reference = match name {
        "name" => "palette.fg",
        "meta" | "hidden" => "palette.muted",
        "marked_bg" => "palette.marked",
        "hover_bg" => "palette.hover",
        "cursor_bg" => "palette.active",
        _ => return fallback_token(name),
    };
    palette_token(theme, reference, name)
}

/// Read one palette reference with its fallback.
fn palette_token(theme: &Theme, reference: &str, name: &str) -> Rgba {
    theme
        .resolve_colour(reference)
        .map(|value| hex(&value))
        .unwrap_or_else(|| fallback_token(name))
}

/// Map one old `[icon]` class token to the typed icon colours.
fn token_icon(theme: &Theme, name: &str) -> Rgba {
    let value = match name {
        "dir" => theme.icons.dir.as_deref().unwrap_or("palette.accent"),
        "file" => theme.icons.file.as_deref().unwrap_or("palette.fg"),
        "symlink" => theme.icons.symlink.as_deref().unwrap_or("palette.muted"),
        "broken" => theme.icons.broken.as_deref().unwrap_or("palette.danger"),
        "sidebar" => theme.icons.sidebar.as_deref().unwrap_or("palette.muted"),
        _ => theme.icons.file.as_deref().unwrap_or("palette.fg"),
    };
    theme
        .resolve_colour(value)
        .map(|colour| hex(&colour))
        .unwrap_or_else(|| fallback_token(name))
}

/// The fallback colour of one token name.
fn fallback_token(name: &str) -> Rgba {
    let value = if name == "bg" || name.ends_with("_bg") {
        FALLBACK_BG
    } else {
        FALLBACK_FG
    };
    hex(value)
}

/// Read a corner radius in pixels (R-244).
///
/// This is a migration bridge for the flat schema. The names are `panel`,
/// `control`, and `row`. An unknown name gives zero.
pub fn radius(theme: &Theme, name: &str) -> Pixels {
    let value = match name {
        "panel" => theme.metrics.radius_panel,
        "control" => theme.metrics.radius_control,
        "row" => theme.metrics.radius_row,
        _ => None,
    };
    px(value.unwrap_or(0.0))
}

/// Build the box shadow list from one shadow override table.
///
/// A missing field is clear or zero. The colour accepts a hex value or a
/// palette reference. A zero alpha or all zero offsets and sizes give an empty
/// value.
pub fn shadow_tokens(theme: &Theme, value: &ShadowOverrides) -> Vec<BoxShadow> {
    let color = value.color.as_deref().unwrap_or("#00000000");
    shadow_boxes(
        theme,
        color,
        (value.offset_x.unwrap_or(0.0), value.offset_y.unwrap_or(0.0)),
        (value.blur.unwrap_or(0.0), value.spread.unwrap_or(0.0)),
    )
}

/// Build the box shadow list from concrete values.
///
/// `offset` is `(x, y)` and `size` is `(blur, spread)`.
pub fn shadow_boxes(
    theme: &Theme,
    color: &str,
    offset: (f32, f32),
    size: (f32, f32),
) -> Vec<BoxShadow> {
    let color = theme
        .resolve_colour(color)
        .map(|value| hex(&value))
        .unwrap_or(CLEAR);
    let zero_shape = offset.0 == 0.0 && offset.1 == 0.0 && size.0 == 0.0 && size.1 == 0.0;
    if color.a == 0.0 || zero_shape {
        return Vec::new();
    }
    vec![
        BoxShadow::new(px(offset.0), px(offset.1), color.into())
            .blur_radius(px(size.0))
            .spread_radius(px(size.1)),
    ]
}

/// Read the panel shadow from `[metrics.shadow]` (R-245, D-245).
pub fn shadow(theme: &Theme) -> Vec<BoxShadow> {
    theme
        .metrics
        .shadow
        .as_ref()
        .map(|shadow| shadow_tokens(theme, shadow))
        .unwrap_or_default()
}

/// The contrast ratio of two colours, by the WCAG relative luminance (N-7).
///
/// The answer runs from 1.0 for two equal colours to 21.0 for black on white.
pub fn contrast(a: Rgba, b: Rgba) -> f32 {
    let first = luminance(a);
    let second = luminance(b);
    let (high, low) = if first >= second {
        (first, second)
    } else {
        (second, first)
    };
    (high + 0.05) / (low + 0.05)
}

/// The relative luminance of one colour, by the WCAG rule.
fn luminance(color: Rgba) -> f32 {
    let channel = |value: f32| {
        if value <= 0.04045 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * channel(color.r) + 0.7152 * channel(color.g) + 0.0722 * channel(color.b)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use bower_config::ThemeMode;

    use super::*;
    use crate::gpui_prelude::point;
    use crate::surface::{SectionId, resolve_section};

    /// The lowest ratio that the standard asks of normal text.
    const GATE: f32 = 4.5;

    #[test]
    fn a_hex_colour_maps_to_channels() {
        assert_eq!(hex("#1b1b1f"), rgb(0x001b1b1f));
        assert_eq!(hex("#fff"), rgb(0x00ffffff));
        assert_eq!(hex("not a colour"), rgb(0x001b1b1f));
    }

    #[test]
    fn a_light_text_on_the_surface_passes_the_gate() {
        assert!(contrast(hex("#14161a"), hex("#e8e6e3")) > GATE);
    }

    #[test]
    fn one_colour_against_itself_reads_one() {
        assert!((contrast(hex("#2a2f37"), hex("#2a2f37")) - 1.0).abs() < 0.001);
    }

    #[test]
    fn the_clear_constant_and_helper_are_transparent_black() {
        assert_eq!(CLEAR, rgba(0x00000000));
        assert_eq!(clear(), CLEAR);
        assert_eq!(CLEAR.a, 0.0);
    }

    #[test]
    fn both_presets_pass_the_n1_matrix_on_every_drawable_section() {
        for mode in [ThemeMode::Dark, ThemeMode::Light] {
            let theme = Theme::preset(mode);
            for section in SectionId::DRAWABLE {
                let style = resolve_section(&theme, section);
                let foregrounds = [
                    ("fg", style.fg),
                    ("muted", style.muted),
                    ("hidden", style.hidden),
                    ("accent", style.accent),
                    ("danger", style.danger),
                ];
                let backgrounds = [
                    ("bg", style.bg),
                    ("hover_bg", style.hover_bg),
                    ("active_bg", style.active_bg),
                    ("marked_bg", style.marked_bg),
                ];
                for (foreground_name, foreground) in foregrounds {
                    for (background_name, background) in backgrounds {
                        let ratio = contrast(foreground, background);
                        assert!(
                            ratio >= GATE,
                            "{mode:?} {section:?}.{foreground_name} on {background_name} reads {ratio}, under {GATE}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn a_default_theme_resolves_the_same_preset_matrix() {
        for mode in [ThemeMode::Dark, ThemeMode::Light] {
            let theme = Theme::default().with_mode(mode);
            let preset = Theme::preset(mode);
            for section in SectionId::DRAWABLE {
                assert_eq!(
                    resolve_section(&theme, section),
                    resolve_section(&preset, section),
                    "{mode:?} {section:?}"
                );
            }
        }
    }

    #[test]
    fn a_missing_token_reads_the_fallback_pair() {
        let theme = Theme::default();
        assert_eq!(
            token(&theme, "row", "name"),
            hex("#e8e6e3"),
            "a missing text token gives the fallback text"
        );
        assert_eq!(
            token(&theme, "region", "pane_bg"),
            hex("#14161a"),
            "a missing background token gives the fallback surface"
        );
        assert_eq!(token(&theme, "unknown", "value"), hex(FALLBACK_FG));
        assert_eq!(token(&theme, "unknown", "value_bg"), hex(FALLBACK_BG));
    }

    #[test]
    fn the_legacy_token_bridge_maps_the_new_palette_and_icons() {
        let theme = Theme::default();
        assert_eq!(token(&theme, "palette", "accent"), hex("#d7a86e"));
        assert_eq!(token(&theme, "palette", "rejected"), hex("#f07178"));
        assert_eq!(token(&theme, "palette", "sidebar"), hex("#0f1115"));
        assert_eq!(token(&theme, "palette", "cursor"), hex("#382f24"));
        assert_eq!(token(&theme, "palette", "transparent"), CLEAR);
        assert_eq!(token(&theme, "region", "pane_bg"), hex("#14161a"));
        assert_eq!(token(&theme, "region", "sidebar_bg"), hex("#0f1115"));
        assert_eq!(token(&theme, "region", "border"), hex("#343a42"));
        assert_eq!(token(&theme, "row", "name"), hex("#e8e6e3"));
        assert_eq!(token(&theme, "row", "meta"), hex("#9aa0a6"));
        assert_eq!(token(&theme, "row", "hidden"), hex("#9aa0a6"));
        assert_eq!(token(&theme, "row", "marked_bg"), hex("#2a2f37"));
        assert_eq!(token(&theme, "row", "hover_bg"), hex("#1b1e24"));
        assert_eq!(token(&theme, "row", "cursor_bg"), hex("#382f24"));
        assert_eq!(token(&theme, "icon", "dir"), hex("#d7a86e"));
        assert_eq!(token(&theme, "icon", "file"), hex("#e8e6e3"));
        assert_eq!(token(&theme, "icon", "symlink"), hex("#9aa0a6"));
        assert_eq!(token(&theme, "icon", "broken"), hex("#f07178"));
        assert_eq!(token(&theme, "icon", "sidebar"), hex("#9aa0a6"));
    }

    #[test]
    fn an_alpha_hex_value_keeps_its_alpha_byte() {
        assert_eq!(hex("#11223344"), rgba(0x11223344));
        assert_eq!(hex("#1b1b1fff"), rgb(0x001b1b1f));
    }

    #[test]
    fn a_bad_alpha_value_gives_the_fallback() {
        assert_eq!(hex("#112233zz"), rgb(0x001b1b1f));
        assert_eq!(hex("#1122334"), rgb(0x001b1b1f));
        assert_eq!(hex("#112233445"), rgb(0x001b1b1f));
        assert_eq!(hex("11223344"), rgb(0x001b1b1f));
    }

    #[test]
    fn the_legacy_radius_helper_reads_all_three_metric_names() {
        let theme =
            theme_with("[metrics]\nradius_panel = 8.0\nradius_control = 4.0\nradius_row = 2.0\n");
        assert_eq!(radius(&theme, "panel"), px(8.0));
        assert_eq!(radius(&theme, "control"), px(4.0));
        assert_eq!(radius(&theme, "row"), px(2.0));
    }

    #[test]
    fn an_unknown_radius_name_reads_zero() {
        let theme = theme_with("[metrics]\nradius_panel = 8.0\n");
        assert_eq!(radius(&theme, "menu"), px(0.0));
    }

    #[test]
    fn a_missing_radius_metric_reads_zero() {
        assert_eq!(radius(&Theme::default(), "panel"), px(0.0));
    }

    #[test]
    fn a_clear_or_zero_shadow_reads_empty() {
        assert!(shadow(&Theme::default()).is_empty());
        let clear = theme_with(
            "[metrics.shadow]\ncolor = \"#11223300\"\noffset_x = 2.0\noffset_y = 4.0\nblur = 8.0\nspread = 1.0\n",
        );
        assert!(shadow(&clear).is_empty());
        let zero = theme_with("[metrics.shadow]\ncolor = \"#11223380\"\n");
        assert!(shadow(&zero).is_empty());
    }

    #[test]
    fn a_visible_shadow_reads_its_colour_and_shape() {
        let theme = theme_with(
            "[palette]\naccent = \"#d7a86e\"\n\n[metrics.shadow]\ncolor = \"palette.accent\"\noffset_x = 2.0\noffset_y = 4.0\nblur = 8.0\nspread = 1.0\n",
        );
        let shadows = shadow(&theme);
        assert_eq!(shadows.len(), 1);
        let value = &shadows[0];
        assert_eq!(value.offset, point(px(2.0), px(4.0)));
        assert_eq!(value.color, hex("#d7a86e").into());
        assert_eq!(value.blur_radius, px(8.0));
        assert_eq!(value.spread_radius, px(1.0));
    }

    #[test]
    fn shadow_tokens_builds_a_value_table_and_drops_clear_or_zero_shapes() {
        let theme = theme_with(
            "[palette]\naccent = \"#d7a86e\"\n\n[metrics.shadow]\ncolor = \"#d7a86e\"\noffset_x = 2.0\noffset_y = 4.0\nblur = 8.0\nspread = 1.0\n",
        );
        let clear = ShadowOverrides {
            color: Some("#00000000".to_string()),
            offset_x: Some(2.0),
            offset_y: Some(4.0),
            blur: Some(8.0),
            spread: Some(1.0),
        };
        assert!(shadow_tokens(&theme, &clear).is_empty());
        let tokens = ShadowOverrides {
            color: Some("palette.accent".to_string()),
            offset_x: Some(2.0),
            offset_y: Some(4.0),
            blur: Some(8.0),
            spread: Some(1.0),
        };
        let shadows = shadow_tokens(&theme, &tokens);
        assert_eq!(shadows.len(), 1);
        assert_eq!(shadows[0].offset, point(px(2.0), px(4.0)));
        assert_eq!(shadows[0].color, hex("#d7a86e").into());
        assert_eq!(shadows[0].blur_radius, px(8.0));
        assert_eq!(shadows[0].spread_radius, px(1.0));

        let zero = ShadowOverrides {
            color: Some("palette.accent".to_string()),
            offset_x: Some(0.0),
            offset_y: Some(0.0),
            blur: Some(0.0),
            spread: Some(0.0),
        };
        assert!(shadow_tokens(&theme, &zero).is_empty());
    }

    fn theme_with(text: &str) -> Theme {
        Theme::from_text(Path::new("/tmp/theme-colour.toml"), text)
            .expect("the inline theme parses")
    }
}
