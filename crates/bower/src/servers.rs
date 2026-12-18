//! The saved server data file at `$XDG_DATA_HOME/bower/servers.toml`
//! (R-4, C-2, A-5).
//!
//! The file holds one `servers` array of destination rows. A load gives an
//! empty list for a missing file and reports one line for a bad file. A save
//! uses one atomic write, so a failure keeps the old file.

use std::io;
use std::path::{Path, PathBuf};

use bower_config::{ServerRow, parse_servers, servers_text};

use crate::atomic::write_atomic;

/// The saved server data file path: `<data_home>/bower/servers.toml`
/// (R-4, A-5).
///
/// A `None` value reads `$XDG_DATA_HOME`. A missing value falls back to
/// `$HOME/.local/share`. The rule matches `favorites::favorites_path`.
pub fn servers_path(data_home: Option<PathBuf>) -> PathBuf {
    bower_shared::paths::data_home(data_home)
        .join("bower")
        .join("servers.toml")
}

/// Load the saved destination rows from the data file (R-4, A-5).
///
/// A missing file gives an empty list. A bad file reports one line and gives
/// an empty list.
pub fn load_servers(path: &Path) -> Vec<ServerRow> {
    match std::fs::read_to_string(path) {
        Ok(text) => match parse_servers(&text, path) {
            Ok(rows) => rows,
            Err(error) => {
                report("cannot read the servers file", path, &error);
                Vec::new()
            }
        },
        Err(error) if error.kind() == io::ErrorKind::NotFound => Vec::new(),
        Err(error) => {
            report("cannot read the servers file", path, &error);
            Vec::new()
        }
    }
}

/// Save the destination rows with the data file schema and one atomic write
/// (R-4, A-5).
///
/// A failed write keeps the old file.
pub fn save_servers(path: &Path, rows: &[ServerRow]) -> io::Result<()> {
    let text = servers_text(rows).map_err(|error| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("cannot format the server rows: {error}"),
        )
    })?;
    write_atomic(path, &text)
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

    /// One destination row.
    fn row(destination: &str) -> ServerRow {
        ServerRow {
            destination: destination.to_string(),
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

    /// Run the probe test in a child process and give its stderr.
    fn probe_stderr(scenario: &str) -> String {
        let output = std::process::Command::new(std::env::current_exe().expect("the test binary"))
            .args([
                "--exact",
                "servers::tests::probe_error_report",
                "--nocapture",
            ])
            .env("BOWER_SERVERS_PROBE", scenario)
            .output()
            .expect("the probe process");
        assert!(output.status.success(), "the probe test must pass");
        String::from_utf8_lossy(&output.stderr).into_owned()
    }

    #[test]
    fn probe_error_report() {
        let Ok(scenario) = std::env::var("BOWER_SERVERS_PROBE") else {
            return;
        };
        let dir = tempfile::tempdir().expect("a temp directory");
        let path = dir.path().join("bower").join("servers.toml");
        match scenario.as_str() {
            "bad_file" => {
                fs::create_dir_all(path.parent().expect("the parent")).expect("the parent dir");
                fs::write(&path, "servers = [\n").expect("the bad file");
                let _ = load_servers(&path);
            }
            other => panic!("unknown probe scenario: {other}"),
        }
    }

    #[test]
    fn a_data_home_gives_its_servers_file() {
        assert_eq!(
            servers_path(Some(PathBuf::from("/data"))),
            PathBuf::from("/data/bower/servers.toml")
        );
    }

    #[test]
    fn a_missing_file_gives_an_empty_list_and_writes_no_file() {
        let dir = tempfile::tempdir().expect("a temp directory");
        let path = dir.path().join("bower").join("servers.toml");
        assert!(load_servers(&path).is_empty());
        assert!(!path.exists(), "a missing file stays missing");
    }

    #[test]
    fn a_save_then_a_load_round_trips_the_destination_rows() {
        let dir = tempfile::tempdir().expect("a temp directory");
        let path = dir.path().join("servers.toml");
        let rows = vec![row("ada@box"), row("Quoted \"host\""), row("it's-here")];
        save_servers(&path, &rows).expect("the servers write");
        assert_eq!(load_servers(&path), rows);
    }

    #[test]
    fn an_empty_row_list_round_trips() {
        let dir = tempfile::tempdir().expect("a temp directory");
        let path = dir.path().join("servers.toml");
        save_servers(&path, &[]).expect("the servers write");
        assert_eq!(
            fs::read_to_string(&path).expect("the data file"),
            "servers = []\n"
        );
        assert!(load_servers(&path).is_empty());
    }

    #[test]
    fn a_bad_file_reports_one_line_and_gives_no_rows() {
        let stderr = probe_stderr("bad_file");
        assert_eq!(stderr.lines().count(), 1, "{stderr:?}");
        assert!(stderr.contains("servers.toml"), "{stderr:?}");
    }

    #[test]
    fn a_failed_save_keeps_the_old_file_and_no_temp_file() {
        let dir = tempfile::tempdir().expect("a temp directory");
        let path = dir.path().join("servers.toml");
        let old = "servers = [\n  { destination = \"old@box\" },\n]\n";
        fs::write(&path, old).expect("the old file");
        set_mode(dir.path(), 0o555);
        let result = save_servers(&path, &[row("new@box")]);
        set_mode(dir.path(), 0o755);
        assert!(result.is_err(), "the save must fail");
        assert_eq!(fs::read_to_string(&path).expect("the old file"), old);
        assert_eq!(entry_names(dir.path()), vec!["servers.toml".to_string()]);
    }

    #[test]
    fn an_error_line_replaces_line_breaks() {
        let line = report_line(
            "cannot read",
            Path::new("/tmp/servers.toml"),
            &"line one\nline two",
        );
        assert_eq!(line, "cannot read /tmp/servers.toml: line one line two");
        assert_eq!(line.lines().count(), 1);
    }

    /// Set the mode of one directory.
    fn set_mode(path: &Path, mode: u32) {
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).expect("the directory mode");
    }
}
