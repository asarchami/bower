//! The recursive search runners (R-34, D-30).
//!
//! The command starts `fd` or `rg` as a child. It falls back to a `walkdir`
//! walk when the program is absent. The output arrives in chunks of 512 rows,
//! and a cancel keeps every row that arrived (design section 22).

use std::collections::VecDeque;
use std::env;
use std::ffi::OsStr;
use std::io::{BufRead, BufReader, Read};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdout, Command, Stdio};
use std::sync::{Arc, Mutex, mpsc};

use bower_shared::{BowerError, CancelToken, ErrorKind, Location, Result};
use walkdir::WalkDir;

use crate::walk::{WalkOptions, walk};

/// The largest row count of one recursive search (design section 22).
pub const MAX_ROWS: usize = 100_000;

/// The row count of one result chunk (design section 22).
pub const CHUNK: usize = 512;

/// The largest match count of one content search (R-10, N-2).
pub const MAX_CONTENT_MATCHES: usize = 10_000;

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

impl Engine {
    /// True when the engine can start.
    ///
    /// `fd` and `rg` need an executable file on `PATH`. `Walk` is always
    /// available.
    pub fn is_available(self) -> bool {
        match self {
            Engine::Fd => program_on_path("fd"),
            Engine::Rg => program_on_path("rg"),
            Engine::Walk | Engine::Auto => true,
        }
    }
}

pub fn program_on_path(name: &str) -> bool {
    let Some(path) = env::var_os("PATH") else {
        return false;
    };
    env::split_paths(&path).any(|dir| {
        if dir.as_os_str().is_empty() {
            return false;
        }
        is_executable_file(&dir.join(name))
    })
}

fn is_executable_file(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path)
        .map(|metadata| metadata.is_file() && metadata.permissions().mode() & 0o111 != 0)
        .unwrap_or(false)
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
/// The child prints one path per NUL byte (D-206). `Walk` and `Auto` give an
/// empty list.
pub fn argv(engine: Engine, _root: &Path, pattern: &str, max_depth: u32) -> Vec<String> {
    let depth = max_depth.to_string();
    match engine {
        Engine::Fd => vec![
            "--hidden".to_string(),
            "--max-depth".to_string(),
            depth,
            "--print0".to_string(),
            "--".to_string(),
            pattern.to_string(),
        ],
        Engine::Rg => vec![
            "--files".to_string(),
            "--hidden".to_string(),
            "--max-depth".to_string(),
            depth,
            "--null".to_string(),
            "--glob".to_string(),
            pattern.to_string(),
        ],
        Engine::Auto | Engine::Walk => Vec::new(),
    }
}

/// Read one NUL-terminated record and give the location.
///
/// The child prints one path per NUL byte. A newline stays part of the name.
/// A relative path joins the root. An empty record gives `None`.
pub fn parse_line(engine: Engine, record: &str, root: &Location) -> Option<Location> {
    if engine == Engine::Walk {
        return None;
    }
    let record = record.trim_end_matches('\0');
    if record.is_empty() {
        return None;
    }
    let path = Path::new(record);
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

/// The child argv list of one raw file listing, without the program name.
///
/// The listing prints one path per NUL byte (D-206). `Walk` and `Auto` give
/// an empty list.
pub fn raw_argv(engine: Engine, max_depth: u32) -> Vec<String> {
    let depth = max_depth.to_string();
    match engine {
        Engine::Fd => vec![
            "--type".to_string(),
            "f".to_string(),
            "--hidden".to_string(),
            "--max-depth".to_string(),
            depth,
            "--print0".to_string(),
        ],
        Engine::Rg => vec![
            "--files".to_string(),
            "--hidden".to_string(),
            "--max-depth".to_string(),
            depth,
            "--null".to_string(),
        ],
        Engine::Auto | Engine::Walk => Vec::new(),
    }
}

/// Parse raw NUL-delimited output into locations.
///
/// A newline is part of a file name, so the parser splits on NUL bytes only
/// (D-206). Empty tokens drop. `Walk` gives an empty list.
pub fn parse_raw(engine: Engine, bytes: &[u8], root: &Location) -> Vec<Location> {
    if engine == Engine::Walk {
        return Vec::new();
    }
    bytes
        .split(|&byte| byte == 0)
        .filter_map(|token| parse_raw_token(token, root))
        .collect()
}

fn parse_raw_token(token: &[u8], root: &Location) -> Option<Location> {
    if token.is_empty() {
        return None;
    }
    let path = Path::new(OsStr::from_bytes(token));
    if path.is_absolute() {
        Some(Location::new_local(path))
    } else {
        Some(root.join(path))
    }
}

/// The cancel handle of one file listing job.
///
/// A clone points at the same flag and child handle. `cancel` kills and
/// reaps the child (R-210, N-41).
#[derive(Clone, Debug)]
pub struct ScanCancel {
    cancelled: CancelToken,
    child: Arc<Mutex<Option<Child>>>,
}

impl ScanCancel {
    fn new(child: Option<Child>) -> Self {
        Self {
            cancelled: CancelToken::new(),
            child: Arc::new(Mutex::new(child)),
        }
    }

    /// Cancel the job. Every clone sees the cancel, and the child stops.
    pub fn cancel(&self) {
        self.cancelled.cancel();
        self.kill_child();
    }

    fn is_cancelled(&self) -> bool {
        self.cancelled.is_cancelled()
    }

    fn kill_child(&self) {
        let mut guard = self
            .child
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(mut child) = guard.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }

    fn take_child(&self) -> Option<Child> {
        self.child
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take()
    }
}

/// One line match from one content search.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContentMatch {
    /// The path of the file that holds the match.
    pub path: PathBuf,
    /// The one-based line number.
    pub line: u32,
    /// The one-based column number.
    pub column: u32,
    /// The text of the matched line.
    pub snippet: String,
}

/// Parse NUL-delimited `rg --vimgrep` output into match rows.
///
/// Each record is `<path>\0<line>:<col>:<text>\n`. The parser reads the path
/// bytes up to the first NUL, so a colon, space, or newline in the path stays
/// part of the path. The snippet keeps colons and spaces. Malformed records
/// drop. A relative path joins `root`.
pub fn parse_rg_vimgrep_null(bytes: &[u8], root: &Path) -> Vec<ContentMatch> {
    let mut matches = Vec::new();
    let mut remaining = bytes;
    while let Some(nul) = remaining.iter().position(|&byte| byte == 0) {
        let path_bytes = &remaining[..nul];
        remaining = &remaining[nul + 1..];
        let (payload, next) = match remaining.iter().position(|&byte| byte == b'\n') {
            Some(end) => (&remaining[..end], &remaining[end + 1..]),
            None => (remaining, &[][..]),
        };
        remaining = next;
        if path_bytes.is_empty() {
            continue;
        }
        let Some((line, column, snippet)) = parse_vimgrep_payload(payload) else {
            continue;
        };
        let path = Path::new(OsStr::from_bytes(path_bytes));
        let path = if path.is_absolute() {
            path.to_path_buf()
        } else {
            root.join(path)
        };
        matches.push(ContentMatch {
            path,
            line,
            column,
            snippet,
        });
    }
    matches
}

fn parse_vimgrep_payload(payload: &[u8]) -> Option<(u32, u32, String)> {
    let mut parts = payload.splitn(3, |&byte| byte == b':');
    let line = parse_content_number(parts.next()?)?;
    let column = parse_content_number(parts.next()?)?;
    let text = parts.next()?;
    let snippet = String::from_utf8_lossy(text)
        .trim_end_matches('\r')
        .to_string();
    Some((line, column, snippet))
}

fn parse_content_number(bytes: &[u8]) -> Option<u32> {
    if bytes.is_empty() || !bytes.iter().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    std::str::from_utf8(bytes).ok()?.parse::<u32>().ok()
}

/// One `rg` content search job below one local directory.
///
/// The job starts `rg` on a background thread and sends match chunks through
/// the receiver. A cancel kills and reaps the child (R-10, A-6, N-2).
#[derive(Debug)]
pub struct ContentSearchJob {
    cancel: ScanCancel,
    receiver: mpsc::Receiver<Vec<ContentMatch>>,
    error: Arc<Mutex<Option<String>>>,
}

impl ContentSearchJob {
    /// Start one content search of `query` below `root`.
    ///
    /// A missing `rg` program gives `ErrorKind::NotFound`.
    pub fn start(root: &Path, query: &str) -> Result<Self> {
        Self::start_program("rg", root, query)
    }

    fn start_program(program: &str, root: &Path, query: &str) -> Result<Self> {
        if !program_on_path(program) {
            return Err(BowerError::new(
                ErrorKind::NotFound,
                format!("{program} is not on PATH"),
            ));
        }
        let root = if root.is_absolute() {
            root.to_path_buf()
        } else {
            std::path::absolute(root).unwrap_or_else(|_| root.to_path_buf())
        };
        let mut child = Command::new(program)
            .args([
                "--vimgrep",
                "--null",
                "--no-heading",
                "--color",
                "never",
                "--max-count",
                "200",
                "--",
                query,
            ])
            .arg(&root)
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(BowerError::from)?;
        let Some(stdout) = child.stdout.take() else {
            let _ = child.kill();
            let _ = child.wait();
            return Err(BowerError::io(
                "the content search child has no output pipe",
            ));
        };
        let cancel = ScanCancel::new(Some(child));
        let (sender, receiver) = mpsc::channel();
        let error = Arc::new(Mutex::new(None));
        let worker_cancel = cancel.clone();
        let worker_error = Arc::clone(&error);
        let spawned = std::thread::Builder::new()
            .name("bower-content-search".to_string())
            .spawn(move || run_content_search(stdout, &root, &worker_cancel, sender, worker_error));
        if let Err(error) = spawned {
            cancel.cancel();
            return Err(BowerError::from(error));
        }
        Ok(Self {
            cancel,
            receiver,
            error,
        })
    }

    /// Give a cloneable cancel handle for this job.
    pub fn handle(&self) -> ScanCancel {
        self.cancel.clone()
    }

    /// Give the receiver of match chunks.
    pub fn receiver(&self) -> &mpsc::Receiver<Vec<ContentMatch>> {
        &self.receiver
    }

    /// The ripgrep failure message after the output closes (R-10).
    pub fn error(&self) -> Option<String> {
        self.error
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }
}

impl Drop for ContentSearchJob {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

fn run_content_search(
    stdout: ChildStdout,
    root: &Path,
    cancel: &ScanCancel,
    sender: mpsc::Sender<Vec<ContentMatch>>,
    error: Arc<Mutex<Option<String>>>,
) {
    let mut reader = BufReader::new(stdout);
    let capped = stream_content_matches(&mut reader, root, cancel, &sender);
    if capped || cancel.is_cancelled() {
        cancel.kill_child();
        return;
    }
    if let Some(mut child) = cancel.take_child() {
        match child.wait() {
            Ok(status) if status.code().is_some_and(|code| code > 1) => {
                let code = status.code().unwrap_or(0);
                *error
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(format!(
                    "ripgrep content search failed with exit code {code}"
                ));
            }
            Ok(_) => {}
            Err(failure) => {
                *error
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner()) =
                    Some(format!("ripgrep content search failed: {failure}"));
            }
        }
    }
}

/// Stream content matches in bounded chunks and stop at the global cap (R-10).
fn stream_content_matches(
    reader: &mut impl BufRead,
    root: &Path,
    cancel: &ScanCancel,
    sender: &mpsc::Sender<Vec<ContentMatch>>,
) -> bool {
    let mut line = Vec::new();
    let mut pending = Vec::new();
    let mut total = 0usize;
    loop {
        if cancel.is_cancelled() {
            return false;
        }
        line.clear();
        let read = match reader.read_until(b'\n', &mut line) {
            Ok(read) => read,
            Err(_) => return false,
        };
        if read == 0 {
            break;
        }
        for found in parse_rg_vimgrep_null(&line, root) {
            if total >= MAX_CONTENT_MATCHES {
                return true;
            }
            pending.push(found);
            total += 1;
            if pending.len() >= CHUNK && sender.send(std::mem::take(&mut pending)).is_err() {
                return false;
            }
            if total >= MAX_CONTENT_MATCHES {
                if !pending.is_empty() && sender.send(std::mem::take(&mut pending)).is_err() {
                    return false;
                }
                return true;
            }
        }
    }
    if !pending.is_empty() && sender.send(pending).is_err() {
        return false;
    }
    false
}

/// One raw file listing job below one local directory.
///
/// The job lists regular files, includes hidden entries, and skips symbolic
/// links (A-81, A-89). It streams chunks of at most `CHUNK` rows, stops the
/// child at `MAX_ROWS`, and stops on a cancel (R-210, N-41, C-38).
pub struct FileListJob {
    root: Location,
    cancel: ScanCancel,
    reader: Option<BufReader<ChildStdout>>,
    buffer: Vec<u8>,
    offset: usize,
    eof: bool,
    row_count: usize,
    truncated: bool,
    done: bool,
    walk_rows: Option<VecDeque<Location>>,
}

impl FileListJob {
    /// Start one raw file listing below `root`.
    ///
    /// The engine resolves through `choose` with an executable check. A
    /// missing program falls back to `Walk` (A-89).
    pub fn start(root: &Location, engine: Engine, max_depth: u32) -> Result<Self> {
        let resolved = choose(engine, |candidate| candidate.is_available());
        match resolved {
            Engine::Fd | Engine::Rg => {
                let Some(name) = program(resolved) else {
                    return Ok(Self::start_walk(root, max_depth));
                };
                let args = raw_argv(resolved, max_depth);
                Self::start_process(name, &args, root)
            }
            Engine::Auto | Engine::Walk => Ok(Self::start_walk(root, max_depth)),
        }
    }

    /// Give a cloneable cancel handle for this job.
    pub fn handle(&self) -> ScanCancel {
        self.cancel.clone()
    }

    /// Give the next chunk of at most `CHUNK` rows.
    ///
    /// `Ok(None)` means the job is done. A row cap or a cancel kills the
    /// child before this call returns.
    pub fn next_chunk(&mut self, size: usize) -> Result<Option<Vec<Location>>> {
        if self.cancel.is_cancelled() {
            self.stop_child();
            return Ok(None);
        }
        if self.done {
            return Ok(None);
        }
        let want = size.min(CHUNK);
        if want == 0 {
            return Ok(Some(Vec::new()));
        }
        if let Some(mut rows) = self.walk_rows.take() {
            let take = want.min(rows.len());
            let chunk: Vec<Location> = rows.drain(..take).collect();
            if rows.is_empty() {
                self.done = true;
            } else {
                self.walk_rows = Some(rows);
            }
            return Ok(if chunk.is_empty() { None } else { Some(chunk) });
        }
        self.next_child_chunk(want)
    }

    /// True when the listing stopped at `MAX_ROWS` (R-210).
    pub fn truncated(&self) -> bool {
        self.truncated
    }

    fn start_walk(root: &Location, max_depth: u32) -> Self {
        let (rows, truncated) = walk_file_rows(root, max_depth);
        let done = rows.is_empty();
        Self {
            root: root.clone(),
            cancel: ScanCancel::new(None),
            reader: None,
            buffer: Vec::new(),
            offset: 0,
            eof: true,
            row_count: rows.len(),
            truncated,
            done,
            walk_rows: if done { None } else { Some(rows) },
        }
    }

    fn start_process(program: &str, args: &[String], root: &Location) -> Result<Self> {
        let mut child = Command::new(program)
            .args(args)
            .current_dir(&root.path)
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(BowerError::from)?;
        let Some(stdout) = child.stdout.take() else {
            let _ = child.kill();
            let _ = child.wait();
            return Err(BowerError::io("the scan child has no output pipe"));
        };
        Ok(Self {
            root: root.clone(),
            cancel: ScanCancel::new(Some(child)),
            reader: Some(BufReader::new(stdout)),
            buffer: Vec::new(),
            offset: 0,
            eof: false,
            row_count: 0,
            truncated: false,
            done: false,
            walk_rows: None,
        })
    }

    fn stop_child(&mut self) {
        self.cancel.kill_child();
        self.reader = None;
        self.buffer.clear();
        self.offset = 0;
        self.eof = true;
        self.done = true;
        self.walk_rows = None;
    }

    fn compact_buffer(&mut self) {
        if self.offset == self.buffer.len() {
            self.buffer.clear();
            self.offset = 0;
        } else if self.offset > 64 * 1024 {
            self.buffer.drain(..self.offset);
            self.offset = 0;
        }
    }

    fn read_more(&mut self) -> Result<bool> {
        const READ_CHUNK: usize = 64 * 1024;
        let base = self.buffer.len();
        let Some(reader) = self.reader.as_mut() else {
            self.eof = true;
            return Ok(false);
        };
        self.buffer.resize(base + READ_CHUNK, 0);
        let result = reader.read(&mut self.buffer[base..]);
        match result {
            Ok(0) => {
                self.buffer.truncate(base);
                self.eof = true;
                Ok(false)
            }
            Ok(read) => {
                self.buffer.truncate(base + read);
                Ok(true)
            }
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {
                self.buffer.truncate(base);
                Ok(true)
            }
            Err(error) => {
                self.buffer.truncate(base);
                self.stop_child();
                Err(BowerError::from(error))
            }
        }
    }

    fn next_child_chunk(&mut self, want: usize) -> Result<Option<Vec<Location>>> {
        let mut chunk = Vec::with_capacity(want);
        loop {
            if self.cancel.is_cancelled() {
                self.stop_child();
                return Ok(None);
            }
            while chunk.len() < want {
                let Some(position) = self.buffer[self.offset..]
                    .iter()
                    .position(|&byte| byte == 0)
                else {
                    break;
                };
                let end = self.offset + position;
                let token = self.buffer[self.offset..end].to_vec();
                self.offset = end + 1;
                if let Some(row) = parse_raw_token(&token, &self.root) {
                    chunk.push(row);
                    self.row_count += 1;
                    if self.row_count >= MAX_ROWS {
                        self.truncated = true;
                        self.stop_child();
                        return Ok(Some(chunk));
                    }
                }
            }
            self.compact_buffer();
            if chunk.len() >= want {
                return Ok(Some(chunk));
            }
            if self.eof {
                let trailing = self.buffer[self.offset..].to_vec();
                self.offset = self.buffer.len();
                if let Some(row) = parse_raw_token(&trailing, &self.root) {
                    chunk.push(row);
                    self.row_count += 1;
                    if self.row_count >= MAX_ROWS {
                        self.truncated = true;
                        self.stop_child();
                        return Ok(Some(chunk));
                    }
                }
                self.stop_child();
                return Ok(if chunk.is_empty() { None } else { Some(chunk) });
            }
            if !self.read_more()? {
                continue;
            }
        }
    }
}

impl Drop for FileListJob {
    fn drop(&mut self) {
        self.cancel.kill_child();
    }
}

/// List the regular files of the fallback walk.
///
/// Hidden entries are included, symbolic links are skipped, the walk stops
/// at `max_depth`, and the result stops at `MAX_ROWS`.
fn walk_file_rows(root: &Location, max_depth: u32) -> (VecDeque<Location>, bool) {
    let depth = max_depth as usize;
    let mut rows = VecDeque::new();
    let mut truncated = false;
    let walker = WalkDir::new(&root.path)
        .min_depth(1)
        .max_depth(depth)
        .follow_links(false)
        .into_iter()
        .filter_map(|entry| entry.ok());
    for entry in walker {
        if !entry.file_type().is_file() {
            continue;
        }
        if rows.len() >= MAX_ROWS {
            truncated = true;
            break;
        }
        rows.push_back(Location::new_local(entry.path()));
    }
    let capped = truncated || rows.len() >= MAX_ROWS;
    (rows, capped)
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
            vec!["--hidden", "--max-depth", "8", "--print0", "--", "*.txt"]
                .into_iter()
                .map(String::from)
                .collect::<Vec<_>>()
        );
        let rg = argv(Engine::Rg, Path::new("/root"), "*.txt", 8);
        assert_eq!(
            rg,
            vec![
                "--files",
                "--hidden",
                "--max-depth",
                "8",
                "--null",
                "--glob",
                "*.txt"
            ]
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
        let relative = parse_line(Engine::Fd, "sub/a.txt\0", &root);
        assert_eq!(relative, Some(root.join("sub/a.txt")));
        let absolute = parse_line(Engine::Rg, "/etc/hosts\0", &root);
        assert_eq!(absolute, Some(Location::new_local("/etc/hosts")));
        let newline_name = parse_line(Engine::Fd, "a\nb\0", &root);
        assert_eq!(newline_name, Some(root.join("a\nb")));
        assert_eq!(parse_line(Engine::Fd, "", &root), None);
        assert_eq!(parse_line(Engine::Rg, "\0", &root), None);
    }

    #[test]
    fn parse_rg_vimgrep_null_keeps_colons_and_spaces() {
        let root = Path::new("/root");
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"sub: dir/name: with: colons.txt\0");
        bytes.extend_from_slice(b"12:34:let key: value = \"text with spaces\";\n");
        bytes.extend_from_slice(b"/etc/hosts\0");
        bytes.extend_from_slice(b"3:7:127.0.0.1 localhost\n");
        assert_eq!(
            parse_rg_vimgrep_null(&bytes, root),
            vec![
                ContentMatch {
                    path: PathBuf::from("/root/sub: dir/name: with: colons.txt"),
                    line: 12,
                    column: 34,
                    snippet: "let key: value = \"text with spaces\";".to_string(),
                },
                ContentMatch {
                    path: PathBuf::from("/etc/hosts"),
                    line: 3,
                    column: 7,
                    snippet: "127.0.0.1 localhost".to_string(),
                },
            ]
        );
    }

    #[test]
    fn parse_rg_vimgrep_null_skips_malformed_records() {
        let root = Path::new("/root");
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"/root/empty\0\n");
        bytes.extend_from_slice(b"\0 1:2:no path\n");
        bytes.extend_from_slice(b"/root/no-colon\0not-a-match\n");
        bytes.extend_from_slice(b"/root/bad-line\0x:2:text\n");
        bytes.extend_from_slice(b"/root/bad-col\x001:y:text\n");
        bytes.extend_from_slice(b"/root/no-text\x001:2\n");
        bytes.extend_from_slice(b"/root/ok\x001:2:snippet: with colon\n");
        bytes.extend_from_slice(b"no-nul-record\n");
        assert_eq!(
            parse_rg_vimgrep_null(&bytes, root),
            vec![ContentMatch {
                path: PathBuf::from("/root/ok"),
                line: 1,
                column: 2,
                snippet: "snippet: with colon".to_string(),
            }]
        );
        assert!(parse_rg_vimgrep_null(b"", root).is_empty());
    }

    #[test]
    fn content_search_job_reports_a_missing_program() {
        let dir = tempfile::tempdir().expect("the test root starts");
        let error = match ContentSearchJob::start_program("bower-missing-rg", dir.path(), "needle")
        {
            Ok(_) => panic!("the missing program starts a job"),
            Err(error) => error,
        };
        assert_eq!(error.kind, ErrorKind::NotFound);
        assert!(error.message.contains("bower-missing-rg"));
    }

    #[test]
    fn content_search_job_sends_ripgrep_matches() {
        if !program_on_path("rg") {
            return;
        }
        let dir = tempfile::tempdir().expect("the test root starts");
        std::fs::write(dir.path().join("sample.txt"), "alpha needle beta\nother\n")
            .expect("the file writes");
        let job = ContentSearchJob::start(dir.path(), "needle").expect("the job starts");
        let mut rows = Vec::new();
        loop {
            match job
                .receiver()
                .recv_timeout(std::time::Duration::from_secs(10))
            {
                Ok(chunk) => rows.extend(chunk),
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                    panic!("the content search stops")
                }
            }
        }
        assert_eq!(
            rows,
            vec![ContentMatch {
                path: dir.path().join("sample.txt"),
                line: 1,
                column: 7,
                snippet: "alpha needle beta".to_string(),
            }]
        );
    }

    #[test]
    fn content_search_stream_caps_matches_and_honors_cancel() {
        let mut input = Vec::new();
        for index in 0..(MAX_CONTENT_MATCHES + 25) {
            input.extend_from_slice(
                format!("/root/file.txt\0{}:1:match {index}\n", index + 1).as_bytes(),
            );
        }
        let root = Path::new("/root");
        let cancel = ScanCancel::new(None);
        let (sender, receiver) = mpsc::channel();
        let capped = stream_content_matches(
            &mut std::io::Cursor::new(input.clone()),
            root,
            &cancel,
            &sender,
        );
        assert!(capped);
        let mut count = 0usize;
        while let Ok(chunk) = receiver.try_recv() {
            count += chunk.len();
        }
        assert_eq!(count, MAX_CONTENT_MATCHES);
        let cancelling = ScanCancel::new(None);
        cancelling.cancel();
        let (sender, receiver) = mpsc::channel();
        assert!(!stream_content_matches(
            &mut std::io::Cursor::new(input),
            root,
            &cancelling,
            &sender
        ));
        assert!(receiver.try_recv().is_err());
    }

    #[test]
    fn content_search_job_surfaces_a_regex_error_exit() {
        if !program_on_path("rg") {
            return;
        }
        let dir = tempfile::tempdir().expect("the test root starts");
        std::fs::write(dir.path().join("sample.txt"), "alpha needle beta\n")
            .expect("the file writes");
        let job = ContentSearchJob::start(dir.path(), "(").expect("the job starts");
        loop {
            match job
                .receiver()
                .recv_timeout(std::time::Duration::from_secs(10))
            {
                Ok(_) => {}
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                    panic!("the content search stops")
                }
            }
        }
        let message = job.error().expect("the rg error surfaces");
        assert!(message.contains("exit code 2"), "{message}");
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

    fn process_job(root: &Location, script: &str) -> FileListJob {
        let args = vec!["-c".to_string(), script.to_string()];
        FileListJob::start_process("sh", &args, root).expect("the test child starts")
    }

    fn collect_names(job: &mut FileListJob) -> Vec<String> {
        let mut names = Vec::new();
        while let Some(chunk) = job.next_chunk(CHUNK).expect("the job continues") {
            for row in chunk {
                names.push(
                    row.file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_default(),
                );
            }
        }
        names
    }

    #[test]
    fn raw_argv_names_files_and_nul_terminators() {
        let fd: Vec<String> = ["--type", "f", "--hidden", "--max-depth", "8", "--print0"]
            .into_iter()
            .map(String::from)
            .collect();
        assert_eq!(raw_argv(Engine::Fd, 8), fd);
        let rg: Vec<String> = ["--files", "--hidden", "--max-depth", "8", "--null"]
            .into_iter()
            .map(String::from)
            .collect();
        assert_eq!(raw_argv(Engine::Rg, 8), rg);
        assert!(raw_argv(Engine::Walk, 8).is_empty());
        assert!(raw_argv(Engine::Auto, 8).is_empty());
    }

    #[test]
    fn parse_raw_splits_nul_tokens_and_keeps_newlines() {
        let root = root();
        let bytes = b"a\nb\0sub/c.txt\0/etc/hosts\0\0";
        let rows = parse_raw(Engine::Fd, bytes, &root);
        assert_eq!(
            rows,
            vec![
                root.join("a\nb"),
                root.join("sub/c.txt"),
                Location::new_local("/etc/hosts"),
            ]
        );
        assert!(parse_raw(Engine::Walk, bytes, &root).is_empty());
    }

    #[test]
    fn the_child_job_reads_nul_tokens_with_newlines() {
        let dir = tempfile::tempdir().expect("the test root starts");
        let base = Location::new_local(dir.path());
        let script = r#"printf 'a\nb\0c\0'"#;
        let mut job = process_job(&base, script);
        let rows = job
            .next_chunk(CHUNK)
            .expect("the child output reads")
            .expect("one chunk arrives");
        assert_eq!(rows, vec![base.join("a\nb"), base.join("c")]);
        assert!(job.next_chunk(CHUNK).expect("the job ends").is_none());
        assert!(!job.truncated());
    }

    #[test]
    fn walk_fallback_lists_regular_hidden_files_with_links_skipped() {
        let dir = tempfile::tempdir().expect("the test tree starts");
        let base = Location::new_local(dir.path());
        std::fs::write(dir.path().join("visible.txt"), "v").expect("the file writes");
        std::fs::write(dir.path().join(".hidden.txt"), "h").expect("the file writes");
        std::fs::create_dir_all(dir.path().join(".hidden_dir")).expect("the hidden dir starts");
        std::fs::write(dir.path().join(".hidden_dir/inner.txt"), "i").expect("the file writes");
        std::fs::create_dir_all(dir.path().join("target_dir")).expect("the target dir starts");
        std::fs::write(dir.path().join("target_dir/target.txt"), "t").expect("the file writes");
        std::os::unix::fs::symlink(
            dir.path().join("visible.txt"),
            dir.path().join("link_file.txt"),
        )
        .expect("the file link starts");
        std::os::unix::fs::symlink(dir.path().join("target_dir"), dir.path().join("link_dir"))
            .expect("the dir link starts");

        let mut job = FileListJob::start(&base, Engine::Walk, 8).expect("the walk starts");
        let mut names = collect_names(&mut job);
        names.sort();
        assert_eq!(
            names,
            vec![".hidden.txt", "inner.txt", "target.txt", "visible.txt"]
        );
    }

    #[test]
    fn walk_fallback_stops_at_max_depth() {
        let dir = tempfile::tempdir().expect("the test tree starts");
        let base = Location::new_local(dir.path());
        std::fs::write(dir.path().join("a.txt"), "a").expect("the file writes");
        std::fs::create_dir_all(dir.path().join("deep/deeper")).expect("the deep tree starts");
        std::fs::write(dir.path().join("deep/b.txt"), "b").expect("the file writes");
        std::fs::write(dir.path().join("deep/deeper/c.txt"), "c").expect("the file writes");

        let mut shallow = FileListJob::start(&base, Engine::Walk, 1).expect("the walk starts");
        let mut shallow_names = collect_names(&mut shallow);
        shallow_names.sort();
        assert_eq!(shallow_names, vec!["a.txt"]);

        let mut middle = FileListJob::start(&base, Engine::Walk, 2).expect("the walk starts");
        let mut middle_names = collect_names(&mut middle);
        middle_names.sort();
        assert_eq!(middle_names, vec!["a.txt", "b.txt"]);

        let mut deep = FileListJob::start(&base, Engine::Walk, 3).expect("the walk starts");
        let mut deep_names = collect_names(&mut deep);
        deep_names.sort();
        assert_eq!(deep_names, vec!["a.txt", "b.txt", "c.txt"]);
    }

    #[test]
    fn walk_fallback_returns_chunks_of_at_most_512() {
        let dir = tempfile::tempdir().expect("the test tree starts");
        let base = Location::new_local(dir.path());
        for index in 0..600 {
            std::fs::write(dir.path().join(format!("f{index}")), "x").expect("the file writes");
        }
        let mut job = FileListJob::start(&base, Engine::Walk, 1).expect("the walk starts");
        let first = job
            .next_chunk(900)
            .expect("the walk continues")
            .expect("one chunk arrives");
        assert_eq!(first.len(), CHUNK);
        let second = job
            .next_chunk(CHUNK)
            .expect("the walk continues")
            .expect("one chunk arrives");
        assert_eq!(second.len(), 88);
        assert!(job.next_chunk(CHUNK).expect("the walk ends").is_none());
        assert!(!job.truncated());
    }

    #[test]
    fn the_child_job_streams_chunks_of_at_most_512() {
        let dir = tempfile::tempdir().expect("the test root starts");
        let base = Location::new_local(dir.path());
        let script = r#"i=0; while [ $i -lt 1200 ]; do printf 'f%d\0' "$i"; i=$((i+1)); done"#;
        let mut job = process_job(&base, script);
        assert_eq!(
            job.next_chunk(CHUNK)
                .expect("the child continues")
                .expect("one chunk arrives")
                .len(),
            CHUNK
        );
        assert_eq!(
            job.next_chunk(900)
                .expect("the child continues")
                .expect("one chunk arrives")
                .len(),
            CHUNK
        );
        assert_eq!(
            job.next_chunk(CHUNK)
                .expect("the child continues")
                .expect("one chunk arrives")
                .len(),
            176
        );
        assert!(job.next_chunk(CHUNK).expect("the child ends").is_none());
        assert!(!job.truncated());
    }

    #[test]
    fn the_child_job_stops_at_the_row_cap() {
        let dir = tempfile::tempdir().expect("the test root starts");
        let base = Location::new_local(dir.path());
        let script = r#"i=0; while [ $i -lt 100050 ]; do printf 'f%d\0' "$i"; i=$((i+1)); done"#;
        let mut job = process_job(&base, script);
        let mut total = 0;
        while let Some(chunk) = job.next_chunk(CHUNK).expect("the child continues") {
            assert!(chunk.len() <= CHUNK);
            total += chunk.len();
        }
        assert_eq!(total, MAX_ROWS);
        assert!(job.truncated());
        assert!(
            job.cancel
                .child
                .lock()
                .expect("the child lock opens")
                .is_none()
        );
    }

    #[test]
    fn cancel_stops_the_child_and_ends_the_job() {
        let dir = tempfile::tempdir().expect("the test root starts");
        let base = Location::new_local(dir.path());
        let script = r#"printf 'a\0b\0'; exec sleep 5"#;
        let mut job = process_job(&base, script);
        let handle = job.handle();
        let cloned = handle.clone();
        let canceller = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(100));
            cloned.cancel();
        });
        let started = std::time::Instant::now();
        let next = job.next_chunk(CHUNK).expect("cancel is not an error");
        assert!(next.is_none());
        assert!(started.elapsed() < std::time::Duration::from_secs(3));
        canceller.join().expect("the cancel thread ends");
        drop(handle);
        assert!(
            job.cancel
                .child
                .lock()
                .expect("the child lock opens")
                .is_none()
        );
    }
}
