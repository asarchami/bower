//! The saved sidebar order and collapse state of
//! `$XDG_DATA_HOME/bower/sidebar.toml` (R-7, R-15, N-1, C-1, D-2).
//!
//! The file holds three top-level string arrays: `places`, `devices`, and
//! `collapsed`. A function takes the text and gives the value, or takes the
//! value and gives the text. The caller writes the file, so this module makes
//! no file system call.

use std::collections::HashSet;
use std::path::Path;

use serde::Deserialize;
use toml_edit::{Array, DocumentMut, Item, Value};

use crate::error::ConfigError;

/// The saved sidebar order and collapse state (R-7, R-15, D-2).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SidebarPersist {
    /// The saved key order of the `Places` section.
    pub places: Vec<String>,
    /// The saved key order of the `Devices` section.
    pub devices: Vec<String>,
    /// The collapsed section keys: `places`, `devices`, `remote`, and
    /// `favorite_files`.
    pub collapsed: Vec<String>,
}

/// The top-level schema of `sidebar.toml` (R-7, R-15, D-2).
#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct SidebarFile {
    /// The saved `Places` keys.
    places: Vec<String>,
    /// The saved `Devices` keys.
    devices: Vec<String>,
    /// The collapsed section keys.
    collapsed: Vec<String>,
}

/// Drop a key when an earlier key of the same array holds it (R-7, R-15).
fn dedupe_keys(keys: Vec<String>) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut kept = Vec::with_capacity(keys.len());
    for key in keys {
        if seen.insert(key.clone()) {
            kept.push(key);
        }
    }
    kept
}

/// Read the saved sidebar order and collapse state (R-7, R-15, N-1, C-1).
///
/// The function drops a key when an earlier key of the same array holds it.
/// A document that breaks the schema gives an error.
pub fn parse_sidebar(text: &str, path: &Path) -> Result<SidebarPersist, ConfigError> {
    let file: SidebarFile = crate::parse_toml(path, text)?;
    Ok(SidebarPersist {
        places: dedupe_keys(file.places),
        devices: dedupe_keys(file.devices),
        collapsed: dedupe_keys(file.collapsed),
    })
}

/// Give one string array for the keys.
fn array_text(keys: &[String]) -> Array {
    let mut array = Array::new();
    array.set_trailing_comma(true);
    for key in keys {
        let mut item = Value::from(key.as_str());
        let decor = item.decor_mut();
        decor.set_prefix("\n  ");
        decor.set_suffix("");
        array.push_formatted(item);
    }
    if !keys.is_empty() {
        array.set_trailing("\n");
    }
    array
}

/// Give the text of the saved sidebar order and collapse state (R-7, R-15,
/// D-2).
///
/// The text holds the `places` array first, the `devices` array second, and
/// the `collapsed` array third. The function drops comments, because the
/// value holds no comment.
pub fn sidebar_text(data: &SidebarPersist) -> Result<String, ConfigError> {
    let mut document = DocumentMut::new();
    document.insert(
        "places",
        Item::Value(Value::Array(array_text(&data.places))),
    );
    document.insert(
        "devices",
        Item::Value(Value::Array(array_text(&data.devices))),
    );
    document.insert(
        "collapsed",
        Item::Value(Value::Array(array_text(&data.collapsed))),
    );
    Ok(document.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A data file with comments before the arrays and after a key.
    const DOC: &str = r#"# the sidebar of Ada
places = [
  "home",
  "downloads",   # the downloads folder
]
devices = [
  "disk:/media/ada/usb",
]
collapsed = [
  "remote",
]
"#;

    fn path() -> &'static Path {
        Path::new("/tmp/sidebar.toml")
    }

    fn keys(items: &[&str]) -> Vec<String> {
        items.iter().map(|item| item.to_string()).collect()
    }

    fn value() -> SidebarPersist {
        SidebarPersist {
            places: keys(&["home", "downloads"]),
            devices: keys(&["disk:/media/ada/usb"]),
            collapsed: keys(&["remote"]),
        }
    }

    fn parsed(text: &str) -> SidebarPersist {
        parse_sidebar(text, path()).expect("the text parses")
    }

    #[test]
    fn a_commented_document_parses_to_its_value() {
        assert_eq!(parsed(DOC), value(), "the comments do not change the value");
    }

    #[test]
    fn the_formatter_gives_the_shared_text_shape() {
        let text = sidebar_text(&value()).expect("the value formats");
        assert_eq!(
            text,
            r#"places = [
  "home",
  "downloads",
]
devices = [
  "disk:/media/ada/usb",
]
collapsed = [
  "remote",
]
"#
        );
    }

    #[test]
    fn the_formatter_and_the_parser_round_trip() {
        let data = SidebarPersist {
            places: keys(&["home", "Quoted \"name\"", "/tmp/it's here"]),
            devices: keys(&["disk:/media/a", "disk:/media/b"]),
            collapsed: keys(&["places", "favorite_files"]),
        };
        let text = sidebar_text(&data).expect("the value formats");
        assert_eq!(parsed(&text), data);
    }

    #[test]
    fn an_empty_value_round_trips() {
        let text = sidebar_text(&SidebarPersist::default()).expect("the value formats");
        assert_eq!(text, "places = []\ndevices = []\ncollapsed = []\n");
        assert_eq!(parsed(&text), SidebarPersist::default());
    }

    #[test]
    fn an_empty_document_gives_the_default_value() {
        assert_eq!(parsed(""), SidebarPersist::default());
        assert_eq!(parsed("# empty sidebar\n"), SidebarPersist::default());
    }

    #[test]
    fn a_duplicate_key_keeps_the_first_one() {
        let text = r#"places = [
  "home",
  "downloads",
  "home",
]
devices = [
  "disk:/media/a",
  "disk:/media/a",
]
collapsed = [
  "remote",
  "places",
  "remote",
]
"#;
        assert_eq!(
            parsed(text),
            SidebarPersist {
                places: keys(&["home", "downloads"]),
                devices: keys(&["disk:/media/a"]),
                collapsed: keys(&["remote", "places"]),
            }
        );
    }

    #[test]
    fn an_unknown_field_gives_an_error() {
        let text = "places = []\nunknown = []\n";
        let error = parse_sidebar(text, path()).expect_err("the field is unknown");
        assert_eq!(error.path, path());
    }

    #[test]
    fn malformed_text_gives_an_error() {
        for text in [
            "places = [\n",
            "places = \"home\"\n",
            "devices = [\n  3,\n]\n",
            "collapsed = [\"remote\", 3]\n",
            "[other]\nvalue = 1\n",
        ] {
            let error = parse_sidebar(text, path()).expect_err("the text is malformed");
            assert_eq!(error.path, path());
        }
    }
}
