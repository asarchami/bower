//! The description of one child process and its start (R-37, D-16, D-40).
//!
//! The core layer builds the description. The app starts the child. This split
//! keeps a test free of a real process. The template runs through `sh`, so
//! `$SHELL -l` and a command with a pipe work without a parser of our own.

use std::io::{self, Result};
use std::path::PathBuf;
use std::time::Duration;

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

/// The wait limit of one clipboard program call (A-4, R-12).
pub const CLIPBOARD_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(2);

/// Write `input` to the stdin of one program, and wait for its exit (R-111, R-12).
///
/// The call reads no output. A `wl-copy` child forks and keeps its pipes, so a
/// read of stdout can wait for a process that never ends (D-93). The call uses
/// `CLIPBOARD_TIMEOUT`, kills a child that does not exit, and returns
/// `ErrorKind::TimedOut`. The `NotFound` error kind means that the program is
/// absent.
pub fn run_feed(program: &str, args: &[&str], input: &[u8]) -> std::io::Result<()> {
    run_feed_timeout(program, args, input, CLIPBOARD_TIMEOUT)
}

/// Write `input` to the stdin of one program, and wait for its exit for at most `timeout` (R-12).
///
/// A helper thread writes stdin. The call polls `try_wait` until `timeout`
/// expires. On timeout, the call kills and reaps the child and returns
/// `ErrorKind::TimedOut`. The `NotFound` error kind means that the program is
/// absent.
pub fn run_feed_timeout(cmd: &str, args: &[&str], input: &[u8], limit: Duration) -> Result<()> {
    use std::io::Write;
    use std::sync::mpsc;

    let deadline = Deadline::new(cmd, limit);
    let mut child = std::process::Command::new(cmd)
        .args(args)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()?;
    let (write_tx, write_rx) = mpsc::channel();
    if let Some(mut stdin) = child.stdin.take() {
        let input = input.to_vec();
        std::thread::spawn(move || {
            let _ = write_tx.send(stdin.write_all(&input));
        });
    } else {
        let _ = write_tx.send(Ok(()));
    }
    let status = deadline.wait(&mut child)?;
    receive(&write_rx, &deadline, &mut child)?;
    if !status.success() {
        return Err(exit_error(cmd, status));
    }
    Ok(())
}

/// Read the stdout of one program, with no input (R-136, R-12).
///
/// The call uses `CLIPBOARD_TIMEOUT`, kills a child that does not exit, and
/// returns `ErrorKind::TimedOut`. The `NotFound` error kind means that the
/// program is absent.
pub fn run_read(program: &str, args: &[&str]) -> std::io::Result<Vec<u8>> {
    run_read_timeout(program, args, CLIPBOARD_TIMEOUT)
}

/// Read the stdout of one program, with no input, and wait for its exit for at most `timeout` (R-12).
///
/// A worker thread drains stdout into a channel. The call polls `try_wait`
/// until `timeout` expires. On timeout, the call kills and reaps the child and
/// returns `ErrorKind::TimedOut`. The `NotFound` error kind means that the
/// program is absent.
pub fn run_read_timeout(program: &str, args: &[&str], timeout: Duration) -> io::Result<Vec<u8>> {
    use std::io::Read;
    use std::sync::mpsc;

    let deadline = Deadline::new(program, timeout);
    let mut child = std::process::Command::new(program)
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()?;
    let mut stdout = child
        .stdout
        .take()
        .ok_or_else(|| std::io::Error::other(format!("{program} has no stdout pipe")))?;
    let (read_tx, read_rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = read_tx.send(stdout.read_to_end(&mut bytes).map(|_| bytes));
    });
    let status = deadline.wait(&mut child)?;
    let bytes = receive(&read_rx, &deadline, &mut child)?;
    if !status.success() {
        return Err(exit_error(program, status));
    }
    Ok(bytes)
}

/// One wait limit and its child controls (R-12).
struct Deadline<'a> {
    program: &'a str,
    timeout: std::time::Duration,
    at: std::time::Instant,
}

impl<'a> Deadline<'a> {
    fn new(program: &'a str, timeout: std::time::Duration) -> Self {
        Self {
            program,
            timeout,
            at: std::time::Instant::now() + timeout,
        }
    }

    fn remaining(&self) -> std::time::Duration {
        self.at.saturating_duration_since(std::time::Instant::now())
    }

    /// Kill and reap the child after the wait limit (R-12).
    fn kill(&self, child: &mut std::process::Child) -> std::io::Error {
        let _ = child.kill();
        let _ = child.wait();
        timeout_error(self.program, self.timeout)
    }

    /// Poll until the child exits or the wait limit expires (R-12).
    fn wait(&self, child: &mut std::process::Child) -> std::io::Result<std::process::ExitStatus> {
        loop {
            if let Some(status) = child.try_wait()? {
                return Ok(status);
            }
            let left = self.remaining();
            if left.is_zero() {
                return Err(self.kill(child));
            }
            std::thread::sleep(left.min(std::time::Duration::from_millis(10)));
        }
    }
}

/// Receive one helper-thread result before the deadline (R-12).
fn receive<T>(
    rx: &std::sync::mpsc::Receiver<std::io::Result<T>>,
    deadline: &Deadline<'_>,
    child: &mut std::process::Child,
) -> std::io::Result<T> {
    match rx.recv_timeout(deadline.remaining()) {
        Ok(result) => result,
        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => Err(deadline.kill(child)),
        Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => Err(std::io::Error::other(
            "the helper thread stopped without a result",
        )),
    }
}

/// Build the error for a child that exceeds its timeout (R-12).
fn timeout_error(program: &str, timeout: std::time::Duration) -> std::io::Error {
    std::io::Error::new(
        std::io::ErrorKind::TimedOut,
        format!("{program} does not exit within {timeout:?}"),
    )
}

/// Build the error for a child that exits with a failure status.
fn exit_error(program: &str, status: std::process::ExitStatus) -> std::io::Error {
    std::io::Error::other(format!("{program} exits with {status}"))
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

    #[test]
    fn a_feed_past_the_timeout_kills_the_child() {
        let started = std::time::Instant::now();
        let error = run_feed_timeout(
            "sh",
            &["-c", "sleep 10"],
            b"input",
            std::time::Duration::from_millis(100),
        )
        .expect_err("the child must time out");
        assert_eq!(error.kind(), std::io::ErrorKind::TimedOut);
        assert!(started.elapsed() < std::time::Duration::from_secs(1));
    }

    #[test]
    fn a_read_past_the_timeout_kills_the_child() {
        let started = std::time::Instant::now();
        let error = run_read_timeout(
            "sh",
            &["-c", "sleep 10"],
            std::time::Duration::from_millis(100),
        )
        .expect_err("the child must time out");
        assert_eq!(error.kind(), std::io::ErrorKind::TimedOut);
        assert!(started.elapsed() < std::time::Duration::from_secs(1));
    }

    #[test]
    fn a_missing_clipboard_program_keeps_not_found() {
        let feed = run_feed_timeout("bower-no-such-program", &[], b"input", CLIPBOARD_TIMEOUT)
            .expect_err("the program must be absent");
        assert_eq!(feed.kind(), std::io::ErrorKind::NotFound);
        let read = run_read_timeout("bower-no-such-program", &[], CLIPBOARD_TIMEOUT)
            .expect_err("the program must be absent");
        assert_eq!(read.kind(), std::io::ErrorKind::NotFound);
    }
}
