//! The localisation gate (N-8, D-28, design section 15).
//!
//! The test reads the shipped Fluent file and the view sources, so it needs the
//! file system. The ban covers the crate source, not this test (design
//! section 2).
#![allow(clippy::disallowed_methods)]

use std::path::{Path, PathBuf};

use bower_core::i18n::{Bundle, EN_US, ids_of};

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

/// The two calls that draw text in a view.
const DRAWN: [&str; 2] = [".child(\"", ".accessibility_label(\""];

/// A drawn literal that the views still hold, as (file, line). The scan
/// reports a new literal and fails. W9-T3 adds the access labels and the marked
/// state, and it moves both lines to the bundle.
// No view holds a drawn literal after W9-T3. A new row here names a file
// and a line, and the reason belongs in a comment beside it.
const ALLOWED: [(&str, usize); 0] = [];

/// The text of one source file below `crates/bower-ui/src`.
fn view_sources() -> Vec<(PathBuf, String)> {
    let dir = Path::new(ROOT).join("crates").join("bower-ui").join("src");
    let mut out = Vec::new();
    let Ok(rows) = std::fs::read_dir(&dir) else {
        return out;
    };
    for row in rows.flatten() {
        let path = row.path();
        if path.extension().is_some_and(|ext| ext == "rs") {
            let text = std::fs::read_to_string(&path).unwrap_or_default();
            out.push((path, text));
        }
    }
    out.sort();
    out
}

/// The drawn literals of the views that `ALLOWED` does not name, as
/// `file:line: text`.
fn drawn_literals() -> Vec<String> {
    let mut out = Vec::new();
    for (path, text) in view_sources() {
        let file = path
            .strip_prefix(ROOT)
            .unwrap_or(&path)
            .to_string_lossy()
            .to_string();
        for (index, line) in text.lines().enumerate() {
            if !DRAWN.iter().any(|needle| line.contains(needle)) {
                continue;
            }
            let at = index + 1;
            if ALLOWED
                .iter()
                .any(|(name, row)| *name == file && *row == at)
            {
                continue;
            }
            out.push(format!("{file}:{at}: {}", line.trim()));
        }
    }
    out
}

#[test]
fn every_id_resolves() {
    let bundle = Bundle::load();
    // A message that gives its id back holds no value, so the lookup failed.
    let missing: Vec<String> = ids_of(EN_US)
        .into_iter()
        .filter(|id| !bundle.has(id) || bundle.message(id) == *id)
        .collect();
    assert!(
        missing.is_empty(),
        "these ids give no message in en-US: {missing:?}"
    );
}

#[test]
fn the_scan_finds_no_drawn_literal() {
    let sources = view_sources();
    assert!(
        sources.iter().any(|(path, _)| path.ends_with("pane.rs")),
        "the scan reads no view source below crates/bower-ui/src"
    );
    let found = drawn_literals();
    assert!(
        found.is_empty(),
        "a view draws a literal user text (N-8, D-28): {found:#?}"
    );
}
