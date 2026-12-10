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
pub mod theme;

pub use config::{Config, ConfirmDelete, LineMode, SearchEngine, SortName};
pub use error::ConfigError;
pub use favorites::{FavoriteRow, add_row, move_row, read_rows, remove_row, rename_row};
pub use keymap::Keymap;
pub use keymap_edit::{BindingRow, read_bindings, write_bindings};
pub use theme::Theme;

use std::path::Path;

/// The three config files after a read.
#[derive(Clone, Debug)]
pub struct Loaded {
    pub config: Config,
    pub keymap: Keymap,
    pub theme: Theme,
}

/// Read the three files from one directory.
///
/// A missing file starts from the built-in default and is not written here.
pub fn load_dir(dir: &Path) -> Result<Loaded, ConfigError> {
    let config = Config::from_path(&dir.join(defaults::CONFIG_FILE))?;
    let keymap = Keymap::from_path(&dir.join(defaults::KEYMAP_FILE))?;
    let theme = Theme::from_path(&dir.join(defaults::THEME_FILE))?;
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
