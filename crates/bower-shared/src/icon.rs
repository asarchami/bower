//! Icon tokens for directory entries (design section 3.8).

use std::fmt;

use crate::entry::{Entry, Kind};

/// One icon of the theme set (design section 3.8).
///
/// The id holds a theme icon token name, for example `dir` or `broken`. A view
/// reads the token from `theme.toml`, so the id holds no colour and no image
/// (R-45).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct IconId(pub String);

impl IconId {
    /// Build one icon id from its token name.
    pub fn new(name: &str) -> Self {
        Self(name.to_string())
    }

    /// The token name of the icon.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for IconId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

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

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use crate::location::{Location, Scheme};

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
    fn an_icon_prints_its_token_name() {
        assert_eq!(IconId::new("dir").as_str(), "dir");
        assert_eq!(IconId::new("dir").to_string(), "dir");
        assert_ne!(IconId::new("dir"), IconId::new("file"));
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
}
