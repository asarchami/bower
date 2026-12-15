//! The recursive search runners (R-34, D-30).
//!
//! The command starts `fd` or `rg` as a child. It falls back to a `walkdir`
//! walk when the program is absent. The output arrives in chunks of 512 rows,
//! and a cancel keeps every row that arrived (design section 22).

use std::path::Path;
use std::process::{Child, Command, Stdio};

use bower_shared::{BowerError, Location, Result};

use crate::walk::{WalkOptions, walk};

/// The largest row count of one recursive search (design section 22).
pub const MAX_ROWS: usize = 100_000;

/// The row count of one result chunk (design section 22).
pub const CHUNK: usize = 512;

/// The program that runs one recursive search.
///
/// `Auto` tries `Fd`, then `Rg`, then `Walk` (D-30).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Engine {
    /// Choose the first engine that is available.
    #[default]
    Auto,
    /// The `fd` program.
    Fd,
    /// The `rg` program.
    Rg,
    /// The `walkdir` fallback.
    Walk,
}

/// Read one setting name and give the engine.
///
/// The names are `auto`, `fd`, `rg`, and `walk`. An unknown name gives
/// `Auto`.
pub fn from_setting(setting: &str) -> Engine {
    match setting.to_ascii_lowercase().as_str() {
        "fd" => Engine::Fd,
        "rg" => Engine::Rg,
        "walk" => Engine::Walk,
        _ => Engine::Auto,
    }
}

/// Resolve one engine through the availability test.
///
/// `Auto` gives the first engine that `available` accepts, in the order `Fd`,
/// `Rg`, `Walk`. A named engine falls back to `Walk` when it is absent.
pub fn choose(engine: Engine, available: impl Fn(Engine) -> bool) -> Engine {
    match engine {
        Engine::Auto => {
            if available(Engine::Fd) {
                Engine::Fd
            } else if available(Engine::Rg) {
                Engine::Rg
            } else {
                Engine::Walk
            }
        }
        Engine::Fd => named(Engine::Fd, available),
        Engine::Rg => named(Engine::Rg, available),
        Engine::Walk => Engine::Walk,
    }
}

fn named(engine: Engine, available: impl Fn(Engine) -> bool) -> Engine {
    if available(engine) {
        engine
    } else {
        Engine::Walk
    }
}

/// The program name of one engine. `Walk` and `Auto` give `None`.
pub fn program(engine: Engine) -> Option<&'static str> {
    match engine {
        Engine::Fd => Some("fd"),
        Engine::Rg => Some("rg"),
        Engine::Auto | Engine::Walk => None,
    }
}

/// The child argv list of one engine, without the program name.
///
/// The caller starts the child in `root`, so the list names no search path.
/// `Walk` and `Auto` give an empty list.
pub fn argv(engine: Engine, _root: &Path, pattern: &str, max_depth: u32) -> Vec<String> {
    let depth = max_depth.to_string();
    match engine {
        Engine::Fd => vec![
            "--hidden".to_string(),
            "--max-depth".to_string(),
            depth,
            "--".to_string(),
            pattern.to_string(),
        ],
        Engine::Rg => vec![
            "--files".to_string(),
            "--hidden".to_string(),
            "--max-depth".to_string(),
            depth,
            "--glob".to_string(),
            pattern.to_string(),
        ],
        Engine::Auto | Engine::Walk => Vec::new(),
    }
}

/// Read one output line and give the location.
///
/// The child prints one path per line. A relative path joins the root. An
/// empty line gives `None`.
pub fn parse_line(engine: Engine, line: &str, root: &Location) -> Option<Location> {
    if engine == Engine::Walk {
        return None;
    }
    let line = line.trim_end_matches(['\r', '\n']);
    if line.is_empty() {
        return None;
    }
    let path = Path::new(line);
    if path.is_absolute() {
        Some(Location::new_local(path))
    } else {
        Some(root.join(path))
    }
}

/// List the rows of the fallback walk.
///
/// The name match is a plain substring and ignores case. The walk stops at
/// `max_depth` and at `MAX_ROWS`.
pub fn walk_rows(root: &Location, pattern: &str, max_depth: usize) -> Result<Vec<Location>> {
    let options = WalkOptions {
        max_depth,
        max_rows: MAX_ROWS,
    };
    let rows = walk(root, options)?;
    let pattern = pattern.to_lowercase();
    Ok(rows
        .into_iter()
        .filter(|row| name_matches(row, &pattern))
        .collect())
}

fn name_matches(row: &Location, pattern: &str) -> bool {
    if pattern.is_empty() {
        return true;
    }
    row.file_name()
        .map(|name| name.to_string_lossy().to_lowercase().contains(pattern))
        .unwrap_or(false)
}

/// One result list that grows with the child output.
///
/// The list holds at most `MAX_ROWS` rows. A cancel stops the child and keeps
/// every row that arrived (R-34).
#[derive(Clone, Debug, Default)]
pub struct RowStream {
    /// The rows that arrived.
    pub rows: Vec<Location>,
    /// True when the stream reached its row cap or stopped.
    pub done: bool,
    /// True when the caller cancelled the search.
    pub cancelled: bool,
    cursor: usize,
}

impl RowStream {
    /// Build an empty row stream.
    pub fn new() -> Self {
        Self::default()
    }

    /// Add rows up to `MAX_ROWS`. The cap sets `done`.
    pub fn push(&mut self, rows: impl IntoIterator<Item = Location>) {
        for row in rows {
            if self.rows.len() >= MAX_ROWS {
                self.done = true;
                break;
            }
            self.rows.push(row);
        }
        if self.rows.len() >= MAX_ROWS {
            self.done = true;
        }
    }

    /// Stop the search and keep the rows that arrived.
    pub fn cancel(&mut self) {
        self.cancelled = true;
    }

    /// Take the first `size` rows that the caller did not draw yet.
    pub fn take_chunk(&mut self, size: usize) -> Vec<Location> {
        let end = self.cursor.saturating_add(size).min(self.rows.len());
        let chunk = self.rows[self.cursor..end].to_vec();
        self.cursor = end;
        chunk
    }
}

/// Start the child of one engine. `Walk` and `Auto` give `None`.
///
/// The caller resolves `Auto` with `choose` before this call. A missing
/// program gives `ErrorKind::NotFound`.
pub fn spawn(
    engine: Engine,
    root: &Location,
    pattern: &str,
    max_depth: u32,
) -> Result<Option<Child>> {
    let Some(program) = program(engine) else {
        return Ok(None);
    };
    let args = argv(engine, &root.path, pattern, max_depth);
    let child = Command::new(program)
        .args(&args)
        .current_dir(&root.path)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(BowerError::from)?;
    Ok(Some(child))
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use bower_shared::Scheme;

    fn root() -> Location {
        Location::from_parts(Scheme::Local, PathBuf::from("/root"))
    }

    #[test]
    fn argv_names_the_depth_and_the_pattern() {
        let fd = argv(Engine::Fd, Path::new("/root"), "*.txt", 8);
        assert_eq!(
            fd,
            vec!["--hidden", "--max-depth", "8", "--", "*.txt"]
                .into_iter()
                .map(String::from)
                .collect::<Vec<_>>()
        );
        let rg = argv(Engine::Rg, Path::new("/root"), "*.txt", 8);
        assert_eq!(
            rg,
            vec!["--files", "--hidden", "--max-depth", "8", "--glob", "*.txt"]
                .into_iter()
                .map(String::from)
                .collect::<Vec<_>>()
        );
        assert!(argv(Engine::Walk, Path::new("/root"), "*.txt", 8).is_empty());
        assert!(argv(Engine::Auto, Path::new("/root"), "*.txt", 8).is_empty());
    }

    #[test]
    fn program_names_the_two_children() {
        assert_eq!(program(Engine::Fd), Some("fd"));
        assert_eq!(program(Engine::Rg), Some("rg"));
        assert_eq!(program(Engine::Walk), None);
        assert_eq!(program(Engine::Auto), None);
    }

    #[test]
    fn parse_line_maps_relative_and_absolute() {
        let root = root();
        let relative = parse_line(Engine::Fd, "sub/a.txt\n", &root);
        assert_eq!(relative, Some(root.join("sub/a.txt")));
        let absolute = parse_line(Engine::Rg, "/etc/hosts\r\n", &root);
        assert_eq!(absolute, Some(Location::new_local("/etc/hosts")));
        assert_eq!(parse_line(Engine::Fd, "", &root), None);
        assert_eq!(parse_line(Engine::Rg, "\n", &root), None);
    }

    #[test]
    fn walk_rows_keeps_matching_names() {
        let dir = tempfile::tempdir().expect("the test tree starts");
        let base = Location::new_local(dir.path());
        std::fs::create_dir_all(dir.path().join("sub")).expect("the sub directory starts");
        std::fs::write(dir.path().join("a.txt"), "a").expect("the file writes");
        std::fs::write(dir.path().join("sub/b.txt"), "b").expect("the file writes");
        std::fs::write(dir.path().join("sub/c.log"), "c").expect("the file writes");

        let rows = walk_rows(&base, ".txt", 8).expect("the walk runs");
        let mut names: Vec<String> = rows
            .iter()
            .filter_map(|row| row.file_name().map(|name| name.to_string_lossy().into()))
            .collect();
        names.sort();
        assert_eq!(names, vec!["a.txt", "b.txt"]);
    }

    #[test]
    fn walk_rows_drops_a_file_below_the_depth_cap() {
        let dir = tempfile::tempdir().expect("the test tree starts");
        let base = Location::new_local(dir.path());
        std::fs::create_dir_all(dir.path().join("deep/deeper")).expect("the deep tree starts");
        std::fs::write(dir.path().join("deep/deeper/d.txt"), "d").expect("the file writes");

        let shallow = walk_rows(&base, ".txt", 2).expect("the walk runs");
        assert!(shallow.is_empty());
        let deep = walk_rows(&base, ".txt", 3).expect("the walk runs");
        assert_eq!(deep.len(), 1);
    }

    #[test]
    fn the_stream_hands_chunks_of_512() {
        let mut stream = RowStream::new();
        let rows: Vec<Location> = (0..1200)
            .map(|index| root().join(format!("row{index}")))
            .collect();
        stream.push(rows);
        assert_eq!(stream.take_chunk(CHUNK).len(), 512);
        assert_eq!(stream.take_chunk(CHUNK).len(), 512);
        assert_eq!(stream.take_chunk(CHUNK).len(), 176);
        assert!(stream.take_chunk(CHUNK).is_empty());
    }

    #[test]
    fn cancel_keeps_the_arrived_rows() {
        let mut stream = RowStream::new();
        stream.push(vec![root().join("a"), root().join("b"), root().join("c")]);
        assert_eq!(stream.take_chunk(2).len(), 2);
        stream.cancel();
        assert!(stream.cancelled);
        assert_eq!(stream.rows.len(), 3);
        assert_eq!(stream.rows[2], root().join("c"));
    }

    #[test]
    fn choose_picks_the_first_available_engine() {
        let picks_fd = choose(Engine::Auto, |engine| engine == Engine::Fd);
        assert_eq!(picks_fd, Engine::Fd);
        let picks_rg = choose(Engine::Auto, |engine| engine == Engine::Rg);
        assert_eq!(picks_rg, Engine::Rg);
        let picks_walk = choose(Engine::Auto, |_| false);
        assert_eq!(picks_walk, Engine::Walk);
    }

    #[test]
    fn choose_falls_back_to_walk_for_an_absent_named_engine() {
        assert_eq!(choose(Engine::Fd, |_| true), Engine::Fd);
        assert_eq!(choose(Engine::Rg, |_| true), Engine::Rg);
        assert_eq!(choose(Engine::Fd, |_| false), Engine::Walk);
        assert_eq!(choose(Engine::Walk, |_| false), Engine::Walk);
    }

    #[test]
    fn from_setting_reads_the_four_names() {
        assert_eq!(from_setting("auto"), Engine::Auto);
        assert_eq!(from_setting("fd"), Engine::Fd);
        assert_eq!(from_setting("rg"), Engine::Rg);
        assert_eq!(from_setting("walk"), Engine::Walk);
        assert_eq!(from_setting("other"), Engine::Auto);
    }
}
