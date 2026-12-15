//! The app: the binary, the argument path, the single instance socket, and the
//! session file (design section 1).
//!
//! This crate may call `std::fs` and `std::env`. It holds no gpui import.

// The bower crate writes the session file itself (R-44, D-26).
#![allow(clippy::disallowed_methods)]

pub mod atomic;
pub mod cli;
pub mod crash;
pub mod favorites;
pub mod file_manager;
pub mod instance;
pub mod persist;
#[cfg(feature = "portal")]
pub mod portal;
pub mod session;
