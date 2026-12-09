//! The preview seam types (design sections 8 and 8.1).
//!
//! A provider reads one request and returns one body. The trait and the
//! payload types live here, so a later provider changes no pane and no panel
//! (D-14).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use bower_shared::{Entry, IconId, Location};

/// One preview provider.
///
/// The registry sorts the providers by `priority`, and the first match wins.
/// A provider reports a failure as `PreviewBody::Message` and never panics
/// (R-23).
pub trait PreviewProvider: Send + Sync {
    /// The order of the provider. A lower number wins.
    fn priority(&self) -> u8;

    /// True when the provider serves this entry at this place.
    fn matches(&self, entry: &Entry, at: &Location) -> bool;

    /// Build the body of one entry. The provider reads the token between the
    /// steps.
    fn render(&self, req: PreviewRequest, cancel: &CancelToken) -> PreviewBody;
}

/// One preview request.
#[derive(Clone, Debug)]
pub struct PreviewRequest {
    pub at: Location,
    pub entry: Entry,
    pub generation: u64,
}

/// The key of one preview request (design section 8).
///
/// A result whose key is not the pending key is stale.
#[derive(Clone, Debug, PartialEq)]
pub struct PreviewKey {
    pub at: Location,
    pub generation: u64,
    pub scroll: u32,
}

/// The metadata body: five label and value rows and one icon (R-17, R-58).
#[derive(Clone, Debug, PartialEq)]
pub struct MetaView {
    pub rows: Arc<[(String, String)]>,
    pub icon: IconId,
}

/// One line of a text body.
#[derive(Clone, Debug, PartialEq)]
pub struct StyledLine {
    pub text: String,
    pub spans: Arc<[TextSpan]>,
}

/// One styled run inside a line. The run is a byte range of the line.
#[derive(Clone, Debug, PartialEq)]
pub struct TextSpan {
    pub start: usize,
    pub len: usize,
    pub style: TextStyle,
}

/// The style of one run.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TextStyle {
    pub bold: bool,
    pub italic: bool,
    pub colour: Option<String>,
}

/// The pixels of an image body.
#[derive(Clone, Debug, PartialEq)]
pub struct ImageSource {
    pub width: u32,
    pub height: u32,
    pub pixels: Arc<[u8]>,
}

/// One row of a list body, for example a directory or an archive.
#[derive(Clone, Debug, PartialEq)]
pub struct ListRow {
    pub icon: IconId,
    pub name: String,
    pub meta: Option<String>,
}

/// The body that the panel draws.
///
/// `Text`, `Image`, and `List` carry no provider in the first release (R-18 to
/// R-21). `Message` is the failure body (R-23).
#[derive(Clone, Debug, PartialEq)]
pub enum PreviewBody {
    Meta(MetaView),
    Text(Arc<[StyledLine]>),
    Image(ImageSource),
    List(Arc<[ListRow]>),
    Message(String),
}

impl PreviewBody {
    /// True when the body holds a message and no content.
    pub fn is_message(&self) -> bool {
        matches!(self, PreviewBody::Message(_))
    }
}

/// The cancel flag of one request.
///
/// A clone points at the same flag. The provider reads it, and the request
/// owner sets it.
#[derive(Clone, Debug, Default)]
pub struct CancelToken(Arc<AtomicBool>);

impl CancelToken {
    /// A token that no one cancels.
    pub fn new() -> Self {
        Self::default()
    }

    /// Set the flag. Every clone sees the cancel.
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    /// True after one `cancel` call.
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cancel_token_reaches_every_clone() {
        let token = CancelToken::new();
        let other = token.clone();
        assert!(!token.is_cancelled());
        other.cancel();
        assert!(token.is_cancelled());
    }

    #[test]
    fn a_message_body_reports_the_kind() {
        assert!(PreviewBody::Message("no preview".to_string()).is_message());
        let meta = MetaView {
            rows: Arc::from(Vec::new()),
            icon: IconId::new("file"),
        };
        assert!(!PreviewBody::Meta(meta).is_message());
    }

    #[test]
    fn a_text_style_starts_plain() {
        let style = TextStyle::default();
        assert!(!style.bold);
        assert!(!style.italic);
        assert_eq!(style.colour, None);
    }
}
