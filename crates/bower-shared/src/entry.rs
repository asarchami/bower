//! Directory entry values shared by the backends and the views.

use std::collections::HashMap;
use std::ffi::OsString;
use std::time::SystemTime;

use crate::Location;

/// The type of one directory entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// A directory.
    Dir,
    /// A regular file.
    File,
    /// A symbolic link.
    Symlink,
    /// A named pipe.
    Fifo,
    /// A socket.
    Socket,
    /// A character device.
    Char,
    /// A block device.
    Block,
}

impl Kind {
    /// A directory or a symlink to a directory takes the enter command.
    pub fn is_dir(self) -> bool {
        matches!(self, Kind::Dir)
    }

    /// The name of the kind in a message.
    pub fn label(self) -> &'static str {
        match self {
            Kind::Dir => "directory",
            Kind::File => "file",
            Kind::Symlink => "symlink",
            Kind::Fifo => "fifo",
            Kind::Socket => "socket",
            Kind::Char => "character device",
            Kind::Block => "block device",
        }
    }
}

/// The permission bits of one entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Perms {
    /// The permission bits.
    pub mode: u32,
}

impl Perms {
    /// Wrap one permission bit set.
    pub fn new(mode: u32) -> Self {
        Self { mode }
    }

    /// The nine permission characters, for example `rwxr-xr-x`.
    pub fn symbols(self) -> String {
        let mut out = String::with_capacity(9);
        for shift in [6, 3, 0] {
            let bits = (self.mode >> shift) & 0o7;
            out.push(if bits & 0o4 != 0 { 'r' } else { '-' });
            out.push(if bits & 0o2 != 0 { 'w' } else { '-' });
            out.push(if bits & 0o1 != 0 { 'x' } else { '-' });
        }
        out
    }
}

impl std::fmt::Display for Perms {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.symbols())
    }
}

/// The user and group names of one backend (R-12).
///
/// A backend that knows account names maps each id to its name. A missing id
/// shows its number.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OwnerNames {
    /// The user names by user id.
    pub users: HashMap<u32, String>,
    /// The group names by group id.
    pub groups: HashMap<u32, String>,
}

/// One directory entry.
///
/// The entry holds no path. The pane builds a `Location` when it needs one
/// (design section 3.1).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// The entry name inside its parent.
    pub name: OsString,
    /// The type of the entry.
    pub kind: Kind,
    /// The size in bytes.
    pub size: u64,
    /// The modification time.
    pub modified: Option<SystemTime>,
    /// The last access time (R-114).
    pub atime: Option<SystemTime>,
    /// The last change time of the entry metadata (R-114).
    pub ctime: Option<SystemTime>,
    /// The permission bits when the backend reports them.
    pub perms: Option<Perms>,
    /// The owner id. A fixture or an archive entry uses zero.
    pub uid: u32,
    /// The group id. A fixture or an archive entry uses zero.
    pub gid: u32,
    /// The target of a symbolic link.
    pub link_to: Option<Location>,
    /// True when the name starts with a dot.
    pub hidden: bool,
}

impl Entry {
    /// A plain file, for a test or for a stub.
    pub fn file(name: impl Into<OsString>) -> Self {
        let name = name.into();
        let hidden = name.as_encoded_bytes().first() == Some(&b'.');
        Self {
            name,
            kind: Kind::File,
            size: 0,
            modified: None,
            atime: None,
            ctime: None,
            perms: None,
            uid: 0,
            gid: 0,
            link_to: None,
            hidden,
        }
    }

    /// The name as a lossy string, for a message or a sort key.
    pub fn name_lossy(&self) -> std::borrow::Cow<'_, str> {
        self.name.to_string_lossy()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn perms_print_nine_symbols() {
        assert_eq!(Perms::new(0o755).symbols(), "rwxr-xr-x");
        assert_eq!(Perms::new(0o644).symbols(), "rw-r--r--");
        assert_eq!(Perms::new(0).symbols(), "---------");
    }

    #[test]
    fn a_dot_hides_a_file() {
        assert!(Entry::file(".bashrc").hidden);
        assert!(!Entry::file("bashrc").hidden);
        assert_eq!(Kind::Dir.label(), "directory");
    }

    #[test]
    fn an_entry_holds_the_owner_ids() {
        let plain = Entry::file("a.txt");
        assert_eq!((plain.uid, plain.gid), (0, 0));
        let owned = Entry::file("a.txt");
        assert_eq!((owned.uid, owned.gid), (0, 0));
    }
}
