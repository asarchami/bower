//! The preview providers: the metadata rows and the kind icon (design
//! section 8).
//!
//! This crate reads `bower-shared` and holds no view code. A provider answers
//! one request with one `PreviewBody`, and it reports a failure as a message
//! (R-23).

pub mod icon;
pub mod meta;
pub mod registry;
pub mod types;

pub use bower_shared::IconId;
pub use icon::{fallback_body, kind_icon};
pub use meta::MetaProvider;
pub use registry::{PreviewQueue, PreviewRegistry};
pub use types::{
    CancelToken, ImageSource, ListRow, MetaView, PreviewBody, PreviewKey, PreviewProvider,
    PreviewRequest, StyledLine, TextSpan, TextStyle,
};
