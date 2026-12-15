//! The description of one child process and its start (R-37, D-16, D-40).
//!
//! The core layer builds the description. The app starts the child. This split
//! keeps a test free of a real process. The template runs through `sh`, so
//! `$SHELL -l` and a command with a pipe work without a parser of our own.

use std::path::PathBuf;

use bower_shared::Location;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// The wait of one child (D-81).
///
/// `Detached` returns at once, and the app holds no handle. `Wait` marks the
/// one preview child, so the app keeps the handle and waits for the exit
/// (R-99).
pub enum SpawnMode {
    Detached,
    Wait,
}

#[derive(Clone, Debug, PartialEq, Eq)]
/// One child process description (D-40).
pub struct ProcessSpec {
    pub program: String,
    pub args: Vec<String>,
    pub cwd: PathBuf,
    pub mode: SpawnMode,
    /// The runtime temp file that the child reads (R-124, D-118).
    ///
    /// An archive entry has no real path, so the app writes the entry under
    /// `$XDG_RUNTIME_DIR/bower/` and starts the program on that file. The
    /// field is `None` for every other request.
    pub temp_path: Option<PathBuf>,
}

/// Describe one template command for the directory `dir` (R-37).
///
/// The program is `sh`, the arguments are `-c` and the template, and the
/// working directory is the pane directory.
pub fn spec_of(template: &str, dir: &Location) -> ProcessSpec {
    ProcessSpec {
        program: "sh".to_string(),
        args: vec!["-c".to_string(), template.to_string()],
        cwd: dir.path.clone(),
        mode: SpawnMode::Detached,
        temp_path: None,
    }
}

/// Start the child and return at once (R-37, design section 21).
///
/// The call takes no handle, so the caller waits for nothing. The child holds
/// no pipe to the app. A `Wait` child goes through the app, which keeps the
/// handle (W3-T2).
pub fn spawn(spec: &ProcessSpec) -> std::io::Result<()> {
    // The child keeps no pipe to the app and no terminal of the app, so an
    // opener that waits for a terminal cannot block the window (R-37).
    let mut command = std::process::Command::new(&spec.program);
    command
        .args(&spec.args)
        .current_dir(&spec.cwd)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    command.spawn()?;
    Ok(())
}

/// Write `input` to the stdin of one program, and wait for its exit (R-111).
///
/// The call reads no output. A `wl-copy` child forks and keeps its pipes, so a
/// read of stdout can wait for a process that never ends (D-93). The
/// `NotFound` error kind means that the program is absent.
pub fn run_feed(program: &str, args: &[&str], input: &[u8]) -> std::io::Result<()> {
    use std::io::Write;

    let mut child = std::process::Command::new(program)
        .args(args)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(input)?;
    }
    let status = child.wait()?;
    if !status.success() {
        return Err(std::io::Error::other(format!(
            "{program} exits with {status}"
        )));
    }
    Ok(())
}

/// Read the stdout of one program, with no input (R-136).
///
/// The `NotFound` error kind means that the program is absent.
pub fn run_read(program: &str, args: &[&str]) -> std::io::Result<Vec<u8>> {
    let output = std::process::Command::new(program)
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .output()?;
    if !output.status.success() {
        return Err(std::io::Error::other(format!(
            "{program} exits with {}",
            output.status
        )));
    }
    Ok(output.stdout)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_template_runs_through_the_shell_in_the_pane_directory() {
        let dir = Location::new_local("/tmp/x");
        let spec = spec_of("$SHELL -l", &dir);
        assert_eq!(spec.program, "sh");
        assert_eq!(spec.args, vec!["-c".to_string(), "$SHELL -l".to_string()]);
        assert_eq!(spec.cwd, PathBuf::from("/tmp/x"));
        assert_eq!(spec.mode, SpawnMode::Detached);
        assert_eq!(spec.temp_path, None);
    }

    #[test]
    fn a_start_of_a_real_program_answers_ok() {
        let spec = ProcessSpec {
            program: "sh".to_string(),
            args: vec!["-c".to_string(), "true".to_string()],
            cwd: std::env::temp_dir(),
            mode: SpawnMode::Detached,
            temp_path: None,
        };
        assert!(spawn(&spec).is_ok());
    }

    #[test]
    fn a_start_of_a_missing_program_answers_err() {
        let spec = ProcessSpec {
            program: "bower-no-such-program".to_string(),
            args: Vec::new(),
            cwd: std::env::temp_dir(),
            mode: SpawnMode::Detached,
            temp_path: None,
        };
        assert!(spawn(&spec).is_err());
    }
}
