//! The elevated storage over `pkexec` (R-102, R-105 to R-108, R-139).
//!
//! One call starts `pkexec <current-exe> __elevated` and sends one framed
//! request (D-84, D-85). The helper reads the request from stdin and writes
//! `Reply` frames to stdout. The helper receives no program and no config
//! value (AG-10, D-87).

use std::ffi::OsString;
use std::io::{Read, Write};
use std::ops::Range;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStderr, ChildStdin, ChildStdout, Command, ExitStatus, Stdio};
use std::sync::Arc;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use bower_shared::{
    BowerError, CancelToken, Entry, ErrorKind, Kind, Listing, Location, Perms, Result, Scheme,
};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::storage::{
    BatchItem, BatchOp, BoxReader, Mount, Progress, ProgressMsg, Storage, WatchSink, WatcherHandle,
};
use crate::wire::wire_to_time;

/// The hidden argument that selects the helper mode (R-105).
pub const ELEVATED_ARG: &str = "__elevated";

/// The program that starts the helper (C-15).
const PKEXEC: &str = "pkexec";

/// The default wait limit in seconds (design section "Data and interfaces").
const DEFAULT_TIMEOUT_SECS: u64 = 120;

/// The bytes of one frame header (D-84).
const FRAME_HEADER: usize = 4;

/// The optional system time of one call.
type TimeValue = Option<SystemTime>;

/// The poll step of a child wait.
const POLL: Duration = Duration::from_millis(10);

/// The maximum byte count of captured helper stderr.
const STDERR_LIMIT: u64 = 4096;

/// The wait limit for the helper stderr reader.
const STDERR_WAIT: Duration = Duration::from_millis(100);

/// One request to the helper (D-84).
///
/// Paths travel as bytes, so a non-UTF-8 path stays exact (R-106). The
/// optional fields carry the arguments of one operation. No field carries a
/// password or a config value (AG-10).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Request {
    /// The operation to run.
    pub op: ElevatedOp,
    /// The source paths as bytes.
    pub sources: Vec<Vec<u8>>,
    /// The items of a batch request (N-15). Each pair holds the source and
    /// the optional target.
    pub items: Vec<(Vec<u8>, Option<Vec<u8>>)>,
    /// The target path as bytes.
    pub target: Option<Vec<u8>>,
    /// The backup path as bytes.
    pub backup: Option<Vec<u8>>,
    /// The trash folder path as bytes.
    pub trash_dir: Option<Vec<u8>>,
    /// The owner id and group id for `SetOwner`.
    pub owner: Option<(u32, u32)>,
    /// The conflict policy byte.
    pub policy: u8,
    /// The permission bits for `SetPerms` or `CreateFile`.
    pub mode: Option<u32>,
    /// The access time in seconds and nanoseconds for `SetTimes`.
    pub atime: Option<(i64, u32)>,
    /// The modification time in seconds and nanoseconds for `SetTimes`.
    pub mtime: Option<(i64, u32)>,
    /// The file bytes for `Write`.
    pub data: Option<Vec<u8>>,
}

impl Request {
    /// A request for one operation with empty fields.
    pub fn new(op: ElevatedOp) -> Self {
        Self {
            op,
            sources: Vec::new(),
            items: Vec::new(),
            target: None,
            backup: None,
            trash_dir: None,
            owner: None,
            policy: 0,
            mode: None,
            atime: None,
            mtime: None,
            data: None,
        }
    }
}

/// The fixed operation list of the helper (R-107, D-87).
///
/// The list holds no shell and no program call. `file:execute` has no
/// operation (D-95).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ElevatedOp {
    /// Check that the helper runs.
    Probe,
    /// Read one directory.
    ReadDir,
    /// Read one entry.
    Stat,
    /// Copy one item.
    Copy,
    /// Move one item.
    Move,
    /// Move one item to the trash.
    Trash,
    /// Remove one item.
    Delete,
    /// Create one directory.
    CreateDir,
    /// Create one file.
    CreateFile,
    /// Create a symbolic link.
    Symlink,
    /// Create a hard link.
    HardLink,
    /// Write the permission bits.
    SetPerms,
    /// Write the owner and the group.
    SetOwner,
    /// Write the access and modification times.
    SetTimes,
    /// Restore items from the trash.
    RestoreTrash,
    /// Remove every item in the trash.
    EmptyTrash,
    /// Extract one archive.
    Extract,
    /// Compress entries into one archive.
    Compress,
    /// Write `data` into one file.
    Write,
}

/// One frame from the helper.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Reply {
    /// One directory read.
    Listing {
        /// The directory path as bytes.
        at: Vec<u8>,
        /// The entries in the read order.
        entries: Vec<WireEntry>,
    },
    /// One entry reply.
    Entry(WireEntry),
    /// One progress step of a long operation.
    Progress {
        /// The number of bytes done.
        done: u64,
        /// The total byte count when the helper reports it.
        total: Option<u64>,
    },
    /// The operation finished with one count.
    Done {
        /// The item count of the operation.
        count: u64,
    },
    /// The operation failed.
    Failed {
        /// The error class byte.
        kind: u8,
        /// The failure message.
        message: String,
        /// The path of the failed item as bytes.
        item: Option<Vec<u8>>,
    },
}

/// One directory entry on the wire.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WireEntry {
    /// The entry name as bytes.
    pub name: Vec<u8>,
    /// The entry kind byte.
    pub kind: u8,
    /// The size in bytes.
    pub size: u64,
    /// The modification time in seconds and nanoseconds.
    pub modified: Option<(i64, u32)>,
    /// The permission bits.
    pub mode: Option<u32>,
    /// The owner id.
    pub uid: u32,
    /// The group id.
    pub gid: u32,
    /// The target path as bytes.
    pub link_to: Option<Vec<u8>>,
    /// True when the name starts with a dot.
    pub hidden: bool,
}

impl WireEntry {
    /// Build one wire entry from a local entry.
    pub fn from_entry(entry: &Entry) -> Self {
        Self {
            name: entry.name.as_bytes().to_vec(),
            kind: kind_to_u8(entry.kind),
            size: entry.size,
            modified: entry.modified.and_then(time_to_wire),
            mode: entry.perms.map(|perms| perms.mode),
            uid: entry.uid,
            gid: entry.gid,
            link_to: entry
                .link_to
                .as_ref()
                .map(|at| at.path.as_os_str().as_bytes().to_vec()),
            hidden: entry.hidden,
        }
    }

    /// Build one local entry from a wire entry.
    pub fn into_entry(self) -> Entry {
        Entry {
            name: OsString::from_vec(self.name),
            kind: kind_from_u8(self.kind),
            size: self.size,
            modified: self.modified.and_then(|value| wire_to_time(value).ok()),
            atime: None,
            ctime: None,
            perms: self.mode.map(Perms::new),
            uid: self.uid,
            gid: self.gid,
            link_to: self.link_to.map(|bytes| location_from_bytes(&bytes)),
            hidden: self.hidden,
        }
    }
}

/// Encode one entry kind as a wire byte.
pub fn kind_to_u8(kind: Kind) -> u8 {
    match kind {
        Kind::Dir => 0,
        Kind::File => 1,
        Kind::Symlink => 2,
        Kind::Fifo => 3,
        Kind::Socket => 4,
        Kind::Char => 5,
        Kind::Block => 6,
    }
}

/// Decode one entry kind from a wire byte.
pub fn kind_from_u8(value: u8) -> Kind {
    match value {
        0 => Kind::Dir,
        1 => Kind::File,
        2 => Kind::Symlink,
        3 => Kind::Fifo,
        4 => Kind::Socket,
        5 => Kind::Char,
        6 => Kind::Block,
        _ => Kind::File,
    }
}

/// Encode one error class as a wire byte.
pub fn error_kind_to_u8(kind: ErrorKind) -> u8 {
    match kind {
        ErrorKind::NotFound => 0,
        ErrorKind::Denied => 1,
        ErrorKind::NotSupported => 2,
        ErrorKind::Io => 3,
        ErrorKind::CrossDevice => 7,
        ErrorKind::Conflict => 4,
        ErrorKind::Parse => 5,
        ErrorKind::Cancelled => 6,
    }
}

/// Decode one error class from a wire byte.
pub fn error_kind_from_u8(value: u8) -> ErrorKind {
    match value {
        0 => ErrorKind::NotFound,
        1 => ErrorKind::Denied,
        2 => ErrorKind::NotSupported,
        3 => ErrorKind::Io,
        4 => ErrorKind::Conflict,
        5 => ErrorKind::Parse,
        6 => ErrorKind::Cancelled,
        7 => ErrorKind::CrossDevice,
        _ => ErrorKind::Io,
    }
}

/// Encode one value as `postcard` bytes.
pub fn encode<T: Serialize>(value: &T) -> Result<Vec<u8>> {
    postcard::to_allocvec(value)
        .map_err(|error| BowerError::parse(format!("the value does not encode: {error}")))
}

/// Decode one value from `postcard` bytes.
pub fn decode<T: DeserializeOwned>(bytes: &[u8]) -> Result<T> {
    postcard::from_bytes(bytes)
        .map_err(|error| BowerError::parse(format!("the value does not decode: {error}")))
}

/// Add one `u32` little-endian length header before `bytes` (D-84).
pub fn frame(bytes: &[u8]) -> Vec<u8> {
    let len = u32::try_from(bytes.len()).expect("the frame length fits in 4 GiB");
    let mut out = Vec::with_capacity(FRAME_HEADER + bytes.len());
    out.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(bytes);
    out
}

/// Read one frame from `reader`.
///
/// The call answers `None` at a clean end of input. A short header or a short
/// body gives `ErrorKind::Parse`.
pub fn read_frame<R: Read>(reader: &mut R) -> Result<Option<Vec<u8>>> {
    let Some(header) = read_frame_header(reader)? else {
        return Ok(None);
    };
    let len = u32::from_le_bytes(header) as usize;
    let mut body = vec![0u8; len];
    match reader.read_exact(&mut body) {
        Ok(()) => Ok(Some(body)),
        Err(error) if error.kind() == std::io::ErrorKind::UnexpectedEof => Err(BowerError::new(
            ErrorKind::Parse,
            "the frame body is incomplete",
        )),
        Err(error) => Err(BowerError::from(error)),
    }
}

/// Read one full frame header, or `None` at a clean end of input.
fn read_frame_header<R: Read>(reader: &mut R) -> Result<Option<[u8; FRAME_HEADER]>> {
    let mut header = [0u8; FRAME_HEADER];
    let mut filled = 0;
    while filled < FRAME_HEADER {
        match reader.read(&mut header[filled..]) {
            Ok(0) if filled == 0 => return Ok(None),
            Ok(0) => {
                return Err(BowerError::new(
                    ErrorKind::Parse,
                    "the frame header is incomplete",
                ));
            }
            Ok(count) => filled += count,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(error) => return Err(BowerError::from(error)),
        }
    }
    Ok(Some(header))
}

/// The storage that reaches the helper through `pkexec` (R-105, D-85).
#[derive(Clone, Debug)]
pub struct ElevatedStorage {
    program: PathBuf,
    exe: PathBuf,
    timeout: Option<Duration>,
    owner: Option<(u32, u32)>,
    trash_dir: Option<PathBuf>,
}

impl ElevatedStorage {
    /// Build the storage with `pkexec`, the current executable, and the
    /// default wait limit.
    pub fn new() -> Self {
        Self::with_timeout(Some(Duration::from_secs(DEFAULT_TIMEOUT_SECS)))
    }

    /// Build the storage with `pkexec`, the current executable, and one wait
    /// limit.
    ///
    /// A `None` timeout has no limit.
    pub fn with_timeout(timeout: Option<Duration>) -> Self {
        let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("bower"));
        Self::with_pkexec(PathBuf::from(PKEXEC), exe, timeout)
    }

    /// Build the storage with one program, one helper path, and one wait limit.
    ///
    /// A test gives a fake `pkexec` here. A `None` timeout has no limit.
    pub fn with_pkexec(program: PathBuf, exe: PathBuf, timeout: Option<Duration>) -> Self {
        Self {
            program,
            exe,
            timeout,
            owner: current_owner(),
            trash_dir: user_trash_dir(),
        }
    }

    /// Prove that the helper starts and authenticates (R-103, D-112).
    ///
    /// A zero exit is success.
    pub fn probe(&self) -> Result<()> {
        let request = self.request(ElevatedOp::Probe);
        self.exchange(&request, None).map(|_| ())
    }

    /// One request with the requester owner of this process.
    fn request(&self, op: ElevatedOp) -> Request {
        let mut request = Request::new(op);
        request.owner = self.owner;
        request
    }

    /// The trash root of the requesting user as bytes (D-127).
    fn trash_dir_bytes(&self) -> Option<Vec<u8>> {
        self.trash_dir
            .as_ref()
            .map(|path| path.as_os_str().as_bytes().to_vec())
    }

    /// One request for `op` on one local source.
    fn source_request(&self, op: ElevatedOp, at: &Location) -> Result<Request> {
        ensure_local(at)?;
        let mut request = self.request(op);
        request.sources = vec![location_bytes(at)];
        Ok(request)
    }

    /// One request for `op` from one local source to one local target.
    fn pair_request(&self, op: ElevatedOp, from: &Location, to: &Location) -> Result<Request> {
        ensure_local(from)?;
        ensure_local(to)?;
        let mut request = self.request(op);
        request.sources = vec![location_bytes(from)];
        request.target = Some(location_bytes(to));
        Ok(request)
    }

    /// Start one helper, pass one request, and collect the reply frames.
    ///
    /// The timeout kills the child. The call waits on the caller thread, which
    /// is a worker (N-16). A helper error reply gives the mapped error.
    fn exchange(&self, request: &Request, watch: Option<&Progress>) -> Result<Vec<Reply>> {
        let framed = frame(&encode(request)?);
        let (mut child, io, stderr) = self.spawn_helper(framed)?;
        let deadline = Deadline::start(self.timeout);
        let (sender, receiver) = mpsc::channel::<Result<Reply>>();
        std::thread::scope(|scope| {
            pump_frames(scope, io, sender);
            let collected = collect_replies(&receiver, deadline, watch);
            finish_exchange(FinishState {
                child: &mut child,
                deadline,
                exchange: collected,
                stderr,
            })
        })
    }

    /// Start one helper with piped stdin, stdout, and stderr.
    fn spawn_helper(&self, framed: Vec<u8>) -> Result<(Child, HelperIo, mpsc::Receiver<String>)> {
        let mut command = Command::new(&self.program);
        command
            .arg(&self.exe)
            .arg(ELEVATED_ARG)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = spawn_piped(&mut command, &self.program)?;
        let (Some(stdin), Some(stdout), Some(stderr)) =
            (child.stdin.take(), child.stdout.take(), child.stderr.take())
        else {
            let _ = child.kill();
            let _ = child.wait();
            return Err(BowerError::new(ErrorKind::Io, "the helper holds no pipes"));
        };
        Ok((
            child,
            HelperIo {
                framed,
                stdin,
                stdout,
            },
            capture_stderr(stderr),
        ))
    }
}

/// Start one command with piped standard streams.
fn spawn_piped(command: &mut Command, program: &Path) -> Result<Child> {
    command.spawn().map_err(|error| {
        let kind = spawn_error_kind(&error);
        BowerError::new(
            kind,
            format!("{} starts no helper: {error}", program.display()),
        )
    })
}

/// Map one spawn error to the Bower error kind.
fn spawn_error_kind(error: &std::io::Error) -> ErrorKind {
    match error.kind() {
        std::io::ErrorKind::NotFound => ErrorKind::NotFound,
        std::io::ErrorKind::PermissionDenied => ErrorKind::Denied,
        _ => ErrorKind::Io,
    }
}

/// Drain the helper stderr on a detached thread with a byte cap.
fn capture_stderr(stderr: ChildStderr) -> mpsc::Receiver<String> {
    let (sender, receiver) = mpsc::channel();
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let mut reader = stderr.take(STDERR_LIMIT);
        let _ = reader.read_to_end(&mut bytes);
        let text = String::from_utf8_lossy(&bytes).trim().to_string();
        let _ = sender.send(text);
    });
    receiver
}

/// The request frame and pipes of one started helper.
struct HelperIo {
    framed: Vec<u8>,
    stdin: ChildStdin,
    stdout: ChildStdout,
}

/// The state of one helper exchange while replies arrive.
struct Exchange {
    replies: Vec<Reply>,
    failure: Option<BowerError>,
    timed_out: bool,
    status: Option<ExitStatus>,
}

impl Exchange {
    fn new() -> Self {
        Self {
            replies: Vec::new(),
            failure: None,
            timed_out: false,
            status: None,
        }
    }
}

/// The wait limit of one helper exchange.
#[derive(Clone, Copy)]
struct Deadline {
    at: Option<Instant>,
}

impl Deadline {
    /// Start the wait limit from one optional duration.
    fn start(limit: Option<Duration>) -> Self {
        Self {
            at: limit.map(|limit| Instant::now() + limit),
        }
    }

    /// The time left before the limit, or `None` when there is no limit.
    fn left(&self) -> Option<Duration> {
        self.at
            .map(|at| at.saturating_duration_since(Instant::now()))
    }
}

/// Write the request frame and forward every reply frame on `sender`.
fn pump_frames<'scope, 'env>(
    scope: &'scope std::thread::Scope<'scope, 'env>,
    io: HelperIo,
    sender: mpsc::Sender<Result<Reply>>,
) {
    scope.spawn(move || {
        let mut stdin = io.stdin;
        let _ = stdin.write_all(&io.framed);
        let _ = stdin.flush();
    });
    scope.spawn(move || {
        forward_frames(io.stdout, sender);
    });
}

/// Decode every reply frame from `stdout` and send it to the collector.
fn forward_frames(mut stdout: ChildStdout, sender: mpsc::Sender<Result<Reply>>) {
    loop {
        let bytes = match read_frame(&mut stdout) {
            Ok(Some(bytes)) => bytes,
            Ok(None) => return,
            Err(error) => {
                let _ = sender.send(Err(error));
                return;
            }
        };
        let reply = match decode::<Reply>(&bytes) {
            Ok(reply) => reply,
            Err(error) => {
                let _ = sender.send(Err(error));
                return;
            }
        };
        if sender.send(Ok(reply)).is_err() {
            return;
        }
    }
}

/// The result of one wait for a reply frame.
enum Wait {
    Reply(Result<Reply>),
    Timeout,
    Closed,
}

/// Wait for one reply frame until the deadline.
fn wait_reply(receiver: &mpsc::Receiver<Result<Reply>>, deadline: Deadline) -> Wait {
    match deadline.left() {
        Some(left) => match receiver.recv_timeout(left) {
            Ok(value) => Wait::Reply(value),
            Err(RecvTimeoutError::Timeout) => Wait::Timeout,
            Err(RecvTimeoutError::Disconnected) => Wait::Closed,
        },
        None => match receiver.recv() {
            Ok(value) => Wait::Reply(value),
            Err(_) => Wait::Closed,
        },
    }
}

/// Collect the replies until `Done`, a failure, or the deadline.
fn collect_replies(
    receiver: &mpsc::Receiver<Result<Reply>>,
    deadline: Deadline,
    watch: Option<&Progress>,
) -> Exchange {
    let mut exchange = Exchange::new();
    loop {
        let received = match wait_reply(receiver, deadline) {
            Wait::Reply(value) => value,
            Wait::Timeout => {
                exchange.timed_out = true;
                break;
            }
            Wait::Closed => break,
        };
        if handle_reply(received, watch, &mut exchange) {
            break;
        }
    }
    exchange
}

/// Apply one reply to `exchange`, and answer true when collection ends.
fn handle_reply(
    received: Result<Reply>,
    watch: Option<&Progress>,
    exchange: &mut Exchange,
) -> bool {
    match received {
        Ok(Reply::Progress { done, .. }) => {
            if let Some(watch) = watch {
                watch.send(ProgressMsg::Bytes(done));
            }
            false
        }
        Ok(Reply::Failed {
            kind,
            message,
            item,
        }) => {
            exchange.failure = Some(failure_of_reply(kind, message, item));
            true
        }
        Ok(reply) => {
            let done = matches!(reply, Reply::Done { .. });
            exchange.replies.push(reply);
            done
        }
        Err(error) => {
            exchange.failure = Some(error);
            true
        }
    }
}

/// The state of one helper exchange at completion.
struct FinishState<'a> {
    child: &'a mut Child,
    deadline: Deadline,
    exchange: Exchange,
    stderr: mpsc::Receiver<String>,
}

/// Wait for the child and apply the exchange error precedence.
fn finish_exchange(state: FinishState<'_>) -> Result<Vec<Reply>> {
    let FinishState {
        child,
        deadline,
        mut exchange,
        stderr,
    } = state;
    match wait_child(child, deadline) {
        Some(exit) => exchange.status = Some(exit),
        None => {
            let _ = child.kill();
            let _ = child.wait();
            exchange.timed_out = true;
        }
    }
    if let Some(error) = exchange.failure {
        return Err(append_stderr(error, &stderr));
    }
    if exchange.timed_out {
        return Err(append_stderr(
            BowerError::new(ErrorKind::Io, "the helper wait timed out"),
            &stderr,
        ));
    }
    let Some(status) = exchange.status else {
        return Err(BowerError::new(
            ErrorKind::Io,
            "the helper gave no exit status",
        ));
    };
    if !status.success() {
        return Err(append_stderr(
            BowerError::new(ErrorKind::Denied, format!("the helper exits with {status}")),
            &stderr,
        ));
    }
    Ok(exchange.replies)
}

/// Append the captured helper stderr text to one error message.
fn append_stderr(mut error: BowerError, receiver: &mpsc::Receiver<String>) -> BowerError {
    if let Ok(text) = receiver.recv_timeout(STDERR_WAIT)
        && !text.is_empty()
    {
        error.message = format!("{}: {text}", error.message);
    }
    error
}

impl Default for ElevatedStorage {
    fn default() -> Self {
        Self::new()
    }
}

impl Storage for ElevatedStorage {
    fn read_dir(&self, at: &Location) -> Result<Listing> {
        let request = self.source_request(ElevatedOp::ReadDir, at)?;
        let replies = self.exchange(&request, None)?;
        let (listing_at, entries) = listing_of(replies)?;
        let entries: Vec<Entry> = entries.into_iter().map(WireEntry::into_entry).collect();
        Ok(Listing {
            at: location_from_bytes(&listing_at),
            entries: Arc::from(entries),
            generation: 0,
            readable: true,
            truncated: false,
        })
    }

    fn stat(&self, at: &Location) -> Result<Entry> {
        let request = self.source_request(ElevatedOp::Stat, at)?;
        let replies = self.exchange(&request, None)?;
        Ok(entry_of(replies)?.into_entry())
    }

    fn read_prefix(&self, at: &Location, _max: u64) -> Result<Vec<u8>> {
        Err(not_supported_at(
            at,
            "the elevated storage holds no read call",
        ))
    }

    fn read(&self, at: &Location, _range: Range<u64>) -> Result<BoxReader> {
        Err(not_supported_at(
            at,
            "the elevated storage holds no stream call",
        ))
    }

    fn write(&self, at: &Location, data: &[u8]) -> Result<()> {
        let mut request = self.source_request(ElevatedOp::Write, at)?;
        request.data = Some(data.to_vec());
        self.exchange(&request, None)?;
        Ok(())
    }

    fn create_dir(&self, at: &Location) -> Result<()> {
        let request = self.source_request(ElevatedOp::CreateDir, at)?;
        self.exchange(&request, None)?;
        Ok(())
    }

    fn create_file(&self, at: &Location) -> Result<()> {
        let request = self.source_request(ElevatedOp::CreateFile, at)?;
        self.exchange(&request, None)?;
        Ok(())
    }

    fn remove(&self, at: &Location) -> Result<()> {
        let request = self.source_request(ElevatedOp::Delete, at)?;
        self.exchange(&request, None)?;
        Ok(())
    }

    fn trash(&self, at: &Location) -> Result<()> {
        let mut request = self.source_request(ElevatedOp::Trash, at)?;
        request.trash_dir = self.trash_dir_bytes();
        self.exchange(&request, None)?;
        Ok(())
    }

    fn rename(&self, from: &Location, to: &Location) -> Result<()> {
        let request = self.pair_request(ElevatedOp::Move, from, to)?;
        self.exchange(&request, None)?;
        Ok(())
    }

    fn copy(
        &self,
        from: &Location,
        to: &Location,
        watch: Progress,
        _cancel: &CancelToken,
    ) -> Result<()> {
        let request = self.pair_request(ElevatedOp::Copy, from, to)?;
        self.exchange(&request, Some(&watch))?;
        watch.send(ProgressMsg::Done);
        Ok(())
    }

    fn run_batch(&self, op: BatchOp, items: &[BatchItem], watch: Progress) -> Result<u64> {
        let mut request = self.request(elevated_op(op));
        let mut pairs = Vec::with_capacity(items.len());
        for item in items {
            pairs.push(batch_pair(item)?);
        }
        request.items = pairs;
        if matches!(op, BatchOp::Trash) {
            request.trash_dir = self.trash_dir_bytes();
        }
        let replies = self.exchange(&request, Some(&watch))?;
        watch.send(ProgressMsg::Done);
        done_count(&replies)
    }

    fn symlink(&self, target: &Location, at: &Location) -> Result<()> {
        let request = self.pair_request(ElevatedOp::Symlink, target, at)?;
        self.exchange(&request, None)?;
        Ok(())
    }

    fn hard_link(&self, from: &Location, to: &Location) -> Result<()> {
        let request = self.pair_request(ElevatedOp::HardLink, from, to)?;
        self.exchange(&request, None)?;
        Ok(())
    }

    fn set_perms(&self, at: &Location, mode: u32) -> Result<()> {
        let mut request = self.source_request(ElevatedOp::SetPerms, at)?;
        request.mode = Some(mode);
        self.exchange(&request, None)?;
        Ok(())
    }

    fn set_owner(&self, at: &Location, uid: u32, gid: u32) -> Result<()> {
        let mut request = self.source_request(ElevatedOp::SetOwner, at)?;
        request.owner = Some((uid, gid));
        self.exchange(&request, None)?;
        Ok(())
    }

    fn set_times(&self, at: &Location, atime: TimeValue, mtime: TimeValue) -> Result<()> {
        let mut request = self.source_request(ElevatedOp::SetTimes, at)?;
        request.atime = atime.and_then(time_to_wire);
        request.mtime = mtime.and_then(time_to_wire);
        self.exchange(&request, None)?;
        Ok(())
    }

    fn restore_trash(&self, items: &[Location]) -> Result<usize> {
        for at in items {
            ensure_local(at)?;
        }
        let mut request = self.request(ElevatedOp::RestoreTrash);
        request.sources = items.iter().map(location_bytes).collect();
        request.trash_dir = self.trash_dir_bytes();
        let replies = self.exchange(&request, None)?;
        count_of(&replies)
    }

    fn empty_trash(&self) -> Result<usize> {
        let mut request = self.request(ElevatedOp::EmptyTrash);
        request.trash_dir = self.trash_dir_bytes();
        let replies = self.exchange(&request, None)?;
        count_of(&replies)
    }

    fn free_space(&self, at: &Location) -> Result<Option<u64>> {
        Err(not_supported_at(
            at,
            "the elevated storage holds no free space call",
        ))
    }

    fn mounts(&self) -> Result<Vec<Mount>> {
        Err(not_supported("the elevated storage holds no mount call"))
    }

    fn watch(&self, at: &Location, _sink: WatchSink) -> Result<WatcherHandle> {
        Err(not_supported_at(
            at,
            "the elevated storage holds no watch call",
        ))
    }
}

/// The listing reply of one exchange.
fn listing_of(replies: Vec<Reply>) -> Result<(Vec<u8>, Vec<WireEntry>)> {
    replies
        .into_iter()
        .find_map(|reply| match reply {
            Reply::Listing { at, entries } => Some((at, entries)),
            _ => None,
        })
        .ok_or_else(|| BowerError::new(ErrorKind::Io, "the helper gave no listing"))
}

/// The entry reply of one exchange.
fn entry_of(replies: Vec<Reply>) -> Result<WireEntry> {
    replies
        .into_iter()
        .find_map(|reply| match reply {
            Reply::Entry(entry) => Some(entry),
            _ => None,
        })
        .ok_or_else(|| BowerError::new(ErrorKind::Io, "the helper gave no entry"))
}

/// The elevated operation of one batch operation.
fn elevated_op(op: BatchOp) -> ElevatedOp {
    match op {
        BatchOp::Copy => ElevatedOp::Copy,
        BatchOp::Move => ElevatedOp::Move,
        BatchOp::Trash => ElevatedOp::Trash,
    }
}

/// The local source and optional target bytes of one batch item.
fn batch_pair(item: &BatchItem) -> Result<(Vec<u8>, Option<Vec<u8>>)> {
    ensure_local(&item.from)?;
    let to = match &item.to {
        Some(at) => {
            ensure_local(at)?;
            Some(location_bytes(at))
        }
        None => None,
    };
    Ok((location_bytes(&item.from), to))
}

/// A not-supported error at one location.
fn not_supported_at(at: &Location, what: &str) -> BowerError {
    BowerError::at(ErrorKind::NotSupported, what, at.clone())
}

/// A not-supported error with no location.
fn not_supported(what: &str) -> BowerError {
    BowerError::new(ErrorKind::NotSupported, what)
}

/// Keep two paths on the local scheme, because the helper is local (R-104).
fn ensure_local(at: &Location) -> Result<()> {
    if matches!(at.scheme, Scheme::Local) {
        Ok(())
    } else {
        Err(BowerError::at(
            ErrorKind::NotSupported,
            "the elevated storage is local only",
            at.clone(),
        ))
    }
}

/// The path bytes of one location.
fn location_bytes(at: &Location) -> Vec<u8> {
    at.path.as_os_str().as_bytes().to_vec()
}

/// One local location from path bytes.
fn location_from_bytes(bytes: &[u8]) -> Location {
    Location::from_parts(
        Scheme::Local,
        PathBuf::from(OsString::from_vec(bytes.to_vec())),
    )
}

/// One error from a `Failed` reply.
fn failure_of_reply(kind: u8, message: String, item: Option<Vec<u8>>) -> BowerError {
    let kind = error_kind_from_u8(kind);
    match item {
        Some(bytes) => BowerError::at(kind, message, location_from_bytes(&bytes)),
        None => BowerError::new(kind, message),
    }
}

/// The count of a `Done` reply.
fn done_count(replies: &[Reply]) -> Result<u64> {
    replies
        .iter()
        .find_map(|reply| match reply {
            Reply::Done { count } => Some(*count),
            _ => None,
        })
        .ok_or_else(|| BowerError::new(ErrorKind::Io, "the helper gave no count"))
}

/// The count of a `Done` reply as a size.
fn count_of(replies: &[Reply]) -> Result<usize> {
    let count = done_count(replies)?;
    usize::try_from(count)
        .map_err(|_| BowerError::new(ErrorKind::Io, "the helper count is too large"))
}

/// The system time as one wire pair of seconds and nanoseconds.
fn time_to_wire(time: SystemTime) -> Option<(i64, u32)> {
    match time.duration_since(UNIX_EPOCH) {
        Ok(duration) => Some((
            i64::try_from(duration.as_secs()).ok()?,
            duration.subsec_nanos(),
        )),
        Err(error) => {
            let duration = error.duration();
            let seconds = i64::try_from(duration.as_secs()).ok()?;
            let nanos = duration.subsec_nanos();
            if nanos == 0 {
                Some((-seconds, 0))
            } else {
                Some((-(seconds.saturating_add(1)), 1_000_000_000 - nanos))
            }
        }
    }
}

/// The user and group of the window process (D-128).
fn current_owner() -> Option<(u32, u32)> {
    let meta = std::fs::metadata("/proc/self")
        .or_else(|_| std::fs::metadata("."))
        .ok()?;
    Some((meta.uid(), meta.gid()))
}

/// The freedesktop trash root of the requesting user (D-127).
fn user_trash_dir() -> Option<PathBuf> {
    if let Some(base) = std::env::var_os("XDG_DATA_HOME").filter(|value| !value.is_empty()) {
        return Some(PathBuf::from(base).join("Trash"));
    }
    let home = std::env::var_os("HOME").filter(|value| !value.is_empty())?;
    Some(
        PathBuf::from(home)
            .join(".local")
            .join("share")
            .join("Trash"),
    )
}

/// Wait for one child until the deadline. A `None` answer means no exit yet.
fn wait_child(child: &mut Child, deadline: Deadline) -> Option<ExitStatus> {
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Some(status),
            Ok(None) => {}
            Err(_) => return None,
        }
        match deadline.at {
            Some(deadline) => {
                let now = Instant::now();
                if now >= deadline {
                    return None;
                }
                std::thread::sleep(POLL.min(deadline.saturating_duration_since(now)));
            }
            None => std::thread::sleep(POLL),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::PermissionsExt;
    use std::path::{Path, PathBuf};
    use std::sync::{Mutex, MutexGuard};
    use std::time::{Duration, Instant, SystemTime};

    use bower_shared::{Entry, ErrorKind, Kind, Location, Perms};
    use tempfile::tempdir;

    use super::*;
    use crate::storage::Storage;

    /// Serialize the script tests, because a fork inherits open file handles.
    static SCRIPT_LOCK: Mutex<()> = Mutex::new(());

    /// Take the script test lock.
    fn lock_scripts() -> MutexGuard<'static, ()> {
        SCRIPT_LOCK
            .lock()
            .unwrap_or_else(|error| error.into_inner())
    }

    /// One fake `pkexec` script and its two output files.
    struct Fake {
        program: PathBuf,
        argv: PathBuf,
        request: PathBuf,
    }

    /// Write one executable shell script in `dir`.
    fn script(dir: &Path, name: &str, body: &str) -> PathBuf {
        let path = dir.join(name);
        fs::write(&path, format!("#!/bin/sh\n{body}\n")).expect("the script writes");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755))
            .expect("the script is executable");
        path
    }

    /// Frame every reply of `replies` into one byte stream.
    fn frames_of(replies: &[Reply]) -> Vec<u8> {
        let mut bytes = Vec::new();
        for reply in replies {
            bytes.extend_from_slice(&frame(&encode(reply).expect("the reply encodes")));
        }
        bytes
    }

    /// Build a fake `pkexec` that logs its arguments, keeps stdin, and writes
    /// `replies` before `status`.
    fn fake_pkexec(dir: &Path, replies: &[Reply], status: i32) -> Fake {
        let reply_path = dir.join("reply.bin");
        fs::write(&reply_path, frames_of(replies)).expect("the reply file writes");
        let argv = dir.join("argv.txt");
        let request = dir.join("request.bin");
        let body = format!(
            "printf '%s\\n' \"$@\" > '{}'\ncat > '{}'\ncat '{}'\nexit {}",
            argv.display(),
            request.display(),
            reply_path.display(),
            status
        );
        Fake {
            program: script(dir, "pkexec-fake", &body),
            argv,
            request,
        }
    }

    /// One storage that uses `fake` with a five second limit.
    fn test_storage(fake: &Fake) -> ElevatedStorage {
        ElevatedStorage::with_pkexec(
            fake.program.clone(),
            PathBuf::from("/bin/bower"),
            Some(Duration::from_secs(5)),
        )
    }

    /// Read the one request frame that the fake helper saved.
    fn saved_request(path: &Path) -> Request {
        let bytes = fs::read(path).expect("the request file reads");
        let mut reader = std::io::Cursor::new(bytes);
        let body = read_frame(&mut reader)
            .expect("the request frame reads")
            .expect("the request frame exists");
        decode(&body).expect("the request decodes")
    }

    #[test]
    fn a_frame_writes_the_length_before_the_bytes() {
        let bytes = frame(b"abc");
        assert_eq!(&bytes[..FRAME_HEADER], &3u32.to_le_bytes());
        assert_eq!(&bytes[FRAME_HEADER..], b"abc");
        let mut reader = std::io::Cursor::new(bytes);
        assert_eq!(read_frame(&mut reader).unwrap(), Some(b"abc".to_vec()));
        assert_eq!(read_frame(&mut reader).unwrap(), None);
    }

    #[test]
    fn a_short_frame_gives_a_parse_error() {
        let mut reader = std::io::Cursor::new(vec![1u8, 0, 0]);
        assert_eq!(read_frame(&mut reader).unwrap_err().kind, ErrorKind::Parse);
        let short: Vec<u8> = frame(b"xy").into_iter().take(5).collect();
        let mut reader = std::io::Cursor::new(short);
        assert_eq!(read_frame(&mut reader).unwrap_err().kind, ErrorKind::Parse);
    }

    #[test]
    fn with_timeout_sets_the_wait_limit() {
        let unlimited = ElevatedStorage::with_timeout(None);
        assert_eq!(unlimited.timeout, None);
        let limited = ElevatedStorage::with_timeout(Some(Duration::from_secs(5)));
        assert_eq!(limited.timeout, Some(Duration::from_secs(5)));
        assert_eq!(
            ElevatedStorage::new().timeout,
            Some(Duration::from_secs(DEFAULT_TIMEOUT_SECS))
        );
    }

    #[test]
    fn the_helper_receives_the_exe_and_the_hidden_argument() {
        let _guard = lock_scripts();
        let dir = tempdir().unwrap();
        let fake = fake_pkexec(dir.path(), &[Reply::Done { count: 0 }], 0);
        let exe = std::env::current_exe().expect("the test binary path");
        let storage = ElevatedStorage::with_pkexec(
            fake.program.clone(),
            exe.clone(),
            Some(Duration::from_secs(5)),
        );
        storage.probe().expect("the probe succeeds");
        let argv = fs::read_to_string(&fake.argv).expect("the argv log reads");
        let lines: Vec<&str> = argv.lines().collect();
        assert_eq!(lines, vec![exe.to_str().unwrap(), ELEVATED_ARG]);
        let request = saved_request(&fake.request);
        assert_eq!(request.op, ElevatedOp::Probe);
    }

    #[test]
    fn a_listing_frame_decodes_into_a_listing() {
        let _guard = lock_scripts();
        let dir = tempdir().unwrap();
        let folder = Location::new_local(dir.path());
        let when = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000);
        let entry = Entry {
            name: "a.txt".into(),
            kind: Kind::File,
            size: 12,
            modified: Some(when),
            atime: None,
            ctime: None,
            perms: Some(Perms::new(0o644)),
            uid: 1000,
            gid: 1000,
            link_to: None,
            hidden: false,
        };
        let wire = WireEntry::from_entry(&entry);
        let replies = vec![
            Reply::Listing {
                at: location_bytes(&folder),
                entries: vec![wire.clone()],
            },
            Reply::Done { count: 1 },
        ];
        let fake = fake_pkexec(dir.path(), &replies, 0);
        let storage = test_storage(&fake);
        let listing = storage.read_dir(&folder).expect("the listing reads");
        assert_eq!(listing.at, folder);
        assert_eq!(listing.entries.len(), 1);
        assert_eq!(listing.entries[0], entry);
        assert_eq!(wire.into_entry(), entry);
        let request = saved_request(&fake.request);
        assert_eq!(request.op, ElevatedOp::ReadDir);
        assert_eq!(request.sources, vec![location_bytes(&folder)]);
    }

    #[test]
    fn a_probe_succeeds_on_a_zero_exit() {
        let _guard = lock_scripts();
        let dir = tempdir().unwrap();
        let fake = fake_pkexec(dir.path(), &[], 0);
        let storage = test_storage(&fake);
        storage.probe().expect("a zero exit succeeds");
    }

    #[test]
    fn a_probe_fails_on_a_nonzero_exit() {
        let _guard = lock_scripts();
        let dir = tempdir().unwrap();
        let fake = fake_pkexec(dir.path(), &[], 1);
        let storage = test_storage(&fake);
        let error = storage.probe().unwrap_err();
        assert_eq!(error.kind, ErrorKind::Denied);
    }

    #[test]
    fn a_failing_helper_captures_stderr_in_the_error() {
        let _guard = lock_scripts();
        let dir = tempdir().unwrap();
        let body = "printf '%s\\n' 'pkexec: the helper is denied' >&2\nexit 127";
        let program = script(dir.path(), "pkexec-stderr", body);
        let storage = ElevatedStorage::with_pkexec(
            program,
            PathBuf::from("/bin/bower"),
            Some(Duration::from_secs(5)),
        );
        let error = storage.probe().unwrap_err();
        assert_eq!(error.kind, ErrorKind::Denied);
        assert!(
            error.message.contains("pkexec: the helper is denied"),
            "unexpected message: {}",
            error.message
        );
    }

    #[test]
    fn a_refused_operation_returns_denied() {
        let _guard = lock_scripts();
        let dir = tempdir().unwrap();
        let replies = vec![Reply::Failed {
            kind: error_kind_to_u8(ErrorKind::Denied),
            message: "the operation is refused".into(),
            item: None,
        }];
        let fake = fake_pkexec(dir.path(), &replies, 1);
        let storage = test_storage(&fake);
        let at = Location::new_local(dir.path().join("secret"));
        let error = storage.remove(&at).unwrap_err();
        assert_eq!(error.kind, ErrorKind::Denied);
        assert_eq!(error.message, "the operation is refused");
    }

    #[test]
    fn a_timeout_kills_the_child_and_returns_an_error() {
        let _guard = lock_scripts();
        let dir = tempdir().unwrap();
        let pid_path = dir.path().join("pid.txt");
        let body = format!(
            "printf '%s\\n' \"$$\" > '{}'\nexec sleep 30",
            pid_path.display()
        );
        let program = script(dir.path(), "pkexec-sleep", &body);
        let storage = ElevatedStorage::with_pkexec(
            program,
            PathBuf::from("/bin/bower"),
            Some(Duration::from_secs(1)),
        );
        let started = Instant::now();
        let error = storage.probe().unwrap_err();
        let waited = started.elapsed();
        assert_eq!(error.kind, ErrorKind::Io);
        assert!(
            waited < Duration::from_secs(2),
            "the timeout returns within 2 s: {waited:?}"
        );
        let text = fs::read_to_string(&pid_path).expect("the pid file writes");
        let pid = text.trim().to_string();
        assert!(!pid.is_empty());
        let proc = PathBuf::from("/proc").join(&pid);
        let deadline = Instant::now() + Duration::from_secs(2);
        while proc.exists() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(!proc.exists(), "the timeout must kill the helper child");
    }

    #[test]
    fn a_trash_request_carries_the_trash_dir() {
        let _guard = lock_scripts();
        let dir = tempdir().unwrap();
        let fake = fake_pkexec(dir.path(), &[Reply::Done { count: 0 }], 0);
        let storage = test_storage(&fake);
        let at = Location::new_local(dir.path().join("old.txt"));
        storage.trash(&at).expect("the trash call succeeds");
        let request = saved_request(&fake.request);
        assert_eq!(request.op, ElevatedOp::Trash);
        assert_eq!(request.sources, vec![location_bytes(&at)]);
        let expected = user_trash_dir().expect("the test user has a home");
        assert_eq!(
            request.trash_dir,
            Some(expected.as_os_str().as_bytes().to_vec())
        );
    }

    #[test]
    fn a_non_utf8_path_crosses_the_wire_unchanged() {
        let _guard = lock_scripts();
        let dir = tempdir().unwrap();
        let bytes = b"/tmp/bower-\xff-\xfe-name".to_vec();
        let at = location_from_bytes(&bytes);
        let name = b"bad-\xff.txt".to_vec();
        let wire = WireEntry {
            name: name.clone(),
            kind: kind_to_u8(Kind::File),
            size: 3,
            modified: None,
            mode: Some(0o600),
            uid: 1000,
            gid: 1000,
            link_to: None,
            hidden: false,
        };
        let replies = vec![
            Reply::Listing {
                at: bytes.clone(),
                entries: vec![wire],
            },
            Reply::Done { count: 1 },
        ];
        let fake = fake_pkexec(dir.path(), &replies, 0);
        let storage = test_storage(&fake);
        let listing = storage.read_dir(&at).expect("the listing reads");
        assert_eq!(listing.at.path.as_os_str().as_bytes(), bytes.as_slice());
        assert_eq!(listing.entries[0].name.as_bytes(), name.as_slice());
        let request = saved_request(&fake.request);
        assert_eq!(request.sources, vec![bytes]);
    }

    #[test]
    fn a_write_request_carries_the_data_inside_the_frame() {
        let _guard = lock_scripts();
        let dir = tempdir().unwrap();
        let fake = fake_pkexec(dir.path(), &[Reply::Done { count: 5 }], 0);
        let storage = test_storage(&fake);
        let at = Location::new_local(dir.path().join("data.txt"));
        storage.write(&at, b"hello").expect("the write succeeds");
        let request = saved_request(&fake.request);
        assert_eq!(request.op, ElevatedOp::Write);
        assert_eq!(request.sources, vec![location_bytes(&at)]);
        assert_eq!(request.data.as_deref(), Some(b"hello".as_slice()));
        assert_eq!(request.owner, current_owner());
    }

    #[test]
    fn a_batch_request_starts_one_helper_and_returns_the_count() {
        let _guard = lock_scripts();
        let dir = tempdir().unwrap();
        let reply_path = dir.path().join("batch-reply.bin");
        fs::write(&reply_path, frames_of(&[Reply::Done { count: 3 }])).unwrap();
        let argv = dir.path().join("batch-argv.txt");
        let request_path = dir.path().join("batch-request.bin");
        let starts = dir.path().join("batch-starts.txt");
        let body = format!(
            "echo start >> '{}'\nprintf '%s\\n' \"$@\" > '{}'\ncat > '{}'\ncat '{}'\nexit 0",
            starts.display(),
            argv.display(),
            request_path.display(),
            reply_path.display()
        );
        let program = script(dir.path(), "pkexec-batch", &body);
        let storage = ElevatedStorage::with_pkexec(
            program,
            PathBuf::from("/bin/bower"),
            Some(Duration::from_secs(5)),
        );
        let mut items = Vec::new();
        for index in 0..3 {
            let from = Location::new_local(dir.path().join(format!("from-{index}.txt")));
            let to = Location::new_local(dir.path().join(format!("to-{index}.txt")));
            items.push(BatchItem { from, to: Some(to) });
        }

        let count = storage
            .run_batch(BatchOp::Copy, &items, Progress::none())
            .expect("the batch call succeeds");
        assert_eq!(count, 3);
        let starts_text = fs::read_to_string(&starts).expect("the start log reads");
        assert_eq!(starts_text.lines().count(), 1, "one helper starts");
        let request = saved_request(&request_path);
        assert_eq!(request.op, ElevatedOp::Copy);
        assert_eq!(request.items.len(), 3);
        assert_eq!(request.items[0].0, location_bytes(&items[0].from));
        assert_eq!(request.items[0].1, items[0].to.as_ref().map(location_bytes));
    }

    #[test]
    fn a_metadata_request_carries_the_mode_owner_and_times() {
        let _guard = lock_scripts();
        let dir = tempdir().unwrap();
        let fake = fake_pkexec(dir.path(), &[Reply::Done { count: 0 }], 0);
        let storage = test_storage(&fake);
        let at = Location::new_local(dir.path().join("meta.txt"));
        let when = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000);
        storage
            .set_perms(&at, 0o640)
            .expect("the mode call succeeds");
        let mode_request = saved_request(&fake.request);
        assert_eq!(mode_request.op, ElevatedOp::SetPerms);
        assert_eq!(mode_request.mode, Some(0o640));
        storage
            .set_owner(&at, 123, 456)
            .expect("the owner call succeeds");
        let owner_request = saved_request(&fake.request);
        assert_eq!(owner_request.op, ElevatedOp::SetOwner);
        assert_eq!(owner_request.owner, Some((123, 456)));
        storage
            .set_times(&at, Some(when), Some(when))
            .expect("the time call succeeds");
        let time_request = saved_request(&fake.request);
        assert_eq!(time_request.op, ElevatedOp::SetTimes);
        assert_eq!(time_request.atime, Some((1_000_000, 0)));
        assert_eq!(time_request.mtime, Some((1_000_000, 0)));
    }

    #[test]
    fn a_cross_device_error_kind_round_trips_through_the_wire() {
        for kind in [
            ErrorKind::NotFound,
            ErrorKind::Denied,
            ErrorKind::NotSupported,
            ErrorKind::Io,
            ErrorKind::CrossDevice,
            ErrorKind::Conflict,
            ErrorKind::Parse,
            ErrorKind::Cancelled,
        ] {
            assert_eq!(error_kind_from_u8(error_kind_to_u8(kind)), kind);
        }
        assert_eq!(error_kind_to_u8(ErrorKind::CrossDevice), 7);
    }
}
