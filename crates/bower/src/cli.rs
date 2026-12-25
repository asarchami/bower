//! The command line: paths and flags (R-77, R-52, R-4, design section 12).
//!
//! The app reads paths, the help flag, the version flag, the new-window flag,
//! and the portal diagnostic flag. A `file://` URI becomes a local path.

use std::ffi::OsString;
use std::fmt;
use std::path::{Path, PathBuf};

use bower_shared::Location;

/// The help text of the app.
pub const USAGE: &str = "bower [OPTIONS] [PATH]...\n\n  PATH  a directory, or a file to put the cursor on\n\n  -h, --help       show this help\n  -V, --version    show the version\n  --new-window     open an independent window\n  --portal-check   show the portal diagnostic";

/// The hidden argument that selects the helper mode (R-105, D-86).
pub use bower_fs::elevated::ELEVATED_ARG;

/// The hidden argument that selects the portal backend mode (R-225, D-220).
pub const PORTAL_ARG: &str = "__portal";

/// The visible argument that prints the portal diagnostic (R-232, D-233).
pub const PORTAL_CHECK_ARG: &str = "--portal-check";

/// True when the first argument selects the hidden helper mode (R-105, D-86).
///
/// The helper mode takes the hidden argument only and no other argument.
pub fn elevated_mode(arguments: &[OsString]) -> bool {
    arguments
        .first()
        .is_some_and(|argument| argument == ELEVATED_ARG)
}

/// True when the first argument selects the hidden portal mode (R-225, D-220).
///
/// The portal mode runs before the regular parse, the single-instance socket,
/// and the main window boot.
pub fn portal_mode(arguments: &[OsString]) -> bool {
    arguments
        .first()
        .is_some_and(|argument| argument == PORTAL_ARG)
}

/// True when the command line asks for the portal diagnostic (R-232, D-233).
///
/// The diagnostic runs before the regular parse, the single-instance socket,
/// and the main window boot. It takes the flag only and no other argument.
pub fn portal_check_mode(arguments: &[OsString]) -> bool {
    arguments.len() == 1 && arguments[0] == PORTAL_CHECK_ARG
}

/// The arguments of one app start.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Args {
    /// The first path of the command line. A `None` value reads the current
    /// directory. The value is always `paths.first().cloned()`.
    pub path: Option<PathBuf>,
    /// Every path of the command line, in argument order (R-4, A-6).
    pub paths: Vec<PathBuf>,
    /// True when the user asks for the help text.
    pub help: bool,
    /// True when the user asks for the version.
    pub version: bool,
    /// True when the user asks for an independent window (R-4).
    pub new_window: bool,
}

/// A command line that the app cannot use.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CliError {
    /// An unknown flag that holds the argument text.
    UnknownFlag(String),
    /// A `file://` URI that does not decode to one local path.
    MalformedUri(String),
}

impl fmt::Display for CliError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownFlag(argument) => write!(f, "unknown flag: {argument}"),
            Self::MalformedUri(argument) => write!(f, "invalid file URI: {argument}"),
        }
    }
}

/// Read the command line arguments (design section 12).
///
/// `-h` and `--help` set `help`. `-V` and `--version` set `version`.
/// `--new-window` sets `new_window`. Each path argument decodes onto `paths`.
/// An argument that starts with `-` is a path only when it holds a separator.
pub fn parse(arguments: impl IntoIterator<Item = OsString>) -> Result<Args, CliError> {
    let mut args = Args::default();
    for argument in arguments {
        match argument.to_str() {
            Some("-h" | "--help") => {
                args.help = true;
                continue;
            }
            Some("-V" | "--version") => {
                args.version = true;
                continue;
            }
            Some("--new-window") => {
                args.new_window = true;
                continue;
            }
            _ => {}
        }
        if argument.to_string_lossy().starts_with('-') && !holds_separator(&argument) {
            return Err(CliError::UnknownFlag(
                argument.to_string_lossy().into_owned(),
            ));
        }
        args.paths.push(decode_path(argument)?);
    }
    args.path = args.paths.first().cloned();
    Ok(args)
}

/// Decode one path argument (R-4).
///
/// A `file://` URI decodes through the shared parser. Other text stays a local
/// path. A malformed URI or a URI for another host gives `MalformedUri`.
fn decode_path(argument: OsString) -> Result<PathBuf, CliError> {
    let Some(text) = argument.to_str() else {
        return Ok(PathBuf::from(argument));
    };
    if !text.starts_with("file://") {
        return Ok(PathBuf::from(argument));
    }
    match bower_shared::uri::parse_file_uri(text) {
        Ok(Some(path)) => Ok(path),
        Ok(None) | Err(_) => Err(CliError::MalformedUri(text.to_string())),
    }
}

/// True when the argument holds a path separator, that is a second component.
fn holds_separator(argument: &OsString) -> bool {
    Path::new(argument).components().count() > 1
}

/// The directory and the cursor name of the first tab (R-77, D-24).
///
/// No path gives `cwd` and no cursor name. A directory path gives itself and no
/// cursor name. A file path gives the parent directory and the file name. A
/// path that does not exist yet follows the file rule, because the cursor step
/// is harmless. A file at the root gives the root.
pub fn first_tab(
    path: Option<&Path>,
    cwd: &Path,
    is_dir: impl Fn(&Path) -> bool,
) -> (Location, Option<String>) {
    let Some(path) = path else {
        return (Location::new_local(cwd), None);
    };
    let full = if path.is_absolute() {
        path.to_path_buf()
    } else {
        cwd.join(path)
    };
    if is_dir(&full) {
        return (Location::new_local(&full), None);
    }
    let dir = full.parent().unwrap_or(&full);
    let name = full
        .file_name()
        .map(|name| name.to_string_lossy().into_owned());
    (Location::new_local(dir), name)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Read one command line of text arguments.
    fn parse_text(texts: &[&str]) -> Result<Args, CliError> {
        parse(texts.iter().map(OsString::from))
    }

    #[test]
    fn no_path_gives_the_current_directory() {
        let cwd = Path::new("/home/user");
        let (at, cursor) = first_tab(None, cwd, |_| true);
        assert_eq!(at, Location::new_local(cwd));
        assert_eq!(cursor, None);
    }

    #[test]
    fn a_directory_path_gives_itself() {
        let dir = Path::new("/home/user/projects");
        let (at, cursor) = first_tab(Some(dir), Path::new("/home/user"), |path| path == dir);
        assert_eq!(at, Location::new_local(dir));
        assert_eq!(cursor, None);
    }

    #[test]
    fn a_file_path_gives_the_parent_and_the_name() {
        let file = Path::new("/home/user/notes.txt");
        let (at, cursor) = first_tab(Some(file), Path::new("/home/user"), |_| false);
        assert_eq!(at, Location::new_local("/home/user"));
        assert_eq!(cursor.as_deref(), Some("notes.txt"));
    }

    #[test]
    fn a_root_file_gives_the_root() {
        let file = Path::new("/vmlinuz");
        let (at, cursor) = first_tab(Some(file), Path::new("/tmp"), |_| false);
        assert_eq!(at, Location::new_local("/"));
        assert_eq!(cursor.as_deref(), Some("vmlinuz"));
    }

    #[test]
    fn a_missing_path_gives_the_parent_and_the_name() {
        let file = Path::new("/home/user/new.txt");
        let (at, cursor) = first_tab(Some(file), Path::new("/home/user"), |_| false);
        assert_eq!(at, Location::new_local("/home/user"));
        assert_eq!(cursor.as_deref(), Some("new.txt"));
    }

    #[test]
    fn a_relative_path_resolves_against_the_current_directory() {
        let (at, cursor) = first_tab(
            Some(Path::new("notes.txt")),
            Path::new("/home/user"),
            |_| false,
        );
        assert_eq!(at, Location::new_local("/home/user"));
        assert_eq!(cursor.as_deref(), Some("notes.txt"));
    }

    #[test]
    fn the_parse_reads_one_path() -> Result<(), CliError> {
        let args = parse_text(&["/home/user"])?;
        assert_eq!(args.path, Some(PathBuf::from("/home/user")));
        assert_eq!(args.paths, vec![PathBuf::from("/home/user")]);
        assert!(!args.help);
        assert!(!args.version);
        assert!(!args.new_window);
        Ok(())
    }

    #[test]
    fn the_parse_reads_both_flags() -> Result<(), CliError> {
        let args = parse_text(&["--help", "--version"])?;
        assert!(args.help);
        assert!(args.version);
        assert_eq!(args.path, None);
        assert!(args.paths.is_empty());
        Ok(())
    }

    #[test]
    fn the_parse_reads_no_argument() {
        let args = parse_text(&[]).expect("no argument");
        assert_eq!(args, Args::default());
    }

    #[test]
    fn the_parse_reads_many_paths() -> Result<(), CliError> {
        let args = parse_text(&["/a", "/b", "/c"])?;
        assert_eq!(args.path, Some(PathBuf::from("/a")));
        assert_eq!(
            args.paths,
            vec![
                PathBuf::from("/a"),
                PathBuf::from("/b"),
                PathBuf::from("/c"),
            ]
        );
        Ok(())
    }

    #[test]
    fn the_parse_reads_new_window() -> Result<(), CliError> {
        let args = parse_text(&["--new-window", "/home/user"])?;
        assert!(args.new_window);
        assert_eq!(args.paths, vec![PathBuf::from("/home/user")]);
        Ok(())
    }

    #[test]
    fn the_parse_decodes_file_uris() -> Result<(), CliError> {
        let args = parse_text(&["file:///tmp/a%20b", "file:///home/user/notes.txt"])?;
        assert_eq!(args.path, Some(PathBuf::from("/tmp/a b")));
        assert_eq!(
            args.paths,
            vec![
                PathBuf::from("/tmp/a b"),
                PathBuf::from("/home/user/notes.txt"),
            ]
        );
        Ok(())
    }

    #[test]
    fn a_malformed_file_uri_gives_an_error() {
        let error = parse_text(&["file:///tmp/%ZZ"]).expect_err("the bad URI");
        assert_eq!(error, CliError::MalformedUri("file:///tmp/%ZZ".to_string()));
        assert!(error.to_string().contains("file:///tmp/%ZZ"));

        let remote = parse_text(&["file://example.com/tmp"]).expect_err("the remote URI");
        assert_eq!(
            remote,
            CliError::MalformedUri("file://example.com/tmp".to_string())
        );
    }

    #[test]
    fn an_unknown_flag_gives_an_error() {
        let error = parse_text(&["-x"]).expect_err("the unknown flag");
        assert_eq!(error, CliError::UnknownFlag("-x".to_string()));
        assert!(error.to_string().contains("-x"));
    }

    #[test]
    fn a_dashed_path_with_a_separator_is_a_path() -> Result<(), CliError> {
        let args = parse_text(&["-odd/dir"])?;
        assert_eq!(args.path, Some(PathBuf::from("-odd/dir")));
        assert_eq!(args.paths, vec![PathBuf::from("-odd/dir")]);
        Ok(())
    }

    #[test]
    fn a_flag_after_a_path_still_sets_the_flag() {
        let args = parse_text(&["/home/user", "-h"]).expect("the flag");
        assert!(args.help);
        assert_eq!(args.path, Some(PathBuf::from("/home/user")));
    }

    #[test]
    fn the_elevated_argument_is_matched_at_the_first_position() {
        assert!(elevated_mode(&[OsString::from(ELEVATED_ARG)]));
        assert!(elevated_mode(&[
            OsString::from(ELEVATED_ARG),
            OsString::from("/tmp")
        ]));
        assert!(!elevated_mode(&[
            OsString::from("/tmp"),
            OsString::from(ELEVATED_ARG)
        ]));
        assert!(!elevated_mode(&[]));
    }

    #[test]
    fn the_portal_argument_is_matched_at_the_first_position() {
        assert!(portal_mode(&[OsString::from(PORTAL_ARG)]));
        assert!(portal_mode(&[
            OsString::from(PORTAL_ARG),
            OsString::from("/tmp")
        ]));
        assert!(!portal_mode(&[
            OsString::from("/tmp"),
            OsString::from(PORTAL_ARG)
        ]));
        assert!(!portal_mode(&[]));
    }

    #[test]
    fn the_portal_check_argument_takes_the_flag_only() {
        assert!(portal_check_mode(&[OsString::from(PORTAL_CHECK_ARG)]));
        assert!(!portal_check_mode(&[
            OsString::from(PORTAL_CHECK_ARG),
            OsString::from("/tmp")
        ]));
        assert!(!portal_check_mode(&[
            OsString::from("/tmp"),
            OsString::from(PORTAL_CHECK_ARG)
        ]));
        assert!(!portal_check_mode(&[]));
    }
}
