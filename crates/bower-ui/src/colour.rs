//! Theme colours for the views (design section 3.8, R-45, D-42).

use bower_config::Theme;
use bower_config::theme::ShadowTokens;

use crate::gpui_prelude::{BoxShadow, Pixels, Rgba, px, rgb, rgba};

/// The fallback surface of a token that the theme lacks.
///
/// The value matches `[palette] bg` of the shipped theme.
const FALLBACK_BG: &str = "#14161a";

/// The fallback text colour of a token that the theme lacks.
///
/// The value matches `[palette] fg` of the shipped theme.
const FALLBACK_FG: &str = "#e8e6e3";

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

/// Read one theme token as a colour (R-45, D-42).
///
/// A missing token gives the fallback pair, and the contrast test covers that
/// pair and the default theme only. A missing `palette.transparent` reads as
/// clear (D-250). A name that reads `bg` or ends in `_bg` takes the fallback
/// surface, and every other name takes the fallback text.
pub fn token(theme: &Theme, group: &str, name: &str) -> Rgba {
    if group == "palette" && name == "transparent" && !theme.palette.contains_key(name) {
        return rgba(0x00000000);
    }
    let value = if group == "palette" {
        theme.palette.get(name).map(String::as_str)
    } else {
        theme.color(group, name)
    };
    let fallback = if name == "bg" || name.ends_with("_bg") {
        FALLBACK_BG
    } else {
        FALLBACK_FG
    };
    hex(value.unwrap_or(fallback))
}

/// Read a corner radius in pixels (R-244).
///
/// The names are `panel`, `control`, and `row`. An unknown name gives zero.
pub fn radius(theme: &Theme, name: &str) -> Pixels {
    match name {
        "panel" => px(theme.radius.panel),
        "control" => px(theme.radius.control),
        "row" => px(theme.radius.row),
        _ => px(0.0),
    }
}

/// Build the box shadow list from one shadow token table (R-245, R-260, D-245,
/// D-256).
///
/// The colour accepts a hex value or a palette reference. A zero alpha or all
/// zero offsets and sizes give an empty value.
pub fn shadow_tokens(theme: &Theme, value: &ShadowTokens) -> Vec<BoxShadow> {
    let color = theme
        .resolve(&value.color)
        .map(hex)
        .unwrap_or_else(|| rgba(0x00000000));
    let zero_shape =
        value.offset_x == 0.0 && value.offset_y == 0.0 && value.blur == 0.0 && value.spread == 0.0;
    if color.a == 0.0 || zero_shape {
        return Vec::new();
    }
    vec![
        BoxShadow::new(px(value.offset_x), px(value.offset_y), color.into())
            .blur_radius(px(value.blur))
            .spread_radius(px(value.spread)),
    ]
}

/// Read the panel shadow (R-245, D-245).
///
/// This wrapper builds the shadow of the global `[shadow]` table.
pub fn shadow(theme: &Theme) -> Vec<BoxShadow> {
    shadow_tokens(theme, &theme.shadow)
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

    use bower_config::defaults;

    use super::*;
    use crate::gpui_prelude::point;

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

    /// The default theme of the shipped text.
    fn shipped_theme() -> Theme {
        Theme::from_text(Path::new("/tmp/theme.toml"), defaults::THEME_TEXT)
            .expect("the shipped theme parses")
    }

    /// The pairs that draw text on a background (N-49).
    fn text_pairs(theme: &Theme) -> Vec<(&'static str, f32)> {
        let surface = token(theme, "region", "pane_bg");
        vec![
            (
                "row.name on region.pane_bg",
                contrast(token(theme, "row", "name"), surface),
            ),
            (
                "row.name on row.cursor_bg",
                contrast(
                    token(theme, "row", "name"),
                    token(theme, "row", "cursor_bg"),
                ),
            ),
            (
                "row.name on row.hover_bg",
                contrast(token(theme, "row", "name"), token(theme, "row", "hover_bg")),
            ),
            (
                "row.name on row.marked_bg",
                contrast(
                    token(theme, "row", "name"),
                    token(theme, "row", "marked_bg"),
                ),
            ),
            (
                "row.meta on region.pane_bg",
                contrast(token(theme, "row", "meta"), surface),
            ),
            (
                "row.meta on row.cursor_bg",
                contrast(
                    token(theme, "row", "meta"),
                    token(theme, "row", "cursor_bg"),
                ),
            ),
            (
                "row.meta on row.hover_bg",
                contrast(token(theme, "row", "meta"), token(theme, "row", "hover_bg")),
            ),
            (
                "row.hidden on region.pane_bg",
                contrast(token(theme, "row", "hidden"), surface),
            ),
            (
                "row.hidden on row.cursor_bg",
                contrast(
                    token(theme, "row", "hidden"),
                    token(theme, "row", "cursor_bg"),
                ),
            ),
            (
                "row.hidden on row.hover_bg",
                contrast(
                    token(theme, "row", "hidden"),
                    token(theme, "row", "hover_bg"),
                ),
            ),
            (
                "palette.accent on region.pane_bg",
                contrast(token(theme, "palette", "accent"), surface),
            ),
            (
                "palette.rejected on region.pane_bg",
                contrast(token(theme, "palette", "rejected"), surface),
            ),
            (
                "palette.muted on region.pane_bg",
                contrast(token(theme, "palette", "muted"), surface),
            ),
        ]
    }

    fn assert_gate(pairs: Vec<(&str, f32)>) {
        for (pair, ratio) in pairs {
            assert!(ratio >= GATE, "{pair} reads {ratio}, under {GATE}");
        }
    }

    /// Parse one inline theme text for a test.
    fn inline_theme(text: &str) -> Theme {
        Theme::from_text(Path::new("/tmp/theme-inline.toml"), text)
            .expect("the inline theme parses")
    }

    #[test]
    fn the_default_theme_holds_a_readable_contrast_on_every_text_pair() {
        let pairs = text_pairs(&shipped_theme());
        assert_eq!(pairs.len(), 13, "the gate covers every design pair");
        assert_gate(pairs);
    }

    #[test]
    fn a_theme_without_tokens_holds_a_readable_contrast_on_every_text_pair() {
        assert_gate(text_pairs(&Theme::default()));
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
    fn a_missing_transparent_token_reads_as_clear() {
        let theme = Theme::default();
        assert_eq!(token(&theme, "palette", "transparent"), rgba(0x00000000));
    }

    #[test]
    fn radius_reads_all_three_names() {
        let theme = inline_theme("[radius]\npanel = 8.0\ncontrol = 4.0\nrow = 2.0\n");
        assert_eq!(radius(&theme, "panel"), px(8.0));
        assert_eq!(radius(&theme, "control"), px(4.0));
        assert_eq!(radius(&theme, "row"), px(2.0));
    }

    #[test]
    fn an_unknown_radius_name_reads_zero() {
        let theme = inline_theme("[radius]\npanel = 8.0\n");
        assert_eq!(radius(&theme, "menu"), px(0.0));
    }

    #[test]
    fn a_clear_or_zero_shadow_reads_empty() {
        assert!(shadow(&Theme::default()).is_empty());
        let clear = inline_theme(
            "[shadow]\ncolor = \"#11223300\"\noffset_x = 2.0\noffset_y = 4.0\nblur = 8.0\nspread = 1.0\n",
        );
        assert!(shadow(&clear).is_empty());
        let zero = inline_theme("[shadow]\ncolor = \"#11223380\"\n");
        assert!(shadow(&zero).is_empty());
    }

    #[test]
    fn a_visible_shadow_reads_its_colour_and_shape() {
        let theme = inline_theme(
            "[palette]\naccent = \"#d7a86e\"\n\n[shadow]\ncolor = \"palette.accent\"\noffset_x = 2.0\noffset_y = 4.0\nblur = 8.0\nspread = 1.0\n",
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
        let theme = inline_theme(
            "[palette]\nclear = \"#00000000\"\naccent = \"#d7a86e\"\n\n[shadow]\ncolor = \"palette.clear\"\noffset_x = 2.0\noffset_y = 4.0\nblur = 8.0\nspread = 1.0\n",
        );
        assert!(shadow_tokens(&theme, &theme.shadow).is_empty());
        let mut tokens = theme.shadow.clone();
        tokens.color = "palette.accent".to_string();
        let shadows = shadow_tokens(&theme, &tokens);
        assert_eq!(shadows.len(), 1);
        assert_eq!(shadows[0].offset, point(px(2.0), px(4.0)));
        assert_eq!(shadows[0].color, hex("#d7a86e").into());
        assert_eq!(shadows[0].blur_radius, px(8.0));
        assert_eq!(shadows[0].spread_radius, px(1.0));

        let mut zero = tokens.clone();
        zero.offset_x = 0.0;
        zero.offset_y = 0.0;
        zero.blur = 0.0;
        zero.spread = 0.0;
        assert!(shadow_tokens(&theme, &zero).is_empty());
    }
}
