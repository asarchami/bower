//! Theme colours for the views (design section 3.8).

use crate::gpui_prelude::{Rgba, rgb};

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hex_colour_maps_to_channels() {
        assert_eq!(hex("#1b1b1f"), rgb(0x001b1b1f));
        assert_eq!(hex("#fff"), rgb(0x00ffffff));
        assert_eq!(hex("not a colour"), rgb(0x001b1b1f));
    }
}
