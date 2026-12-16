//! The XDG Desktop Portal FileChooser backend mapping (R-225 to R-227,
//! R-237, R-238, C-43, C-49, D-221).
//!
//! This crate owns the D-Bus option decode and the result map of the
//! FileChooser backend. The service that exports the interface joins this
//! crate in wave 3.

pub mod request;
pub mod result;

pub use request::{RequestError, decode_request};
pub use result::result_map;
