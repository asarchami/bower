//! The SHA-256 stream of one entry (R-117).
//!
//! The function reads the entry through `Storage::read`. A local file, an
//! archive entry, and a remote entry use the same path.

use std::io::Read;

use bower_shared::{BowerError, ErrorKind, Kind, Location, Result};
use sha2::{Digest, Sha256};

use crate::copy_stream::CHUNK;
use crate::storage::Storage;

/// Compute the SHA-256 digest of one entry (R-117).
///
/// The sink receives the cumulative byte count after each chunk. An empty
/// entry reports zero once. A directory answers `NotSupported`.
pub fn sha256_stream(storage: &dyn Storage, at: &Location, sink: impl Fn(u64)) -> Result<String> {
    let entry = storage.stat(at)?;
    if entry.kind == Kind::Dir {
        return Err(BowerError::at(
            ErrorKind::NotSupported,
            "a directory holds no checksum",
            at.clone(),
        ));
    }
    let mut reader = storage.read(at, 0..entry.size)?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; CHUNK];
    let mut done = 0u64;
    let mut reported = false;
    loop {
        let count = reader
            .read(&mut buffer)
            .map_err(|error| BowerError::at(ErrorKind::Io, error.to_string(), at.clone()))?;
        if count == 0 {
            break;
        }
        hasher.update(&buffer[..count]);
        done += count as u64;
        sink(done);
        reported = true;
    }
    if !reported {
        sink(0);
    }
    let digest = hasher.finalize();
    Ok(hex(digest.as_slice()))
}

/// Write one digest as lowercase hexadecimal text.
fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use bower_shared::Location;

    use super::sha256_stream;
    use crate::local::Local;
    use crate::storage::Storage;

    /// The SHA-256 digest of no bytes.
    const EMPTY: &str = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
    /// The SHA-256 digest of `abc`.
    const ABC: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

    fn write(dir: &tempfile::TempDir, name: &str, data: &[u8]) -> Location {
        let at = Location::new_local(dir.path().join(name));
        Local::new()
            .write(&at, data)
            .expect("the write call succeeds");
        at
    }

    #[test]
    fn the_digest_of_no_bytes_is_known() {
        let dir = tempfile::tempdir().expect("the test directory");
        let at = write(&dir, "empty.txt", b"");
        let seen = Cell::new(u64::MAX);
        let digest = sha256_stream(&Local::new(), &at, |done| seen.set(done))
            .expect("the checksum call succeeds");
        assert_eq!(digest, EMPTY);
        assert_eq!(seen.get(), 0, "an empty entry reports zero");
    }

    #[test]
    fn the_digest_of_abc_is_known() {
        let dir = tempfile::tempdir().expect("the test directory");
        let at = write(&dir, "abc.txt", b"abc");
        let seen = Cell::new(0);
        let digest = sha256_stream(&Local::new(), &at, |done| seen.set(done))
            .expect("the checksum call succeeds");
        assert_eq!(digest, ABC);
        assert_eq!(seen.get(), 3, "the sink reports three bytes");
    }

    #[test]
    fn a_directory_answers_not_supported() {
        let dir = tempfile::tempdir().expect("the test directory");
        let at = Location::new_local(dir.path());
        let error =
            sha256_stream(&Local::new(), &at, |_| {}).expect_err("a directory holds no checksum");
        assert_eq!(error.kind, bower_shared::ErrorKind::NotSupported);
        assert!(
            error.message.contains("directory"),
            "the message names a directory: {}",
            error.message
        );
    }
}
