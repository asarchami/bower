//! The three config files and their defaults (design sections 3.6 and 3.8).
//!
//! This crate owns the schema, the defaults, the validation, and the file
//! write. A view reads the value and holds no copy.

#![allow(clippy::disallowed_methods)]

pub mod config;
pub mod defaults;
pub mod error;
pub mod favorites;
pub mod keymap;
pub mod keymap_edit;
pub mod reload;
pub mod servers;
pub mod sidebar;
pub mod theme;

pub use config::{
    Config, ConfirmDelete, DetailsColumn, LineMode, SearchEngine, SortName, ThemeMode,
    update_general_theme_text,
};
pub use error::ConfigError;
pub use favorites::{
    FavoriteRow, FavoritesData, favorites_text, parse_favorites, parse_rows, rows_text,
};
pub use keymap::Keymap;
pub use keymap_edit::{BindingRow, read_bindings, write_bindings};
pub use servers::{ServerRow, add_server, parse_servers, remove_server, servers_text};
pub use sidebar::{SidebarPersist, parse_sidebar, sidebar_text};
pub use theme::{
    IconOverrides, MainTheme, MetricsOverrides, OverlayTheme, PaletteOverrides, SectionStyle,
    ShadowOverrides, SidebarTheme, Theme, TypographyOverrides,
};

use std::path::Path;

use serde::de::DeserializeOwned;

/// Read one config file, or return its default text when the file is missing.
pub(crate) fn read_or_default(path: &Path, default_text: &str) -> Result<String, ConfigError> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(text),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(default_text.to_string()),
        Err(error) => Err(ConfigError::new(
            path.to_path_buf(),
            None,
            format!("cannot read the file: {error}"),
        )),
    }
}

/// Parse one config file text and keep the file path and line in any error.
pub(crate) fn parse_toml<T: DeserializeOwned>(path: &Path, text: &str) -> Result<T, ConfigError> {
    toml::from_str(text).map_err(|error| ConfigError::from_toml(path, text, &error))
}

/// The three config files after a read.
#[derive(Clone, Debug)]
pub struct Loaded {
    /// The parsed `config.toml` value.
    pub config: Config,
    /// The parsed `keymap.toml` value.
    pub keymap: Keymap,
    /// The parsed `theme.toml` value.
    pub theme: Theme,
}

/// Read the three files from one directory.
///
/// A missing file starts from the built-in default and is not written here.
pub fn load_dir(dir: &Path) -> Result<Loaded, ConfigError> {
    let config = Config::from_path(&dir.join(defaults::CONFIG_FILE))?;
    let keymap = Keymap::from_path(&dir.join(defaults::KEYMAP_FILE))?;
    let mut theme = Theme::from_path(&dir.join(defaults::THEME_FILE))?;
    theme.mode = config.general.theme;
    Ok(Loaded {
        config,
        keymap,
        theme,
    })
}

/// Write the default text of a missing file. An existing file is untouched
/// (R-46).
///
/// Returns the paths that this call wrote.
pub fn write_defaults(dir: &Path) -> Result<Vec<std::path::PathBuf>, ConfigError> {
    std::fs::create_dir_all(dir).map_err(|error| {
        ConfigError::new(
            dir.to_path_buf(),
            None,
            format!("cannot make the directory: {error}"),
        )
    })?;
    let mut written = Vec::new();
    for (name, text) in defaults::all() {
        let path = dir.join(name);
        if path.exists() {
            continue;
        }
        std::fs::write(&path, text).map_err(|error| {
            ConfigError::new(
                path.clone(),
                None,
                format!("cannot write the file: {error}"),
            )
        })?;
        written.push(path);
    }
    Ok(written)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn load_dir_sets_the_theme_mode_from_general_theme() {
        let dir = tempfile::tempdir().expect("a temp directory");
        write_defaults(dir.path()).expect("the default files");
        let config_path = dir.path().join(defaults::CONFIG_FILE);
        let text = std::fs::read_to_string(&config_path).expect("the config text");
        let text = update_general_theme_text(&text, ThemeMode::Light).expect("the theme update");
        std::fs::write(&config_path, text).expect("the config write");

        let loaded = load_dir(dir.path()).expect("the config files load");
        assert_eq!(loaded.config.general.theme, ThemeMode::Light);
        assert_eq!(loaded.theme.mode, ThemeMode::Light);
    }
}
