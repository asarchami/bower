//! The saved server rows of `$XDG_DATA_HOME/bower/servers.toml`
//! (R-4, C-2, A-5).
//!
//! The file holds one top-level `servers` array of destination rows. Each row
//! holds a destination and no credential or connection state. A function
//! takes the text and gives the rows, or takes the rows and gives the text.
//! The caller writes the file, so this module makes no file system call.

use std::collections::HashSet;
use std::path::Path;

use serde::{Deserialize, Serialize};
use toml_edit::{Array, DocumentMut, InlineTable, Item, Value};

use crate::error::ConfigError;

/// One saved server row: the destination of `servers.toml` (R-4, A-5).
///
/// The row holds no credential or connection state.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ServerRow {
    /// The SSH destination.
    pub destination: String,
}

/// The top-level schema of `servers.toml` (R-4, A-5).
#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct ServersFile {
    /// The saved destination rows.
    servers: Vec<ServerRow>,
}

/// Drop a row when an earlier row holds the same destination (R-4).
fn dedupe_rows(rows: Vec<ServerRow>) -> Vec<ServerRow> {
    let mut seen = HashSet::new();
    let mut kept = Vec::with_capacity(rows.len());
    for row in rows {
        if seen.insert(row.destination.clone()) {
            kept.push(row);
        }
    }
    kept
}

/// Read the saved destination rows of the data file (R-4, C-2).
///
/// The function drops a row when an earlier row holds the same destination.
/// A document that breaks the schema gives an error.
pub fn parse_servers(text: &str, path: &Path) -> Result<Vec<ServerRow>, ConfigError> {
    let file: ServersFile = crate::parse_toml(path, text)?;
    Ok(dedupe_rows(file.servers))
}

/// Add one destination row at the end of the list (R-4).
///
/// A destination that the list already holds gives `false`.
pub fn add_server(rows: &mut Vec<ServerRow>, destination: &str) -> bool {
    if rows.iter().any(|row| row.destination == destination) {
        return false;
    }
    rows.push(ServerRow {
        destination: destination.to_string(),
    });
    true
}

/// Drop every row with this destination (R-4).
///
/// A list that holds the destination gives `true`.
pub fn remove_server(rows: &mut Vec<ServerRow>, destination: &str) -> bool {
    let before = rows.len();
    rows.retain(|row| row.destination != destination);
    rows.len() != before
}

/// Give one inline table array for the rows.
fn array_text(rows: &[ServerRow]) -> Array {
    let mut array = Array::new();
    array.set_trailing_comma(true);
    for row in rows {
        let mut table = InlineTable::new();
        table.insert("destination", Value::from(row.destination.as_str()));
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

/// Give the text of the saved destination rows for the data file (R-4, A-5).
///
/// Each row is one inline table. The function drops comments, because the
/// rows hold no comment.
pub fn servers_text(rows: &[ServerRow]) -> Result<String, ConfigError> {
    let mut document = DocumentMut::new();
    document.insert("servers", Item::Value(Value::Array(array_text(rows))));
    Ok(document.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A data file with a leading comment and a comment after a row.
    const DOC: &str = r#"# the servers of Ada
servers = [
  { destination = "ada@box" },   # the work box
  { destination = "alias" },
]
"#;

    fn path() -> &'static Path {
        Path::new("/tmp/servers.toml")
    }

    fn rows(text: &str) -> Vec<ServerRow> {
        parse_servers(text, path()).expect("the text parses")
    }

    fn row(destination: &str) -> ServerRow {
        ServerRow {
            destination: destination.to_string(),
        }
    }

    #[test]
    fn a_commented_document_parses_to_its_rows() {
        assert_eq!(
            rows(DOC),
            vec![row("ada@box"), row("alias")],
            "the comments do not change the rows"
        );
    }

    #[test]
    fn the_formatter_gives_the_shared_text_shape() {
        let text = servers_text(&[row("ada@box"), row("alias")]).expect("the rows format");
        assert_eq!(
            text,
            r#"servers = [
  { destination = "ada@box" },
  { destination = "alias" },
]
"#
        );
    }

    #[test]
    fn the_formatter_and_the_parser_round_trip() {
        let rows = vec![row("ada@box"), row("Quoted \"host\""), row("it's-here")];
        let text = servers_text(&rows).expect("the rows format");
        assert_eq!(parse_servers(&text, path()).expect("the text parses"), rows);
    }

    #[test]
    fn an_empty_row_list_round_trips() {
        let text = servers_text(&[]).expect("the rows format");
        assert_eq!(text, "servers = []\n");
        let parsed = parse_servers(&text, path()).expect("the text parses");
        assert!(parsed.is_empty());
    }

    #[test]
    fn malformed_text_gives_an_error() {
        for text in [
            "servers = [\n  { other = \"box\" },\n]\n",
            "servers = [\n",
            "servers = \"not an array\"\n",
            "[other]\nvalue = 1\n",
            "servers = [\n  { destination = 3 },\n]\n",
        ] {
            let error = parse_servers(text, path()).expect_err("the text is malformed");
            assert_eq!(error.path, path());
        }
    }

    #[test]
    fn credential_and_connection_fields_give_an_error() {
        for field in ["password", "passphrase", "key", "private_key", "session"] {
            let text = format!("servers = [{{ destination = \"box\", {field} = \"secret\" }}]\n");
            let error = parse_servers(&text, path()).expect_err("the field is unknown");
            assert_eq!(error.path, path());
        }
    }

    #[test]
    fn a_duplicate_destination_keeps_the_first_row() {
        let text = r#"servers = [
  { destination = "ada@box" },
  { destination = "alias" },
  { destination = "ada@box" },
]
"#;
        assert_eq!(rows(text), vec![row("ada@box"), row("alias")]);
    }

    #[test]
    fn a_document_without_servers_gives_no_rows() {
        assert!(rows("# empty servers\n").is_empty());
    }

    #[test]
    fn adding_a_server_appends_it_once() {
        let mut list = Vec::new();
        assert!(add_server(&mut list, "ada@box"));
        assert_eq!(list, vec![row("ada@box")]);
    }

    #[test]
    fn adding_a_duplicate_destination_keeps_the_old_row() {
        let mut list = vec![row("ada@box")];
        assert!(!add_server(&mut list, "ada@box"));
        assert_eq!(list, vec![row("ada@box")]);
    }

    #[test]
    fn removing_a_server_drops_only_its_rows() {
        let mut list = vec![row("ada@box"), row("alias")];
        assert!(remove_server(&mut list, "ada@box"));
        assert_eq!(list, vec![row("alias")]);
    }

    #[test]
    fn removing_a_missing_destination_gives_false() {
        let mut list = vec![row("ada@box")];
        assert!(!remove_server(&mut list, "alias"));
        assert_eq!(list, vec![row("ada@box")]);
    }
}
