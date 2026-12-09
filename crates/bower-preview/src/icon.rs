//! The kind icon map and the failure body (design section 8.1).
//!
//! The map gives one theme token for the kind of an entry (R-58). A provider
//! reports a failure as a message body and never panics (R-23).

use bower_shared::{Entry, IconId, Kind};

use crate::types::PreviewBody;

/// The theme token of one kind.
fn kind_token(kind: Kind) -> &'static str {
    match kind {
        Kind::Dir => "dir",
        Kind::File => "file",
        Kind::Symlink => "symlink",
        Kind::Fifo => "fifo",
        Kind::Socket => "socket",
        Kind::Char => "char",
        Kind::Block => "block",
    }
}

/// The icon of one entry (R-58).
///
/// A symlink with no target reads the `broken` token. Every other entry
/// reads the token of its kind.
pub fn kind_icon(entry: &Entry) -> IconId {
    if entry.kind == Kind::Symlink && entry.link_to.is_none() {
        return IconId::new("broken");
    }
    IconId::new(kind_token(entry.kind))
}

/// The body of a failed request (R-23).
///
/// The function always returns a message. An empty reason gives a short
/// default text.
pub fn fallback_body(reason: &str) -> PreviewBody {
    if reason.is_empty() {
        return PreviewBody::Message("no preview for this entry".to_string());
    }
    PreviewBody::Message(reason.to_string())
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use bower_shared::{Location, Scheme};

    use super::*;

    fn target() -> Location {
        Location::from_parts(Scheme::Local, PathBuf::from("/tmp/target"))
    }

    fn entry_of(kind: Kind) -> Entry {
        let mut entry = Entry::file("entry");
        entry.kind = kind;
        entry
    }

    #[test]
    fn each_kind_reads_one_icon() {
        let cases = [
            (Kind::Dir, "dir"),
            (Kind::File, "file"),
            (Kind::Symlink, "symlink"),
            (Kind::Fifo, "fifo"),
            (Kind::Socket, "socket"),
            (Kind::Char, "char"),
            (Kind::Block, "block"),
        ];
        for (kind, token) in cases {
            let mut entry = entry_of(kind);
            entry.link_to = Some(target());
            assert_eq!(kind_icon(&entry), IconId::new(token), "{kind:?}");
        }
    }

    #[test]
    fn a_broken_symlink_reads_the_broken_icon() {
        let mut broken = entry_of(Kind::Symlink);
        broken.link_to = None;
        assert_eq!(kind_icon(&broken), IconId::new("broken"));

        let mut live = entry_of(Kind::Symlink);
        live.link_to = Some(target());
        assert_eq!(kind_icon(&live), IconId::new("symlink"));
    }

    #[test]
    fn a_failure_reads_a_message_body() {
        let body = fallback_body("a failure");
        assert_eq!(body, PreviewBody::Message("a failure".to_string()));
        assert!(body.is_message());

        let empty = fallback_body("");
        let PreviewBody::Message(text) = &empty else {
            panic!("the fallback always returns a message body");
        };
        assert!(!text.is_empty());
        assert!(empty.is_message());
    }
}
