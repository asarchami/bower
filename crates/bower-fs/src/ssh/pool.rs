//! The per-session OpenSSH worker pool (design section 3, D-7, D-8, D-9).
//!
//! Each live session owns one OpenSSH child, one owner I/O thread, and one
//! exit watcher. Requests carry a priority and a request id. The owner thread
//! yields between transfer chunks so navigation runs first.

use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering as AtomicOrdering};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use bower_shared::location::validate_ssh_destination;
use bower_shared::{BowerError, ErrorKind, OwnerNames, Result, SshSession, UNBOUND};

use super::client::{self, Handshake, OpenSshProcess, PacketIo, ProcessControl, SSH_PROGRAM};
use super::extensions::{Extensions, Limits};
use super::protocol::{Packet, RequestIds};

/// The wait time between two exit watcher polls.
const EXIT_POLL: Duration = Duration::from_millis(10);

/// The scheduling class of one session request (N-1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Priority {
    /// One transfer chunk. The owner thread yields after each chunk.
    Transfer,
    /// A normal request.
    Normal,
    /// A navigation or listing request. It runs before transfer chunks.
    Navigation,
}

/// The state of one SSH session (R-15).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConnectionState {
    /// The child starts and the handshake runs.
    Connecting,
    /// The handshake finished and requests can run.
    Ready,
    /// The child ended or the connection dropped.
    Disconnected,
    /// The session hit a protocol failure.
    Failed(String),
}

/// The OpenSSH worker pool keyed by tab session id (D-7, D-13).
pub struct SshPool {
    program: PathBuf,
    sessions: Mutex<HashMap<SshSession, Arc<Session>>>,
}

impl SshPool {
    /// Build a pool that starts the system `ssh` program.
    pub fn new() -> Self {
        Self::with_program(SSH_PROGRAM)
    }

    /// Build a pool with an explicit OpenSSH program path.
    pub fn with_program(program: impl Into<PathBuf>) -> Self {
        Self {
            program: program.into(),
            sessions: Mutex::new(HashMap::new()),
        }
    }

    /// Connect one session to one destination.
    ///
    /// A ready session with the same destination reuses its child. A ready
    /// session with another destination gives `Conflict`.
    pub fn connect(&self, session: SshSession, destination: &str) -> Result<()> {
        check_session(session)?;
        validate_ssh_destination(destination)?;
        let existing = { lock(&self.sessions).get(&session).cloned() };
        if let Some(existing) = existing {
            if existing.shared.destination != destination {
                return Err(BowerError::new(
                    ErrorKind::Conflict,
                    format!("the SSH session {} holds another destination", session.0),
                ));
            }
            match existing.shared.state() {
                ConnectionState::Ready | ConnectionState::Connecting => return Ok(()),
                ConnectionState::Disconnected | ConnectionState::Failed(_) => {
                    self.close(session);
                }
            }
        }
        let started = spawn_connection(&self.program, destination)?;
        self.install(
            session,
            destination,
            started.io,
            started.control,
            started.handshake,
        )
    }

    /// Kill the old child and start a new child for the same destination.
    ///
    /// The session id stays. The extension table, limits, and owner name
    /// cache of the new child start fresh.
    pub fn reconnect(&self, session: SshSession) -> Result<()> {
        check_session(session)?;
        let existing = { lock(&self.sessions).remove(&session) };
        let Some(existing) = existing else {
            return Err(BowerError::new(
                ErrorKind::NotFound,
                format!("the SSH session {} does not exist", session.0),
            ));
        };
        let destination = existing.shared.destination.clone();
        existing.shutdown();
        drop(existing);
        let started = spawn_connection(&self.program, &destination)?;
        self.install(
            session,
            &destination,
            started.io,
            started.control,
            started.handshake,
        )
    }

    /// Kill the child and remove one session. A missing session is idle.
    pub fn close(&self, session: SshSession) {
        let existing = { lock(&self.sessions).remove(&session) };
        if let Some(existing) = existing {
            existing.shutdown();
        }
    }

    /// Run one SFTP request on the session and wait for its reply packet.
    ///
    /// The closure receives the request id that the session owns.
    pub fn request<F>(&self, session: SshSession, priority: Priority, build: F) -> Result<Packet>
    where
        F: FnOnce(u32) -> Result<Packet>,
    {
        let entry = self.session(session)?;
        entry.request(priority, build)
    }

    /// Give the current state of one session.
    pub fn state(&self, session: SshSession) -> Option<ConnectionState> {
        self.session(session).ok().map(|entry| entry.shared.state())
    }

    /// Give the destination of one session.
    pub fn destination(&self, session: SshSession) -> Option<String> {
        self.session(session)
            .ok()
            .map(|entry| entry.shared.destination.clone())
    }

    /// Give the verified extension table of one session.
    pub fn extensions(&self, session: SshSession) -> Option<Extensions> {
        self.session(session)
            .ok()
            .map(|entry| entry.shared.extensions.clone())
    }

    /// Give the negotiated limits of one session.
    pub fn limits(&self, session: SshSession) -> Option<Limits> {
        self.session(session).ok().map(|entry| entry.shared.limits)
    }

    /// Give a copy of the session owner name cache.
    pub fn owner_names(&self, session: SshSession) -> Option<OwnerNames> {
        self.session(session)
            .ok()
            .map(|entry| entry.shared.owner_names())
    }

    /// Merge names into the session owner name cache.
    pub fn store_owner_names(&self, session: SshSession, names: &OwnerNames) -> Result<()> {
        let entry = self.session(session)?;
        entry.shared.store_owner_names(names);
        Ok(())
    }

    /// Find one live or disconnected session entry.
    fn session(&self, session: SshSession) -> Result<Arc<Session>> {
        let guard = lock(&self.sessions);
        guard.get(&session).cloned().ok_or_else(|| {
            BowerError::new(
                ErrorKind::NotFound,
                format!("the SSH session {} does not exist", session.0),
            )
        })
    }

    /// Store a new session after a successful handshake.
    fn install(
        &self,
        session: SshSession,
        destination: &str,
        io: Box<dyn PacketIo>,
        control: Arc<dyn ProcessControl>,
        handshake: Handshake,
    ) -> Result<()> {
        let new_session = Session::start(destination, io, control, handshake);
        let existing = { lock(&self.sessions).get(&session).cloned() };
        if let Some(existing) = existing {
            let same = existing.shared.destination == destination;
            new_session.shutdown();
            if same {
                return Ok(());
            }
            return Err(BowerError::new(
                ErrorKind::Conflict,
                format!("the SSH session {} holds another destination", session.0),
            ));
        }
        lock(&self.sessions).insert(session, new_session);
        Ok(())
    }

    /// Attach one prepared packet stream and control handle. This is the test
    /// seam for the in-process fake server.
    #[cfg(test)]
    pub(crate) fn attach_io(
        &self,
        session: SshSession,
        destination: &str,
        mut io: Box<dyn PacketIo>,
        control: Arc<dyn ProcessControl>,
    ) -> Result<()> {
        check_session(session)?;
        validate_ssh_destination(destination)?;
        let handshake = match client::handshake(io.as_mut()) {
            Ok(handshake) => handshake,
            Err(error) => {
                control.stop();
                let tail = control.stderr_tail();
                return Err(client::connection_failure(destination, &error, &tail));
            }
        };
        self.install(session, destination, io, control, handshake)
    }
}

impl Default for SshPool {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for SshPool {
    fn drop(&mut self) {
        let sessions: Vec<Arc<Session>> = {
            let mut guard = lock(&self.sessions);
            guard.drain().map(|(_, entry)| entry).collect()
        };
        for entry in sessions {
            entry.shutdown();
        }
    }
}

/// Reject the reserved unbound session id.
fn check_session(session: SshSession) -> Result<()> {
    if session == UNBOUND {
        return Err(BowerError::parse("the SSH session id is zero"));
    }
    Ok(())
}

/// The started child and its completed handshake.
struct StartedConnection {
    io: Box<dyn PacketIo>,
    control: Arc<dyn ProcessControl>,
    handshake: Handshake,
}

/// Start one child and finish the SFTP handshake.
fn spawn_connection(program: &Path, destination: &str) -> Result<StartedConnection> {
    let mut process = OpenSshProcess::spawn(program, destination)?;
    let Some(mut io) = process.take_io() else {
        process.shutdown();
        return Err(BowerError::new(
            ErrorKind::Io,
            format!("the OpenSSH child for {destination} holds no stream pipes"),
        ));
    };
    match client::handshake(io.as_mut()) {
        Ok(handshake) => Ok(StartedConnection {
            io,
            control: Arc::new(process),
            handshake,
        }),
        Err(error) => {
            process.shutdown();
            let tail = process.stderr_tail();
            Err(client::connection_failure(destination, &error, &tail))
        }
    }
}

/// The per-session data that callers read.
struct SessionShared {
    destination: String,
    state: Mutex<ConnectionState>,
    extensions: Extensions,
    limits: Limits,
    ids: Mutex<RequestIds>,
    owner_names: Mutex<OwnerNames>,
}

impl SessionShared {
    fn new(destination: &str, extensions: Extensions, limits: Limits, ids: RequestIds) -> Self {
        Self {
            destination: destination.to_string(),
            state: Mutex::new(ConnectionState::Connecting),
            extensions,
            limits,
            ids: Mutex::new(ids),
            owner_names: Mutex::new(OwnerNames::default()),
        }
    }

    fn state(&self) -> ConnectionState {
        lock(&self.state).clone()
    }

    fn set_state(&self, state: ConnectionState) {
        *lock(&self.state) = state;
    }

    fn mark_disconnected(&self) {
        let mut state = lock(&self.state);
        if matches!(*state, ConnectionState::Connecting | ConnectionState::Ready) {
            *state = ConnectionState::Disconnected;
        }
    }

    fn next_id(&self) -> u32 {
        lock(&self.ids).next_id()
    }

    fn disconnected_error(&self) -> BowerError {
        BowerError::new(
            ErrorKind::Io,
            format!("the SSH connection to {} is disconnected", self.destination),
        )
    }

    fn stopped_error(&self) -> BowerError {
        BowerError::new(
            ErrorKind::Io,
            format!("the SSH worker for {} stopped", self.destination),
        )
    }

    fn closed_error(&self) -> BowerError {
        BowerError::new(
            ErrorKind::Io,
            format!("the SSH session for {} closed", self.destination),
        )
    }

    fn lost_error(&self, error: &BowerError) -> BowerError {
        BowerError::new(
            ErrorKind::Io,
            format!(
                "the SSH connection to {} lost: {}",
                self.destination, error.message
            ),
        )
    }

    fn owner_names(&self) -> OwnerNames {
        lock(&self.owner_names).clone()
    }

    fn store_owner_names(&self, names: &OwnerNames) {
        let mut cache = lock(&self.owner_names);
        for (id, name) in &names.users {
            cache.users.insert(*id, name.clone());
        }
        for (id, name) in &names.groups {
            cache.groups.insert(*id, name.clone());
        }
    }
}

/// One request that waits in the priority queue.
struct PendingRequest {
    priority: Priority,
    id: u32,
    packet: Packet,
    reply: Sender<Result<Packet>>,
}

/// One command for the owner thread.
enum WorkerCommand {
    Request(PendingRequest),
    Stop,
    ProcessExited,
}

/// One queued request with its queue sequence number.
struct QueuedJob {
    priority: Priority,
    sequence: u64,
    request: PendingRequest,
}

impl QueuedJob {
    fn new(request: PendingRequest, sequence: u64) -> Self {
        Self {
            priority: request.priority,
            sequence,
            request,
        }
    }
}

impl PartialEq for QueuedJob {
    fn eq(&self, other: &Self) -> bool {
        self.priority == other.priority && self.sequence == other.sequence
    }
}

impl Eq for QueuedJob {}

impl PartialOrd for QueuedJob {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for QueuedJob {
    fn cmp(&self, other: &Self) -> Ordering {
        self.priority
            .cmp(&other.priority)
            .then_with(|| other.sequence.cmp(&self.sequence))
    }
}

/// One live session worker.
struct Session {
    shared: Arc<SessionShared>,
    sender: Sender<WorkerCommand>,
    control: Arc<dyn ProcessControl>,
    stop: Arc<AtomicBool>,
    owner: Mutex<Option<JoinHandle<()>>>,
    watcher: Mutex<Option<JoinHandle<()>>>,
}

impl Session {
    fn start(
        destination: &str,
        io: Box<dyn PacketIo>,
        control: Arc<dyn ProcessControl>,
        handshake: Handshake,
    ) -> Arc<Self> {
        let shared = Arc::new(SessionShared::new(
            destination,
            handshake.extensions,
            handshake.limits,
            handshake.ids,
        ));
        let (sender, receiver) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));

        let owner_shared = Arc::clone(&shared);
        let owner_control = Arc::clone(&control);
        let owner = thread::spawn(move || run_owner(receiver, io, owner_shared, owner_control));

        shared.set_state(ConnectionState::Ready);

        let watcher_shared = Arc::clone(&shared);
        let watcher_control = Arc::clone(&control);
        let watcher_stop = Arc::clone(&stop);
        let watcher_sender = sender.clone();
        let watcher = thread::spawn(move || {
            run_watcher(
                watcher_shared,
                watcher_control,
                watcher_stop,
                watcher_sender,
            )
        });

        Arc::new(Self {
            shared,
            sender,
            control,
            stop,
            owner: Mutex::new(Some(owner)),
            watcher: Mutex::new(Some(watcher)),
        })
    }

    fn request<F>(&self, priority: Priority, build: F) -> Result<Packet>
    where
        F: FnOnce(u32) -> Result<Packet>,
    {
        let receiver = self.submit_request(priority, build)?;
        match receiver.recv() {
            Ok(result) => result,
            Err(_) => Err(self.shared.stopped_error()),
        }
    }

    fn submit_request<F>(&self, priority: Priority, build: F) -> Result<Receiver<Result<Packet>>>
    where
        F: FnOnce(u32) -> Result<Packet>,
    {
        match self.shared.state() {
            ConnectionState::Ready => {}
            ConnectionState::Disconnected => {
                return Err(self.shared.disconnected_error());
            }
            ConnectionState::Failed(message) => {
                return Err(BowerError::new(ErrorKind::Io, message));
            }
            ConnectionState::Connecting => {
                return Err(BowerError::new(
                    ErrorKind::Io,
                    format!(
                        "the SSH connection to {} is connecting",
                        self.shared.destination
                    ),
                ));
            }
        }
        let id = self.shared.next_id();
        let packet = build(id)?;
        let actual = client::packet_request_id(&packet)?;
        if actual != id {
            return Err(BowerError::parse(format!(
                "the SFTP request id {actual} does not match {id}"
            )));
        }
        let (reply, receiver) = mpsc::channel();
        let command = WorkerCommand::Request(PendingRequest {
            priority,
            id,
            packet,
            reply,
        });
        self.sender
            .send(command)
            .map_err(|_| self.shared.stopped_error())?;
        Ok(receiver)
    }

    fn shutdown(&self) {
        self.stop.store(true, AtomicOrdering::SeqCst);
        self.control.kill();
        let _ = self.sender.send(WorkerCommand::Stop);
        let owner = {
            let mut guard = lock(&self.owner);
            guard.take()
        };
        if let Some(owner) = owner {
            let _ = owner.join();
        }
        let watcher = {
            let mut guard = lock(&self.watcher);
            guard.take()
        };
        if let Some(watcher) = watcher {
            let _ = watcher.join();
        }
        self.control.stop();
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.shutdown();
    }
}

enum OwnerExit {
    Stopped,
    Disconnected(BowerError),
    Failed(BowerError),
}

enum Drain {
    Running,
    Stopped,
    Exited,
}

/// Run the single owner I/O loop of one session.
fn run_owner(
    receiver: Receiver<WorkerCommand>,
    mut io: Box<dyn PacketIo>,
    shared: Arc<SessionShared>,
    control: Arc<dyn ProcessControl>,
) {
    let mut heap: BinaryHeap<QueuedJob> = BinaryHeap::new();
    let mut sequence = 0u64;
    let exit = loop {
        if heap.is_empty() {
            match receiver.recv() {
                Ok(WorkerCommand::Request(request)) => {
                    sequence = sequence.wrapping_add(1);
                    heap.push(QueuedJob::new(request, sequence));
                }
                Ok(WorkerCommand::Stop) | Err(_) => break OwnerExit::Stopped,
                Ok(WorkerCommand::ProcessExited) => {
                    break OwnerExit::Disconnected(shared.disconnected_error());
                }
            }
        }
        match drain_commands(&receiver, &mut heap, &mut sequence) {
            Drain::Running => {}
            Drain::Stopped => break OwnerExit::Stopped,
            Drain::Exited => {
                break OwnerExit::Disconnected(shared.disconnected_error());
            }
        }
        let Some(job) = heap.pop() else {
            continue;
        };
        let priority = job.priority;
        if let Some(exit) = run_request(&mut io, &shared, job) {
            break exit;
        }
        if priority == Priority::Transfer {
            thread::yield_now();
        }
    };
    let failure = finish_owner(&shared, &control, &exit);
    while let Some(job) = heap.pop() {
        let _ = job.request.reply.send(Err(failure.clone()));
    }
}

/// Move every waiting command into the priority queue. A stop command wins.
fn drain_commands(
    receiver: &Receiver<WorkerCommand>,
    heap: &mut BinaryHeap<QueuedJob>,
    sequence: &mut u64,
) -> Drain {
    loop {
        match receiver.try_recv() {
            Ok(WorkerCommand::Request(request)) => {
                *sequence = sequence.wrapping_add(1);
                heap.push(QueuedJob::new(request, *sequence));
            }
            Ok(WorkerCommand::Stop) => return Drain::Stopped,
            Ok(WorkerCommand::ProcessExited) => return Drain::Exited,
            Err(TryRecvError::Empty) => return Drain::Running,
            Err(TryRecvError::Disconnected) => return Drain::Stopped,
        }
    }
}

/// Send one request and route its reply by request id.
fn run_request(
    io: &mut Box<dyn PacketIo>,
    shared: &SessionShared,
    job: QueuedJob,
) -> Option<OwnerExit> {
    if !matches!(shared.state(), ConnectionState::Ready) {
        let _ = job.request.reply.send(Err(shared.disconnected_error()));
        return Some(OwnerExit::Disconnected(shared.disconnected_error()));
    }
    if let Err(error) = io.send(&job.request.packet) {
        let failure = shared.lost_error(&error);
        let _ = job.request.reply.send(Err(failure.clone()));
        return Some(OwnerExit::Disconnected(failure));
    }
    let reply = match io.recv() {
        Ok(Some(reply)) => reply,
        Ok(None) => {
            let failure = shared.disconnected_error();
            let _ = job.request.reply.send(Err(failure.clone()));
            return Some(OwnerExit::Disconnected(failure));
        }
        Err(error) => {
            let failure = shared.lost_error(&error);
            let _ = job.request.reply.send(Err(failure.clone()));
            return Some(OwnerExit::Disconnected(failure));
        }
    };
    match client::packet_request_id(&reply) {
        Ok(id) if id == job.request.id => {
            let _ = job.request.reply.send(Ok(reply));
            None
        }
        Ok(id) => {
            let failure = BowerError::parse(format!(
                "the SFTP reply id {id} does not match request {}",
                job.request.id
            ));
            let _ = job.request.reply.send(Err(failure.clone()));
            Some(OwnerExit::Failed(failure))
        }
        Err(error) => {
            let _ = job.request.reply.send(Err(error.clone()));
            Some(OwnerExit::Failed(error))
        }
    }
}

/// Store the final state and give the error for queued requests.
fn finish_owner(
    shared: &SessionShared,
    control: &Arc<dyn ProcessControl>,
    exit: &OwnerExit,
) -> BowerError {
    match exit {
        OwnerExit::Stopped => shared.closed_error(),
        OwnerExit::Disconnected(error) => {
            shared.mark_disconnected();
            control.kill();
            error.clone()
        }
        OwnerExit::Failed(error) => {
            shared.set_state(ConnectionState::Failed(error.message.clone()));
            control.kill();
            error.clone()
        }
    }
}

/// Poll the child process and set Disconnected when it ends.
fn run_watcher(
    shared: Arc<SessionShared>,
    control: Arc<dyn ProcessControl>,
    stop: Arc<AtomicBool>,
    sender: Sender<WorkerCommand>,
) {
    loop {
        if control.poll_exit() {
            if !stop.load(AtomicOrdering::SeqCst) {
                shared.mark_disconnected();
                let _ = sender.send(WorkerCommand::ProcessExited);
            }
            return;
        }
        if stop.load(AtomicOrdering::SeqCst) {
            return;
        }
        thread::sleep(EXIT_POLL);
    }
}

/// One lock that survives a poison flag.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[cfg(test)]
mod ssh_pool {
    use std::collections::HashMap;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicBool, Ordering as AtomicOrdering};
    use std::sync::{Arc, Mutex};
    use std::thread;
    use std::time::{Duration, Instant};

    use bower_shared::{ErrorKind, OwnerNames, SshSession};

    use super::*;
    use crate::ssh::fake::{FakeClient, FakeServer};
    use crate::ssh::protocol::{
        PacketType, SFTP_VERSION, Version, decode_extended_request, decode_init,
        encode_extended_reply, encode_extended_request, encode_version,
    };

    impl PacketIo for FakeClient {
        fn send(&mut self, packet: &Packet) -> Result<()> {
            FakeClient::send(self, packet)
        }

        fn recv(&mut self) -> Result<Option<Packet>> {
            FakeClient::recv(self)
        }
    }

    struct FakeControl {
        exited: AtomicBool,
        killed: AtomicBool,
    }

    impl FakeControl {
        fn new() -> Self {
            Self {
                exited: AtomicBool::new(false),
                killed: AtomicBool::new(false),
            }
        }
    }

    impl ProcessControl for FakeControl {
        fn poll_exit(&self) -> bool {
            self.exited.load(AtomicOrdering::SeqCst)
        }

        fn kill(&self) {
            self.killed.store(true, AtomicOrdering::SeqCst);
        }

        fn stop(&self) {
            self.kill();
        }

        fn stderr_tail(&self) -> String {
            String::new()
        }
    }

    fn write_script(dir: &tempfile::TempDir, name: &str, body: &str) -> PathBuf {
        let path = dir.path().join(name);
        fs::write(&path, format!("#!/bin/sh\n{body}\n")).expect("the test script writes");
        let mut perms = fs::metadata(&path)
            .expect("the script metadata")
            .permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&path, perms).expect("the script is executable");
        path
    }

    fn handshake_body(after: &str) -> String {
        format!(
            "head -c 9 >/dev/null\nprintf '\\000\\000\\000\\005\\002\\000\\000\\000\\003'\n{after}"
        )
    }

    fn read_pids(log: &Path) -> Vec<u32> {
        fs::read_to_string(log)
            .unwrap_or_default()
            .lines()
            .filter_map(|line| line.trim().parse().ok())
            .collect()
    }

    fn process_alive(pid: u32) -> bool {
        Path::new(&format!("/proc/{pid}")).exists()
    }

    fn wait_absent(pid: u32) -> bool {
        for _ in 0..100 {
            if !process_alive(pid) {
                return true;
            }
            thread::sleep(Duration::from_millis(10));
        }
        false
    }

    fn wait_state(
        pool: &SshPool,
        session: SshSession,
        wanted: &ConnectionState,
        limit: Duration,
    ) -> bool {
        let deadline = Instant::now() + limit;
        while Instant::now() < deadline {
            if pool.state(session).as_ref() == Some(wanted) {
                return true;
            }
            thread::sleep(Duration::from_millis(10));
        }
        false
    }

    #[test]
    fn ssh_pool_reports_a_missing_program() {
        let dir = tempfile::tempdir().expect("the test directory");
        let missing = dir.path().join("no-such-openssh");
        let pool = SshPool::with_program(&missing);
        let error = pool
            .connect(SshSession(1), "user@board.test")
            .expect_err("the missing program fails");
        assert_eq!(error.kind, ErrorKind::NotFound);
        assert!(error.message.contains("user@board.test"));
        assert_eq!(pool.state(SshSession(1)), None);
    }

    #[test]
    fn ssh_pool_reports_an_auth_failure_with_the_stderr_tail() {
        let dir = tempfile::tempdir().expect("the test directory");
        let script = write_script(
            &dir,
            "ssh-auth",
            "printf 'Permission denied (publickey).\\n' >&2\nexit 255",
        );
        let pool = SshPool::with_program(&script);
        let error = pool
            .connect(SshSession(1), "user@board.test")
            .expect_err("the auth failure fails");
        assert_eq!(error.kind, ErrorKind::Denied);
        assert!(error.message.contains("user@board.test"));
        assert!(error.message.contains("Permission denied (publickey)."));
        assert_eq!(pool.state(SshSession(1)), None);
    }

    #[test]
    fn ssh_pool_sets_disconnected_on_idle_exit() {
        let dir = tempfile::tempdir().expect("the test directory");
        let script = write_script(&dir, "ssh-idle", &handshake_body("sleep 0.2"));
        let pool = SshPool::with_program(&script);
        let session = SshSession(1);
        pool.connect(session, "user@board.test")
            .expect("the handshake succeeds");
        assert!(
            wait_state(
                &pool,
                session,
                &ConnectionState::Disconnected,
                Duration::from_secs(3),
            ),
            "the exit watcher sets Disconnected"
        );
        let error = pool
            .request(session, Priority::Navigation, |id| {
                encode_extended_request(id, b"test", &[])
            })
            .expect_err("a disconnected session rejects a request");
        assert_eq!(error.kind, ErrorKind::Io);
        assert!(error.message.contains("disconnected"));
        pool.close(session);
    }

    #[test]
    fn ssh_pool_shares_one_child_per_session_and_closes_it() {
        let dir = tempfile::tempdir().expect("the test directory");
        let log = dir.path().join("pids");
        let script = write_script(
            &dir,
            "ssh-share",
            &handshake_body(&format!(
                "printf '%s\\n' \"$$\" >> '{}'\nexec sleep 30",
                log.display()
            )),
        );
        let pool = SshPool::with_program(&script);
        let first = SshSession(1);
        pool.connect(first, "user@board.test")
            .expect("the first connect succeeds");
        pool.connect(first, "user@board.test")
            .expect("the second connect reuses the child");
        assert_eq!(read_pids(&log).len(), 1);
        let second = SshSession(2);
        pool.connect(second, "user@board.test")
            .expect("the second session connects");
        let pids = read_pids(&log);
        assert_eq!(pids.len(), 2);
        assert_ne!(pids[0], pids[1]);
        assert!(process_alive(pids[0]));
        assert!(process_alive(pids[1]));
        pool.close(first);
        assert_eq!(pool.state(first), None);
        assert!(wait_absent(pids[0]));
        assert!(process_alive(pids[1]));
        pool.close(second);
        assert!(wait_absent(pids[1]));
    }

    #[test]
    fn ssh_pool_drop_kills_the_child() {
        let dir = tempfile::tempdir().expect("the test directory");
        let log = dir.path().join("pids");
        let script = write_script(
            &dir,
            "ssh-drop",
            &handshake_body(&format!(
                "printf '%s\\n' \"$$\" >> '{}'\nexec sleep 30",
                log.display()
            )),
        );
        let pool = SshPool::with_program(&script);
        let session = SshSession(8);
        pool.connect(session, "user@board.test")
            .expect("the connect succeeds");
        let pids = read_pids(&log);
        assert_eq!(pids.len(), 1);
        let pid = pids[0];
        assert!(process_alive(pid));
        drop(pool);
        assert!(wait_absent(pid));
    }

    #[test]
    fn ssh_pool_reconnect_kills_the_old_child_and_clears_the_name_cache() {
        let dir = tempfile::tempdir().expect("the test directory");
        let log = dir.path().join("pids");
        let script = write_script(
            &dir,
            "ssh-reconnect",
            &handshake_body(&format!(
                "printf '%s\\n' \"$$\" >> '{}'\nexec sleep 30",
                log.display()
            )),
        );
        let pool = SshPool::with_program(&script);
        let session = SshSession(7);
        pool.connect(session, "user@board.test")
            .expect("the connect succeeds");
        let pids = read_pids(&log);
        assert_eq!(pids.len(), 1);
        let old_pid = pids[0];
        let names = OwnerNames {
            users: HashMap::from([(1000, "ada".to_string())]),
            groups: HashMap::from([(1001, "staff".to_string())]),
        };
        pool.store_owner_names(session, &names)
            .expect("the cache stores");
        assert_eq!(
            pool.owner_names(session)
                .expect("the cache")
                .users
                .get(&1000)
                .map(String::as_str),
            Some("ada")
        );
        pool.reconnect(session).expect("the reconnect succeeds");
        assert_eq!(pool.state(session), Some(ConnectionState::Ready));
        assert_eq!(
            pool.destination(session).as_deref(),
            Some("user@board.test")
        );
        let pids = read_pids(&log);
        assert_eq!(pids.len(), 2);
        let new_pid = pids[1];
        assert_ne!(new_pid, old_pid);
        assert!(wait_absent(old_pid));
        assert!(process_alive(new_pid));
        let cached = pool.owner_names(session).expect("the new cache");
        assert!(cached.users.is_empty());
        assert!(cached.groups.is_empty());
        pool.close(session);
        assert!(wait_absent(new_pid));
    }

    #[test]
    fn ssh_pool_probes_limits_and_extension_versions() {
        let server_limits = Limits {
            max_packet_length: 8192,
            max_read_length: 4096,
            max_write_length: 2048,
            max_open_handles: 3,
        };
        let mut server = FakeServer::start(move |packet| match packet.kind {
            PacketType::Init => {
                assert_eq!(decode_init(&packet)?, SFTP_VERSION);
                encode_version(&Version {
                    version: SFTP_VERSION,
                    extensions: vec![
                        (b"limits@openssh.com".to_vec(), b"1".to_vec()),
                        (b"home-directory".to_vec(), b"1".to_vec()),
                        (b"fsync@openssh.com".to_vec(), b"2".to_vec()),
                    ],
                })
            }
            PacketType::Extended => {
                let (id, name, data) = decode_extended_request(&packet)?;
                assert_eq!(name, b"limits@openssh.com");
                assert!(data.is_empty());
                encode_extended_reply(id, &server_limits.encode())
            }
            _ => Err(BowerError::parse("unexpected packet")),
        });
        let client = server.take_client();
        let pool = SshPool::with_program(dirless_program());
        let session = SshSession(3);
        pool.attach_io(
            session,
            "user@board.test",
            Box::new(client),
            Arc::new(FakeControl::new()),
        )
        .expect("the attach succeeds");
        assert_eq!(pool.state(session), Some(ConnectionState::Ready));
        let extensions = pool.extensions(session).expect("the extensions");
        assert!(extensions.supports(crate::ssh::extensions::Extension::Limits));
        assert!(extensions.supports(crate::ssh::extensions::Extension::HomeDirectory));
        assert!(!extensions.supports(crate::ssh::extensions::Extension::Fsync));
        assert_eq!(pool.limits(session), Some(server_limits));
        pool.close(session);
        server.finish().expect("the server stops");
    }

    #[test]
    fn ssh_pool_keeps_defaults_when_the_limits_version_is_wrong() {
        let mut server = FakeServer::start(|packet| match packet.kind {
            PacketType::Init => encode_version(&Version {
                version: SFTP_VERSION,
                extensions: vec![(b"limits@openssh.com".to_vec(), b"2".to_vec())],
            }),
            _ => Err(BowerError::parse(
                "the client must not probe a wrong version",
            )),
        });
        let client = server.take_client();
        let pool = SshPool::with_program(dirless_program());
        let session = SshSession(4);
        pool.attach_io(
            session,
            "user@board.test",
            Box::new(client),
            Arc::new(FakeControl::new()),
        )
        .expect("the attach succeeds");
        let extensions = pool.extensions(session).expect("the extensions");
        assert!(!extensions.supports(crate::ssh::extensions::Extension::Limits));
        assert_eq!(pool.limits(session), Some(Limits::default()));
        pool.close(session);
        server.finish().expect("the server stops");
    }

    #[test]
    fn ssh_pool_runs_navigation_before_queued_transfer_chunks() {
        let (started_tx, started_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        let mut release_rx = Some(release_rx);
        let seen = Arc::new(Mutex::new(Vec::<String>::new()));
        let log = Arc::clone(&seen);
        let mut server = FakeServer::start(move |packet| match packet.kind {
            PacketType::Init => {
                let _ = decode_init(&packet)?;
                encode_version(&Version::v3())
            }
            PacketType::Extended => {
                let (id, name, data) = decode_extended_request(&packet)?;
                assert_eq!(name, b"test");
                let label = String::from_utf8_lossy(&data).into_owned();
                log.lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .push(label.clone());
                if label == "first" {
                    started_tx.send(()).expect("the first request starts");
                    if let Some(release_rx) = release_rx.take() {
                        release_rx.recv().expect("the first request releases");
                    }
                }
                encode_extended_reply(id, &[])
            }
            _ => Err(BowerError::parse("unexpected packet")),
        });
        let client = server.take_client();
        let pool = SshPool::with_program(dirless_program());
        let session = SshSession(5);
        pool.attach_io(
            session,
            "user@board.test",
            Box::new(client),
            Arc::new(FakeControl::new()),
        )
        .expect("the attach succeeds");
        let entry = pool.session(session).expect("the session entry");
        let first = entry
            .submit_request(Priority::Transfer, |id| {
                encode_extended_request(id, b"test", b"first")
            })
            .expect("the first chunk queues");
        started_rx
            .recv_timeout(Duration::from_secs(2))
            .expect("the server holds the first chunk");
        let second = entry
            .submit_request(Priority::Transfer, |id| {
                encode_extended_request(id, b"test", b"second")
            })
            .expect("the second chunk queues");
        let navigation = entry
            .submit_request(Priority::Navigation, |id| {
                encode_extended_request(id, b"test", b"nav")
            })
            .expect("the navigation request queues");
        release_tx.send(()).expect("the first chunk releases");
        first
            .recv_timeout(Duration::from_secs(2))
            .expect("the first reply")
            .expect("the first packet");
        second
            .recv_timeout(Duration::from_secs(2))
            .expect("the second reply")
            .expect("the second packet");
        navigation
            .recv_timeout(Duration::from_secs(2))
            .expect("the navigation reply")
            .expect("the navigation packet");
        let order = seen
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();
        assert_eq!(order, vec!["first", "nav", "second"]);
        pool.close(session);
        server.finish().expect("the server stops");
    }

    #[test]
    fn ssh_pool_routes_replies_by_request_id() {
        let mut server = FakeServer::start(|packet| match packet.kind {
            PacketType::Init => {
                let _ = decode_init(&packet)?;
                encode_version(&Version::v3())
            }
            PacketType::Extended => {
                let (id, _, _) = decode_extended_request(&packet)?;
                encode_extended_reply(id + 100, &[])
            }
            _ => Err(BowerError::parse("unexpected packet")),
        });
        let client = server.take_client();
        let pool = SshPool::with_program(dirless_program());
        let session = SshSession(6);
        pool.attach_io(
            session,
            "user@board.test",
            Box::new(client),
            Arc::new(FakeControl::new()),
        )
        .expect("the attach succeeds");
        let error = pool
            .request(session, Priority::Normal, |id| {
                encode_extended_request(id, b"test", &[])
            })
            .expect_err("the reply id mismatch fails");
        assert_eq!(error.kind, ErrorKind::Parse);
        assert!(error.message.contains("does not match"));
        assert!(matches!(
            pool.state(session),
            Some(ConnectionState::Failed(_))
        ));
        pool.close(session);
        server.finish().expect("the server stops");
    }

    fn dirless_program() -> PathBuf {
        PathBuf::from("bower-test-no-ssh")
    }
}
