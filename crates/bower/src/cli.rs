//! The command line: one optional path (R-77, R-52, design section 12).
//!
//! The rule is small. The app reads one path, the help flag, and the version
//! flag. A second path is an error.

use std::ffi::OsString;
use std::fmt;
use std::path::{Path, PathBuf};

use bower_shared::Location;

/// The help text of the app.
pub const USAGE: &str = "bower [PATH]\n\n  PATH  a directory, or a file to put the cursor on\n\n  -h, --help       show this help\n  -V, --version    show the version\n  --portal-check   show the portal diagnostic";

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
    /// The one path of the command line. A `None` value reads the current
    /// directory.
    pub path: Option<PathBuf>,
    /// True when the user asks for the help text.
    pub help: bool,
    /// True when the user asks for the version.
    pub version: bool,
}

/// A command line that the app cannot use.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CliError {
    /// A second path, or an unknown flag, that holds the argument text.
    TooManyPaths(String),
}

impl fmt::Display for CliError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooManyPaths(argument) => write!(f, "unexpected argument: {argument}"),
        }
    }
}

/// Read the command line arguments (design section 12).
///
/// The app reads one optional path. `-h` and `--help` set `help`. `-V` and
/// `--version` set `version`. An argument that starts with `-` is a path only
/// when it holds a separator, so a mistyped flag stops the start.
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
            _ => {}
        }
        let unknown = argument.to_string_lossy().starts_with('-') && !holds_separator(&argument);
        if unknown || args.path.is_some() {
            return Err(CliError::TooManyPaths(
                argument.to_string_lossy().into_owned(),
            ));
        }
        args.path = Some(PathBuf::from(argument));
    }
    Ok(args)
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
    fn the_parse_reads_one_path() {
        let args = parse_text(&["/home/user"]).expect("one path");
        assert_eq!(args.path, Some(PathBuf::from("/home/user")));
        assert!(!args.help);
        assert!(!args.version);
    }

    #[test]
    fn the_parse_reads_both_flags() {
        let args = parse_text(&["--help", "--version"]).expect("both flags");
        assert!(args.help);
        assert!(args.version);
        assert_eq!(args.path, None);
    }

    #[test]
    fn the_parse_reads_no_argument() {
        let args = parse_text(&[]).expect("no argument");
        assert_eq!(args, Args::default());
    }

    #[test]
    fn a_second_path_gives_an_error() {
        let error = parse_text(&["/a", "/b"]).expect_err("the second path");
        assert_eq!(error, CliError::TooManyPaths("/b".to_string()));
        assert!(error.to_string().contains("/b"));
    }

    #[test]
    fn an_unknown_flag_gives_an_error() {
        let error = parse_text(&["-x"]).expect_err("the unknown flag");
        assert_eq!(error, CliError::TooManyPaths("-x".to_string()));
    }

    #[test]
    fn a_dashed_path_with_a_separator_is_a_path() {
        let args = parse_text(&["-odd/dir"]).expect("the dashed path");
        assert_eq!(args.path, Some(PathBuf::from("-odd/dir")));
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
