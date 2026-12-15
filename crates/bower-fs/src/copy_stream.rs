//! The chunked copy and move stream.
//!
//! A copy reads one chunk of 1 MiB and writes it in full. The loop reads the
//! cancel token before each chunk (R-31, design section 4).

use std::io::{Read, Write};

use bower_shared::{BowerError, CancelToken, ErrorKind, Result};

use crate::storage::{Progress, ProgressMsg};

/// The chunk size of a copy. A cancel stops the loop inside one chunk.
pub const CHUNK: usize = 1024 * 1024;

/// The stream ends and controls of one chunked move.
struct MoveChunked<'a, R: Read, W: Write> {
    from: &'a mut R,
    to: &'a mut W,
    cancel: &'a CancelToken,
    progress: &'a Progress,
}

impl<R: Read, W: Write> MoveChunked<'_, R, W> {
    /// Copy every byte of the source into the target.
    fn copy_chunks(&mut self) -> Result<u64> {
        let mut buffer = vec![0u8; CHUNK];
        let mut done = 0u64;
        loop {
            if self.cancel.is_cancelled() {
                return Err(BowerError::new(
                    ErrorKind::Cancelled,
                    "the transfer stopped",
                ));
            }
            let read = self.from.read(&mut buffer).map_err(io_error)?;
            if read == 0 {
                break;
            }
            self.to.write_all(&buffer[..read]).map_err(io_error)?;
            done += read as u64;
            self.progress.send(ProgressMsg::Bytes(done));
        }
        self.progress.send(ProgressMsg::Done);
        Ok(done)
    }
}

/// Copy every byte of `from` into `to`.
///
/// A `Bytes` message follows each chunk, and a `Done` message closes a whole
/// copy. A cancelled token returns `ErrorKind::Cancelled` and sends no
/// further message.
pub fn copy_chunked<R: Read, W: Write>(
    from: &mut R,
    to: &mut W,
    cancel: &CancelToken,
    progress: &Progress,
) -> Result<u64> {
    let mut stream = MoveChunked {
        from,
        to,
        cancel,
        progress,
    };
    stream.copy_chunks()
}

/// The source, sink, controls, and cleanup of one chunked move.
pub struct MoveRequest<'a, R: Read, W: Write, F: FnOnce() -> Result<()>> {
    /// The source reader.
    pub from: &'a mut R,
    /// The target writer.
    pub to: &'a mut W,
    /// The token that stops the copy before a chunk.
    pub cancel: &'a CancelToken,
    /// The sink that receives progress messages.
    pub progress: &'a Progress,
    /// The cleanup that runs after a complete copy.
    pub remove: F,
}

/// Copy every byte of `from` into `to`, then call `remove`.
///
/// A cancelled copy returns the error of the copy and does not call `remove`.
/// The source stays in place, so the move loses no byte (AG-1).
pub fn move_chunked<R: Read, W: Write, F: FnOnce() -> Result<()>>(
    request: MoveRequest<'_, R, W, F>,
) -> Result<u64> {
    let MoveRequest {
        from,
        to,
        cancel,
        progress,
        remove,
    } = request;
    let mut stream = MoveChunked {
        from,
        to,
        cancel,
        progress,
    };
    let done = stream.copy_chunks()?;
    remove()?;
    Ok(done)
}

fn io_error(error: std::io::Error) -> BowerError {
    BowerError::new(ErrorKind::Io, error.to_string())
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::io::Cursor;
    use std::sync::{Arc, Mutex};

    use super::*;

    /// The size of the test file. It holds five chunks.
    const FULL: usize = 5 * CHUNK;

    type Log = Arc<Mutex<Vec<ProgressMsg>>>;

    fn recording() -> (Progress, Log) {
        let log: Log = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&log);
        let progress = Progress::new(move |message| {
            if let Ok(mut rows) = sink.lock() {
                rows.push(message);
            }
        });
        (progress, log)
    }

    fn logged(log: &Log) -> Vec<ProgressMsg> {
        match log.lock() {
            Ok(messages) => messages.clone(),
            Err(error) => panic!("the log lock failed: {error}"),
        }
    }

    fn five_mib() -> Cursor<Vec<u8>> {
        Cursor::new(vec![7u8; FULL])
    }

    #[test]
    fn a_five_mib_copy_reports_progress_and_ends_with_done() {
        let mut from = five_mib();
        let mut to: Vec<u8> = Vec::new();
        let (progress, log) = recording();

        let copied = copy_chunked(&mut from, &mut to, &CancelToken::new(), &progress)
            .unwrap_or_else(|error| panic!("the copy failed: {error}"));

        assert_eq!(copied, FULL as u64);
        assert_eq!(to.len(), FULL);
        let messages = logged(&log);
        assert_eq!(messages.last(), Some(&ProgressMsg::Done));
        let bytes: Vec<u64> = messages
            .iter()
            .filter_map(|message| match message {
                ProgressMsg::Bytes(count) => Some(*count),
                _ => None,
            })
            .collect();
        assert_eq!(bytes.len(), 5);
        assert_eq!(bytes.last(), Some(&(FULL as u64)));
    }

    #[test]
    fn a_cancel_stops_the_transfer_inside_one_chunk() {
        let mut from = five_mib();
        let mut to: Vec<u8> = Vec::new();
        let token = CancelToken::new();
        let trigger = token.clone();
        let progress = Progress::new(move |message| {
            if matches!(message, ProgressMsg::Bytes(_)) {
                trigger.cancel();
            }
        });

        let error = copy_chunked(&mut from, &mut to, &token, &progress).unwrap_err();

        assert_eq!(error.kind, ErrorKind::Cancelled);
        assert!(to.len() <= CHUNK);
        assert!(to.len() < FULL);
    }

    #[test]
    fn a_move_removes_the_source_after_the_copy() {
        let mut from = five_mib();
        let mut to: Vec<u8> = Vec::new();
        let removed = Cell::new(false);
        let (progress, log) = recording();

        let request = MoveRequest {
            from: &mut from,
            to: &mut to,
            cancel: &CancelToken::new(),
            progress: &progress,
            remove: || {
                removed.set(true);
                Ok(())
            },
        };
        let moved =
            move_chunked(request).unwrap_or_else(|error| panic!("the move failed: {error}"));

        assert_eq!(moved, FULL as u64);
        assert!(removed.get());
        assert_eq!(logged(&log).last(), Some(&ProgressMsg::Done));
    }

    #[test]
    fn a_cancelled_move_keeps_the_source() {
        let mut from = five_mib();
        let mut to: Vec<u8> = Vec::new();
        let token = CancelToken::new();
        token.cancel();
        let removed = Cell::new(false);

        let request = MoveRequest {
            from: &mut from,
            to: &mut to,
            cancel: &token,
            progress: &Progress::none(),
            remove: || {
                removed.set(true);
                Ok(())
            },
        };
        let error = move_chunked(request).unwrap_err();

        assert_eq!(error.kind, ErrorKind::Cancelled);
        assert!(!removed.get());
        assert_eq!(to.len(), 0);
    }
}
