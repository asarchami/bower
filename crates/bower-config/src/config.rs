use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::defaults;
use crate::error::ConfigError;

/// `config.toml` (design section 3.6).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub general: General,
    pub preview: Preview,
    pub elevation: Elevation,
    pub operations: Operations,
    pub session: Session,
    pub terminal: Terminal,
    pub shell: Shell,
    pub search: Search,
    pub archive: Archive,
    pub favorites: Favorites,
    pub opener: Opener,
}

/// The sort key names that the config file holds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SortName {
    #[default]
    Name,
    Size,
    Mtime,
    Ext,
}

/// The row columns (R-35).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LineMode {
    #[default]
    Name,
    Permissions,
    Size,
    Time,
}

/// The confirm rule for `file:delete` (R-27).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ConfirmDelete {
    #[default]
    Always,
    Big,
    Never,
}

/// The engine of `find:recursive` (D-30).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SearchEngine {
    #[default]
    Auto,
    Fd,
    Rg,
    Walk,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct General {
    pub show_hidden: bool,
    /// An old hover preview key. It loads and does nothing (C-18, D-129).
    pub preview_delay: u64,
    pub sort: SortName,
    pub reverse: bool,
    #[serde(deserialize_with = "deserialize_ratio")]
    pub ratio: Vec<f32>,
    pub linemode: LineMode,
    pub follow_symlinks: bool,
    pub confirm_delete: ConfirmDelete,
    pub hint_delay: u64,
    pub leader: String,
}

impl Default for General {
    fn default() -> Self {
        Self {
            show_hidden: false,
            preview_delay: 120,
            sort: SortName::Name,
            reverse: false,
            ratio: default_ratio(),
            linemode: LineMode::Name,
            follow_symlinks: false,
            confirm_delete: ConfirmDelete::Always,
            hint_delay: 300,
            leader: "\\".to_string(),
        }
    }
}

/// The two shares of the window: the sidebar and the main pane.
fn default_ratio() -> Vec<f32> {
    vec![0.18, 0.82]
}

/// Read the shares. Bower has no preview column, so every part after the
/// second part joins the main pane (D-131).
fn deserialize_ratio<'de, D>(deserializer: D) -> Result<Vec<f32>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let mut parts = Vec::<f32>::deserialize(deserializer)?.into_iter();
    let Some(sidebar) = parts.next() else {
        return Ok(Vec::new());
    };
    Ok(vec![sidebar, parts.sum()])
}

/// The overlay preview (R-97, R-100, R-124).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Preview {
    pub program: String,
    pub enabled: bool,
    pub overlay_args: Vec<String>,
    pub archive_max_bytes: u64,
    // The old panel keys load and do nothing (C-18).
    pub collapsed: bool,
    pub width: f32,
    pub scroll_step: u32,
    pub text_max_bytes: u64,
    pub text_max_lines: u32,
    pub image_max_px: u32,
}

impl Default for Preview {
    fn default() -> Self {
        Self {
            program: "oxeye".to_string(),
            enabled: true,
            overlay_args: vec!["--preview".to_string()],
            archive_max_bytes: 268_435_456,
            collapsed: false,
            width: 0.20,
            scroll_step: 3,
            text_max_bytes: 8_388_608,
            text_max_lines: 2_000,
            image_max_px: 4_096,
        }
    }
}

/// The `pkexec` elevation (R-102, R-105).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Elevation {
    pub enabled: bool,
    /// One `pkexec` wait. Zero means no limit.
    pub timeout_seconds: u64,
}

impl Default for Elevation {
    fn default() -> Self {
        Self {
            enabled: true,
            timeout_seconds: 120,
        }
    }
}

/// The undo journal limit (A-23, D-91).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Operations {
    pub undo_limit: usize,
    pub undo_max_age_days: u64,
}

impl Default for Operations {
    fn default() -> Self {
        Self {
            undo_limit: 100,
            undo_max_age_days: 30,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Session {
    pub restore: bool,
}

impl Default for Session {
    fn default() -> Self {
        Self { restore: true }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Terminal {
    pub command: String,
}

impl Default for Terminal {
    fn default() -> Self {
        Self {
            command: "foot".to_string(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Shell {
    pub command: String,
}

impl Default for Shell {
    fn default() -> Self {
        Self {
            command: "$SHELL -l".to_string(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Search {
    pub recursive_engine: SearchEngine,
    pub max_depth: u32,
}

impl Default for Search {
    fn default() -> Self {
        Self {
            recursive_engine: SearchEngine::Auto,
            max_depth: 8,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Archive {
    pub extract_beside: bool,
}

impl Default for Archive {
    fn default() -> Self {
        Self {
            extract_beside: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Favorites {
    pub items: Vec<Favorite>,
}

impl Default for Favorites {
    fn default() -> Self {
        Self {
            items: vec![
                Favorite {
                    name: "Home".to_string(),
                    path: "~".to_string(),
                },
                Favorite {
                    name: "Downloads".to_string(),
                    path: "~/Downloads".to_string(),
                },
            ],
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Favorite {
    pub name: String,
    pub path: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Opener {
    pub rules: Vec<OpenerRule>,
}

impl Default for Opener {
    fn default() -> Self {
        Self {
            rules: vec![
                OpenerRule {
                    mime: Some("inode/directory".to_string()),
                    suffix: None,
                    open: "self".to_string(),
                },
                OpenerRule {
                    mime: None,
                    suffix: Some("rs".to_string()),
                    open: "code {path}".to_string(),
                },
            ],
        }
    }
}

/// One rule of `file:open-with` (R-36). The rule names one matcher.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OpenerRule {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mime: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suffix: Option<String>,
    pub open: String,
}

impl OpenerRule {
    /// True when this rule holds exactly one matcher.
    pub fn is_well_formed(&self) -> bool {
        self.mime.is_some() != self.suffix.is_some()
    }
}

impl Config {
    /// Read one file. A missing file gives the built-in default.
    pub fn from_path(path: &Path) -> Result<Self, ConfigError> {
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                defaults::CONFIG_TEXT.to_string()
            }
            Err(error) => {
                return Err(ConfigError::new(
                    path.to_path_buf(),
                    None,
                    format!("cannot read the file: {error}"),
                ));
            }
        };
        Self::from_text(path, &text)
    }

    pub fn from_text(path: &Path, text: &str) -> Result<Self, ConfigError> {
        let value: Self =
            toml::from_str(text).map_err(|error| ConfigError::from_toml(path, text, &error))?;
        value.validate(path)?;
        Ok(value)
    }

    /// Reject a value that breaks a rule of the schema.
    pub fn validate(&self, path: &Path) -> Result<(), ConfigError> {
        let general = &self.general;
        if general.ratio.len() != 2 {
            return Err(ConfigError::new(
                path.to_path_buf(),
                None,
                format!(
                    "general.ratio must hold two parts, found {}",
                    general.ratio.len()
                ),
            ));
        }
        let sum: f32 = general.ratio.iter().sum();
        if general.ratio.iter().any(|part| *part <= 0.0) || (sum - 1.0).abs() > 0.01 {
            return Err(ConfigError::new(
                path.to_path_buf(),
                None,
                format!("general.ratio must hold two parts that sum to 1, found sum {sum}"),
            ));
        }
        if self.search.max_depth == 0 {
            return Err(ConfigError::new(
                path.to_path_buf(),
                None,
                "search.max_depth must be at least 1",
            ));
        }
        if general.leader.is_empty() {
            return Err(ConfigError::new(
                path.to_path_buf(),
                None,
                "general.leader must hold at least one chord",
            ));
        }
        for (index, rule) in self.opener.rules.iter().enumerate() {
            if !rule.is_well_formed() {
                return Err(ConfigError::new(
                    path.to_path_buf(),
                    None,
                    format!("opener.rules[{index}] needs one of mime or suffix, not both"),
                ));
            }
        }
        Ok(())
    }

    /// The sidebar and main shares of the window.
    pub fn ratio(&self) -> &[f32] {
        &self.general.ratio
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> std::path::PathBuf {
        std::path::Path::new("/tmp").join(name)
    }

    #[test]
    fn the_default_text_parses_to_the_default_value() {
        let parsed = Config::from_text(&tmp("config.toml"), defaults::CONFIG_TEXT).unwrap();
        assert_eq!(parsed, Config::default());
    }

    #[test]
    fn a_bad_ratio_names_the_field() {
        let text = "[general]\nratio = [0.5, 0.5, 0.5]\n";
        let error = Config::from_text(&tmp("config.toml"), text).unwrap_err();
        assert!(error.message.contains("ratio"), "{}", error.message);
    }

    #[test]
    fn an_old_ratio_and_an_old_preview_table_load() {
        let text = "[general]\npreview_delay = 250\nratio = [0.18, 0.62, 0.20]\n\n[preview]\ncollapsed = false\nwidth = 0.20\nscroll_step = 3\ntext_max_bytes = 8388608\ntext_max_lines = 2000\nimage_max_px = 4096\n";
        let parsed = Config::from_text(&tmp("config.toml"), text).unwrap();
        assert_eq!(parsed.general.preview_delay, 250);
        assert_eq!(parsed.ratio().len(), 2);
        assert!((parsed.ratio()[0] - 0.18).abs() < 0.001);
        assert!((parsed.ratio()[1] - 0.82).abs() < 0.001);
        assert_eq!(parsed.preview, Preview::default());
    }

    #[test]
    fn a_missing_ratio_uses_the_default() {
        let text = "[general]\nshow_hidden = true\n";
        let parsed = Config::from_text(&tmp("config.toml"), text).unwrap();
        assert_eq!(parsed.ratio(), &[0.18f32, 0.82][..]);
    }

    #[test]
    fn the_new_preview_elevation_and_operations_keys_load() {
        let text = "[preview]\nprogram = \"my-preview\"\nenabled = false\noverlay_args = [\"-p\"]\narchive_max_bytes = 1024\n\n[elevation]\nenabled = false\ntimeout_seconds = 9\n\n[operations]\nundo_limit = 7\nundo_max_age_days = 2\n";
        let parsed = Config::from_text(&tmp("config.toml"), text).unwrap();
        assert_eq!(parsed.preview.program, "my-preview");
        assert!(!parsed.preview.enabled);
        assert_eq!(parsed.preview.overlay_args, vec!["-p".to_string()]);
        assert_eq!(parsed.preview.archive_max_bytes, 1024);
        assert!(!parsed.elevation.enabled);
        assert_eq!(parsed.elevation.timeout_seconds, 9);
        assert_eq!(parsed.operations.undo_limit, 7);
        assert_eq!(parsed.operations.undo_max_age_days, 2);
    }

    #[test]
    fn the_default_preview_keys_are_set() {
        let config = Config::default();
        assert_eq!(config.preview.program, "oxeye");
        assert!(config.preview.enabled);
        assert_eq!(config.preview.overlay_args, vec!["--preview".to_string()]);
        assert_eq!(config.preview.archive_max_bytes, 268_435_456);
        assert!(config.elevation.enabled);
        assert_eq!(config.elevation.timeout_seconds, 120);
        assert_eq!(config.operations.undo_limit, 100);
        assert_eq!(config.operations.undo_max_age_days, 30);
        assert_eq!(config.ratio(), &[0.18f32, 0.82][..]);
    }

    #[test]
    fn a_rule_needs_one_matcher() {
        let text = "[[opener.rules]]\nmime = \"image/png\"\nsuffix = \"png\"\nopen = \"x\"\n";
        assert!(Config::from_text(&tmp("config.toml"), text).is_err());
        let ok = "[[opener.rules]]\nsuffix = \"rs\"\nopen = \"code {path}\"\n";
        let parsed = Config::from_text(&tmp("config.toml"), ok).unwrap();
        assert_eq!(parsed.opener.rules.len(), 1);
    }

    #[test]
    fn an_unknown_key_fails() {
        let text = "[general]\nshwo_hidden = true\n";
        assert!(Config::from_text(&tmp("config.toml"), text).is_err());
    }
}
