//! The storage seam, the local backend, sort, filter, walk, and plans.
//!
//! Every file call of the app passes this crate (C-8, N-10). The trait is
//! synchronous and a caller runs it on the io pool (D-34).

#![allow(clippy::disallowed_methods)]

pub mod archive;
pub mod checksum;
pub mod copy_stream;
pub mod desktop_apps;
pub mod device;
pub mod elevated;
pub mod filter;
pub mod find;
pub mod local;
pub mod mime;
pub mod router;
pub mod size;
pub mod sort;
pub mod ssh;
pub mod storage;
#[cfg(feature = "stress")]
pub mod testing;
pub mod trash;
pub mod undo;
pub mod walk;
pub mod wire;

pub use archive::{ArchiveFormat, ArchiveStorage, compress, extract, format_of, list};
pub use checksum::sha256_stream;
pub use copy_stream::{CHUNK, copy_chunked, move_chunked};
pub use desktop_apps::{
    DesktopApp, apps_for_mime, apps_for_mime_in, expand_exec, launch_desktop_app,
};
pub use device::{eject, mount, unmount};
pub use elevated::{
    ELEVATED_ARG, ElevatedOp, ElevatedStorage, Reply, Request, WireEntry, decode, encode,
    error_kind_from_u8, error_kind_to_u8, frame, kind_from_u8, kind_to_u8, read_frame,
};
pub use filter::Glob;
pub use find::{Engine, FileListJob, RowStream, ScanCancel, choose, from_setting, program_on_path};
pub use local::{Local, is_writable, owner_names_for};
pub use router::{ElevatedRouter, Router};
pub use size::folder_size;
pub use sort::{SortKey, SortOptions, sort_entries, sort_entries_with};
pub use storage::{
    BoxReader, DiskSpace, Mount, Progress, ProgressMsg, Storage, WatchEvent, WatchSink,
    WatcherHandle,
};
pub use trash::{FreedesktopTrash, TrashBackend, TrashOutcome, send, send_with};
pub use walk::{WalkOptions, walk};
pub use wire::wire_to_time;

pub use bower_shared::{BowerError, ErrorKind, Result};
