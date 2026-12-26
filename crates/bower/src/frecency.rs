//! The frecency data file at `$XDG_STATE_HOME/bower/frecency.toml`
//! (R-2, A-2, D-5).
//!
//! The file holds one top-level `entries` array of path rows. A row holds the
//! path, the score, and the last visit epoch. A load gives an empty list for a
//! missing file and for a bad file. A save uses one atomic write, so a failure
//! keeps the old file.

use std::io;
use std::path::{Path, PathBuf};

use bower_core::frecency::FrecencyRow;
use serde::{Deserialize, Serialize};

use crate::atomic::write_atomic;

/// One stored frecency row of `frecency.toml` (R-2, A-2).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct StoredRow {
    /// The directory path.
    path: String,
    /// The current score.
    score: f64,
    /// The last visit time in seconds from the Unix epoch.
    last_visit_epoch: u64,
}

/// The top-level schema of `frecency.toml` (R-2, A-2).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct FrecencyFile {
    /// The stored frecency rows.
    entries: Vec<StoredRow>,
}

/// The frecency data file path: `<state_home>/bower/frecency.toml` (R-2, A-2).
///
/// A non-empty state home gives `<state_home>/bower/frecency.toml`. A `None`
/// or empty value gives `<home>/.local/state/bower/frecency.toml`. The rule
/// matches `user_dirs_path`.
pub fn frecency_path(state_home: Option<&Path>, home: &Path) -> PathBuf {
    match state_home {
        Some(value) if !value.as_os_str().is_empty() => value.join("bower").join("frecency.toml"),
        _ => home
            .join(".local")
            .join("state")
            .join("bower")
            .join("frecency.toml"),
    }
}

/// Load the frecency rows from the data file (R-2, A-2).
///
/// A missing file gives an empty list. A bad file reports one line and gives
/// an empty list.
pub fn load(path: &Path) -> Vec<FrecencyRow> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Vec::new(),
        Err(error) => {
            report("cannot read the frecency file", path, &error);
            return Vec::new();
        }
    };
    match toml::from_str::<FrecencyFile>(&text) {
        Ok(file) => file.entries.into_iter().map(row_from_stored).collect(),
        Err(error) => {
            report("cannot read the frecency file", path, &error);
            Vec::new()
        }
    }
}

/// Save the frecency rows with one atomic write (R-2, A-2, D-5).
///
/// A failed write keeps the old file.
pub fn save(path: &Path, rows: &[FrecencyRow]) -> io::Result<()> {
    let file = FrecencyFile {
        entries: rows.iter().map(stored_from_row).collect(),
    };
    let text = toml::to_string(&file).map_err(|error| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("cannot format the frecency rows: {error}"),
        )
    })?;
    write_atomic(path, &text)
}

/// Turn one stored row into a frecency row.
fn row_from_stored(stored: StoredRow) -> FrecencyRow {
    FrecencyRow {
        path: PathBuf::from(stored.path),
        score: stored.score,
        last_visit: stored.last_visit_epoch,
    }
}

/// Turn one frecency row into a stored row.
fn stored_from_row(row: &FrecencyRow) -> StoredRow {
    StoredRow {
        path: row.path.to_string_lossy().into_owned(),
        score: row.score,
        last_visit_epoch: row.last_visit,
    }
}

/// Print one error line.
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

    /// One frecency row for a test.
    fn row(path: &str, score: f64, last_visit: u64) -> FrecencyRow {
        FrecencyRow {
            path: PathBuf::from(path),
            score,
            last_visit,
        }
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

    /// Set the mode of one directory.
    fn set_mode(path: &Path, mode: u32) {
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).expect("the directory mode");
    }

    /// Run the probe test in a child process and give its stderr.
    fn probe_stderr(scenario: &str) -> String {
        let output = std::process::Command::new(std::env::current_exe().expect("the test binary"))
            .args([
                "--exact",
                "frecency::tests::probe_error_report",
                "--nocapture",
            ])
            .env("BOWER_FRECENCY_PROBE", scenario)
            .output()
            .expect("the probe process");
        assert!(output.status.success(), "the probe test must pass");
        String::from_utf8_lossy(&output.stderr).into_owned()
    }

    #[test]
    fn probe_error_report() {
        let Ok(scenario) = std::env::var("BOWER_FRECENCY_PROBE") else {
            return;
        };
        let dir = tempfile::tempdir().expect("a temp directory");
        let path = dir.path().join("bower").join("frecency.toml");
        match scenario.as_str() {
            "bad_file" => {
                fs::create_dir_all(path.parent().expect("the parent")).expect("the parent dir");
                fs::write(&path, "entries = [\n").expect("the bad file");
                let _ = load(&path);
            }
            other => panic!("unknown probe scenario: {other}"),
        }
    }

    #[test]
    fn a_state_home_gives_its_frecency_file() {
        assert_eq!(
            frecency_path(Some(Path::new("/state")), Path::new("/home/ada")),
            PathBuf::from("/state/bower/frecency.toml")
        );
    }

    #[test]
    fn a_missing_or_empty_state_home_falls_back_to_home() {
        let expected = PathBuf::from("/home/ada/.local/state/bower/frecency.toml");
        assert_eq!(frecency_path(None, Path::new("/home/ada")), expected);
        assert_eq!(
            frecency_path(Some(Path::new("")), Path::new("/home/ada")),
            expected
        );
    }

    #[test]
    fn a_missing_file_gives_an_empty_list_and_writes_no_file() {
        let dir = tempfile::tempdir().expect("a temp directory");
        let path = dir.path().join("bower").join("frecency.toml");
        assert!(load(&path).is_empty());
        assert!(!path.exists(), "a missing file stays missing");
    }

    #[test]
    fn a_save_then_a_load_round_trips_the_frecency_rows() {
        let dir = tempfile::tempdir().expect("a temp directory");
        let path = dir.path().join("frecency.toml");
        let rows = vec![
            row("/home/ada/projects", 12.5, 1_700_000_000),
            row("/tmp/quoted \"dir\"", 3.25, 1_700_000_360),
        ];
        save(&path, &rows).expect("the frecency write");
        let loaded = load(&path);
        assert_eq!(loaded.len(), rows.len());
        for (loaded, saved) in loaded.iter().zip(rows.iter()) {
            assert_eq!(loaded.path, saved.path);
            assert_eq!(loaded.score, saved.score);
            assert_eq!(loaded.last_visit, saved.last_visit);
        }
    }

    #[test]
    fn an_empty_row_list_round_trips() {
        let dir = tempfile::tempdir().expect("a temp directory");
        let path = dir.path().join("frecency.toml");
        save(&path, &[]).expect("the frecency write");
        assert_eq!(
            fs::read_to_string(&path).expect("the data file"),
            "entries = []\n"
        );
        assert!(load(&path).is_empty());
    }

    #[test]
    fn a_malformed_file_gives_an_empty_list_without_panic() {
        let dir = tempfile::tempdir().expect("a temp directory");
        let path = dir.path().join("frecency.toml");
        fs::write(&path, "entries = [\n").expect("the bad file");
        assert!(load(&path).is_empty());
    }

    #[test]
    fn a_bad_file_reports_one_line_and_gives_no_rows() {
        let stderr = probe_stderr("bad_file");
        assert_eq!(stderr.lines().count(), 1, "{stderr:?}");
        assert!(stderr.contains("frecency.toml"), "{stderr:?}");
    }

    #[test]
    fn a_failed_save_keeps_the_old_file_and_no_temp_file() {
        let dir = tempfile::tempdir().expect("a temp directory");
        let path = dir.path().join("frecency.toml");
        let old = "entries = []\n";
        fs::write(&path, old).expect("the old file");
        set_mode(dir.path(), 0o555);
        let result = save(&path, &[row("/home/ada", 1.0, 10)]);
        set_mode(dir.path(), 0o755);
        assert!(result.is_err(), "the save must fail");
        assert_eq!(fs::read_to_string(&path).expect("the old file"), old);
        assert_eq!(entry_names(dir.path()), vec!["frecency.toml".to_string()]);
    }

    #[test]
    fn an_error_line_replaces_line_breaks() {
        let line = report_line(
            "cannot read",
            Path::new("/tmp/frecency.toml"),
            &"line one\nline two",
        );
        assert_eq!(line, "cannot read /tmp/frecency.toml: line one line two");
        assert_eq!(line.lines().count(), 1);
    }
}
