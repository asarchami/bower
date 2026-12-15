//! The keymap rows and their write into `keymap.toml` (R-47, R-48, D-11).
//!
//! A function takes the document text and gives new text. The caller writes
//! the file, so this module makes no file system call. `toml_edit` holds the
//! comments of the document, so a write returns them (D-11). The editor view
//! is not a second store (D-11).

use std::collections::BTreeMap;
use std::path::Path;

use toml_edit::{DocumentMut, Item, Table, Value};

use crate::error::ConfigError;
use crate::keymap::Keymap;

/// One binding row: the section, the chord, and the command of the document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BindingRow {
    /// The section name of the row.
    pub section: String,
    /// The chord text of the row.
    pub chord: String,
    /// The command id of the row.
    pub command: String,
}

/// Read the binding rows through the keymap schema.
///
/// The rows come in section order, then chord order. A document that breaks
/// the schema gives an error.
pub fn read_bindings(text: &str, path: &Path) -> Result<Vec<BindingRow>, ConfigError> {
    let keymap = Keymap::from_text(path, text)?;
    Ok(keymap
        .entries()
        .map(|(section, chord, command)| BindingRow {
            section: section.to_string(),
            chord: chord.to_string(),
            command: command.to_string(),
        })
        .collect())
}

/// Write the rows into the document and give the new text.
///
/// The rows are the whole set. A section that holds no row loses its entries,
/// and a section that the rows name gets a table. The call always keeps a
/// `[mgr]` table, because the pane chords live there (design section 9.1).
/// The comment above a table and the comment of an unchanged entry stay in
/// the document (D-11).
pub fn write_bindings(text: &str, path: &Path, rows: &[BindingRow]) -> Result<String, ConfigError> {
    let mut document = parse(text, path)?;
    let mut sections: BTreeMap<&str, BTreeMap<&str, &str>> = BTreeMap::new();
    for row in rows {
        sections
            .entry(row.section.as_str())
            .or_default()
            .insert(row.chord.as_str(), row.command.as_str());
    }
    sections.entry("mgr").or_default();
    for (name, entries) in sections {
        let table = table_mut(&mut document, name, path)?;
        let stale: Vec<String> = table
            .iter()
            .map(|(key, _)| key.to_string())
            .filter(|key| !entries.contains_key(key.as_str()))
            .collect();
        for key in stale {
            table.remove(&key);
        }
        for (chord, command) in entries {
            match table.get_mut(chord) {
                // The entry keeps the comment that leads it (D-11).
                Some(item) => *item = Item::Value(Value::from(command)),
                None => {
                    table.insert(chord, Item::Value(Value::from(command)));
                }
            }
        }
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

/// The section table of the document.
///
/// The call makes the table when the document holds no table with that name.
fn table_mut<'a>(
    document: &'a mut DocumentMut,
    name: &str,
    path: &Path,
) -> Result<&'a mut Table, ConfigError> {
    if !document.contains_key(name) {
        document.insert(name, Item::Table(Table::new()));
    }
    document
        .get_mut(name)
        .and_then(Item::as_table_mut)
        .ok_or_else(|| {
            ConfigError::new(
                path.to_path_buf(),
                None,
                format!("{name} is not a table in the document"),
            )
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::defaults;

    /// A document with one comment above `[mgr]` and one comment above an
    /// entry.
    const DOC: &str = r#"# the keymap of Ada
[mgr]
# the cursor keys
"j" = "cursor:down"
"k" = "cursor:up"
"#;

    fn path() -> &'static Path {
        Path::new("/tmp/keymap.toml")
    }

    fn rows(text: &str) -> Vec<BindingRow> {
        read_bindings(text, path()).expect("the text parses")
    }

    fn row(section: &str, chord: &str, command: &str) -> BindingRow {
        BindingRow {
            section: section.to_string(),
            chord: chord.to_string(),
            command: command.to_string(),
        }
    }

    /// The rows in one fixed order, because a document orders the chords.
    fn sorted(mut rows: Vec<BindingRow>) -> Vec<BindingRow> {
        rows.sort_by(|left, right| {
            left.section
                .cmp(&right.section)
                .then_with(|| left.chord.cmp(&right.chord))
        });
        rows
    }

    #[test]
    fn a_read_answers_the_rows_of_the_default_text() {
        let rows = rows(defaults::KEYMAP_TEXT);
        assert!(rows.contains(&row("mgr", "j", "cursor:down")));
        assert!(rows.contains(&row("tab", "1", "tab:select 1")));
    }

    #[test]
    fn a_read_answers_the_sections_in_order() {
        let rows = rows(defaults::KEYMAP_TEXT);
        let sections: Vec<&str> = rows.iter().map(|row| row.section.as_str()).collect();
        assert_eq!(sections.first(), Some(&"mgr"));
        assert_eq!(sections.last(), Some(&"tab"));
    }

    #[test]
    fn a_write_keeps_the_comments_and_the_new_rows() {
        let written = vec![
            row("mgr", "j", "cursor:down"),
            row("mgr", "Ctrl+w v", "view:split-v"),
        ];
        let text = write_bindings(DOC, path(), &written).expect("the write works");
        assert!(text.contains("# the keymap of Ada"), "{text}");
        assert!(text.contains("# the cursor keys"), "{text}");
        assert_eq!(sorted(rows(&text)), sorted(written));
        let keymap = Keymap::from_text(path(), &text).expect("the new text parses");
        assert_eq!(
            keymap
                .section("mgr")
                .and_then(|section| section.get("Ctrl+w v"))
                .map(String::as_str),
            Some("view:split-v")
        );
        assert_eq!(
            keymap.section("mgr").and_then(|section| section.get("k")),
            None
        );
    }

    #[test]
    fn a_write_drops_the_rows_that_the_set_does_not_hold() {
        let text = write_bindings(DOC, path(), &[row("mgr", "j", "cursor:down")])
            .expect("the write works");
        assert_eq!(rows(&text), vec![row("mgr", "j", "cursor:down")]);
    }

    #[test]
    fn a_write_makes_the_missing_mgr_table() {
        let text = write_bindings("[tab]\n\"1\" = \"tab:select 1\"\n", path(), &[])
            .expect("the write works");
        let keymap = Keymap::from_text(path(), &text).expect("the new text parses");
        assert_eq!(keymap.section("mgr").map(|mgr| mgr.len()), Some(0));
        assert_eq!(
            keymap
                .section("tab")
                .and_then(|tab| tab.get("1"))
                .map(String::as_str),
            Some("tab:select 1")
        );
    }

    #[test]
    fn a_broken_document_gives_an_error() {
        let error = write_bindings("this is no toml", path(), &[]).expect_err("the parse fails");
        assert!(!error.message.is_empty());
    }
}
