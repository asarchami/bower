//! The favorite rows of `$XDG_DATA_HOME/bower/favorites.toml`
//! (R-153, D-145).
//!
//! The file holds one top-level `items` array. Each row holds a name and a
//! path. A function takes the text and gives the rows, or takes the rows and
//! gives the text. The caller writes the file, so this module makes no file
//! system call.

use std::collections::HashSet;
use std::path::Path;

use serde::{Deserialize, Serialize};
use toml_edit::{Array, DocumentMut, InlineTable, Item, Value};

use crate::error::ConfigError;

/// One favorite row: the name and the path of `favorites.toml` (D-145).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FavoriteRow {
    /// The display name of the row.
    pub name: String,
    /// The path of the row.
    pub path: String,
}

/// The top-level schema of `favorites.toml` (D-145).
#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct FavoritesFile {
    /// The favorite rows.
    items: Vec<FavoriteRow>,
}

/// Read the favorite rows of the data file (D-145).
///
/// The function drops a row when an earlier row holds the same path
/// (R-154). A document that breaks the schema gives an error.
pub fn parse_rows(text: &str, path: &Path) -> Result<Vec<FavoriteRow>, ConfigError> {
    let file: FavoritesFile = crate::parse_toml(path, text)?;
    let mut seen = HashSet::new();
    let mut rows = Vec::with_capacity(file.items.len());
    for row in file.items {
        if seen.insert(row.path.clone()) {
            rows.push(row);
        }
    }
    Ok(rows)
}

/// Give the text of the favorite rows for the data file (D-145).
///
/// The text holds one top-level `items` array. Each row is one inline table.
/// The function drops comments, because the rows hold no comment.
pub fn rows_text(rows: &[FavoriteRow]) -> Result<String, ConfigError> {
    let mut array = Array::new();
    array.set_trailing_comma(true);
    for row in rows {
        let mut table = InlineTable::new();
        table.insert("name", Value::from(row.name.as_str()));
        table.insert("path", Value::from(row.path.as_str()));
        let mut item = Value::InlineTable(table);
        let decor = item.decor_mut();
        decor.set_prefix("\n  ");
        decor.set_suffix("");
        array.push_formatted(item);
    }
    if !rows.is_empty() {
        array.set_trailing("\n");
    }
    let mut document = DocumentMut::new();
    document.insert("items", Item::Value(Value::Array(array)));
    Ok(document.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A data file with a leading comment and a comment after a row.
    const DOC: &str = r#"# the favorites of Ada
items = [
  { name = "Home", path = "~" },   # the home folder
  { name = "Work", path = "/work" },
]
"#;

    fn path() -> &'static Path {
        Path::new("/tmp/favorites.toml")
    }

    fn rows(text: &str) -> Vec<FavoriteRow> {
        parse_rows(text, path()).expect("the text parses")
    }

    fn row(name: &str, path: &str) -> FavoriteRow {
        FavoriteRow {
            name: name.to_string(),
            path: path.to_string(),
        }
    }

    #[test]
    fn a_commented_document_parses_to_its_rows() {
        assert_eq!(
            rows(DOC),
            vec![row("Home", "~"), row("Work", "/work")],
            "the comments do not change the rows"
        );
    }

    #[test]
    fn the_formatter_gives_the_shared_text_shape() {
        let text = rows_text(&[row("Home", "~"), row("Work", "/work")]).expect("the rows format");
        assert_eq!(
            text,
            r#"items = [
  { name = "Home", path = "~" },
  { name = "Work", path = "/work" },
]
"#
        );
    }

    #[test]
    fn the_formatter_and_the_parser_round_trip() {
        let rows = vec![
            row("Home", "~"),
            row("Work", "~/work"),
            row("Quoted \"name\"", "/tmp/it's here"),
        ];
        let text = rows_text(&rows).expect("the rows format");
        assert_eq!(parse_rows(&text, path()).expect("the text parses"), rows);
    }

    #[test]
    fn an_empty_row_list_round_trips() {
        let text = rows_text(&[]).expect("the rows format");
        assert_eq!(text, "items = []\n");
        let parsed = parse_rows(&text, path()).expect("the text parses");
        assert!(parsed.is_empty());
    }

    #[test]
    fn malformed_text_gives_an_error() {
        for text in [
            "items = [\n  { name = \"Home\" },\n]\n",
            "items = [\n",
            "items = \"not an array\"\n",
            "[other]\nvalue = 1\n",
        ] {
            let error = parse_rows(text, path()).expect_err("the text is malformed");
            assert_eq!(error.path, path());
        }
    }

    #[test]
    fn a_duplicate_path_keeps_the_first_row() {
        let text = r#"items = [
  { name = "Home", path = "~" },
  { name = "Start", path = "~" },
  { name = "Work", path = "/work" },
]
"#;
        assert_eq!(rows(text), vec![row("Home", "~"), row("Work", "/work")]);
    }

    #[test]
    fn a_document_without_items_gives_no_rows() {
        assert!(rows("# empty favorites\n").is_empty());
    }
}
