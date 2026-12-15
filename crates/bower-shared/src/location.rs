//! Locations and their backend schemes (design section 3.1).

use std::fmt;
use std::path::{Component, Path, PathBuf};

/// The backend that holds an entry.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Default)]
pub enum Scheme {
    /// The local file system.
    #[default]
    Local,
    /// A remote host with one alias.
    Ssh {
        /// The alias of the remote host.
        alias: String,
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
}

impl fmt::Display for Location {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.scheme {
            Scheme::Local => write!(f, "{}", self.path.display()),
            Scheme::Ssh { alias } => write!(f, "ssh://{alias}{}", self.path.display()),
            Scheme::Archive { container } => {
                write!(f, "archive:{}:{}", container.display(), self.path.display())
            }
        }
    }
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

    #[test]
    fn location_hashes_by_scheme_and_path() {
        use std::collections::HashMap;
        let mut map = HashMap::new();
        map.insert(Location::new_local("/etc"), 1);
        assert_eq!(map.get(&Location::new_local("/etc/")), Some(&1));
        let ssh = Location::from_parts(
            Scheme::Ssh {
                alias: "box".into(),
            },
            PathBuf::from("/x"),
        );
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
        assert_eq!(at.join("b").path, PathBuf::from("/inner/b"));
    }
}
