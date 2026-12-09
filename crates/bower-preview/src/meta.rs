//! The metadata provider: five rows and one kind icon (design section 8).
//!
//! The provider serves every entry. It reads no file, so it answers from the
//! `Entry` only (R-17).

use std::sync::Arc;

use bower_shared::format::{size_label, stamp_label};
use bower_shared::{Entry, IconId, Kind, Location};

use crate::types::{CancelToken, MetaView, PreviewBody, PreviewProvider, PreviewRequest};

/// The label of the kind row, before the W3-T2 icon map exists.
fn kind_token(kind: Kind) -> &'static str {
    match kind {
        Kind::Dir => "dir",
        Kind::File => "file",
        Kind::Symlink => "symlink",
        Kind::Fifo => "fifo",
        Kind::Socket => "socket",
        Kind::Char => "char",
        Kind::Block => "block",
    }
}

/// A row value. An empty value reads `unknown`.
fn value(text: impl Into<String>) -> String {
    let text = text.into();
    if text.is_empty() {
        "unknown".to_string()
    } else {
        text
    }
}

/// The five rows in one fixed order (design section 8.1).
fn rows(entry: &Entry) -> Arc<[(String, String)]> {
    let kind = match (entry.kind, &entry.link_to) {
        (Kind::Symlink, Some(target)) => format!("{} -> {}", entry.kind.label(), target),
        _ => entry.kind.label().to_string(),
    };
    let perms = entry
        .perms
        .map(|perms| perms.symbols())
        .unwrap_or_else(|| "unknown".to_string());
    Arc::from(vec![
        ("Name".to_string(), value(entry.name_lossy())),
        ("Kind".to_string(), value(kind)),
        ("Size".to_string(), value(size_label(entry.size))),
        ("Changed".to_string(), value(stamp_label(entry.modified))),
        ("Permissions".to_string(), value(perms)),
    ])
}

/// The first release provider. It wins every match.
#[derive(Debug, Default)]
pub struct MetaProvider;

impl PreviewProvider for MetaProvider {
    fn priority(&self) -> u8 {
        0
    }

    fn matches(&self, _entry: &Entry, _at: &Location) -> bool {
        true
    }

    fn render(&self, req: PreviewRequest, _cancel: &CancelToken) -> PreviewBody {
        // W3-T2 replaces this call with `crate::icon::kind_icon`.
        let icon = IconId::new(kind_token(req.entry.kind));
        PreviewBody::Meta(MetaView {
            rows: rows(&req.entry),
            icon,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::path::{Path, PathBuf};

    use bower_fs::{Local, Storage};
    use tempfile::Builder;

    const FIXTURE_BYTES: &[u8] = b"hello bower";

    fn stat(path: &Path) -> Entry {
        <Local as Storage>::stat(&Local, &Location::new_local(path)).expect("the fixture stat")
    }

    fn view_of(path: &Path) -> MetaView {
        let at = Location::new_local(path);
        let body = MetaProvider.render(
            PreviewRequest {
                at,
                entry: stat(path),
                generation: 0,
            },
            &CancelToken::new(),
        );
        let PreviewBody::Meta(view) = body else {
            panic!("the metadata provider returns a metadata body");
        };
        view
    }

    fn row<'a>(view: &'a MetaView, label: &str) -> &'a str {
        view.rows
            .iter()
            .find(|(name, _)| name == label)
            .map(|(_, text)| text.as_str())
            .expect("the row label exists")
    }

    fn assert_five_rows(view: &MetaView) {
        let labels: Vec<&str> = view.rows.iter().map(|(label, _)| label.as_str()).collect();
        assert_eq!(
            labels,
            ["Name", "Kind", "Size", "Changed", "Permissions"],
            "the five labels in one fixed order"
        );
        assert_eq!(row(view, "Permissions").chars().count(), 9);
        assert!(!row(view, "Changed").is_empty());
    }

    fn fixture_file(dir: &Path) -> (tempfile::NamedTempFile, PathBuf) {
        let mut file = Builder::new()
            .prefix("fixture")
            .tempfile_in(dir)
            .expect("a fixture file");
        file.as_file_mut()
            .write_all(FIXTURE_BYTES)
            .expect("the fixture bytes");
        file.as_file_mut().flush().expect("the fixture flush");
        let path = file.path().to_path_buf();
        (file, path)
    }

    #[test]
    fn a_file_entry_reads_five_rows() {
        let dir = tempfile::tempdir().expect("a temp directory");
        let (_keep, path) = fixture_file(dir.path());
        let view = view_of(&path);
        assert_five_rows(&view);
        assert_eq!(row(&view, "Kind"), "file");
        assert_eq!(row(&view, "Size"), size_label(FIXTURE_BYTES.len() as u64));
        assert_eq!(view.icon, IconId::new("file"));
    }

    #[test]
    fn a_directory_entry_reads_five_rows() {
        let dir = tempfile::tempdir().expect("a temp directory");
        let sub = Builder::new()
            .prefix("sub")
            .tempdir_in(dir.path())
            .expect("a fixture directory");
        let view = view_of(sub.path());
        assert_five_rows(&view);
        assert_eq!(row(&view, "Kind"), "directory");
        assert_eq!(view.icon, IconId::new("dir"));
    }

    #[test]
    fn the_meta_provider_wins_every_entry() {
        let dir = tempfile::tempdir().expect("a temp directory");
        let (_keep, path) = fixture_file(dir.path());
        let sub = Builder::new()
            .prefix("sub")
            .tempdir_in(dir.path())
            .expect("a fixture directory");
        assert_eq!(MetaProvider.priority(), 0);
        let file_at = Location::new_local(&path);
        let dir_at = Location::new_local(sub.path());
        assert!(MetaProvider.matches(&stat(&path), &file_at));
        assert!(MetaProvider.matches(&stat(sub.path()), &dir_at));
    }
}
