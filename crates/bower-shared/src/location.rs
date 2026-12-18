//! Locations and their backend schemes (design section 3.1).

use std::fmt;
use std::path::{Component, Path, PathBuf};

use crate::error::{BowerError, Result};

/// The id of one live SSH connection (R-5, D-2, D-13).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SshSession(pub u64);

/// The session id of one stored SSH location (D-3).
pub const UNBOUND: SshSession = SshSession(0);

/// The backend that holds an entry.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Default)]
pub enum Scheme {
    /// The local file system.
    #[default]
    Local,
    /// A remote host with one destination.
    Ssh {
        /// The destination token for OpenSSH.
        destination: String,
        /// The tab session that holds the connection.
        session: SshSession,
    },
    /// A read-only path inside an archive file (R-121).
    Archive {
        /// The archive file that holds the path.
        container: PathBuf,
    },
}

/// One place in one backend.
///
/// The path is absolute and normalized (design section 3.1).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Location {
    /// The backend that holds the path.
    pub scheme: Scheme,
    /// The absolute normalized path.
    pub path: PathBuf,
}

impl Location {
    /// Build a local location from any path.
    ///
    /// A relative path resolves against the current directory.
    pub fn new_local(path: impl AsRef<Path>) -> Self {
        let path = path.as_ref();
        let full = if path.is_absolute() {
            path.to_path_buf()
        } else {
            std::env::current_dir()
                .map(|dir| dir.join(path))
                .unwrap_or_else(|_| path.to_path_buf())
        };
        Self {
            scheme: Scheme::Local,
            path: normalize(&full),
        }
    }

    /// Build a location from an absolute normalized path.
    pub fn from_parts(scheme: Scheme, path: PathBuf) -> Self {
        Self {
            scheme,
            path: normalize(&path),
        }
    }

    /// Append one path fragment.
    pub fn join(&self, name: impl AsRef<Path>) -> Self {
        Self {
            scheme: self.scheme.clone(),
            path: normalize(&self.path.join(name)),
        }
    }

    /// The parent location. A root location returns `None`.
    pub fn parent(&self) -> Option<Self> {
        self.path.parent().map(|path| Self {
            scheme: self.scheme.clone(),
            path: path.to_path_buf(),
        })
    }

    /// The last path fragment.
    pub fn file_name(&self) -> Option<&std::ffi::OsStr> {
        self.path.file_name()
    }

    /// True when the path names the root directory.
    pub fn is_root(&self) -> bool {
        self.path.parent().is_none()
    }

    /// The number of path fragments below the root.
    pub fn depth(&self) -> usize {
        self.path
            .components()
            .filter(|c| matches!(c, Component::Normal(_)))
            .count()
    }

    /// The stored text for this location (R-11, D-12).
    ///
    /// The text omits the SSH session id. A local and an archive location give
    /// the same text as their `Display` output. An SSH location gives `None`
    /// when its path holds a byte outside UTF-8.
    pub fn canonical(&self) -> Option<String> {
        match &self.scheme {
            Scheme::Ssh { destination, .. } => {
                let path = self.path.to_str()?;
                Some(format!("ssh://{destination}{path}"))
            }
            Scheme::Local | Scheme::Archive { .. } => Some(self.to_string()),
        }
    }

    /// Parse one stored location text (R-11, D-3).
    ///
    /// An `ssh://<destination><path>` text gives an SSH location with session
    /// [`UNBOUND`]. Other text gives a local location.
    pub fn parse_stored(text: &str) -> Self {
        let Some(rest) = text.strip_prefix("ssh://") else {
            return Self::new_local(text);
        };
        let (destination, path) = match rest.split_once('/') {
            Some((destination, path)) => (destination, format!("/{path}")),
            None => (rest, "/".to_string()),
        };
        Self::from_parts(
            Scheme::Ssh {
                destination: destination.to_string(),
                session: UNBOUND,
            },
            PathBuf::from(path),
        )
    }
}

impl fmt::Display for Location {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.scheme {
            Scheme::Local => write!(f, "{}", self.path.display()),
            Scheme::Ssh { destination, .. } => {
                write!(f, "ssh://{destination}{}", self.path.display())
            }
            Scheme::Archive { container } => {
                write!(f, "archive:{}:{}", container.display(), self.path.display())
            }
        }
    }
}

/// Check one SSH destination token (R-1, AG-2).
///
/// A valid token holds no empty text, whitespace, control byte, leading `-`,
/// or slash.
pub fn validate_ssh_destination(text: &str) -> Result<()> {
    if text.is_empty() {
        return Err(BowerError::parse("the SSH destination is empty"));
    }
    if text.starts_with('-') {
        return Err(BowerError::parse("the SSH destination starts with '-'"));
    }
    for ch in text.chars() {
        if ch == '/' {
            return Err(BowerError::parse("the SSH destination holds a slash"));
        }
        if ch.is_control() {
            return Err(BowerError::parse(
                "the SSH destination holds a control byte",
            ));
        }
        if ch.is_whitespace() {
            return Err(BowerError::parse("the SSH destination holds whitespace"));
        }
    }
    Ok(())
}

/// Drop `.` and resolve `..` without a file system call.
pub fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::Prefix(_) | Component::RootDir => out.push(part),
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() && !out.has_root() {
                    out.push(part);
                }
            }
            Component::Normal(name) => out.push(name),
        }
    }
    if out.as_os_str().is_empty() {
        out.push(Component::RootDir);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ErrorKind;

    #[test]
    fn normalize_drops_dot_and_parent() {
        assert_eq!(normalize(Path::new("/a/./b/../c")), PathBuf::from("/a/c"));
        assert_eq!(normalize(Path::new("/..")), PathBuf::from("/"));
        assert_eq!(normalize(Path::new("a/b")), PathBuf::from("a/b"));
    }

    #[test]
    fn location_joins_and_walks_up() {
        let root = Location {
            scheme: Scheme::Local,
            path: PathBuf::from("/a/b"),
        };
        assert_eq!(root.join("c").path, PathBuf::from("/a/b/c"));
        assert_eq!(root.parent().unwrap().path, PathBuf::from("/a"));
        let top = Location {
            scheme: Scheme::Local,
            path: PathBuf::from("/"),
        };
        assert!(top.parent().is_none());
        assert!(top.is_root());
        assert_eq!(root.depth(), 2);
    }

    fn ssh_at(destination: &str, session: SshSession, path: &str) -> Location {
        Location::from_parts(
            Scheme::Ssh {
                destination: destination.to_string(),
                session,
            },
            PathBuf::from(path),
        )
    }

    #[test]
    fn location_hashes_by_scheme_and_path() {
        use std::collections::HashMap;
        let mut map = HashMap::new();
        map.insert(Location::new_local("/etc"), 1);
        assert_eq!(map.get(&Location::new_local("/etc/")), Some(&1));
        let ssh = ssh_at("box", UNBOUND, "/x");
        assert_eq!(ssh.to_string(), "ssh://box/x");
    }

    #[test]
    fn an_archive_location_shows_its_container_and_path() {
        let at = Location::from_parts(
            Scheme::Archive {
                container: PathBuf::from("/tmp/a.zip"),
            },
            PathBuf::from("/inner"),
        );
        assert_eq!(at.to_string(), "archive:/tmp/a.zip:/inner");
        assert_eq!(at.canonical(), Some("archive:/tmp/a.zip:/inner".into()));
        assert_eq!(at.join("b").path, PathBuf::from("/inner/b"));
    }

    #[test]
    fn a_local_location_keeps_its_display_and_canonical_text() {
        let at = Location::new_local("/tmp/a file");
        assert_eq!(at.to_string(), "/tmp/a file");
        assert_eq!(at.canonical(), Some("/tmp/a file".into()));
        assert_eq!(Location::parse_stored("/tmp/a file"), at);
    }

    #[test]
    fn an_ssh_location_hides_the_session_id_in_display_and_canonical() {
        let at = ssh_at("user@host", SshSession(7), "/home/a");
        assert_eq!(at.to_string(), "ssh://user@host/home/a");
        assert_eq!(at.canonical(), Some("ssh://user@host/home/a".into()));
    }

    #[test]
    fn ssh_location_equality_and_hash_include_the_session_id() {
        use std::collections::HashMap;
        let first = ssh_at("box", SshSession(1), "/x");
        let same = ssh_at("box", SshSession(1), "/x");
        let other = ssh_at("box", SshSession(2), "/x");
        let unbound = ssh_at("box", UNBOUND, "/x");
        assert_eq!(UNBOUND, SshSession(0));
        assert_eq!(first, same);
        assert_ne!(first, other);
        assert_ne!(first, unbound);
        let mut map = HashMap::new();
        map.insert(first.clone(), 1);
        map.insert(other.clone(), 2);
        map.insert(unbound.clone(), 0);
        assert_eq!(map.len(), 3);
        assert_eq!(map.get(&same), Some(&1));
        assert_eq!(map.get(&other), Some(&2));
        assert_eq!(map.get(&unbound), Some(&0));
    }

    #[test]
    fn a_stored_ssh_text_round_trips_to_an_unbound_location() {
        let text = "ssh://user@host/home/a";
        let at = Location::parse_stored(text);
        assert_eq!(at.canonical().as_deref(), Some(text));
        match &at.scheme {
            Scheme::Ssh {
                destination,
                session,
            } => {
                assert_eq!(destination, "user@host");
                assert_eq!(*session, UNBOUND);
            }
            other => panic!("expected an SSH scheme, got {other:?}"),
        }
        assert_eq!(at.path, PathBuf::from("/home/a"));
        assert_eq!(Location::parse_stored("ssh://box").path, PathBuf::from("/"));
        assert_eq!(
            Location::parse_stored("ssh://box").canonical(),
            Some("ssh://box/".into())
        );
    }

    #[test]
    fn a_live_ssh_canonical_text_parses_to_the_unbound_session() {
        let live = ssh_at("box", SshSession(4), "/home/a");
        let text = live.canonical().expect("the path is UTF-8");
        let stored = Location::parse_stored(&text);
        assert_ne!(stored, live);
        assert_eq!(stored, ssh_at("box", UNBOUND, "/home/a"));
        assert_eq!(stored.canonical(), live.canonical());
    }

    #[test]
    fn a_valid_ssh_destination_passes() {
        for text in ["box", "user@host", "host.example.com", "alias_1", "[::1]"] {
            assert!(validate_ssh_destination(text).is_ok(), "{text:?}");
        }
    }

    #[test]
    fn an_empty_ssh_destination_fails() {
        let error = validate_ssh_destination("").expect_err("empty text fails");
        assert_eq!(error.kind, ErrorKind::Parse);
    }

    #[test]
    fn an_ssh_destination_with_whitespace_or_a_control_byte_fails() {
        for text in [
            "user host",
            "user\thost",
            "user\nhost",
            "user\u{a0}host",
            "user\u{7}host",
        ] {
            let error = validate_ssh_destination(text).expect_err(text);
            assert_eq!(error.kind, ErrorKind::Parse, "{text:?}");
        }
    }

    #[test]
    fn an_ssh_destination_with_a_leading_dash_or_slash_fails() {
        for text in ["-host", "-oProxyCommand=box", "host/path", "/host"] {
            let error = validate_ssh_destination(text).expect_err(text);
            assert_eq!(error.kind, ErrorKind::Parse, "{text:?}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn only_a_non_utf8_ssh_path_has_no_canonical_text() {
        use std::ffi::OsString;
        use std::os::unix::ffi::OsStringExt;
        let path = PathBuf::from(OsString::from_vec(b"/tmp/\xffa".to_vec()));
        let local = Location::from_parts(Scheme::Local, path.clone());
        assert_eq!(local.canonical(), Some(local.to_string()));
        let archive = Location::from_parts(
            Scheme::Archive {
                container: PathBuf::from("/tmp/a.zip"),
            },
            path.clone(),
        );
        assert_eq!(archive.canonical(), Some(archive.to_string()));
        let ssh = Location::from_parts(
            Scheme::Ssh {
                destination: "box".into(),
                session: SshSession(3),
            },
            path,
        );
        assert_eq!(ssh.canonical(), None);
        assert_eq!(ssh.to_string(), "ssh://box/tmp/\u{fffd}a");
    }
}
