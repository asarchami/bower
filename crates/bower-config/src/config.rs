//! The schema of `config.toml` (design section 3.6).

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::defaults;
use crate::error::ConfigError;

/// `config.toml` (design section 3.6).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    /// The `[general]` table.
    pub general: General,
    /// The `[preview]` table.
    pub preview: Preview,
    /// The `[elevation]` table.
    pub elevation: Elevation,
    /// The `[operations]` table.
    pub operations: Operations,
    /// The `[session]` table.
    pub session: Session,
    /// The `[terminal]` table.
    pub terminal: Terminal,
    /// The `[shell]` table.
    pub shell: Shell,
    /// The `[search]` table.
    pub search: Search,
    /// The `[archive]` table.
    pub archive: Archive,
    /// The `[favorites]` table (R-154, R-156, R-168, D-164).
    ///
    /// The data file holds the live rows (D-145). The config loader accepts
    /// an old table without error. The prompt settings stay live.
    pub favorites: Favorites,
    /// The `[opener]` table.
    pub opener: Opener,
}

/// The active built-in theme preset (R-7).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ThemeMode {
    /// The built-in Dark preset.
    #[default]
    Dark,
    /// The built-in Light preset.
    Light,
}

impl ThemeMode {
    /// The spelling that `config.toml` holds.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Dark => "dark",
            Self::Light => "light",
        }
    }
}

/// The sort key names that the config file holds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SortName {
    /// The item name.
    #[default]
    Name,
    /// The item size.
    Size,
    /// The modification time.
    Mtime,
    /// The file extension.
    Ext,
}

/// The row columns (R-35).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LineMode {
    /// The item name.
    #[default]
    Name,
    /// The permission bits.
    Permissions,
    /// The item size.
    Size,
    /// The modification time.
    Time,
    /// All columns: permissions, size, and modification time (A-5).
    All,
}

/// One toggleable `Details` column (R-3). Every `Details` view shows `Name`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DetailsColumn {
    /// The item size.
    Size,
    /// The modification time.
    Modified,
    /// The permission bits.
    Permissions,
    /// The owner name.
    Owner,
    /// The group name.
    Group,
    /// The item type.
    Type,
}

/// The confirm rule for `file:delete` (R-27).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ConfirmDelete {
    /// Confirm each delete.
    #[default]
    Always,
    /// Confirm a large delete.
    Big,
    /// Confirm no delete.
    Never,
}

/// The engine of `find:recursive` (D-30).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SearchEngine {
    /// Select the engine from the available tools.
    #[default]
    Auto,
    /// Use `fd`.
    Fd,
    /// Use `rg`.
    Rg,
    /// Use the built-in walk.
    Walk,
}

/// The `[general]` table (design section 3.6).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct General {
    /// Show hidden entries.
    pub show_hidden: bool,
    /// The active theme preset (R-7).
    pub theme: ThemeMode,
    /// An old hover preview key. It loads and does nothing (C-18, D-129).
    pub preview_delay: u64,
    /// The sort key.
    pub sort: SortName,
    /// Reverse the sort order.
    pub reverse: bool,
    /// Put directories before files (R-3, A-1).
    pub dirs_first: bool,
    /// Compare digit runs by numeric value (R-3, A-1).
    pub natural_sort: bool,
    /// Compare names without letter case (R-3, A-1).
    pub case_insensitive: bool,
    /// The sidebar and main shares of the window.
    #[serde(deserialize_with = "deserialize_ratio")]
    pub ratio: Vec<f32>,
    /// The row column mode.
    pub linemode: LineMode,
    /// The enabled `Details` columns (R-3, A-4).
    pub details_columns: Vec<DetailsColumn>,
    /// True when the tab bar hides with one tab (R-10, A-2).
    pub auto_hide_single_tab: bool,
    /// Follow symbolic links.
    pub follow_symlinks: bool,
    /// The delete confirm rule.
    pub confirm_delete: ConfirmDelete,
    /// The chord hint delay in milliseconds.
    pub hint_delay: u64,
    /// The chord leader key.
    pub leader: String,
}

impl Default for General {
    fn default() -> Self {
        Self {
            show_hidden: false,
            theme: ThemeMode::Dark,
            preview_delay: 120,
            sort: SortName::Name,
            reverse: false,
            dirs_first: true,
            natural_sort: true,
            case_insensitive: true,
            ratio: default_ratio(),
            linemode: LineMode::Name,
            details_columns: vec![DetailsColumn::Size, DetailsColumn::Modified],
            auto_hide_single_tab: false,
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
    /// The overlay preview program.
    pub program: String,
    /// True when the overlay preview is available.
    pub enabled: bool,
    /// The arguments that the program receives.
    pub overlay_args: Vec<String>,
    /// The largest archive that the preview reads.
    pub archive_max_bytes: u64,
    /// An old panel key. It loads and does nothing (C-18).
    pub collapsed: bool,
    /// An old panel key. It loads and does nothing (C-18).
    pub width: f32,
    /// An old panel key. It loads and does nothing (C-18).
    pub scroll_step: u32,
    /// An old panel key. It loads and does nothing (C-18).
    pub text_max_bytes: u64,
    /// An old panel key. It loads and does nothing (C-18).
    pub text_max_lines: u32,
    /// An old panel key. It loads and does nothing (C-18).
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
    /// Enable the `pkexec` elevation.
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
    /// The largest count of records in the undo journal.
    pub undo_limit: usize,
    /// The largest age of a record in the undo journal, in days.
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

/// The `[session]` table (R-44).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Session {
    /// True when the app restores the last session.
    pub restore: bool,
}

impl Default for Session {
    fn default() -> Self {
        Self { restore: true }
    }
}

/// The `[terminal]` table (R-37).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Terminal {
    /// The command that `app:terminal` starts.
    ///
    /// An empty value or `"auto"` resolves `$TERMINAL` and then a known
    /// Wayland terminal on `PATH` (R-8).
    pub command: String,
}

/// The `[shell]` table (R-37).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Shell {
    /// The command that `app:shell` runs.
    pub command: String,
}

impl Default for Shell {
    fn default() -> Self {
        Self {
            command: "$SHELL -l".to_string(),
        }
    }
}

/// The `[search]` table (R-34).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Search {
    /// The engine of `find:recursive`.
    pub recursive_engine: SearchEngine,
    /// The largest depth of a recursive search.
    pub max_depth: u32,
    /// True when the idle timer starts one warm scan (R-217, D-211).
    pub prewarm: bool,
    /// True when the idle timer starts a warm scan at `/` (R-217, A-95).
    pub prewarm_root: bool,
}

impl Default for Search {
    fn default() -> Self {
        Self {
            recursive_engine: SearchEngine::Auto,
            max_depth: 8,
            prewarm: true,
            prewarm_root: false,
        }
    }
}

/// The `[archive]` table (R-38).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Archive {
    /// True when an archive extracts beside the archive file.
    pub extract_beside: bool,
}

impl Default for Archive {
    fn default() -> Self {
        Self {
            extract_beside: true,
        }
    }
}

/// The `[favorites]` table (R-7, R-154, R-156, R-168, D-164).
///
/// The default rows serve the first-boot migration when the data file is
/// absent. The shipped default config holds no favorite rows (R-153).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Favorites {
    /// The favorite rows.
    pub items: Vec<Favorite>,
    /// True when a folder add asks for a name (R-168, D-164).
    pub prompt_add_dir: bool,
    /// True when a file add asks for a name (R-168, D-164).
    pub prompt_add_file: bool,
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
            prompt_add_dir: false,
            prompt_add_file: false,
        }
    }
}

/// One favorite row of the legacy `config.toml` table.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Favorite {
    /// The display name of the row.
    pub name: String,
    /// The path of the row.
    pub path: String,
}

/// The `[opener]` table (R-36).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Opener {
    /// The opener rules.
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
    /// The MIME type that the rule matches.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mime: Option<String>,
    /// The file suffix that the rule matches.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suffix: Option<String>,
    /// The command template that the rule runs.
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
        let text = crate::read_or_default(path, defaults::CONFIG_TEXT)?;
        Self::from_text(path, &text)
    }

    /// Read one config text and reject a value that breaks the schema.
    pub fn from_text(path: &Path, text: &str) -> Result<Self, ConfigError> {
        let value: Self = crate::parse_toml(path, text)?;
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

/// Set `general.theme` in one `config.toml` text.
///
/// The edit uses `toml_edit` and keeps every other key, comment, and line
/// break. It creates `[general]` when the table is absent (A-6).
pub fn update_general_theme_text(text: &str, mode: ThemeMode) -> Result<String, ConfigError> {
    let mut doc: toml_edit::DocumentMut = text.parse().map_err(|error| {
        ConfigError::new(
            PathBuf::from(defaults::CONFIG_FILE),
            None,
            format!("cannot parse config.toml: {error}"),
        )
    })?;
    let value_text = mode.as_str();
    if let Some(item) = doc.get_mut("general") {
        let Some(table) = item.as_table_like_mut() else {
            return Err(ConfigError::new(
                PathBuf::from(defaults::CONFIG_FILE),
                None,
                "general must be a table".to_string(),
            ));
        };
        if let Some(existing) = table.get_mut("theme") {
            let decor = existing.as_value().map(|value| value.decor().clone());
            let mut value = toml_edit::Value::from(value_text);
            if let Some(decor) = decor {
                *value.decor_mut() = decor;
            }
            *existing = toml_edit::Item::Value(value);
        } else {
            table.insert("theme", toml_edit::value(value_text));
        }
    } else {
        let mut table = toml_edit::Table::new();
        table.insert("theme", toml_edit::value(value_text));
        doc.as_table_mut()
            .insert("general", toml_edit::Item::Table(table));
    }
    Ok(doc.to_string())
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
    fn details_columns_parse_all_variants() {
        let columns = [
            ("size", DetailsColumn::Size),
            ("modified", DetailsColumn::Modified),
            ("permissions", DetailsColumn::Permissions),
            ("owner", DetailsColumn::Owner),
            ("group", DetailsColumn::Group),
            ("type", DetailsColumn::Type),
        ];
        for (text, column) in columns {
            let config = format!("[general]\ndetails_columns = [\"{text}\"]\n");
            let parsed = Config::from_text(&tmp("config.toml"), &config).unwrap();
            assert_eq!(parsed.general.details_columns, vec![column]);
        }
    }

    #[test]
    fn details_columns_reject_unknown_values() {
        let text = "[general]\ndetails_columns = [\"name\"]\n";
        assert!(Config::from_text(&tmp("config.toml"), text).is_err());
    }

    #[test]
    fn details_columns_defaults_are_set() {
        let config = Config::default();
        assert_eq!(
            config.general.details_columns,
            vec![DetailsColumn::Size, DetailsColumn::Modified]
        );
        assert!(!config.general.auto_hide_single_tab);
    }

    #[test]
    fn auto_hide_single_tab_parses_and_round_trips() {
        let text = "[general]\nauto_hide_single_tab = true\n";
        let parsed = Config::from_text(&tmp("config.toml"), text).unwrap();
        assert!(parsed.general.auto_hide_single_tab);
        let serialized = toml::to_string(&parsed).unwrap();
        let round_tripped = Config::from_text(&tmp("config.toml"), &serialized).unwrap();
        assert_eq!(round_tripped, parsed);
    }

    #[test]
    fn linemode_all_parses_and_round_trips() {
        let text = "[general]\nlinemode = \"all\"\n";
        let parsed = Config::from_text(&tmp("config.toml"), text).unwrap();
        assert_eq!(parsed.general.linemode, LineMode::All);
        let serialized = toml::to_string(&parsed).unwrap();
        let round_tripped = Config::from_text(&tmp("config.toml"), &serialized).unwrap();
        assert_eq!(round_tripped, parsed);
    }

    #[test]
    fn the_sort_flags_default_to_true_and_parse() {
        let config = Config::default();
        assert!(config.general.dirs_first);
        assert!(config.general.natural_sort);
        assert!(config.general.case_insensitive);
        let text =
            "[general]\ndirs_first = false\nnatural_sort = false\ncase_insensitive = false\n";
        let parsed = Config::from_text(&tmp("config.toml"), text).unwrap();
        assert!(!parsed.general.dirs_first);
        assert!(!parsed.general.natural_sort);
        assert!(!parsed.general.case_insensitive);
        let serialized = toml::to_string(&config).unwrap();
        let round_tripped = Config::from_text(&tmp("config.toml"), &serialized).unwrap();
        assert_eq!(round_tripped, config);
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
    fn the_default_search_keys_are_set() {
        let config = Config::default();
        assert_eq!(config.search.recursive_engine, SearchEngine::Auto);
        assert_eq!(config.search.max_depth, 8);
        assert!(config.search.prewarm);
        assert!(!config.search.prewarm_root);
    }

    #[test]
    fn search_prewarm_keys_load_from_text() {
        let text = "[search]\nprewarm = false\nprewarm_root = true\n";
        let parsed = Config::from_text(&tmp("config.toml"), text).unwrap();
        assert!(!parsed.search.prewarm);
        assert!(parsed.search.prewarm_root);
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
    fn an_old_favorites_table_still_loads() {
        let text = "[favorites]\nitems = [\n  { name = \"Notes\", path = \"/notes\" },\n  { name = \"Work\", path = \"/work\" },\n]\n";
        let parsed = Config::from_text(&tmp("config.toml"), text).unwrap();
        assert_eq!(parsed.favorites.items.len(), 2);
        assert_eq!(parsed.favorites.items[0].name, "Notes");
        assert_eq!(parsed.favorites.items[0].path, "/notes");
        assert_eq!(parsed.favorites.items[1].name, "Work");
        assert_eq!(parsed.favorites.items[1].path, "/work");
        assert!(!parsed.favorites.prompt_add_dir);
        assert!(!parsed.favorites.prompt_add_file);
    }

    #[test]
    fn favorites_prompt_keys_load_from_text() {
        let text = "[favorites]\nprompt_add_dir = true\nprompt_add_file = true\n";
        let parsed = Config::from_text(&tmp("config.toml"), text).unwrap();
        assert!(parsed.favorites.prompt_add_dir);
        assert!(parsed.favorites.prompt_add_file);
    }

    #[test]
    fn default_favorites_prompt_keys_are_false() {
        let config = Config::default();
        assert!(!config.favorites.prompt_add_dir);
        assert!(!config.favorites.prompt_add_file);
    }

    #[test]
    fn an_unknown_key_fails() {
        let text = "[general]\nshwo_hidden = true\n";
        assert!(Config::from_text(&tmp("config.toml"), text).is_err());
    }

    #[test]
    fn the_default_theme_mode_is_dark() {
        assert_eq!(Config::default().general.theme, ThemeMode::Dark);
        assert_eq!(ThemeMode::Dark.as_str(), "dark");
        assert_eq!(ThemeMode::Light.as_str(), "light");
    }

    #[test]
    fn general_theme_parses_both_modes() {
        for (text, mode) in [("dark", ThemeMode::Dark), ("light", ThemeMode::Light)] {
            let config = format!("[general]\ntheme = \"{text}\"\n");
            let parsed = Config::from_text(&tmp("config.toml"), &config).unwrap();
            assert_eq!(parsed.general.theme, mode);
        }
        let bad = "[general]\ntheme = \"auto\"\n";
        assert!(Config::from_text(&tmp("config.toml"), bad).is_err());
    }

    #[test]
    fn updating_general_theme_keeps_comments_and_keys() {
        let text = "# top comment\n[general]\nshow_hidden = true\n# the theme comment\ntheme = \"dark\" # inline comment\n\n# preview comment\n[preview]\nprogram = \"my-preview\"\n";
        let updated = update_general_theme_text(text, ThemeMode::Light).unwrap();
        assert!(updated.contains("# top comment"));
        assert!(updated.contains("show_hidden = true"));
        assert!(updated.contains("# the theme comment"));
        assert!(updated.contains("theme = \"light\" # inline comment"));
        assert!(updated.contains("# preview comment"));
        assert!(updated.contains("program = \"my-preview\""));
        let parsed = Config::from_text(&tmp("config.toml"), &updated).unwrap();
        assert_eq!(parsed.general.theme, ThemeMode::Light);
        assert!(parsed.general.show_hidden);
        assert_eq!(parsed.preview.program, "my-preview");
    }

    #[test]
    fn updating_general_theme_adds_a_missing_key_and_table() {
        let text = "[general]\nshow_hidden = true\n";
        let updated = update_general_theme_text(text, ThemeMode::Light).unwrap();
        assert!(updated.contains("show_hidden = true"));
        let parsed = Config::from_text(&tmp("config.toml"), &updated).unwrap();
        assert_eq!(parsed.general.theme, ThemeMode::Light);

        let text = "# keep me\n[preview]\nprogram = \"oxeye\"\n";
        let updated = update_general_theme_text(text, ThemeMode::Dark).unwrap();
        assert!(updated.contains("# keep me"));
        assert!(updated.contains("[general]"));
        let parsed = Config::from_text(&tmp("config.toml"), &updated).unwrap();
        assert_eq!(parsed.general.theme, ThemeMode::Dark);
        assert_eq!(parsed.preview.program, "oxeye");

        let updated = update_general_theme_text("", ThemeMode::Light).unwrap();
        let parsed = Config::from_text(&tmp("config.toml"), &updated).unwrap();
        assert_eq!(parsed.general.theme, ThemeMode::Light);
    }

    #[test]
    fn updating_general_theme_rejects_bad_text() {
        assert!(update_general_theme_text("[general\n", ThemeMode::Light).is_err());
        assert!(update_general_theme_text("general = 1\n", ThemeMode::Light).is_err());
    }

    #[test]
    fn updating_the_default_config_keeps_every_other_line() {
        let updated = update_general_theme_text(defaults::CONFIG_TEXT, ThemeMode::Light).unwrap();
        let original_lines: Vec<&str> = defaults::CONFIG_TEXT.lines().collect();
        let updated_lines: Vec<&str> = updated.lines().collect();
        assert_eq!(original_lines.len(), updated_lines.len());
        for (before, after) in original_lines.iter().zip(&updated_lines) {
            if before.trim_start().starts_with("theme") {
                assert!(after.contains("\"light\""), "{after}");
                assert!(after.contains("# dark | light"), "{after}");
            } else {
                assert_eq!(before, after);
            }
        }
        let parsed = Config::from_text(&tmp("config.toml"), &updated).unwrap();
        assert_eq!(parsed.general.theme, ThemeMode::Light);
        assert_eq!(parsed.preview, Config::default().preview);
    }
}
