//! The MIME type lookup of one path (R-9, D-3).
//!
//! The module reads `/usr/share/mime/globs2` one time into a cache. A common
//! suffix resolves from the cache with no child process. An unmatched path can
//! use `xdg-mime` when the caller allows a child process.

use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

/// The freedesktop shared MIME globs file.
const GLOBS2_PATH: &str = "/usr/share/mime/globs2";

/// The timeout of one `xdg-mime` fallback call.
const FALLBACK_TIMEOUT: Duration = Duration::from_secs(1);

/// The sleep between two child exit checks.
const FALLBACK_POLL: Duration = Duration::from_millis(10);

/// The cached globs2 table.
static GLOBS2: OnceLock<GlobTable> = OnceLock::new();

/// One glob kind that the table stores.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum GlobKind {
    /// A pattern that starts with `*`, such as `*.rs` or `*.tar.gz`.
    Suffix,
    /// A pattern with no wildcard, such as `Makefile`.
    Literal,
}

/// One glob row of a globs2 file.
#[derive(Clone, Debug, PartialEq, Eq)]
struct GlobEntry {
    /// The freedesktop match weight.
    weight: u32,
    /// The MIME type of this row.
    mime: String,
    /// The glob text. The parser lowercases it when the row has no `:cs` flag.
    pattern: String,
    /// True when the row has the `:cs` flag.
    case_sensitive: bool,
    /// The kind of this glob.
    kind: GlobKind,
}

/// The parsed rows of a globs2 file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GlobTable {
    /// The rows in match order: weight descending, then pattern length descending.
    entries: Vec<GlobEntry>,
}

impl GlobTable {
    /// Find the MIME type of one file name (R-9, D-3).
    ///
    /// The lookup tries each row in weight order. The first match wins. A row
    /// without `:cs` compares without case.
    pub fn lookup(&self, file_name: &str) -> Option<&str> {
        if file_name.is_empty() {
            return None;
        }
        let lowered = file_name.to_lowercase();
        self.entries.iter().find_map(|entry| {
            let name = if entry.case_sensitive {
                file_name
            } else {
                lowered.as_str()
            };
            let matched = match entry.kind {
                GlobKind::Suffix => entry
                    .pattern
                    .strip_prefix('*')
                    .is_some_and(|suffix| name.ends_with(suffix)),
                GlobKind::Literal => name == entry.pattern,
            };
            matched.then_some(entry.mime.as_str())
        })
    }
}

/// Parse the text of one globs2 file (R-9, D-3).
///
/// A comment line starts with `#`. An empty line and a malformed line are
/// ignored. The table keeps suffix patterns and literal patterns.
pub fn parse_globs2(text: &str) -> GlobTable {
    let mut entries = Vec::new();
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(entry) = parse_row(line) {
            entries.push(entry);
        }
    }
    entries.sort_by(|a, b| {
        b.weight
            .cmp(&a.weight)
            .then_with(|| b.pattern.len().cmp(&a.pattern.len()))
    });
    GlobTable { entries }
}

/// Parse one non-comment globs2 row.
fn parse_row(line: &str) -> Option<GlobEntry> {
    let mut parts = line.splitn(4, ':');
    let weight = parts.next()?.parse::<u32>().ok()?;
    let mime = parts.next()?;
    let pattern = parts.next()?;
    if mime.is_empty() || pattern.is_empty() {
        return None;
    }
    let flags = parts.next().unwrap_or("");
    let case_sensitive = flags.split(',').any(|flag| flag.trim() == "cs");
    let kind = glob_kind(pattern)?;
    let pattern = if case_sensitive {
        pattern.to_string()
    } else {
        pattern.to_lowercase()
    };
    Some(GlobEntry {
        weight,
        mime: mime.to_string(),
        pattern,
        case_sensitive,
        kind,
    })
}

/// Classify one glob pattern.
fn glob_kind(pattern: &str) -> Option<GlobKind> {
    if let Some(rest) = pattern.strip_prefix('*') {
        if !rest.is_empty() && !has_wildcard(rest) {
            return Some(GlobKind::Suffix);
        }
        return None;
    }
    if has_wildcard(pattern) {
        return None;
    }
    Some(GlobKind::Literal)
}

/// True when the text holds a glob wildcard.
fn has_wildcard(text: &str) -> bool {
    text.contains('*') || text.contains('?') || text.contains('[')
}

/// Get the cached globs2 table.
///
/// A missing or unreadable file gives an empty table.
fn globs2() -> &'static GlobTable {
    GLOBS2.get_or_init(|| {
        std::fs::read_to_string(GLOBS2_PATH)
            .map(|text| parse_globs2(&text))
            .unwrap_or_default()
    })
}

/// Detect the MIME type of one path (R-9, D-3).
///
/// The cache answers first and starts no child process. When the cache has no
/// match and `allow_subprocess_fallback` is true, the call runs
/// `xdg-mime query filetype <path>` with a one second timeout.
pub fn detect_mime(path: &Path, allow_subprocess_fallback: bool) -> Option<String> {
    if let Some(name) = path.file_name().and_then(|name| name.to_str())
        && let Some(mime) = globs2().lookup(name)
    {
        return Some(mime.to_string());
    }
    if allow_subprocess_fallback {
        return xdg_mime(path);
    }
    None
}

/// Ask `xdg-mime` for the MIME type of one path.
///
/// A missing program, a failed call, or a timeout gives `None`.
fn xdg_mime(path: &Path) -> Option<String> {
    let mut child = Command::new("xdg-mime")
        .arg("query")
        .arg("filetype")
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let deadline = Instant::now() + FALLBACK_TIMEOUT;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return None;
                }
                std::thread::sleep(FALLBACK_POLL);
            }
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
    let output = child.wait_with_output().ok()?;
    mime_from_output(output.status.success(), &output.stdout)
}

/// Decode the stdout of one `xdg-mime` call when the call succeeded (R-9).
fn mime_from_output(success: bool, stdout: &[u8]) -> Option<String> {
    if !success {
        return None;
    }
    let text = std::str::from_utf8(stdout).ok()?;
    let trimmed = text.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_globs2_prefers_the_higher_weight() {
        let table = parse_globs2("50:application/octet-stream:*.bin\n80:text/plain:*.bin\n");
        assert_eq!(table.lookup("file.bin"), Some("text/plain"));
    }

    #[test]
    fn parse_globs2_prefers_the_longer_multi_dot_glob() {
        let table =
            parse_globs2("50:application/gzip:*.gz\n50:application/x-compressed-tar:*.tar.gz\n");
        assert_eq!(
            table.lookup("archive.tar.gz"),
            Some("application/x-compressed-tar")
        );
        assert_eq!(table.lookup("archive.gz"), Some("application/gzip"));
    }

    #[test]
    fn parse_globs2_matches_case_insensitive_rows_without_regard_to_case() {
        let table = parse_globs2("50:text/plain:*.TXT\n");
        assert_eq!(table.lookup("notES.txt"), Some("text/plain"));
    }

    #[test]
    fn parse_globs2_keeps_a_case_sensitive_row_exact() {
        let table = parse_globs2("50:image/x-make:Makefile:cs\n50:text/x-make:makefile\n");
        assert_eq!(table.lookup("Makefile"), Some("image/x-make"));
        assert_eq!(table.lookup("makefile"), Some("text/x-make"));
        assert_eq!(table.lookup("MAKEFILE"), Some("text/x-make"));
    }

    #[test]
    fn parse_globs2_ignores_comments_blank_lines_and_bad_rows() {
        let table = parse_globs2("# comment\n\nnot-a-row\nx:text/plain:*.txt\n");
        assert_eq!(table.lookup("notes.txt"), None);
    }

    #[test]
    fn a_failed_xdg_mime_exit_returns_none() {
        assert_eq!(mime_from_output(false, b"text/plain\n"), None);
        assert_eq!(
            mime_from_output(true, b"text/plain\n"),
            Some("text/plain".to_string())
        );
        assert_eq!(mime_from_output(true, b"  \n"), None);
    }

    #[test]
    fn detect_mime_matches_from_globs2_without_subprocess_fallback() {
        let dir = tempfile::tempdir().expect("the tempdir call succeeds");
        let path = dir.path().join("sample.rs");
        std::fs::write(&path, b"fn main() {}\n").expect("the write call succeeds");
        assert_eq!(detect_mime(&path, false), Some("text/rust".to_string()));
    }
}
