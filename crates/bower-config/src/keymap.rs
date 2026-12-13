use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::defaults;
use crate::error::ConfigError;

/// `keymap.toml`: one table for each focus section (R-50).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Keymap {
    pub sections: BTreeMap<String, BTreeMap<String, String>>,
}

impl Keymap {
    pub fn from_path(path: &Path) -> Result<Self, ConfigError> {
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                defaults::KEYMAP_TEXT.to_string()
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
        toml::from_str(text).map_err(|error| ConfigError::from_toml(path, text, &error))
    }

    /// The section names in file order.
    pub fn section_names(&self) -> impl Iterator<Item = &String> {
        self.sections.keys()
    }

    /// The chord to command pairs of one section.
    pub fn section(&self, name: &str) -> Option<&BTreeMap<String, String>> {
        self.sections.get(name)
    }

    /// Every chord to command pair with its section.
    pub fn entries(&self) -> impl Iterator<Item = (&str, &str, &str)> {
        self.sections.iter().flat_map(|(section, rows)| {
            rows.iter()
                .map(move |(chord, command)| (section.as_str(), chord.as_str(), command.as_str()))
        })
    }

    pub fn to_text(&self) -> String {
        toml::to_string(self).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_text_holds_the_pane_layer() {
        let keymap = Keymap::from_text(Path::new("/tmp/keymap.toml"), defaults::KEYMAP_TEXT)
            .expect("the shipped keymap");
        let mgr = keymap.section("mgr").expect("the mgr section");
        for (chord, id) in [
            ("p s", "view:split-h"),
            ("p v", "view:split-v"),
            ("p q", "pane:close"),
            ("p x", "pane:swap"),
        ] {
            assert_eq!(mgr.get(chord).map(String::as_str), Some(id), "{chord}");
        }
    }

    #[test]
    fn the_default_text_round_trips() {
        let path = Path::new("/tmp/keymap.toml");
        let first = Keymap::from_text(path, defaults::KEYMAP_TEXT).unwrap();
        let second = Keymap::from_text(path, &first.to_text()).unwrap();
        assert_eq!(first, second);
        assert!(first.section("mgr").is_some());
        assert!(first.entries().count() > 10);
    }

    #[test]
    fn two_mgr_tables_fail() {
        let text = "[mgr]\n\"j\" = \"cursor:down\"\n\n[mgr]\n\"k\" = \"cursor:up\"\n";
        let error = Keymap::from_text(Path::new("/tmp/keymap.toml"), text).unwrap_err();
        assert!(error.line.is_some());
    }
}
