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
        value.validate(path)?;
        Ok(value)
    }

    /// Reject a bad colour and a dangling palette reference.
    pub fn validate(&self, path: &Path) -> Result<(), ConfigError> {
        self.validate_palette(path)?;
        self.validate_groups(path)?;
        self.validate_text(path)
    }

    fn validate_palette(&self, path: &Path) -> Result<(), ConfigError> {
        for (name, value) in &self.palette {
            if !is_hex(value) {
                return Err(ConfigError::new(
                    path.to_path_buf(),
                    None,
                    format!("palette.{name} is not a hex colour: {value}"),
                ));
            }
        }
        Ok(())
    }

    fn validate_groups(&self, path: &Path) -> Result<(), ConfigError> {
        for group in ["region", "row", "icon"] {
            let Some(values) = self.group(group) else {
                continue;
            };
            for (name, value) in values {
                if self.resolve(value).is_none() {
                    return Err(ConfigError::new(
                        path.to_path_buf(),
                        None,
                        format!("{group}.{name} points at a missing token: {value}"),
                    ));
                }
            }
        }
        Ok(())
    }

    fn validate_text(&self, path: &Path) -> Result<(), ConfigError> {
        if self.text.size <= 0.0 {
            return Err(ConfigError::new(
                path.to_path_buf(),
                None,
                "text.size must be larger than 0",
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

/// True for `#rgb` or `#rrggbb`.
fn is_hex(value: &str) -> bool {
    let Some(digits) = value.strip_prefix('#') else {
        return false;
    };
    matches!(digits.len(), 3 | 6) && digits.chars().all(|c| c.is_ascii_hexdigit())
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
}
