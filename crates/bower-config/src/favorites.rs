//! The favorite rows of `config.toml` and the edits that keep the comments
//! (R-7, design section 7, D-11).
//!
//! A function takes the document text and gives new text. The caller writes
//! the file, so this module makes no file system call. `toml_edit` holds the
//! comments of the document, so an edit returns them (D-11).

use std::path::Path;

use toml_edit::{Array, DocumentMut, InlineTable, Item, Table, Value, value};

use crate::config::Config;
use crate::error::ConfigError;

/// One favorite row: the name and the path that `config.toml` holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FavoriteRow {
    /// The display name of the row.
    pub name: String,
    /// The path of the row.
    pub path: String,
}

/// Read the favorite rows through the config schema.
///
/// The call is the reload of R-7, so a row that breaks the schema gives an
/// error.
pub fn read_rows(text: &str, path: &Path) -> Result<Vec<FavoriteRow>, ConfigError> {
    let config = Config::from_text(path, text)?;
    Ok(config
        .favorites
        .items
        .iter()
        .map(|favorite| FavoriteRow {
            name: favorite.name.clone(),
            path: favorite.path.clone(),
        })
        .collect())
}

/// Append one favorite row to `[favorites].items` and give the new text.
///
/// The call makes a missing table or array first, because the schema allows a
/// document without the section.
pub fn add_row(
    text: &str,
    path: &Path,
    name: &str,
    item_path: &str,
) -> Result<String, ConfigError> {
    let mut document = parse(text, path)?;
    let items = items_mut(&mut document, path)?;
    let mut row = InlineTable::new();
    row.insert("name", Value::from(name));
    row.insert("path", Value::from(item_path));
    items.push(row);
    Ok(document.to_string())
}

/// Drop the favorite row at `index` and give the new text.
///
/// The call keeps the comment block that leads the dropped row. The block
/// moves to the next row, or to the end of the array when the dropped row is
/// the last (D-11).
pub fn remove_row(text: &str, path: &Path, index: usize) -> Result<String, ConfigError> {
    let mut document = parse(text, path)?;
    let items = items_mut(&mut document, path)?;
    if index >= items.len() {
        return Err(out_of_range(path, index, items.len()));
    }
    let dropped = items.remove(index);
    let prefix = prefix_of(&dropped);
    let comment = prefix.trim_end();
    if comment.contains('#') && index < items.len() {
        let len = items.len();
        let next = items
            .get_mut(index)
            .ok_or_else(|| out_of_range(path, index, len))?;
        let rest = prefix_of(next);
        next.decor_mut().set_prefix(format!("{comment}{rest}"));
    } else if comment.contains('#') {
        let rest = items.trailing().as_str().unwrap_or_default().to_string();
        items.set_trailing(format!("{comment}{rest}"));
    }
    Ok(document.to_string())
}

/// Give the favorite row at `index` a new name and give the new text.
pub fn rename_row(
    text: &str,
    path: &Path,
    index: usize,
    name: &str,
) -> Result<String, ConfigError> {
    let mut document = parse(text, path)?;
    let items = items_mut(&mut document, path)?;
    if index >= items.len() {
        return Err(out_of_range(path, index, items.len()));
    }
    let row = items
        .get_mut(index)
        .and_then(Value::as_inline_table_mut)
        .ok_or_else(|| {
            ConfigError::new(path.to_path_buf(), None, "the favorite row is not a table")
        })?;
    row.insert("name", Value::from(name));
    Ok(document.to_string())
}

/// Move the favorite row at `from` to the position `to` and give the new text.
pub fn move_row(text: &str, path: &Path, from: usize, to: usize) -> Result<String, ConfigError> {
    let mut document = parse(text, path)?;
    let items = items_mut(&mut document, path)?;
    let len = items.len();
    if from >= len {
        return Err(out_of_range(path, from, len));
    }
    if to >= len {
        return Err(out_of_range(path, to, len));
    }
    if from == to {
        return Ok(document.to_string());
    }
    let mut rows = Vec::with_capacity(len);
    for value in items.iter() {
        let row = value.as_inline_table().cloned().ok_or_else(|| {
            ConfigError::new(path.to_path_buf(), None, "the favorite row is not a table")
        })?;
        rows.push(row);
    }
    let row = rows.remove(from);
    rows.insert(to, row);
    for (index, row) in rows.into_iter().enumerate() {
        items.replace(index, row);
    }
    Ok(document.to_string())
}

/// Parse the document and keep its comments.
fn parse(text: &str, path: &Path) -> Result<DocumentMut, ConfigError> {
    text.parse::<DocumentMut>().map_err(|error| {
        ConfigError::new(
            path.to_path_buf(),
            None,
            format!("cannot parse the document: {error}"),
        )
    })
}

/// The `[favorites].items` array of the document.
///
/// The call makes the table and the array when the document holds neither.
fn items_mut<'a>(document: &'a mut DocumentMut, path: &Path) -> Result<&'a mut Array, ConfigError> {
    if !document.contains_key("favorites") {
        document.insert("favorites", Item::Table(Table::new()));
    }
    let favorites = document
        .get_mut("favorites")
        .and_then(Item::as_table_mut)
        .ok_or_else(|| {
            ConfigError::new(
                path.to_path_buf(),
                None,
                "favorites is not a table in the document",
            )
        })?;
    if !favorites.contains_key("items") {
        favorites.insert("items", value(Array::new()));
    }
    favorites
        .get_mut("items")
        .and_then(Item::as_array_mut)
        .ok_or_else(|| {
            ConfigError::new(
                path.to_path_buf(),
                None,
                "favorites.items is not an array in the document",
            )
        })
}

/// The text that leads one array value, which holds its comments.
fn prefix_of(value: &Value) -> String {
    value
        .decor()
        .prefix()
        .map(|prefix| prefix.as_str().unwrap_or_default().to_string())
        .unwrap_or_default()
}

/// The error of an index that the array does not hold.
fn out_of_range(path: &Path, index: usize, len: usize) -> ConfigError {
    ConfigError::new(
        path.to_path_buf(),
        None,
        format!("favorites.items holds {len} rows, so index {index} is out of range"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A document with one comment above `[favorites]`, one comment inside
    /// the table, and one comment after a row.
    const DOC: &str = r#"# the favorites of Ada
[favorites]
# the favorite rows
items = [
  { name = "Home", path = "~" },   # the home folder
  { name = "Work", path = "/work" },
]
"#;

    fn path() -> &'static Path {
        Path::new("/tmp/config.toml")
    }

    fn rows(text: &str) -> Vec<FavoriteRow> {
        read_rows(text, path()).expect("the text parses")
    }

    fn row(name: &str, path: &str) -> FavoriteRow {
        FavoriteRow {
            name: name.to_string(),
            path: path.to_string(),
        }
    }

    /// Each comment of `DOC` is still in the edited text.
    fn assert_comments(text: &str) {
        assert!(text.contains("# the favorites of Ada"), "{text}");
        assert!(text.contains("# the favorite rows"), "{text}");
        assert!(text.contains("# the home folder"), "{text}");
    }

    #[test]
    fn an_add_keeps_the_comments_and_appends_one_row() {
        let text = add_row(DOC, path(), "Notes", "/home/ada/notes").expect("the add works");
        assert_comments(&text);
        assert_eq!(
            rows(&text),
            vec![
                row("Home", "~"),
                row("Work", "/work"),
                row("Notes", "/home/ada/notes"),
            ]
        );
    }

    #[test]
    fn a_remove_keeps_the_comments_and_drops_one_row() {
        let text = remove_row(DOC, path(), 1).expect("the remove works");
        assert_comments(&text);
        assert_eq!(rows(&text), vec![row("Home", "~")]);
    }

    #[test]
    fn a_rename_keeps_the_comments_and_changes_one_name() {
        let text = rename_row(DOC, path(), 0, "Start").expect("the rename works");
        assert_comments(&text);
        assert_eq!(rows(&text), vec![row("Start", "~"), row("Work", "/work")]);
    }

    #[test]
    fn a_move_keeps_the_comments_and_reorders_the_rows() {
        let text = move_row(DOC, path(), 0, 1).expect("the move works");
        assert_comments(&text);
        assert_eq!(rows(&text), vec![row("Work", "/work"), row("Home", "~")]);
    }

    #[test]
    fn an_index_out_of_range_gives_an_error() {
        for result in [
            remove_row(DOC, path(), 2),
            rename_row(DOC, path(), 5, "Start"),
            move_row(DOC, path(), 0, 5),
        ] {
            let error = result.expect_err("the index is out of range");
            assert!(error.message.contains("out of range"), "{}", error.message);
        }
    }

    #[test]
    fn an_add_makes_the_missing_favorites_section() {
        let text = add_row("[general]\nleader = \"\\\\\"\n", path(), "Work", "/work")
            .expect("the add works");
        assert_eq!(rows(&text), vec![row("Work", "/work")]);
    }
}
