//! The description of one child process and its start (R-37, D-16, D-40).
//!
//! The core layer builds the description. The app starts the child. This split
//! keeps a test free of a real process. The template runs through `sh`, so
//! `$SHELL -l` and a command with a pipe work without a parser of our own.

use std::path::PathBuf;

use bower_shared::Location;

/// The wait of one child (D-81).
///
/// `Detached` returns at once, and the app holds no handle. `Wait` marks the
/// one preview child, so the app keeps the handle and waits for the exit
/// (R-99).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpawnMode {
    Detached,
    Wait,
}

/// One child process description (D-40).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProcessSpec {
    pub program: String,
    pub args: Vec<String>,
    pub cwd: PathBuf,
    pub mode: SpawnMode,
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
    }

    #[test]
    fn a_start_of_a_real_program_answers_ok() {
        let spec = ProcessSpec {
            program: "sh".to_string(),
            args: vec!["-c".to_string(), "true".to_string()],
            cwd: std::env::temp_dir(),
            mode: SpawnMode::Detached,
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
        };
        assert!(spawn(&spec).is_err());
    }
}
