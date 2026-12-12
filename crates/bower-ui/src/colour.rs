//! Theme colours for the views (design section 3.8, R-45, D-42).

use bower_config::Theme;

use crate::gpui_prelude::{Rgba, rgb};

/// The fallback surface of a token that the theme lacks.
///
/// The value matches `[palette] bg` of the shipped theme.
const FALLBACK_BG: &str = "#14161a";

/// The fallback text colour of a token that the theme lacks.
///
/// The value matches `[palette] fg` of the shipped theme.
const FALLBACK_FG: &str = "#e8e6e3";

/// Read a `#rgb` or `#rrggbb` colour from the theme.
pub fn hex(value: &str) -> Rgba {
    let digits = value.strip_prefix('#').unwrap_or(value);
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
        _ => rgb(0x001b1b1f),
    }
}

/// Read one theme token as a colour (R-45, D-42).
///
/// A missing token gives the fallback pair, and the contrast test covers that
/// pair and the default theme only. A name that reads `bg` or ends in `_bg`
/// takes the fallback surface, and every other name takes the fallback text.
pub fn token(theme: &Theme, group: &str, name: &str) -> Rgba {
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

    /// The four pairs that draw text on a background (R-45).
    fn text_pairs(theme: &Theme) -> [(&'static str, f32); 4] {
        let surface = token(theme, "region", "pane_bg");
        [
            (
                "row.name on region.pane_bg",
                contrast(token(theme, "row", "name"), surface),
            ),
            (
                "row.meta on region.pane_bg",
                contrast(token(theme, "row", "meta"), surface),
            ),
            (
                "row.name on row.marked_bg",
                contrast(
                    token(theme, "row", "name"),
                    token(theme, "row", "marked_bg"),
                ),
            ),
            (
                "row.name on row.cursor_bg",
                contrast(
                    token(theme, "row", "name"),
                    token(theme, "row", "cursor_bg"),
                ),
            ),
        ]
    }

    fn assert_gate(pairs: [(&str, f32); 4]) {
        for (pair, ratio) in pairs {
            assert!(ratio >= GATE, "{pair} reads {ratio}, under {GATE}");
        }
    }

    #[test]
    fn the_default_theme_holds_a_readable_contrast_on_every_text_pair() {
        assert_gate(text_pairs(&shipped_theme()));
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
}
