//! The pure file picker types and rules (R-226, R-227, R-235, R-238,
//! C-44, C-49, D-221, D-229).
//!
//! This module holds plain data and pure functions. It runs no D-Bus call and
//! no file system call. The `bower-portal` crate decodes D-Bus values into
//! these types. The `bower-ui` crate draws the picker view from them.

use std::ffi::{OsStr, OsString};
use std::os::unix::ffi::OsStrExt;

use bower_fs::Glob;
use bower_shared::Location;

use crate::plan::keep_both_name;

/// The byte cap of one text option (R-237).
pub const MAX_TEXT_BYTES: usize = 4096;

/// The item cap of one list option (R-237).
pub const MAX_LIST_ITEMS: usize = 1024;

/// The byte cap of one path or file name (R-237).
pub const MAX_PATH_BYTES: usize = 4096;

/// The MIME type of a name with an unknown suffix (A-115).
const UNKNOWN_MIME: &str = "application/octet-stream";

#[derive(Clone, Debug, PartialEq, Eq)]
/// The mode of one picker request (R-226, R-227).
pub enum PickerMode {
    /// Choose one or more files or folders (R-226).
    Open {
        /// True accepts several paths.
        multiple: bool,
        /// True accepts folders.
        directory: bool,
    },
    /// Choose one save path (R-227, R-238).
    Save {
        /// The `current_name` option.
        current_name: Option<String>,
        /// The `current_folder` option.
        current_folder: Option<Location>,
        /// The `current_file` option.
        current_file: Option<Location>,
    },
    /// Choose a save path for each input name (R-227).
    SaveFiles {
        /// The input names in result order.
        files: Vec<OsString>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// The syntax of one filter pattern (R-226, R-235).
pub enum FilterKind {
    /// A case-sensitive glob over the name.
    Glob,
    /// A MIME type with an optional `type/*` wildcard (A-115).
    Mime,
}

#[derive(Clone, Debug, PartialEq, Eq)]
/// One pattern of one filter (R-226).
pub struct FilterPattern {
    /// The pattern syntax.
    pub kind: FilterKind,
    /// The pattern text.
    pub pattern: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
/// One filter of a picker request (R-226, R-235).
pub struct Filter {
    /// The filter name.
    pub name: String,
    /// The patterns of the filter.
    pub patterns: Vec<FilterPattern>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
/// The control of one choice (R-235, R-238).
pub enum ChoiceKind {
    /// A combo box of value and label pairs.
    List(Vec<(String, String)>),
    /// A check box.
    Bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
/// One choice of a picker request (R-226, R-238).
pub struct Choice {
    /// The choice id.
    pub id: String,
    /// The visible label.
    pub label: String,
    /// The control of the choice.
    pub kind: ChoiceKind,
    /// The initial value. An empty value lets the picker choose (R-238).
    pub initial: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
/// One picker request (R-226, R-227).
pub struct PickerRequest {
    /// The picker mode.
    pub mode: PickerMode,
    /// The dialog title.
    pub title: String,
    /// The accept button label.
    pub accept_label: Option<String>,
    /// True asks for a modal dialog. V1 parses the flag only (D-232).
    pub modal: bool,
    /// The caller parent window handle. V1 parses the handle only (D-232).
    pub parent_window: Option<String>,
    /// The `current_folder` option for every mode (R-238, D-237).
    pub current_folder: Option<Location>,
    /// The filters of the request.
    pub filters: Vec<Filter>,
    /// The selected filter of the request.
    pub current_filter: Option<Filter>,
    /// The choices of the request, in input order.
    pub choices: Vec<Choice>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
/// The result of one picker request (R-226, R-227).
pub enum PickerOutcome {
    /// The user accepted the selection.
    Accepted {
        /// The selected paths.
        paths: Vec<Location>,
        /// One `(id, value)` pair for each input choice, in input order (R-238).
        choices: Vec<(String, String)>,
        /// The selected filter (R-235).
        current_filter: Option<Filter>,
    },
    /// The user cancelled the dialog.
    Cancelled,
    /// The picker failed and sent one error reason (R-228).
    Failed(String),
}

/// True when one filter accepts one file name (R-235, A-114).
///
/// A filter accepts the name when one pattern matches. A glob match respects
/// case. A malformed glob matches no name because the filter is advisory. The
/// caller keeps directories outside this test.
pub fn filter_matches(filter: &Filter, name: &OsStr) -> bool {
    filter.patterns.iter().any(|pattern| match pattern.kind {
        FilterKind::Glob => glob_matches(&pattern.pattern, name),
        FilterKind::Mime => mime_matches(&pattern.pattern, name),
    })
}

/// True when one glob pattern accepts one file name.
///
/// The match respects case (A-114). A malformed pattern matches no name.
fn glob_matches(pattern: &str, name: &OsStr) -> bool {
    match Glob::parse(pattern) {
        Ok(glob) => glob.is_match(&name.to_string_lossy()),
        Err(_) => false,
    }
}

/// True when one MIME pattern accepts one file name (A-115, D-229).
///
/// The suffix table maps common suffixes to MIME types. An unknown suffix
/// gives `application/octet-stream`. A pattern with a `type/*` subtype
/// wildcard matches each type in that family. `*/*` matches every name.
pub fn mime_matches(pattern: &str, name: &OsStr) -> bool {
    let pattern = pattern.trim().to_ascii_lowercase();
    let Some((want_type, want_subtype)) = pattern.split_once('/') else {
        return false;
    };
    let mime = mime_of(name);
    let (have_type, have_subtype) = mime.split_once('/').unwrap_or((mime, ""));
    let type_match = want_type == "*" || want_type == have_type;
    let subtype_match = want_subtype == "*" || want_subtype == have_subtype;
    type_match && subtype_match
}

/// The MIME type of one name from the built-in suffix table (A-115, D-229).
fn mime_of(name: &OsStr) -> &'static str {
    let Some(suffix) = suffix_of(name) else {
        return UNKNOWN_MIME;
    };
    match suffix.as_str() {
        "txt" | "text" | "log" => "text/plain",
        "md" | "markdown" => "text/markdown",
        "csv" => "text/csv",
        "html" | "htm" => "text/html",
        "css" => "text/css",
        "js" | "mjs" => "text/javascript",
        "rs" => "text/x-rust",
        "py" => "text/x-python",
        "c" | "h" => "text/x-c",
        "cpp" | "cc" | "cxx" | "hpp" => "text/x-c++",
        "sh" | "bash" | "zsh" => "text/x-shellscript",
        "json" => "application/json",
        "xml" => "application/xml",
        "yaml" | "yml" => "application/yaml",
        "toml" => "application/toml",
        "pdf" => "application/pdf",
        "zip" => "application/zip",
        "gz" | "tgz" => "application/gzip",
        "tar" => "application/x-tar",
        "bz2" => "application/x-bzip2",
        "xz" => "application/x-xz",
        "7z" => "application/x-7z-compressed",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "bmp" => "image/bmp",
        "ico" => "image/x-icon",
        "tif" | "tiff" => "image/tiff",
        "avif" => "image/avif",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "ogg" => "audio/ogg",
        "flac" => "audio/flac",
        "opus" => "audio/opus",
        "m4a" => "audio/mp4",
        "mp4" => "video/mp4",
        "mkv" => "video/x-matroska",
        "webm" => "video/webm",
        "avi" => "video/x-msvideo",
        "mov" => "video/quicktime",
        "ogv" => "video/ogg",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        _ => UNKNOWN_MIME,
    }
}

/// The lower-case suffix after the last dot of one name.
///
/// A name without a dot, a name with a leading dot only, and a name that ends
/// with a dot give `None`.
fn suffix_of(name: &OsStr) -> Option<String> {
    let bytes = name.as_bytes();
    let dot = bytes.iter().rposition(|byte| *byte == b'.')?;
    if dot == 0 || dot + 1 == bytes.len() {
        return None;
    }
    let text = String::from_utf8_lossy(&bytes[dot + 1..]);
    Some(text.to_ascii_lowercase())
}

/// The start value of one choice (R-238, A-114).
///
/// A non-empty initial value stays unchanged. An empty initial value gives
/// the first value of the first list option. A boolean choice gives `false`.
/// An empty list of options gives an empty string.
pub fn initial_choice_value(choice: &Choice) -> String {
    if !choice.initial.is_empty() {
        return choice.initial.clone();
    }
    match &choice.kind {
        ChoiceKind::List(options) => options
            .first()
            .map(|(value, _label)| value.clone())
            .unwrap_or_default(),
        ChoiceKind::Bool => "false".to_string(),
    }
}

/// True when one save name is safe inside its folder (R-227, R-237).
///
/// The name stays raw bytes. An empty name, a name longer than
/// `MAX_PATH_BYTES`, `.`, `..`, a name with `/`, and a name with NUL are
/// invalid.
pub fn valid_file_name(name: &OsStr) -> bool {
    let bytes = name.as_bytes();
    if bytes.is_empty() || bytes.len() > MAX_PATH_BYTES {
        return false;
    }
    if bytes == b"." || bytes == b".." {
        return false;
    }
    !bytes.iter().any(|byte| *byte == b'/' || *byte == 0)
}

/// A free save name beside a taken name (R-227, A-107).
///
/// A free name stays unchanged. A taken name becomes `name (1).ext` through
/// `keep_both_name`, and the number grows until `taken` is false.
pub fn unique_file_name(name: &OsStr, taken: &dyn Fn(&OsStr) -> bool) -> OsString {
    if !taken(name) {
        return name.to_os_string();
    }
    keep_both_name(name, taken)
}

#[cfg(test)]
mod tests {
    use std::os::unix::ffi::OsStringExt;

    use super::*;

    fn filter_of(kind: FilterKind, pattern: &str) -> Filter {
        Filter {
            name: "Files".to_string(),
            patterns: vec![FilterPattern {
                kind,
                pattern: pattern.to_string(),
            }],
        }
    }

    fn choice_of(kind: ChoiceKind, initial: &str) -> Choice {
        Choice {
            id: "choice".to_string(),
            label: "Choice".to_string(),
            kind,
            initial: initial.to_string(),
        }
    }

    fn combo_options() -> Vec<(String, String)> {
        vec![
            ("pdf".to_string(), "PDF".to_string()),
            ("png".to_string(), "PNG".to_string()),
        ]
    }

    #[test]
    fn a_glob_filter_is_case_sensitive() {
        let lower = filter_of(FilterKind::Glob, "*.txt");
        assert!(filter_matches(&lower, OsStr::new("notes.txt")));
        assert!(!filter_matches(&lower, OsStr::new("NOTES.TXT")));
        let upper = filter_of(FilterKind::Glob, "*.TXT");
        assert!(filter_matches(&upper, OsStr::new("NOTES.TXT")));
        assert!(!filter_matches(&upper, OsStr::new("notes.txt")));
    }

    #[test]
    fn a_filter_accepts_one_matching_pattern() {
        let filter = Filter {
            name: "Images and text".to_string(),
            patterns: vec![
                FilterPattern {
                    kind: FilterKind::Glob,
                    pattern: "*.png".to_string(),
                },
                FilterPattern {
                    kind: FilterKind::Mime,
                    pattern: "text/*".to_string(),
                },
            ],
        };
        assert!(filter_matches(&filter, OsStr::new("cat.png")));
        assert!(filter_matches(&filter, OsStr::new("notes.txt")));
        assert!(!filter_matches(&filter, OsStr::new("movie.mp4")));
    }

    #[test]
    fn a_malformed_glob_matches_no_name() {
        let filter = filter_of(FilterKind::Glob, "[abc");
        assert!(!filter_matches(&filter, OsStr::new("a")));
    }

    #[test]
    fn a_mime_type_wildcard_matches_the_type_family() {
        assert!(mime_matches("image/*", OsStr::new("cat.png")));
        assert!(mime_matches("image/*", OsStr::new("cat.svg")));
        assert!(!mime_matches("image/*", OsStr::new("notes.txt")));
        assert!(mime_matches("text/*", OsStr::new("notes.txt")));
        assert!(mime_matches("*/*", OsStr::new("cat.png")));
        assert!(mime_matches("*/*", OsStr::new("no-extension")));
    }

    #[test]
    fn a_mime_pattern_matches_one_type_and_ignores_suffix_case() {
        assert!(mime_matches("image/png", OsStr::new("cat.PNG")));
        assert!(mime_matches("image/jpeg", OsStr::new("cat.jpg")));
        assert!(!mime_matches("image/png", OsStr::new("cat.jpg")));
        assert!(mime_matches("IMAGE/PNG", OsStr::new("cat.png")));
    }

    #[test]
    fn the_last_suffix_sets_the_mime_type() {
        assert!(mime_matches(
            "application/gzip",
            OsStr::new("archive.tar.gz")
        ));
        assert!(mime_matches(
            "application/octet-stream",
            OsStr::new("report.txt.bak")
        ));
        assert!(!mime_matches("text/plain", OsStr::new("report.txt.bak")));
    }

    #[test]
    fn an_unknown_suffix_gives_octet_stream() {
        assert!(mime_matches(
            "application/octet-stream",
            OsStr::new("blob.zzz")
        ));
        assert!(mime_matches("application/*", OsStr::new("blob.zzz")));
        assert!(mime_matches(
            "application/octet-stream",
            OsStr::new("no-extension")
        ));
        assert!(!mime_matches(
            "application/octet-stream",
            OsStr::new("notes.txt")
        ));
        assert!(!mime_matches("text/*", OsStr::new("blob.zzz")));
    }

    #[test]
    fn a_mime_filter_matches_one_file_name() {
        let filter = filter_of(FilterKind::Mime, "image/*");
        assert!(filter_matches(&filter, OsStr::new("cat.webp")));
        assert!(!filter_matches(&filter, OsStr::new("notes.txt")));
    }

    #[test]
    fn a_combo_choice_starts_from_the_first_option() {
        let choice = choice_of(ChoiceKind::List(combo_options()), "");
        assert_eq!(initial_choice_value(&choice), "pdf");
    }

    #[test]
    fn a_non_empty_choice_initial_stays_unchanged() {
        let combo = choice_of(ChoiceKind::List(combo_options()), "png");
        assert_eq!(initial_choice_value(&combo), "png");
        let boolean = choice_of(ChoiceKind::Bool, "true");
        assert_eq!(initial_choice_value(&boolean), "true");
    }

    #[test]
    fn a_boolean_choice_starts_false() {
        let choice = choice_of(ChoiceKind::Bool, "");
        assert_eq!(initial_choice_value(&choice), "false");
    }

    #[test]
    fn an_empty_combo_choice_gives_an_empty_value() {
        let choice = choice_of(ChoiceKind::List(Vec::new()), "");
        assert_eq!(initial_choice_value(&choice), "");
    }

    #[test]
    fn a_bad_save_name_is_rejected() {
        assert!(!valid_file_name(OsStr::new("")));
        assert!(!valid_file_name(OsStr::new(".")));
        assert!(!valid_file_name(OsStr::new("..")));
        assert!(!valid_file_name(OsStr::new("a/b")));
        let with_nul = OsString::from_vec(b"a\0b".to_vec());
        assert!(!valid_file_name(&with_nul));
    }

    #[test]
    fn a_good_save_name_is_accepted() {
        assert!(valid_file_name(OsStr::new("notes.txt")));
        assert!(valid_file_name(OsStr::new(".bashrc")));
        let raw = OsString::from_vec(vec![b'a', 0xff]);
        assert!(valid_file_name(&raw));
    }

    #[test]
    fn a_free_name_stays_unchanged() {
        let none = |_name: &OsStr| false;
        let result = unique_file_name(OsStr::new("notes.txt"), &none);
        assert_eq!(result, OsString::from("notes.txt"));
    }

    #[test]
    fn a_collision_puts_the_number_before_the_suffix() {
        let first = |candidate: &OsStr| candidate == OsStr::new("notes.txt");
        let result = unique_file_name(OsStr::new("notes.txt"), &first);
        assert_eq!(result, OsString::from("notes (1).txt"));
        let second = |candidate: &OsStr| {
            candidate == OsStr::new("notes.txt") || candidate == OsStr::new("notes (1).txt")
        };
        let result = unique_file_name(OsStr::new("notes.txt"), &second);
        assert_eq!(result, OsString::from("notes (2).txt"));
    }

    #[test]
    fn a_collision_follows_the_keep_both_rules() {
        let no_dot = |candidate: &OsStr| candidate == OsStr::new("notes");
        let result = unique_file_name(OsStr::new("notes"), &no_dot);
        assert_eq!(result, OsString::from("notes (1)"));
        let dotfile = |candidate: &OsStr| candidate == OsStr::new(".bashrc");
        let result = unique_file_name(OsStr::new(".bashrc"), &dotfile);
        assert_eq!(result, OsString::from(".bashrc (1)"));
        let multi_dot = |candidate: &OsStr| candidate == OsStr::new("archive.tar.gz");
        let result = unique_file_name(OsStr::new("archive.tar.gz"), &multi_dot);
        assert_eq!(result, OsString::from("archive.tar (1).gz"));
    }

    #[test]
    fn the_picker_caps_match_the_design() {
        assert_eq!(MAX_TEXT_BYTES, 4096);
        assert_eq!(MAX_LIST_ITEMS, 1024);
        assert_eq!(MAX_PATH_BYTES, 4096);
        let edge = OsString::from_vec(vec![b'a'; MAX_PATH_BYTES]);
        assert!(valid_file_name(&edge));
        let over = OsString::from_vec(vec![b'a'; MAX_PATH_BYTES + 1]);
        assert!(!valid_file_name(&over));
    }
}
