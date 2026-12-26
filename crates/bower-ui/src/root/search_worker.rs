//! The recursive search workers (R-210, N-41, N-44, D-204, D-212).
//!
//! One scan thread owns the `FileListJob` and sends chunks of 512 rows. One
//! filter worker owns the raw rows and scores them for the current query.
//! Replies carry the query generation, so the UI drops a stale answer.

use std::collections::VecDeque;
use std::path::Path;
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

use bower_core::{NameQuery, compile_query, match_name};
use bower_fs::find::{ContentMatch, ContentSearchJob};
use bower_fs::{Engine, FileListJob, ScanCancel};
use bower_shared::{Listing, Location};

use crate::search::MAX_ROWS;

use super::preview::lock_value;
use super::search::SearchOpenTarget;

/// The quiet time before one content search job starts (R-10, A-6, N-2).
pub(super) const CONTENT_DEBOUNCE: Duration = Duration::from_millis(120);

/// The row count of one scan chunk (N-41).
const SCAN_CHUNK: usize = 512;

/// One command to the filter worker.
enum FilterCommand {
    /// Append one raw scan chunk.
    Chunk(Vec<Location>),
    /// Filter the raw rows for one query generation.
    Query { query: String, generation: u64 },
    /// The scan reached its end.
    ScanDone { truncated: bool },
    /// The scan stopped with an error.
    ScanError(String),
}

/// One reply from the filter worker.
pub(super) enum WorkerReply {
    /// Scored rows for one generation. `replace` resets the visible list.
    Rows {
        generation: u64,
        rows: Vec<Location>,
        replace: bool,
    },
    /// The scan ended.
    Done { truncated: bool },
    /// The scan failed.
    Failed { message: String },
}

/// One parent listing reply for an open request (R-212, D-212).
pub(super) struct OpenReply {
    /// The generation of the open request.
    pub(super) generation: u64,
    /// The captured pane that the reply moves.
    pub(super) pane: bower_shared::PaneId,
    /// The selected file.
    pub(super) file: Location,
    /// The parent directory of the file.
    pub(super) parent: Location,
    /// The parent listing result.
    pub(super) listing: std::result::Result<Listing, String>,
    /// Where the selected row opens (R-10).
    pub(super) target: SearchOpenTarget,
}

/// One reply from the content search worker (R-10, A-6, N-2).
pub(super) enum ContentReply {
    /// One chunk of content matches for one generation.
    Matches {
        generation: u64,
        matches: Vec<ContentMatch>,
    },
    /// The content search child closed its output.
    Done { generation: u64 },
    /// The content search child failed.
    Failed { generation: u64, message: String },
}

/// One content search job and its cancel handle (R-10, A-6, N-2).
pub(super) struct ContentWorkers {
    job: Option<ContentSearchJob>,
    cancel: Option<ScanCancel>,
    generation: u64,
}

impl ContentWorkers {
    /// Start one `rg` content search below `root` (R-10, A-6, N-2).
    ///
    /// A missing `rg` returns the error message from the job start.
    pub(super) fn start(
        root: &Path,
        query: &str,
        generation: u64,
    ) -> std::result::Result<Self, String> {
        let job = ContentSearchJob::start(root, query).map_err(|error| error.message)?;
        let cancel = job.handle();
        Ok(Self {
            job: Some(job),
            cancel: Some(cancel),
            generation,
        })
    }

    /// Take every buffered chunk, and one done reply when the child closes
    /// (R-10, A-6, N-2).
    pub(super) fn take_replies(&mut self) -> Vec<ContentReply> {
        let Some(job) = self.job.as_ref() else {
            return Vec::new();
        };
        let generation = self.generation;
        let mut replies = Vec::new();
        let mut disconnected = false;
        loop {
            match job.receiver().try_recv() {
                Ok(matches) => replies.push(ContentReply::Matches {
                    generation,
                    matches,
                }),
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    disconnected = true;
                    break;
                }
            }
        }
        if disconnected {
            let error = job.error();
            self.cancel();
            match error {
                Some(message) => replies.push(ContentReply::Failed {
                    generation,
                    message,
                }),
                None => replies.push(ContentReply::Done { generation }),
            }
        }
        replies
    }

    /// Cancel the running `rg` child through its `ScanCancel` handle
    /// (R-10, A-6, N-2).
    pub(super) fn cancel(&mut self) {
        if let Some(cancel) = self.cancel.take() {
            cancel.cancel();
        }
        self.job = None;
    }

    /// Cancel the running child before the receiver drops.
    pub(super) fn is_running(&self) -> bool {
        self.job.is_some()
    }
}

impl Drop for ContentWorkers {
    fn drop(&mut self) {
        self.cancel();
    }
}

/// The cancel handle of the scan thread, kept behind one lock (N-41).
struct CancelState {
    cancel: Option<ScanCancel>,
    cancelled: bool,
}

/// One scan thread and one filter worker for a recursive search (N-44).
pub struct SearchWorkers {
    commands: mpsc::Sender<FilterCommand>,
    replies: Mutex<mpsc::Receiver<WorkerReply>>,
    cancel: Arc<Mutex<CancelState>>,
}

impl SearchWorkers {
    /// Start one background scan and one filter worker for `root`.
    ///
    /// The call starts two threads and returns before the scan reads a
    /// directory (N-44). The scan thread calls `FileListJob::start`, so a
    /// walk fallback runs off the UI thread too.
    pub(super) fn start(
        root: &Location,
        engine: Engine,
        max_depth: u32,
    ) -> std::result::Result<Self, String> {
        let (command_tx, command_rx) = mpsc::channel::<FilterCommand>();
        let (reply_tx, reply_rx) = mpsc::channel::<WorkerReply>();
        std::thread::Builder::new()
            .name("bower-search-filter".to_string())
            .spawn(move || filter_worker(command_rx, reply_tx))
            .map_err(|error| error.to_string())?;
        let cancel = Arc::new(Mutex::new(CancelState {
            cancel: None,
            cancelled: false,
        }));
        let scan_cancel = Arc::clone(&cancel);
        let scan_commands = command_tx.clone();
        let scan_root = root.clone();
        std::thread::Builder::new()
            .name("bower-search-scan".to_string())
            .spawn(move || {
                scan_worker(scan_root, engine, max_depth, scan_commands, scan_cancel);
            })
            .map_err(|error| error.to_string())?;
        Ok(Self {
            commands: command_tx,
            replies: Mutex::new(reply_rx),
            cancel,
        })
    }

    /// Send one query edit to the filter worker (R-210, N-40).
    pub(super) fn send_query(&self, query: &str, generation: u64) -> bool {
        self.commands
            .send(FilterCommand::Query {
                query: query.to_string(),
                generation,
            })
            .is_ok()
    }

    /// Take every reply that arrived, without a block (N-40).
    pub(super) fn take_replies(&self) -> Vec<WorkerReply> {
        let receiver = lock_value(&self.replies);
        let mut replies = Vec::new();
        while let Ok(reply) = receiver.try_recv() {
            replies.push(reply);
        }
        replies
    }

    /// Cancel the active scan child (R-213, N-41).
    pub(super) fn cancel(&self) {
        let mut state = lock_value(&self.cancel);
        state.cancelled = true;
        if let Some(cancel) = state.cancel.as_ref() {
            cancel.cancel();
        }
    }
}

impl Drop for SearchWorkers {
    fn drop(&mut self) {
        self.cancel();
    }
}

/// Start the file listing and stream its chunks to the filter worker.
fn scan_worker(
    root: Location,
    engine: Engine,
    max_depth: u32,
    commands: mpsc::Sender<FilterCommand>,
    cancel: Arc<Mutex<CancelState>>,
) {
    let mut job = match FileListJob::start(&root, engine, max_depth) {
        Ok(job) => job,
        Err(error) => {
            let _ = commands.send(FilterCommand::ScanError(error.to_string()));
            return;
        }
    };
    let handle = job.handle();
    let cancelled = {
        let mut state = lock_value(&cancel);
        if state.cancelled {
            true
        } else {
            state.cancel = Some(handle);
            false
        }
    };
    if cancelled {
        job.handle().cancel();
        return;
    }
    loop {
        match job.next_chunk(SCAN_CHUNK) {
            Ok(Some(chunk)) => {
                if chunk.is_empty() {
                    continue;
                }
                if commands.send(FilterCommand::Chunk(chunk)).is_err() {
                    break;
                }
            }
            Ok(None) => {
                let _ = commands.send(FilterCommand::ScanDone {
                    truncated: job.truncated(),
                });
                break;
            }
            Err(error) => {
                let _ = commands.send(FilterCommand::ScanError(error.to_string()));
                break;
            }
        }
    }
}

/// Own the raw rows and answer each query with scored matches.
fn filter_worker(receiver: mpsc::Receiver<FilterCommand>, replies: mpsc::Sender<WorkerReply>) {
    let mut raw: Vec<Location> = Vec::new();
    let mut query = String::new();
    let mut generation = 0u64;
    let mut pending: VecDeque<FilterCommand> = VecDeque::new();
    while let Some(command) = next_command(&mut pending, &receiver) {
        match command {
            FilterCommand::Query {
                query: first_query,
                generation: first_generation,
            } => {
                let mut next_query = first_query;
                let mut next_generation = first_generation;
                // Coalesce the query edits that already wait in the channel
                // (R-211, D-204).
                while let Ok(next) = receiver.try_recv() {
                    match next {
                        FilterCommand::Query { query, generation } => {
                            next_query = query;
                            next_generation = generation;
                        }
                        other => {
                            pending.push_back(other);
                            break;
                        }
                    }
                }
                query = next_query;
                generation = next_generation;
                let rows = if query.is_empty() {
                    Vec::new()
                } else {
                    score_all(&raw, &query)
                };
                if replies
                    .send(WorkerReply::Rows {
                        generation,
                        rows,
                        replace: true,
                    })
                    .is_err()
                {
                    break;
                }
            }
            FilterCommand::Chunk(chunk) => {
                let before = raw.len();
                let room = MAX_ROWS.saturating_sub(before);
                if room > 0 {
                    let take = room.min(chunk.len());
                    raw.extend(chunk.into_iter().take(take));
                }
                if !query.is_empty() {
                    let rows = score_new(&raw[before..], &query);
                    if replies
                        .send(WorkerReply::Rows {
                            generation,
                            rows,
                            replace: false,
                        })
                        .is_err()
                    {
                        break;
                    }
                }
            }
            FilterCommand::ScanDone { truncated } => {
                if replies.send(WorkerReply::Done { truncated }).is_err() {
                    break;
                }
            }
            FilterCommand::ScanError(message) => {
                if replies.send(WorkerReply::Failed { message }).is_err() {
                    break;
                }
            }
        }
    }
}

/// Take the next queued command, or wait for a new one.
fn next_command(
    pending: &mut VecDeque<FilterCommand>,
    receiver: &mpsc::Receiver<FilterCommand>,
) -> Option<FilterCommand> {
    if let Some(command) = pending.pop_front() {
        return Some(command);
    }
    receiver.recv().ok()
}

/// Score every raw row and sort the matches by score and raw order.
///
/// The scoring runs over chunks of 512 rows (D-204).
fn score_all(raw: &[Location], query: &str) -> Vec<Location> {
    let compiled = compile_query(query);
    let mut ranked: Vec<(u32, usize)> = Vec::new();
    for (base, chunk) in raw.chunks(SCAN_CHUNK).enumerate() {
        for (offset, at) in chunk.iter().enumerate() {
            if let Some(score) = score_location(&compiled, at) {
                ranked.push((score, base.saturating_mul(SCAN_CHUNK) + offset));
            }
        }
    }
    ranked.sort_by(|left, right| right.0.cmp(&left.0).then_with(|| left.1.cmp(&right.1)));
    ranked
        .into_iter()
        .filter_map(|(_, index)| raw.get(index).cloned())
        .collect()
}

/// Keep the new chunk rows that match the current query, in raw order.
fn score_new(rows: &[Location], query: &str) -> Vec<Location> {
    let compiled = compile_query(query);
    rows.iter()
        .filter(|at| score_location(&compiled, at).is_some())
        .cloned()
        .collect()
}

/// The score of one query against the name of one location.
fn score_location(query: &NameQuery, at: &Location) -> Option<u32> {
    let name = match at.file_name() {
        Some(name) => name.to_string_lossy().into_owned(),
        None => at.to_string(),
    };
    match_name(query, &name)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn locations(paths: &[&str]) -> Vec<Location> {
        paths.iter().map(Location::new_local).collect()
    }

    #[test]
    fn score_all_sorts_by_score_then_listing_order() {
        let raw = locations(&["/a/ab.txt", "/a/beta.txt", "/a/note.md"]);
        let scored = score_all(&raw, "b");
        let names: Vec<String> = scored
            .iter()
            .map(|at| at.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, vec!["beta.txt", "ab.txt"]);
    }

    #[test]
    fn score_all_uses_wildcards_and_keeps_raw_order() {
        let raw = locations(&["/a/beta.txt", "/a/alpha.txt", "/a/gamma.md"]);
        let scored = score_all(&raw, "*.txt");
        let names: Vec<String> = scored
            .iter()
            .map(|at| at.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, vec!["beta.txt", "alpha.txt"]);
    }

    #[test]
    fn score_new_keeps_only_matching_new_rows() {
        let raw = locations(&["/a/ab.txt", "/a/beta.txt", "/a/note.md"]);
        let scored = score_new(&raw, "b");
        let names: Vec<String> = scored
            .iter()
            .map(|at| at.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, vec!["ab.txt", "beta.txt"]);
    }
}
