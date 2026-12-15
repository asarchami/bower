//! The favorites data file at `$XDG_DATA_HOME/bower/favorites.toml`
//! (R-153 to R-160, D-143, D-145, D-158).
//!
//! The file holds one `items` array for folder rows and one `files` array for
//! file rows. A save shortens a path under home to `~/...` in both arrays.
//! Expansion stays in `bower_core::sidebar`.

use std::io;
use std::path::{Path, PathBuf};

use bower_config::config::Favorite;
use bower_config::{FavoriteRow, FavoritesData, favorites_text, parse_favorites};

use crate::atomic::write_atomic;

/// The folder rows and the file rows of the data file (R-160, D-158).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FavoriteRows {
    /// The folder rows from the `items` array.
    pub folders: Vec<(String, String)>,
    /// The file rows from the `files` array.
    pub files: Vec<(String, String)>,
}

/// The favorites data file path: `<data_home>/bower/favorites.toml` (D-143).
///
/// A `None` value reads `$XDG_DATA_HOME`. A missing value falls back to
/// `$HOME/.local/share`. The rule matches `session::session_path`.
pub fn favorites_path(data_home: Option<PathBuf>) -> PathBuf {
    bower_shared::paths::data_home(data_home)
        .join("bower")
        .join("favorites.toml")
}

/// Load both row lists, or migrate the legacy config rows (R-154, R-160).
///
/// A missing file imports `legacy` into the folder rows and leaves the file
/// rows empty. The call writes the data file and gives the imported rows. A
/// failed migration write keeps the rows in memory and prints one line
/// (R-154, N-30). A bad file prints one line and gives no rows (N-29).
pub fn load_or_migrate(path: &Path, legacy: &[Favorite]) -> FavoriteRows {
    match std::fs::read_to_string(path) {
        Ok(text) => match parse_favorites(&text, path) {
            Ok(data) => FavoriteRows {
                folders: rows_to_pairs(data.folders),
                files: rows_to_pairs(data.files),
            },
            Err(error) => {
                report("cannot read the favorites file", path, &error);
                FavoriteRows::default()
            }
        },
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            let rows = FavoriteRows {
                folders: legacy_rows(legacy),
                files: Vec::new(),
            };
            if let Err(error) = write_favorites(path, &rows.folders, &rows.files) {
                report("cannot write the favorites file", path, &error);
            }
            rows
        }
        Err(error) => {
            report("cannot read the favorites file", path, &error);
            FavoriteRows::default()
        }
    }
}

/// Save both row lists to the data file (R-154, R-155, R-160, R-167).
///
/// A path under `home` becomes `~` or `~/...` in both lists before the write
/// (R-157). The write uses one sibling temporary file and a rename, so a
/// failure keeps the old file (N-30, D-162).
pub fn save_rows(
    path: &Path,
    folders: &[(String, String)],
    files: &[(String, String)],
    home: &Path,
) -> io::Result<()> {
    let folders = shorten_rows(folders, home);
    let files = shorten_rows(files, home);
    write_favorites(path, &folders, &files)
}

/// Shorten the paths of one row list under `home` (R-157).
fn shorten_rows(rows: &[(String, String)], home: &Path) -> Vec<(String, String)> {
    rows.iter()
        .map(|(name, path)| (name.clone(), shorten_path(path, home)))
        .collect()
}

/// Write both row lists with the data file schema and one atomic write
/// (D-145, D-158, D-162).
fn write_favorites(
    path: &Path,
    folders: &[(String, String)],
    files: &[(String, String)],
) -> io::Result<()> {
    let data = FavoritesData {
        folders: pairs_to_rows(folders),
        files: pairs_to_rows(files),
    };
    let text = favorites_text(&data).map_err(|error| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("cannot format the favorite rows: {error}"),
        )
    })?;
    write_atomic(path, &text)
}

/// Convert `(name, path)` row pairs to schema rows.
fn pairs_to_rows(pairs: &[(String, String)]) -> Vec<FavoriteRow> {
    pairs
        .iter()
        .map(|(name, path)| FavoriteRow {
            name: name.clone(),
            path: path.clone(),
        })
        .collect()
}

/// Convert parsed rows to `(name, path)` pairs.
fn rows_to_pairs(rows: Vec<FavoriteRow>) -> Vec<(String, String)> {
    rows.into_iter().map(|row| (row.name, row.path)).collect()
}

/// Convert legacy config rows to `(name, path)` pairs. A duplicate path keeps
/// the first row (R-154).
fn legacy_rows(legacy: &[Favorite]) -> Vec<(String, String)> {
    let mut rows: Vec<(String, String)> = Vec::with_capacity(legacy.len());
    for favorite in legacy {
        if rows.iter().any(|(_, path)| *path == favorite.path) {
            continue;
        }
        rows.push((favorite.name.clone(), favorite.path.clone()));
    }
    rows
}

/// Shorten a path under `home` to `~` or `~/...` (R-157).
fn shorten_path(path: &str, home: &Path) -> String {
    let Ok(rest) = Path::new(path).strip_prefix(home) else {
        return path.to_string();
    };
    let rest = rest.to_string_lossy();
    if rest.is_empty() {
        "~".to_string()
    } else {
        format!("~/{rest}")
    }
}

/// Print one error line (N-29, N-30).
fn report(action: &str, path: &Path, error: &dyn std::fmt::Display) {
    eprintln!("{}", report_line(action, path, error));
}

/// Build one error line with the action, the path, and the reason.
fn report_line(action: &str, path: &Path, error: &dyn std::fmt::Display) -> String {
    format!("{action} {}: {error}", path.display()).replace(['\n', '\r'], " ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    /// One legacy config row.
    fn legacy(name: &str, path: &str) -> Favorite {
        Favorite {
            name: name.to_string(),
            path: path.to_string(),
        }
    }

    /// One `(name, path)` row pair.
    fn pair(name: &str, path: &str) -> (String, String) {
        (name.to_string(), path.to_string())
    }

    /// Both row lists for an assertion.
    fn stored(folders: Vec<(String, String)>, files: Vec<(String, String)>) -> FavoriteRows {
        FavoriteRows { folders, files }
    }

    /// The entry names of `dir` in sorted order.
    fn entry_names(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(dir)
            .expect("the directory")
            .map(|entry| {
                entry
                    .expect("the entry")
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        names.sort();
        names
    }

    /// Run the probe test in a child process and give its stderr.
    fn probe_stderr(scenario: &str) -> String {
        let output = std::process::Command::new(std::env::current_exe().expect("the test binary"))
            .args([
                "--exact",
                "favorites::tests::probe_error_report",
                "--nocapture",
            ])
            .env("BOWER_FAVORITES_PROBE", scenario)
            .output()
            .expect("the probe process");
        assert!(output.status.success(), "the probe test must pass");
        String::from_utf8_lossy(&output.stderr).into_owned()
    }

    #[test]
    fn probe_error_report() {
        let Ok(scenario) = std::env::var("BOWER_FAVORITES_PROBE") else {
            return;
        };
        let dir = tempfile::tempdir().expect("a temp directory");
        let path = dir.path().join("bower").join("favorites.toml");
        match scenario.as_str() {
            "bad_file" => {
                fs::create_dir_all(path.parent().expect("the parent")).expect("the parent dir");
                fs::write(&path, "items = [\n").expect("the bad file");
                let _ = load_or_migrate(&path, &[]);
            }
            "failed_migration" => {
                let parent = path.parent().expect("the parent");
                fs::create_dir_all(parent).expect("the parent dir");
                set_mode(parent, 0o555);
                let _ = load_or_migrate(&path, &[legacy("Home", "~")]);
                set_mode(parent, 0o755);
            }
            other => panic!("unknown probe scenario: {other}"),
        }
    }

    #[test]
    fn a_data_home_gives_its_favorites_file() {
        assert_eq!(
            favorites_path(Some(PathBuf::from("/data"))),
            PathBuf::from("/data/bower/favorites.toml")
        );
    }

    #[test]
    fn a_missing_file_imports_the_default_config_rows() {
        let dir = tempfile::tempdir().expect("a temp directory");
        let path = dir.path().join("bower").join("favorites.toml");
        let legacy = bower_config::Config::default().favorites.items;
        let rows = load_or_migrate(&path, &legacy);
        assert_eq!(
            rows,
            stored(
                vec![pair("Home", "~"), pair("Downloads", "~/Downloads")],
                Vec::new()
            )
        );
        let text = fs::read_to_string(&path).expect("the data file");
        let parsed = parse_favorites(&text, &path).expect("the data file text");
        assert_eq!(
            parsed.folders,
            vec![
                FavoriteRow {
                    name: "Home".to_string(),
                    path: "~".to_string(),
                },
                FavoriteRow {
                    name: "Downloads".to_string(),
                    path: "~/Downloads".to_string(),
                },
            ]
        );
        assert!(
            parsed.files.is_empty(),
            "the migration leaves the files empty"
        );
    }

    #[test]
    fn a_missing_file_without_legacy_rows_writes_an_empty_file() {
        let dir = tempfile::tempdir().expect("a temp directory");
        let path = dir.path().join("favorites.toml");
        let rows = load_or_migrate(&path, &[]);
        assert_eq!(rows, FavoriteRows::default());
        assert_eq!(
            fs::read_to_string(&path).expect("the data file"),
            "items = []\nfiles = []\n"
        );
    }

    #[test]
    fn an_old_file_with_only_items_loads_with_no_file_rows() {
        let dir = tempfile::tempdir().expect("a temp directory");
        let path = dir.path().join("favorites.toml");
        fs::write(
            &path,
            "items = [\n  { name = \"Home\", path = \"~\" },\n]\n",
        )
        .expect("the old file");
        let rows = load_or_migrate(&path, &[legacy("Other", "/other")]);
        assert_eq!(rows, stored(vec![pair("Home", "~")], Vec::new()));
    }

    #[test]
    fn migration_writes_once_and_later_loads_keep_the_live_rows() {
        let dir = tempfile::tempdir().expect("a temp directory");
        let path = dir.path().join("bower").join("favorites.toml");
        let first = load_or_migrate(&path, &[legacy("Work", "/work")]);
        assert_eq!(first, stored(vec![pair("Work", "/work")], Vec::new()));
        let before = fs::read_to_string(&path).expect("the data file");
        let second = load_or_migrate(&path, &[legacy("Other", "/other")]);
        assert_eq!(second, stored(vec![pair("Work", "/work")], Vec::new()));
        assert_eq!(
            fs::read_to_string(&path).expect("the data file"),
            before,
            "a live data file is not overwritten by another migration"
        );
    }

    #[test]
    fn a_migration_keeps_the_first_row_for_a_duplicate_path() {
        let dir = tempfile::tempdir().expect("a temp directory");
        let path = dir.path().join("favorites.toml");
        let rows = load_or_migrate(
            &path,
            &[
                legacy("Home", "~"),
                legacy("Start", "~"),
                legacy("Work", "/work"),
            ],
        );
        assert_eq!(
            rows,
            stored(vec![pair("Home", "~"), pair("Work", "/work")], Vec::new())
        );
        let text = fs::read_to_string(&path).expect("the data file");
        let parsed = parse_favorites(&text, &path).expect("the data file text");
        assert_eq!(parsed.folders.len(), 2);
        assert!(parsed.files.is_empty());
    }

    #[test]
    fn a_bad_file_gives_no_rows_and_stays_as_it_is() {
        let dir = tempfile::tempdir().expect("a temp directory");
        let path = dir.path().join("favorites.toml");
        let bad = "items = [\n";
        fs::write(&path, bad).expect("the bad file");
        let rows = load_or_migrate(&path, &[legacy("Home", "~")]);
        assert_eq!(rows, FavoriteRows::default());
        assert_eq!(fs::read_to_string(&path).expect("the bad file"), bad);
    }

    #[test]
    fn a_duplicate_path_in_each_array_keeps_the_first_row() {
        let dir = tempfile::tempdir().expect("a temp directory");
        let path = dir.path().join("favorites.toml");
        fs::write(
            &path,
            "items = [\n  { name = \"Home\", path = \"~\" },\n  { name = \"Start\", path = \"~\" },\n  { name = \"Work\", path = \"/work\" },\n]\nfiles = [\n  { name = \"notes.txt\", path = \"~/notes.txt\" },\n  { name = \"Notes\", path = \"~/notes.txt\" },\n  { name = \"todo.md\", path = \"/tmp/todo.md\" },\n]\n",
        )
        .expect("the data file");
        let rows = load_or_migrate(&path, &[]);
        assert_eq!(
            rows,
            stored(
                vec![pair("Home", "~"), pair("Work", "/work")],
                vec![
                    pair("notes.txt", "~/notes.txt"),
                    pair("todo.md", "/tmp/todo.md")
                ]
            )
        );
    }

    #[test]
    fn saving_shortens_paths_under_home_for_both_lists() {
        let dir = tempfile::tempdir().expect("a temp directory");
        let path = dir.path().join("favorites.toml");
        let home = Path::new("/home/ada");
        let folders = vec![
            pair("Home", "/home/ada"),
            pair("Work", "/home/ada/work"),
            pair("Neighbor", "/home/adam/work"),
            pair("Etc", "/etc"),
            pair("Stored", "~/notes"),
        ];
        let files = vec![
            pair("Home file", "/home/ada/notes.txt"),
            pair("Work file", "/home/ada/work/todo.md"),
            pair("Elsewhere", "/opt/data.txt"),
            pair("Stored file", "~/keep.txt"),
        ];
        save_rows(&path, &folders, &files, home).expect("the favorites write");
        let loaded = load_or_migrate(&path, &[]);
        assert_eq!(
            loaded,
            stored(
                vec![
                    pair("Home", "~"),
                    pair("Work", "~/work"),
                    pair("Neighbor", "/home/adam/work"),
                    pair("Etc", "/etc"),
                    pair("Stored", "~/notes"),
                ],
                vec![
                    pair("Home file", "~/notes.txt"),
                    pair("Work file", "~/work/todo.md"),
                    pair("Elsewhere", "/opt/data.txt"),
                    pair("Stored file", "~/keep.txt"),
                ]
            )
        );
    }

    #[test]
    fn a_save_then_a_load_round_trips_both_lists_with_missing_row_fields() {
        let dir = tempfile::tempdir().expect("a temp directory");
        let path = dir.path().join("favorites.toml");
        let folders = vec![pair("Quoted \"name\"", "/tmp/it's here"), pair("Empty", "")];
        let files = vec![
            pair("notes \"one\".txt", "/tmp/it's here.txt"),
            pair("Empty file", ""),
        ];
        save_rows(&path, &folders, &files, Path::new("/home/ada")).expect("the favorites write");
        assert_eq!(load_or_migrate(&path, &[]), stored(folders, files));
    }

    #[test]
    fn a_failed_save_keeps_the_old_file_and_no_temp_file() {
        let dir = tempfile::tempdir().expect("a temp directory");
        let path = dir.path().join("favorites.toml");
        let old = "items = [\n  { name = \"Old\", path = \"/old\" },\n]\nfiles = []\n";
        fs::write(&path, old).expect("the old file");
        set_mode(dir.path(), 0o555);
        let result = save_rows(
            &path,
            &[pair("New", "/new")],
            &[pair("New file", "/new.txt")],
            Path::new("/home/ada"),
        );
        set_mode(dir.path(), 0o755);
        assert!(result.is_err(), "the save must fail");
        assert_eq!(fs::read_to_string(&path).expect("the old file"), old);
        assert_eq!(entry_names(dir.path()), vec!["favorites.toml".to_string()]);
    }

    #[test]
    fn a_failed_migration_keeps_the_imported_rows_in_memory() {
        let dir = tempfile::tempdir().expect("a temp directory");
        let parent = dir.path().join("bower");
        fs::create_dir_all(&parent).expect("the parent dir");
        set_mode(&parent, 0o555);
        let path = parent.join("favorites.toml");
        let legacy = [legacy("Home", "~"), legacy("Work", "/work")];
        let rows = load_or_migrate(&path, &legacy);
        set_mode(&parent, 0o755);
        assert_eq!(
            rows,
            stored(vec![pair("Home", "~"), pair("Work", "/work")], Vec::new())
        );
        assert!(!path.exists(), "the failed write makes no file");
    }

    #[test]
    fn a_bad_file_reports_one_line() {
        let stderr = probe_stderr("bad_file");
        assert_eq!(stderr.lines().count(), 1, "{stderr:?}");
        assert!(stderr.contains("favorites.toml"), "{stderr:?}");
    }

    #[test]
    fn a_failed_migration_reports_one_line() {
        let stderr = probe_stderr("failed_migration");
        assert_eq!(stderr.lines().count(), 1, "{stderr:?}");
        assert!(stderr.contains("favorites.toml"), "{stderr:?}");
        assert!(
            stderr.contains("cannot write the favorites file"),
            "{stderr:?}"
        );
    }

    #[test]
    fn an_error_line_replaces_line_breaks() {
        let line = report_line(
            "cannot read",
            Path::new("/tmp/favorites.toml"),
            &"line one\nline two",
        );
        assert_eq!(line, "cannot read /tmp/favorites.toml: line one line two");
        assert_eq!(line.lines().count(), 1);
    }

    /// Set the mode of one directory.
    fn set_mode(path: &Path, mode: u32) {
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).expect("the directory mode");
    }
}
