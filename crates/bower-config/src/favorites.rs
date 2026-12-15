//! The favorite rows of `$XDG_DATA_HOME/bower/favorites.toml`
//! (R-153, D-145).
//!
//! The file holds one top-level `items` array for folder rows and one
//! top-level `files` array for file rows. Each row holds a name and a path.
//! A function takes the text and gives the rows, or takes the rows and gives
//! the text. The caller writes the file, so this module makes no file system
//! call (R-160, C-32, D-158).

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

/// The top-level schema of `favorites.toml` (D-145, D-158).
#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct FavoritesFile {
    /// The folder rows.
    items: Vec<FavoriteRow>,
    /// The file rows. An absent array gives no file rows (R-160, N-32).
    #[serde(default)]
    files: Vec<FavoriteRow>,
}

/// The folder rows and the file rows of the data file (R-160, D-158).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FavoritesData {
    /// The folder rows from the `items` array.
    pub folders: Vec<FavoriteRow>,
    /// The file rows from the `files` array.
    pub files: Vec<FavoriteRow>,
}

/// Drop a row when an earlier row holds the same path (R-154).
fn dedupe_rows(rows: Vec<FavoriteRow>) -> Vec<FavoriteRow> {
    let mut seen = HashSet::new();
    let mut kept = Vec::with_capacity(rows.len());
    for row in rows {
        if seen.insert(row.path.clone()) {
            kept.push(row);
        }
    }
    kept
}

/// Read the folder rows and the file rows of the data file (R-160, C-32).
///
/// The function drops a row when an earlier row of the same array holds the
/// same path (R-154). A document that breaks the schema gives an error. An
/// old document without a `files` array gives empty file rows (N-32).
pub fn parse_favorites(text: &str, path: &Path) -> Result<FavoritesData, ConfigError> {
    let file: FavoritesFile = crate::parse_toml(path, text)?;
    Ok(FavoritesData {
        folders: dedupe_rows(file.items),
        files: dedupe_rows(file.files),
    })
}

/// Read only the folder rows of the data file (D-145).
pub fn parse_rows(text: &str, path: &Path) -> Result<Vec<FavoriteRow>, ConfigError> {
    Ok(parse_favorites(text, path)?.folders)
}

/// Give one inline table array for the rows.
fn array_text(rows: &[FavoriteRow]) -> Array {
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
    array
}

/// Give the text of the folder rows and the file rows for the data file
/// (D-145, D-158).
///
/// The text holds the `items` array first and the `files` array second. Each
/// row is one inline table. The function drops comments, because the rows
/// hold no comment.
pub fn favorites_text(data: &FavoritesData) -> Result<String, ConfigError> {
    let mut document = DocumentMut::new();
    document.insert(
        "items",
        Item::Value(Value::Array(array_text(&data.folders))),
    );
    document.insert("files", Item::Value(Value::Array(array_text(&data.files))));
    Ok(document.to_string())
}

/// Give only the folder rows text for the data file (D-145).
pub fn rows_text(rows: &[FavoriteRow]) -> Result<String, ConfigError> {
    let mut document = DocumentMut::new();
    document.insert("items", Item::Value(Value::Array(array_text(rows))));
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

    fn data(folders: Vec<FavoriteRow>, files: Vec<FavoriteRow>) -> FavoritesData {
        FavoritesData { folders, files }
    }

    fn parsed(text: &str) -> FavoritesData {
        parse_favorites(text, path()).expect("the text parses")
    }

    #[test]
    fn an_old_document_loads_with_empty_files() {
        assert_eq!(
            parsed(DOC),
            data(vec![row("Home", "~"), row("Work", "/work")], vec![])
        );
    }

    #[test]
    fn a_document_with_both_arrays_loads_both() {
        let text = r#"items = [
  { name = "Home", path = "~" },
]
files = [
  { name = "notes.txt", path = "~/notes.txt" },
  { name = "todo.md", path = "~/todo.md" },
]
"#;
        assert_eq!(
            parsed(text),
            data(
                vec![row("Home", "~")],
                vec![row("notes.txt", "~/notes.txt"), row("todo.md", "~/todo.md")]
            )
        );
    }

    #[test]
    fn the_favorites_formatter_puts_items_before_files() {
        let text = favorites_text(&data(
            vec![row("Home", "~")],
            vec![row("notes.txt", "~/notes.txt")],
        ))
        .expect("the favorites format");
        assert_eq!(
            text,
            r#"items = [
  { name = "Home", path = "~" },
]
files = [
  { name = "notes.txt", path = "~/notes.txt" },
]
"#
        );
    }

    #[test]
    fn the_favorites_formatter_and_parser_round_trip_both_arrays() {
        let value = data(
            vec![row("Home", "~"), row("Quoted \"name\"", "/tmp/it's here")],
            vec![
                row("notes.txt", "/tmp/notes.txt"),
                row("todo.md", "/tmp/todo.md"),
            ],
        );
        let text = favorites_text(&value).expect("the favorites format");
        assert_eq!(parsed(&text), value);
    }

    #[test]
    fn an_empty_favorites_value_round_trips() {
        let text = favorites_text(&FavoritesData::default()).expect("the favorites format");
        assert_eq!(text, "items = []\nfiles = []\n");
        assert_eq!(parsed(&text), FavoritesData::default());
    }

    #[test]
    fn a_duplicate_path_in_each_array_keeps_the_first_row() {
        let text = r#"items = [
  { name = "Home", path = "~" },
  { name = "Start", path = "~" },
  { name = "Work", path = "/work" },
]
files = [
  { name = "notes.txt", path = "~/notes.txt" },
  { name = "other.txt", path = "~/notes.txt" },
  { name = "todo.md", path = "~/todo.md" },
]
"#;
        assert_eq!(
            parsed(text),
            data(
                vec![row("Home", "~"), row("Work", "/work")],
                vec![row("notes.txt", "~/notes.txt"), row("todo.md", "~/todo.md")]
            )
        );
    }

    #[test]
    fn the_same_path_stays_in_both_arrays() {
        let text = r#"items = [
  { name = "tmp", path = "/tmp" },
]
files = [
  { name = "tmp file", path = "/tmp" },
]
"#;
        assert_eq!(
            parsed(text),
            data(vec![row("tmp", "/tmp")], vec![row("tmp file", "/tmp")])
        );
    }

    #[test]
    fn empty_favorites_text_gives_empty_arrays() {
        assert_eq!(parsed("# empty favorites\n"), FavoritesData::default());
    }

    #[test]
    fn malformed_favorites_text_gives_an_error() {
        for text in [
            "files = [\n  { name = \"notes.txt\" },\n]\n",
            "files = [\n",
            "files = \"not an array\"\n",
            "[other]\nvalue = 1\n",
            "files = [\n  { name = \"notes.txt\", path = 3 },\n]\n",
        ] {
            let error = parse_favorites(text, path()).expect_err("the text is malformed");
            assert_eq!(error.path, path());
        }
    }

    #[test]
    fn the_folder_wrappers_ignore_files() {
        let text = "items = [\n  { name = \"Home\", path = \"~\" },\n]\nfiles = [\n  { name = \"notes.txt\", path = \"~/notes.txt\" },\n]\n";
        assert_eq!(
            parse_rows(text, path()).expect("the text parses"),
            vec![row("Home", "~")]
        );
        let folder_text = rows_text(&[row("Home", "~")]).expect("the rows format");
        assert_eq!(
            folder_text,
            "items = [\n  { name = \"Home\", path = \"~\" },\n]\n"
        );
    }
}
