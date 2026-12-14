//! The storage seam, the local backend, sort, filter, walk, and plans.
//!
//! Every file call of the app passes this crate (C-8, N-10). The trait is
//! synchronous and a caller runs it on the io pool (D-34).

#![allow(clippy::disallowed_methods)]

pub mod archive;
pub mod checksum;
pub mod copy_stream;
pub mod device;
pub mod filter;
pub mod find;
pub mod local;
pub mod router;
pub mod size;
pub mod sort;
pub mod storage;
#[cfg(feature = "stress")]
pub mod testing;
pub mod trash;
pub mod undo;
pub mod walk;

pub use archive::{ArchiveFormat, ArchiveStorage, compress, extract, format_of, list};
pub use checksum::sha256_stream;
pub use copy_stream::{CHUNK, copy_chunked, move_chunked};
pub use device::{eject, mount, unmount};
pub use filter::Glob;
pub use find::{Engine, RowStream, choose, from_setting};
pub use local::Local;
pub use router::Router;
pub use size::folder_size;
pub use sort::{SortKey, sort_entries};
pub use storage::{
    BoxReader, Mount, Progress, ProgressMsg, Storage, WatchEvent, WatchSink, WatcherHandle,
};
pub use trash::{FreedesktopTrash, TrashBackend, TrashOutcome, send, send_with};
pub use walk::{WalkOptions, walk};

pub use bower_shared::{BowerError, ErrorKind, Result};
