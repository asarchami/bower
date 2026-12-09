//! The only file of `bower-ui` that names gpui.
//!
//! Every view imports this module instead of the gpui crate, so a version
//! change has one place to touch (DR-1, design section 2).

pub use gpui_kit::*;
