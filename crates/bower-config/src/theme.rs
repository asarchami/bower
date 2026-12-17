//! The schema of `theme.toml` (design section 3.8).

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::defaults;
use crate::error::ConfigError;

/// `theme.toml`: one token map for each view group (design section 3.8).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Theme {
    /// The named colors of the theme.
    pub palette: BTreeMap<String, String>,
    /// The live keys are `sidebar_bg`, `pane_bg`, `status_bg`, and `border`.
    /// The old key `preview_bg` loads and does nothing (D-131).
    pub region: BTreeMap<String, String>,
    /// The row colors by row name.
    pub row: BTreeMap<String, String>,
    /// The icon colors by icon class.
    pub icon: BTreeMap<String, String>,
    /// The text style.
    pub text: ThemeText,
    /// The border widths.
    pub border: BorderTokens,
    /// The corner radii.
    pub radius: RadiusTokens,
    /// The panel shadow.
    pub shadow: ShadowTokens,
}

/// The border widths of the theme.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct BorderTokens {
    /// The normal outline width.
    pub width: f32,
    /// The active row marker width.
    pub focus_width: f32,
}

impl Default for BorderTokens {
    fn default() -> Self {
        Self {
            width: 1.0,
            focus_width: 2.0,
        }
    }
}

/// The corner radii of the theme.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RadiusTokens {
    /// The radius of a floating panel.
    pub panel: f32,
    /// The radius of a control.
    pub control: f32,
    /// The radius of a row.
    pub row: f32,
}

impl Default for RadiusTokens {
    fn default() -> Self {
        Self {
            panel: 0.0,
            control: 0.0,
            row: 0.0,
        }
    }
}

/// The shadow of a floating panel.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ShadowTokens {
    /// The shadow colour, as a hex colour or a palette reference.
    pub color: String,
    /// The horizontal offset.
    pub offset_x: f32,
    /// The vertical offset.
    pub offset_y: f32,
    /// The blur radius.
    pub blur: f32,
    /// The spread radius.
    pub spread: f32,
}

impl Default for ShadowTokens {
    fn default() -> Self {
        Self {
            color: "#00000000".to_string(),
            offset_x: 0.0,
            offset_y: 0.0,
            blur: 0.0,
            spread: 0.0,
        }
    }
}

/// The text font of the theme.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ThemeText {
    /// The font family name.
    pub family: String,
    /// The font size.
    pub size: f32,
}

impl Default for ThemeText {
    fn default() -> Self {
        Self {
            family: "monospace".to_string(),
            size: 13.0,
        }
    }
}

impl Theme {
    /// Read the theme file. A missing file gives the built-in default.
    pub fn from_path(path: &Path) -> Result<Self, ConfigError> {
        let text = crate::read_or_default(path, defaults::THEME_TEXT)?;
        Self::from_text(path, &text)
    }

    /// Read one theme text and reject an invalid color or reference.
    pub fn from_text(path: &Path, text: &str) -> Result<Self, ConfigError> {
        let value: Self = crate::parse_toml(path, text)?;
        value.validate(path, text)?;
        Ok(value)
    }

    /// Reject a bad colour, a bad number, and a dangling palette reference.
    pub fn validate(&self, path: &Path, text: &str) -> Result<(), ConfigError> {
        self.validate_palette(path, text)?;
        self.validate_groups(path, text)?;
        self.validate_text(path, text)?;
        self.validate_border(path, text)?;
        self.validate_radius(path, text)?;
        self.validate_shadow(path, text)
    }

    fn validate_palette(&self, path: &Path, text: &str) -> Result<(), ConfigError> {
        for (name, value) in &self.palette {
            if !is_hex(value) {
                return Err(key_error(
                    path,
                    text,
                    "palette",
                    name,
                    format!("palette.{name} is not a hex colour: {value}"),
                ));
            }
        }
        Ok(())
    }

    fn validate_groups(&self, path: &Path, text: &str) -> Result<(), ConfigError> {
        for group in ["region", "row", "icon"] {
            let Some(values) = self.group(group) else {
                continue;
            };
            for (name, value) in values {
                if self.resolve(value).is_none() {
                    return Err(key_error(
                        path,
                        text,
                        group,
                        name,
                        format!("{group}.{name} points at a missing token: {value}"),
                    ));
                }
            }
        }
        Ok(())
    }

    fn validate_text(&self, path: &Path, text: &str) -> Result<(), ConfigError> {
        let size = self.text.size;
        require_finite(path, text, "text", "size", size)?;
        if size <= 0.0 {
            return Err(key_error(
                path,
                text,
                "text",
                "size",
                "text.size must be larger than 0".to_string(),
            ));
        }
        Ok(())
    }

    fn validate_border(&self, path: &Path, text: &str) -> Result<(), ConfigError> {
        require_non_negative(path, text, "border", "width", self.border.width)?;
        require_non_negative(path, text, "border", "focus_width", self.border.focus_width)
    }

    fn validate_radius(&self, path: &Path, text: &str) -> Result<(), ConfigError> {
        for (key, value) in [
            ("panel", self.radius.panel),
            ("control", self.radius.control),
            ("row", self.radius.row),
        ] {
            require_non_negative(path, text, "radius", key, value)?;
        }
        Ok(())
    }

    fn validate_shadow(&self, path: &Path, text: &str) -> Result<(), ConfigError> {
        for (key, value) in [
            ("offset_x", self.shadow.offset_x),
            ("offset_y", self.shadow.offset_y),
            ("spread", self.shadow.spread),
        ] {
            require_finite(path, text, "shadow", key, value)?;
        }
        require_non_negative(path, text, "shadow", "blur", self.shadow.blur)?;
        if self.resolve(&self.shadow.color).is_none() {
            return Err(key_error(
                path,
                text,
                "shadow",
                "color",
                format!(
                    "shadow.color is not a hex colour or palette reference: {}",
                    self.shadow.color
                ),
            ));
        }
        Ok(())
    }

    fn group(&self, name: &str) -> Option<&BTreeMap<String, String>> {
        match name {
            "region" => Some(&self.region),
            "row" => Some(&self.row),
            "icon" => Some(&self.icon),
            _ => None,
        }
    }

    /// Resolve a token value to a hex colour.
    pub fn resolve<'a>(&'a self, value: &'a str) -> Option<&'a str> {
        if is_hex(value) {
            return Some(value);
        }
        let name = value.strip_prefix("palette.")?;
        self.palette.get(name).map(String::as_str)
    }

    /// Resolve a token by its group and name, for example `row`, `cursor_bg`.
    pub fn color(&self, group: &str, name: &str) -> Option<&str> {
        self.resolve(self.group(group)?.get(name)?)
    }
}

/// True for `#rgb`, `#rrggbb`, or `#rrggbbaa`.
fn is_hex(value: &str) -> bool {
    let Some(digits) = value.strip_prefix('#') else {
        return false;
    };
    matches!(digits.len(), 3 | 6 | 8) && digits.chars().all(|c| c.is_ascii_hexdigit())
}

/// Build an error for one key and point it at the key line when found.
fn key_error(path: &Path, text: &str, section: &str, key: &str, message: String) -> ConfigError {
    ConfigError::new(path.to_path_buf(), line_of_key(text, section, key), message)
}

/// Reject a number that is `nan` or `inf`.
fn require_finite(
    path: &Path,
    text: &str,
    section: &str,
    key: &str,
    value: f32,
) -> Result<(), ConfigError> {
    if value.is_finite() {
        return Ok(());
    }
    Err(key_error(
        path,
        text,
        section,
        key,
        format!("{section}.{key} must be a finite number: {value}"),
    ))
}

/// Reject a number that is negative.
fn require_non_negative(
    path: &Path,
    text: &str,
    section: &str,
    key: &str,
    value: f32,
) -> Result<(), ConfigError> {
    require_finite(path, text, section, key, value)?;
    if value < 0.0 {
        return Err(key_error(
            path,
            text,
            section,
            key,
            format!("{section}.{key} must be zero or larger: {value}"),
        ));
    }
    Ok(())
}

/// The one-based line of `key` in `section` (D-248, N-50).
///
/// The scan runs once over the text. A table header sets the current section,
/// and a key line starts with the key name followed by `=`.
fn line_of_key(text: &str, section: &str, key: &str) -> Option<usize> {
    let mut current = "";
    for (index, line) in text.lines().enumerate() {
        let trimmed = line.trim();
        if let Some(header) = trimmed.strip_prefix('[') {
            current = header
                .split_once(']')
                .map_or(header, |(name, _)| name)
                .trim();
            continue;
        }
        if current == section && starts_key(trimmed, key) {
            return Some(index + 1);
        }
        if current.is_empty() && starts_root_section_key(trimmed, section, key) {
            return Some(index + 1);
        }
    }
    None
}

/// True when the line starts with `key` and then `=`.
fn starts_key(line: &str, key: &str) -> bool {
    line.strip_prefix(key)
        .map(|rest| rest.trim_start().starts_with('='))
        .unwrap_or(false)
}

/// True for a root dotted key or an inline table that holds `section.key`.
fn starts_root_section_key(line: &str, section: &str, key: &str) -> bool {
    let Some(rest) = line.strip_prefix(section) else {
        return false;
    };
    if let Some(rest) = rest.strip_prefix('.') {
        return starts_key(rest.trim_start(), key);
    }
    let Some(value) = rest.trim_start().strip_prefix('=') else {
        return false;
    };
    let Some(body) = value.trim_start().strip_prefix('{') else {
        return false;
    };
    body.split(',').any(|field| starts_key(field.trim(), key))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_theme_resolves_every_token() {
        let path = Path::new("/tmp/theme.toml");
        let theme = Theme::from_text(path, defaults::THEME_TEXT).unwrap();
        assert_eq!(theme.color("row", "cursor_bg"), Some("#382f24"));
        assert_eq!(theme.color("icon", "broken"), Some("#e06c75"));
        assert_eq!(theme.color("region", "status_bg"), Some("#0f1115"));
        // The preview looks like the sidebar, and the left border marks it
        // (R-1).
        assert_eq!(
            theme.color("region", "preview_bg"),
            theme.color("region", "sidebar_bg")
        );
    }

    #[test]
    fn an_old_theme_file_with_the_preview_key_loads() {
        let text = "[palette]\nbg = \"#14161a\"\nsidebar = \"#0f1115\"\n\n[region]\nsidebar_bg = \"palette.sidebar\"\npane_bg = \"palette.bg\"\npreview_bg = \"palette.sidebar\"\nborder = \"palette.sidebar\"\n";
        let theme = Theme::from_text(Path::new("/tmp/theme.toml"), text).unwrap();
        assert_eq!(theme.color("region", "preview_bg"), Some("#0f1115"));
        assert_eq!(theme.color("region", "status_bg"), None);
    }

    #[test]
    fn a_dangling_reference_fails() {
        let text = "[palette]\nbg = \"#000000\"\n\n[row]\nname = \"palette.missing\"\n";
        let error = Theme::from_text(Path::new("/tmp/theme.toml"), text).unwrap_err();
        assert!(
            error.message.contains("palette.missing"),
            "{}",
            error.message
        );
    }

    #[test]
    fn a_bad_colour_fails() {
        let text = "[palette]\nbg = \"black\"\n";
        assert!(Theme::from_text(Path::new("/tmp/theme.toml"), text).is_err());
        assert!(is_hex("#abc") && is_hex("#aabbcc"));
        assert!(!is_hex("#abcd"));
    }

    #[test]
    fn an_old_theme_text_keeps_the_new_defaults() {
        let text = "[palette]\nbg = \"#14161a\"\n\n[region]\nsidebar_bg = \"palette.bg\"\npreview_bg = \"palette.bg\"\n";
        let theme = Theme::from_text(Path::new("/tmp/theme.toml"), text).unwrap();
        assert_eq!(
            theme.border,
            BorderTokens {
                width: 1.0,
                focus_width: 2.0,
            }
        );
        assert_eq!(
            theme.radius,
            RadiusTokens {
                panel: 0.0,
                control: 0.0,
                row: 0.0,
            }
        );
        assert_eq!(
            theme.shadow,
            ShadowTokens {
                color: "#00000000".to_string(),
                offset_x: 0.0,
                offset_y: 0.0,
                blur: 0.0,
                spread: 0.0,
            }
        );
    }

    #[test]
    fn the_new_sections_parse_their_values() {
        let text = "[palette]\nbg = \"#14161a\"\ntransparent = \"#00000000\"\n\n[border]\nwidth = 0.0\nfocus_width = 3.0\n\n[radius]\npanel = 8.0\ncontrol = 4.0\nrow = 2.0\n\n[shadow]\ncolor = \"palette.transparent\"\noffset_x = 1.0\noffset_y = -2.0\nblur = 6.0\nspread = 1.0\n";
        let theme = Theme::from_text(Path::new("/tmp/theme.toml"), text).unwrap();
        assert_eq!(theme.border.width, 0.0);
        assert_eq!(theme.border.focus_width, 3.0);
        assert_eq!(theme.radius.panel, 8.0);
        assert_eq!(theme.radius.control, 4.0);
        assert_eq!(theme.radius.row, 2.0);
        assert_eq!(theme.shadow.color, "palette.transparent");
        assert_eq!(theme.shadow.offset_x, 1.0);
        assert_eq!(theme.shadow.offset_y, -2.0);
        assert_eq!(theme.shadow.blur, 6.0);
        assert_eq!(theme.shadow.spread, 1.0);
    }

    #[test]
    fn alpha_hex_colours_are_valid() {
        assert!(is_hex("#aabbccdd"));
        assert!(is_hex("#00000000"));
        assert!(!is_hex("#abcd"));
        let text = "[palette]\nbg = \"#14161aff\"\nclear = \"#00000000\"\n\n[shadow]\ncolor = \"#00000080\"\n";
        let theme = Theme::from_text(Path::new("/tmp/theme.toml"), text).unwrap();
        assert_eq!(
            theme.palette.get("clear").map(String::as_str),
            Some("#00000000")
        );
        assert_eq!(theme.shadow.color, "#00000080");
        assert_eq!(theme.resolve(&theme.shadow.color), Some("#00000080"));
    }

    #[test]
    fn a_bad_alpha_colour_reports_its_line() {
        let text = "[palette]\nbg = \"#14161aff\"\nbad = \"#abcd\"\n";
        let error = Theme::from_text(Path::new("/tmp/theme.toml"), text).unwrap_err();
        assert_eq!(error.line, Some(3));
        assert!(error.message.contains("palette.bad"), "{}", error.message);
        assert!(error.message.contains("#abcd"), "{}", error.message);
    }

    #[test]
    fn a_negative_size_reports_its_line() {
        let cases = [
            ("[text]\nsize = -1.0\n", 2, "text.size"),
            ("[border]\nwidth = -1.0\n", 2, "border.width"),
            ("[border]\nfocus_width = -1.0\n", 2, "border.focus_width"),
            ("[radius]\npanel = -1.0\n", 2, "radius.panel"),
            ("[radius]\ncontrol = -1.0\n", 2, "radius.control"),
            ("[radius]\nrow = -1.0\n", 2, "radius.row"),
            ("[shadow]\nblur = -1.0\n", 2, "shadow.blur"),
        ];
        for (text, line, key) in cases {
            let error = Theme::from_text(Path::new("/tmp/theme.toml"), text).unwrap_err();
            assert_eq!(error.line, Some(line), "{key}: {}", error.message);
            assert!(error.message.contains(key), "{key}: {}", error.message);
        }
    }

    #[test]
    fn a_non_finite_number_reports_its_line() {
        let cases = [
            ("[text]\nsize = nan\n", 2, "text.size"),
            ("[text]\nsize = inf\n", 2, "text.size"),
            ("[border]\nwidth = nan\n", 2, "border.width"),
            ("[border]\nfocus_width = inf\n", 2, "border.focus_width"),
            ("[radius]\npanel = nan\n", 2, "radius.panel"),
            ("[radius]\ncontrol = inf\n", 2, "radius.control"),
            ("[radius]\nrow = nan\n", 2, "radius.row"),
            ("[shadow]\noffset_x = inf\n", 2, "shadow.offset_x"),
            ("[shadow]\noffset_y = nan\n", 2, "shadow.offset_y"),
            ("[shadow]\nblur = inf\n", 2, "shadow.blur"),
            ("[shadow]\nspread = nan\n", 2, "shadow.spread"),
        ];
        for (text, line, key) in cases {
            let error = Theme::from_text(Path::new("/tmp/theme.toml"), text).unwrap_err();
            assert_eq!(error.line, Some(line), "{key}: {}", error.message);
            assert!(error.message.contains(key), "{key}: {}", error.message);
        }
    }

    #[test]
    fn a_shadow_palette_reference_resolves() {
        let text = "[palette]\nclear = \"#00000000\"\n\n[shadow]\ncolor = \"palette.clear\"\n";
        let theme = Theme::from_text(Path::new("/tmp/theme.toml"), text).unwrap();
        assert_eq!(theme.shadow.color, "palette.clear");
        assert_eq!(theme.resolve(&theme.shadow.color), Some("#00000000"));
    }

    #[test]
    fn a_dangling_shadow_reference_reports_its_line() {
        let text = "[palette]\nbg = \"#000000\"\n\n[shadow]\ncolor = \"palette.missing\"\n";
        let error = Theme::from_text(Path::new("/tmp/theme.toml"), text).unwrap_err();
        assert_eq!(error.line, Some(5));
        assert!(error.message.contains("shadow.color"), "{}", error.message);
        assert!(
            error.message.contains("palette.missing"),
            "{}",
            error.message
        );
    }

    #[test]
    fn every_semantic_error_reports_its_line() {
        let cases = [
            ("[palette]\nbg = \"black\"\n", 2, "palette.bg"),
            ("[row]\nname = \"palette.missing\"\n", 2, "row.name"),
            ("[text]\nsize = 0.0\n", 2, "text.size"),
            ("[border]\nwidth = -1.0\n", 2, "border.width"),
            ("[radius]\npanel = -1.0\n", 2, "radius.panel"),
            ("[shadow]\ncolor = \"black\"\n", 2, "shadow.color"),
            ("[shadow]\nblur = -1.0\n", 2, "shadow.blur"),
        ];
        for (text, line, key) in cases {
            let error = Theme::from_text(Path::new("/tmp/theme.toml"), text).unwrap_err();
            assert_eq!(error.line, Some(line), "{key}: {}", error.message);
            assert!(error.message.contains(key), "{key}: {}", error.message);
        }
    }

    #[test]
    fn a_line_lookup_follows_the_section() {
        let text = "[palette]\ncolor = \"#000000\"\n\n[border]\nwidth = 1.0\n\n[shadow]\ncolor = \"black\"\n";
        let error = Theme::from_text(Path::new("/tmp/theme.toml"), text).unwrap_err();
        assert_eq!(error.line, Some(8));
        assert!(error.message.contains("shadow.color"), "{}", error.message);
    }

    #[test]
    fn a_palette_with_five_thousand_entries_loads() {
        let mut text = String::from("[palette]\n");
        for index in 0..5_000 {
            text.push_str(&format!("c{index} = \"#{index:06x}\"\n"));
        }
        let theme = Theme::from_text(Path::new("/tmp/theme.toml"), &text).unwrap();
        assert_eq!(theme.palette.len(), 5_000);
        assert_eq!(
            theme.palette.get("c4999").map(String::as_str),
            Some("#001387")
        );
    }
}
