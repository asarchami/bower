//! The storage seam, the local backend, sort, filter, walk, and plans.
//!
//! Every file call of the app passes this crate (C-8, N-10). The trait is
//! synchronous and a caller runs it on the io pool (D-34).

#![allow(clippy::disallowed_methods)]

pub mod local;
pub mod storage;
pub mod walk;

pub use local::Local;
pub use storage::{
    BoxReader, Mount, Progress, ProgressMsg, Storage, WatchEvent, WatchSink, WatcherHandle,
};
pub use walk::{WalkOptions, walk};

pub use bower_shared::{BowerError, ErrorKind, Result};
