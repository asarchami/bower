//! The archive engine (R-38, D-27).
//!
//! One seam serves `file:extract` and `file:compress`. The suffix of the
//! archive selects the format (D-27). A bad archive returns
//! `ErrorKind::Parse`, and an entry that leaves the target returns
//! `ErrorKind::Denied`.

use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::io::{Cursor, Read, Write};
use std::ops::Range;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use bower_shared::{
    BowerError, CancelToken, ErrorKind, Kind, Listing, Location, Perms, Result, Scheme,
};

use crate::storage::{BoxReader, Mount, Progress, Storage, WatchSink, WatcherHandle};
use crate::{WalkOptions, walk};

/// The archive formats of the engine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArchiveFormat {
    /// A zip archive.
    Zip,
    /// An uncompressed tar archive.
    Tar,
    /// A gzip-compressed tar archive.
    TarGz,
}

/// Read the format from the file suffix.
///
/// A capital suffix reads the same. Any other suffix gives `None` (D-27).
pub fn format_of(path: &Path) -> Option<ArchiveFormat> {
    let name = path.file_name()?.to_str()?.to_ascii_lowercase();
    if name.ends_with(".tar.gz") || name.ends_with(".tgz") {
        Some(ArchiveFormat::TarGz)
    } else if name.ends_with(".zip") {
        Some(ArchiveFormat::Zip)
    } else if name.ends_with(".tar") {
        Some(ArchiveFormat::Tar)
    } else {
        None
    }
}

/// List the entry names of one archive, in the archive order.
pub fn list(archive: &Location) -> Result<Vec<String>> {
    let format = format_or_error(archive)?;
    match format {
        ArchiveFormat::Zip => list_zip(archive),
        ArchiveFormat::Tar | ArchiveFormat::TarGz => list_tar(archive, format),
    }
}

/// Extract every entry under `target` and answer the count.
///
/// The engine reads no permission of the archive. A directory passes through
/// `create_dir_all`, and a file passes through a normal write.
pub fn extract(archive: &Location, target: &Location) -> Result<usize> {
    let format = format_or_error(archive)?;
    std::fs::create_dir_all(&target.path).map_err(|error| io_error(target, error))?;
    match format {
        ArchiveFormat::Zip => extract_zip(archive, target),
        ArchiveFormat::Tar | ArchiveFormat::TarGz => extract_tar(archive, target, format),
    }
}

/// Write one archive of the suffix format at `archive` and answer the count.
///
/// One entry comes from each source. A source directory also gives one entry
/// for each path that `crate::walk` finds.
pub fn compress(archive: &Location, sources: &[Location]) -> Result<usize> {
    let format = format_or_error(archive)?;
    let entries = collect(sources)?;
    match format {
        ArchiveFormat::Zip => write_zip(archive, &entries),
        ArchiveFormat::Tar => {
            write_tar(archive, &entries, false)?;
            Ok(entries.len())
        }
        ArchiveFormat::TarGz => {
            write_tar(archive, &entries, true)?;
            Ok(entries.len())
        }
    }
}

fn format_or_error(archive: &Location) -> Result<ArchiveFormat> {
    format_of(&archive.path).ok_or_else(|| {
        BowerError::new(
            ErrorKind::NotSupported,
            format!("the suffix of {archive} names no archive format"),
        )
    })
}

fn list_zip(archive: &Location) -> Result<Vec<String>> {
    let mut zip = open_zip(&archive.path, archive)?;
    let mut names = Vec::new();
    for index in 0..zip.len() {
        let (_entry, name) = zip_entry(&mut zip, index, archive)?;
        names.push(name);
    }
    Ok(names)
}

fn list_tar(archive: &Location, format: ArchiveFormat) -> Result<Vec<String>> {
    let mut tar = open_tar(&archive.path, format, archive)?;
    let entries = tar.entries().map_err(|error| parse_error(archive, error))?;
    let mut names = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|error| parse_error(archive, error))?;
        names.push(tar_entry_name(&entry, archive)?);
    }
    Ok(names)
}

/// Open the zip container at `container`.
fn open_zip(container: &Path, at: &Location) -> Result<zip::ZipArchive<File>> {
    let file = File::open(container).map_err(|error| io_error(at, error))?;
    zip::ZipArchive::new(file).map_err(|error| parse_error(at, error))
}

/// One zip entry at `index` and its entry name.
fn zip_entry<'a>(
    zip: &'a mut zip::ZipArchive<File>,
    index: usize,
    at: &Location,
) -> Result<(zip::read::ZipFile<'a, File>, String)> {
    let entry = zip
        .by_index(index)
        .map_err(|error| parse_error(at, error))?;
    let name = entry
        .name()
        .map_err(|error| parse_error(at, error))?
        .into_owned();
    Ok((entry, name))
}

/// Open the tar container at `container`.
fn open_tar(
    container: &Path,
    format: ArchiveFormat,
    at: &Location,
) -> Result<tar::Archive<Box<dyn std::io::Read>>> {
    let file = File::open(container).map_err(|error| io_error(at, error))?;
    Ok(tar::Archive::new(tar_reader(file, format)))
}

/// The name of one tar entry.
fn tar_entry_name<R: Read>(entry: &tar::Entry<'_, R>, at: &Location) -> Result<String> {
    let path = entry.path().map_err(|error| parse_error(at, error))?;
    Ok(path.to_string_lossy().into_owned())
}

/// Extract one archive entry into `path`.
fn extract_entry(path: &Path, target: &Location, is_dir: bool, source: impl Read) -> Result<()> {
    if is_dir {
        std::fs::create_dir_all(path).map_err(|error| io_error(target, error))?;
    } else {
        create_parent(path, target)?;
        let mut source = source;
        let mut out = File::create(path).map_err(|error| io_error(target, error))?;
        std::io::copy(&mut source, &mut out).map_err(|error| io_error(target, error))?;
    }
    Ok(())
}

fn extract_zip(archive: &Location, target: &Location) -> Result<usize> {
    let mut zip = open_zip(&archive.path, archive)?;
    let mut count = 0;
    for index in 0..zip.len() {
        let (entry, name) = zip_entry(&mut zip, index, archive)?;
        let path = target.path.join(safe_name(&name)?);
        let is_dir = entry.is_dir();
        extract_entry(&path, target, is_dir, entry)?;
        count += 1;
    }
    Ok(count)
}

fn extract_tar(archive: &Location, target: &Location, format: ArchiveFormat) -> Result<usize> {
    let mut tar = open_tar(&archive.path, format, archive)?;
    let entries = tar.entries().map_err(|error| parse_error(archive, error))?;
    let mut count = 0;
    for entry in entries {
        let entry = entry.map_err(|error| parse_error(archive, error))?;
        let name = tar_entry_name(&entry, archive)?;
        let is_dir = matches!(entry.header().entry_type(), tar::EntryType::Directory);
        let path = target.path.join(safe_name(&name)?);
        extract_entry(&path, target, is_dir, entry)?;
        count += 1;
    }
    Ok(count)
}

fn write_zip(archive: &Location, entries: &[Entry]) -> Result<usize> {
    let file = File::create(&archive.path).map_err(|error| io_error(archive, error))?;
    let mut zip = zip::ZipWriter::new(file);
    for entry in entries {
        let options = zip::write::SimpleFileOptions::default();
        if entry.dir {
            zip.add_directory(entry.name.clone(), options)
                .map_err(|error| write_error(archive, error))?;
        } else {
            zip.start_file(entry.name.clone(), options)
                .map_err(|error| write_error(archive, error))?;
            let mut source = File::open(&entry.path).map_err(|error| io_error(archive, error))?;
            std::io::copy(&mut source, &mut zip).map_err(|error| io_error(archive, error))?;
        }
    }
    zip.finish().map_err(|error| write_error(archive, error))?;
    Ok(entries.len())
}

fn write_tar(archive: &Location, entries: &[Entry], gzip: bool) -> Result<()> {
    let file = File::create(&archive.path).map_err(|error| io_error(archive, error))?;
    if gzip {
        let encoder = flate2::write::GzEncoder::new(file, flate2::Compression::default());
        let encoder = tar_with(archive, encoder, entries)?;
        encoder.finish().map_err(|error| io_error(archive, error))?;
    } else {
        tar_with(archive, file, entries)?;
    }
    Ok(())
}

fn tar_with<W: Write>(archive: &Location, writer: W, entries: &[Entry]) -> Result<W> {
    let mut builder = tar::Builder::new(writer);
    for entry in entries {
        if entry.dir {
            builder
                .append_dir(&entry.name, &entry.path)
                .map_err(|error| write_error(archive, error))?;
        } else {
            builder
                .append_path_with_name(&entry.path, &entry.name)
                .map_err(|error| write_error(archive, error))?;
        }
    }
    builder
        .finish()
        .map_err(|error| write_error(archive, error))?;
    builder
        .into_inner()
        .map_err(|error| write_error(archive, error))
}

/// One entry of a new archive.
struct Entry {
    name: String,
    path: PathBuf,
    dir: bool,
}

fn collect(sources: &[Location]) -> Result<Vec<Entry>> {
    let mut rows = Vec::new();
    for source in sources {
        let name = source
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| {
                BowerError::new(
                    ErrorKind::Denied,
                    format!("the source has no name: {source}"),
                )
            })?
            .to_string();
        if source.path.is_dir() {
            let parent = source.path.parent().ok_or_else(|| {
                BowerError::new(
                    ErrorKind::Denied,
                    format!("the source has no parent: {source}"),
                )
            })?;
            rows.push(Entry {
                name,
                path: source.path.clone(),
                dir: true,
            });
            for row in walk(source, WalkOptions::default())? {
                let relative = row.path.strip_prefix(parent).map_err(|_| {
                    BowerError::new(
                        ErrorKind::Denied,
                        format!("the entry leaves the source: {row}"),
                    )
                })?;
                let dir = row.path.is_dir();
                rows.push(Entry {
                    name: relative.to_string_lossy().replace('\\', "/"),
                    path: row.path,
                    dir,
                });
            }
        } else {
            rows.push(Entry {
                name,
                path: source.path.clone(),
                dir: false,
            });
        }
    }
    Ok(rows)
}

fn tar_reader(file: File, format: ArchiveFormat) -> Box<dyn std::io::Read> {
    match format {
        ArchiveFormat::TarGz => Box::new(flate2::read::GzDecoder::new(file)),
        ArchiveFormat::Zip | ArchiveFormat::Tar => Box::new(file),
    }
}

fn create_parent(path: &Path, target: &Location) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|error| io_error(target, error))?;
    }
    Ok(())
}

/// Refuse an entry name that escapes the target (D-27).
fn safe_name(name: &str) -> Result<PathBuf> {
    let path = Path::new(name);
    let escapes = path.is_absolute()
        || path
            .components()
            .any(|part| matches!(part, Component::ParentDir));
    if name.is_empty() || escapes {
        return Err(BowerError::new(
            ErrorKind::Denied,
            format!("the entry name escapes the target: {name}"),
        ));
    }
    Ok(path.to_path_buf())
}

fn io_error(archive: &Location, error: std::io::Error) -> BowerError {
    let mut mapped = BowerError::from(error);
    mapped.message = format!("{archive}: {}", mapped.message);
    mapped.at = Some(archive.clone());
    mapped
}

fn write_error(archive: &Location, error: impl std::fmt::Display) -> BowerError {
    BowerError::at(ErrorKind::Io, error.to_string(), archive.clone())
}

fn parse_error(archive: &Location, error: impl std::fmt::Display) -> BowerError {
    BowerError::new(ErrorKind::Parse, format!("{archive}: {error}"))
}

// The read-only backend (R-121 to R-125, R-138, C-22, D-90, D-102).

/// The read-only archive backend (R-121, C-22).
///
/// One call parses the container into a tree, so one call costs one parse and
/// the backend holds no state between calls. The container is a snapshot, so
/// every write call answers `NotSupported` and changes no file (R-122).
#[derive(Clone, Copy, Debug, Default)]
pub struct ArchiveStorage;

impl ArchiveStorage {
    /// The container path and its format (R-123).
    ///
    /// A location of another scheme and a container with no known suffix
    /// answer an error.
    fn container(at: &Location) -> Result<(PathBuf, ArchiveFormat)> {
        let Scheme::Archive { container } = &at.scheme else {
            return Err(unsupported(
                at,
                "the archive backend reads archive locations only",
            ));
        };
        let format = format_of(container).ok_or_else(|| {
            BowerError::at(
                ErrorKind::Parse,
                format!(
                    "the suffix of {} names no archive format",
                    container.display()
                ),
                at.clone(),
            )
        })?;
        Ok((container.clone(), format))
    }

    /// The entry tree of the container (D-90).
    fn tree(at: &Location) -> Result<Node> {
        let (container, format) = Self::container(at)?;
        match format {
            ArchiveFormat::Zip => read_zip(&container, at),
            ArchiveFormat::Tar | ArchiveFormat::TarGz => read_tar(&container, format, at),
        }
    }
}

impl Storage for ArchiveStorage {
    fn read_dir(&self, at: &Location) -> Result<Listing> {
        let root = Self::tree(at)?;
        let node = find(&root, at).ok_or_else(|| not_found(at))?;
        if node.kind != Kind::Dir {
            return Err(BowerError::at(
                ErrorKind::Io,
                "the entry is not a folder",
                at.clone(),
            ));
        }
        let entries: Vec<bower_shared::Entry> = node
            .children
            .iter()
            .map(|(name, child)| plain_entry(name.clone(), child.kind, child.size))
            .collect();
        Ok(Listing {
            at: at.clone(),
            entries: Arc::from(entries),
            generation: 0,
            readable: true,
            truncated: false,
        })
    }

    fn stat(&self, at: &Location) -> Result<bower_shared::Entry> {
        let (container, _format) = Self::container(at)?;
        let root = Self::tree(at)?;
        let node = find(&root, at).ok_or_else(|| not_found(at))?;
        let name = at
            .file_name()
            .map(|name| name.to_os_string())
            .or_else(|| container.file_name().map(|name| name.to_os_string()))
            .unwrap_or_default();
        Ok(plain_entry(name, node.kind, node.size))
    }

    fn read_prefix(&self, at: &Location, max: u64) -> Result<Vec<u8>> {
        read_entry(at, max)
    }

    fn read(&self, at: &Location, range: Range<u64>) -> Result<BoxReader> {
        let bytes = read_entry(at, range.end)?;
        let start = usize::try_from(range.start)
            .unwrap_or(usize::MAX)
            .min(bytes.len());
        Ok(Box::new(Cursor::new(bytes[start..].to_vec())))
    }

    fn write(&self, at: &Location, _data: &[u8]) -> Result<()> {
        Err(unsupported(at, "an archive holds no write call"))
    }

    fn create_dir(&self, at: &Location) -> Result<()> {
        Err(unsupported(at, "an archive holds no folder call"))
    }

    fn create_file(&self, at: &Location) -> Result<()> {
        Err(unsupported(at, "an archive holds no file call"))
    }

    fn remove(&self, at: &Location) -> Result<()> {
        Err(unsupported(at, "an archive holds no remove call"))
    }

    fn trash(&self, at: &Location) -> Result<()> {
        Err(unsupported(at, "an archive holds no trash call"))
    }

    fn rename(&self, from: &Location, _to: &Location) -> Result<()> {
        Err(unsupported(from, "an archive holds no rename call"))
    }

    fn copy(
        &self,
        from: &Location,
        _to: &Location,
        _watch: Progress,
        _cancel: &CancelToken,
    ) -> Result<()> {
        Err(unsupported(from, "an archive holds no copy call"))
    }

    fn symlink(&self, _target: &Location, at: &Location) -> Result<()> {
        Err(unsupported(at, "an archive holds no link call"))
    }

    fn hard_link(&self, from: &Location, _to: &Location) -> Result<()> {
        Err(unsupported(from, "an archive holds no link call"))
    }

    fn free_space(&self, _at: &Location) -> Result<Option<u64>> {
        // An archive holds no space of its own, and the container file lives
        // in a local folder (R-122).
        Ok(None)
    }

    fn mounts(&self) -> Result<Vec<Mount>> {
        Ok(Vec::new())
    }

    fn watch(&self, at: &Location, _sink: WatchSink) -> Result<WatcherHandle> {
        Err(unsupported(at, "an archive holds no watch call"))
    }
}

/// One node of the entry tree.
///
/// A folder holds its children by name, and the root node holds the archive
/// root. The node keeps no name, because the parent keys it (D-90).
struct Node {
    kind: Kind,
    size: u64,
    children: BTreeMap<OsString, Node>,
}

impl Node {
    fn dir() -> Self {
        Self {
            kind: Kind::Dir,
            size: 0,
            children: BTreeMap::new(),
        }
    }

    fn entry(kind: Kind, size: u64) -> Self {
        Self {
            kind,
            size,
            children: BTreeMap::new(),
        }
    }
}

/// Add one entry to the tree (AG-16).
///
/// A name that holds `..` or starts with `/` drops out, and the other entries
/// stay in the listing (AG-16). A path that holds a folder adds the folder
/// nodes, so a listing of one level needs no second parse.
fn insert(root: &mut Node, name: &str, kind: Kind, size: u64) {
    let Some(parts) = parts_of(name) else {
        return;
    };
    let mut node = root;
    for part in &parts[..parts.len() - 1] {
        node = node
            .children
            .entry(OsString::from(*part))
            .or_insert_with(Node::dir);
        // A path that holds a file of the same name makes it a folder.
        node.kind = Kind::Dir;
    }
    let last = OsString::from(parts[parts.len() - 1]);
    let child = node
        .children
        .entry(last)
        .or_insert_with(|| Node::entry(kind, size));
    if kind == Kind::Dir {
        child.kind = Kind::Dir;
    } else {
        child.size = size;
    }
}

/// Split one entry name into path parts (AG-16).
///
/// An empty part and `.` drop out. A name that is absolute or holds `..`
/// answers `None`.
fn parts_of(name: &str) -> Option<Vec<&str>> {
    if name.starts_with('/') {
        return None;
    }
    let mut parts = Vec::new();
    for part in name.split('/') {
        match part {
            "" | "." => {}
            ".." => return None,
            other => parts.push(other),
        }
    }
    if parts.is_empty() { None } else { Some(parts) }
}

/// Walk to the node of one location. The archive root answers the root node.
fn find<'a>(root: &'a Node, at: &Location) -> Option<&'a Node> {
    let mut node = root;
    for part in at.path.components() {
        let Component::Normal(name) = part else {
            continue;
        };
        node = node.children.get(name)?;
    }
    Some(node)
}

/// The path parts inside the archive (R-125).
fn inner_parts(at: &Location) -> Vec<OsString> {
    at.path
        .components()
        .filter_map(|part| match part {
            Component::Normal(name) => Some(name.to_os_string()),
            _ => None,
        })
        .collect()
}

/// True when the stored name of an entry names the wanted path.
fn names_match(stored: &str, parts: &[OsString]) -> bool {
    let Some(found) = parts_of(stored) else {
        return false;
    };
    found.len() == parts.len()
        && found
            .iter()
            .zip(parts)
            .all(|(name, want)| OsStr::new(*name) == want.as_os_str())
}

/// The bounded read of one archive entry (R-124).
struct TarRead<'a> {
    container: &'a Path,
    parts: &'a [OsString],
    at: &'a Location,
    limit: u64,
}

/// Read the bytes of one entry, and stop at `limit` (R-124).
fn read_entry(at: &Location, limit: u64) -> Result<Vec<u8>> {
    let (container, format) = ArchiveStorage::container(at)?;
    let parts = inner_parts(at);
    if parts.is_empty() {
        return Err(not_found(at));
    }
    let read = TarRead {
        container: &container,
        parts: &parts,
        at,
        limit,
    };
    match format {
        ArchiveFormat::Zip => read_zip_entry(&read),
        ArchiveFormat::Tar | ArchiveFormat::TarGz => read_tar_entry(&read, format),
    }
}

/// The bounded read of one entry from `source`.
fn read_limited(source: impl Read, limit: u64, at: &Location) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    source
        .take(limit)
        .read_to_end(&mut bytes)
        .map_err(|error| parse_error(at, error))?;
    Ok(bytes)
}

fn read_zip_entry(read: &TarRead) -> Result<Vec<u8>> {
    let mut zip = open_zip(read.container, read.at)?;
    for index in 0..zip.len() {
        let (entry, name) = zip_entry(&mut zip, index, read.at)?;
        if !names_match(&name, read.parts) {
            continue;
        }
        return read_limited(entry, read.limit, read.at);
    }
    Err(not_found(read.at))
}

fn read_tar_entry(read: &TarRead, format: ArchiveFormat) -> Result<Vec<u8>> {
    let mut tar = open_tar(read.container, format, read.at)?;
    let entries = tar.entries().map_err(|error| parse_error(read.at, error))?;
    for entry in entries {
        let entry = entry.map_err(|error| parse_error(read.at, error))?;
        let name = tar_entry_name(&entry, read.at)?;
        if !names_match(&name, read.parts) {
            continue;
        }
        return read_limited(entry, read.limit, read.at);
    }
    Err(not_found(read.at))
}

fn read_zip(container: &Path, at: &Location) -> Result<Node> {
    let mut zip = open_zip(container, at)?;
    let mut root = Node::dir();
    for index in 0..zip.len() {
        let (entry, name) = zip_entry(&mut zip, index, at)?;
        let kind = if entry.is_dir() {
            Kind::Dir
        } else {
            Kind::File
        };
        insert(&mut root, &name, kind, entry.size());
    }
    Ok(root)
}

fn read_tar(container: &Path, format: ArchiveFormat, at: &Location) -> Result<Node> {
    let mut tar = open_tar(container, format, at)?;
    let entries = tar.entries().map_err(|error| parse_error(at, error))?;
    let mut root = Node::dir();
    for entry in entries {
        let entry = entry.map_err(|error| parse_error(at, error))?;
        let name = tar_entry_name(&entry, at)?;
        let kind = kind_of_tar(entry.header().entry_type());
        insert(&mut root, &name, kind, entry.size());
    }
    Ok(root)
}

/// The kind of one tar header type.
///
/// A symlink and a hard link show as a plain file, so the pane never follows
/// one (design table row for R-121).
fn kind_of_tar(kind: tar::EntryType) -> Kind {
    match kind {
        tar::EntryType::Directory => Kind::Dir,
        tar::EntryType::Fifo => Kind::Fifo,
        tar::EntryType::Char => Kind::Char,
        tar::EntryType::Block => Kind::Block,
        _ => Kind::File,
    }
}

/// One entry with mode 0 and owner 0, because an archive holds no owner
/// (R-121, R-113).
fn plain_entry(name: OsString, kind: Kind, size: u64) -> bower_shared::Entry {
    let hidden = name.as_encoded_bytes().first() == Some(&b'.');
    bower_shared::Entry {
        name,
        kind,
        size,
        modified: None,
        atime: None,
        ctime: None,
        perms: Some(Perms::new(0)),
        uid: 0,
        gid: 0,
        link_to: None,
        hidden,
    }
}

fn unsupported(at: &Location, what: &str) -> BowerError {
    BowerError::at(ErrorKind::NotSupported, what, at.clone())
}

fn not_found(at: &Location) -> BowerError {
    BowerError::at(
        ErrorKind::NotFound,
        "the archive holds no such entry",
        at.clone(),
    )
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use tempfile::tempdir;
    use zip::write::SimpleFileOptions;

    use super::*;

    const FIRST: &[u8] = b"the first file";
    const SECOND: &[u8] = b"the second file";

    /// Build a tar stream of plain files.
    fn tar_bytes(data: &[(&str, &[u8])]) -> Vec<u8> {
        let mut builder = tar::Builder::new(Vec::new());
        for (name, bytes) in data {
            let mut header = tar::Header::new_gnu();
            header.set_size(bytes.len() as u64);
            header.set_mode(0o644);
            header.set_cksum();
            builder.append_data(&mut header, name, *bytes).unwrap();
        }
        builder.into_inner().unwrap()
    }

    /// The entries of one archive fixture.
    type Entries<'a> = &'a [(&'a str, &'a [u8])];

    /// Write one archive with the given entries in the asked format.
    fn write_fixture(dir: &Path, stem: &str, format: ArchiveFormat, data: Entries<'_>) -> PathBuf {
        let path = match format {
            ArchiveFormat::Zip => dir.join(format!("{stem}.zip")),
            ArchiveFormat::Tar => dir.join(format!("{stem}.tar")),
            ArchiveFormat::TarGz => dir.join(format!("{stem}.tar.gz")),
        };
        match format {
            ArchiveFormat::Zip => {
                let file = File::create(&path).unwrap();
                let mut zip = zip::ZipWriter::new(file);
                for &(name, bytes) in data {
                    zip.start_file(name, SimpleFileOptions::default()).unwrap();
                    zip.write_all(bytes).unwrap();
                }
                zip.finish().unwrap();
            }
            ArchiveFormat::Tar => std::fs::write(&path, tar_bytes(data)).unwrap(),
            ArchiveFormat::TarGz => {
                let file = File::create(&path).unwrap();
                let mut encoder =
                    flate2::write::GzEncoder::new(file, flate2::Compression::default());
                encoder.write_all(&tar_bytes(data)).unwrap();
                encoder.finish().unwrap();
            }
        }
        path
    }

    /// Write one archive with two files in the asked format.
    fn sample(dir: &Path, format: ArchiveFormat) -> PathBuf {
        write_fixture(
            dir,
            "sample",
            format,
            &[("one.txt", FIRST), ("two.txt", SECOND)],
        )
    }

    /// Extract one archive and check the two sample files.
    fn assert_two_files(archive: &Path, target: &Path) {
        let count = extract(&Location::new_local(archive), &Location::new_local(target)).unwrap();
        assert_eq!(count, 2);
        assert_eq!(std::fs::read(target.join("one.txt")).unwrap(), FIRST);
        assert_eq!(std::fs::read(target.join("two.txt")).unwrap(), SECOND);
    }

    #[test]
    fn the_suffix_names_the_format() {
        assert_eq!(format_of(Path::new("/tmp/a.zip")), Some(ArchiveFormat::Zip));
        assert_eq!(format_of(Path::new("/tmp/a.tar")), Some(ArchiveFormat::Tar));
        assert_eq!(
            format_of(Path::new("/tmp/a.tar.gz")),
            Some(ArchiveFormat::TarGz)
        );
        assert_eq!(
            format_of(Path::new("/tmp/a.tgz")),
            Some(ArchiveFormat::TarGz)
        );
        assert_eq!(
            format_of(Path::new("/tmp/A.TAR.GZ")),
            Some(ArchiveFormat::TarGz)
        );
        assert_eq!(format_of(Path::new("/tmp/a.txt")), None);
    }

    #[test]
    fn each_format_extracts_its_two_files() {
        let dir = tempdir().unwrap();
        for format in [ArchiveFormat::Zip, ArchiveFormat::Tar, ArchiveFormat::TarGz] {
            let archive = sample(dir.path(), format);
            let target = dir.path().join("out");
            assert_two_files(&archive, &target);
            std::fs::remove_dir_all(&target).unwrap();
        }
    }

    #[test]
    fn list_answers_both_names_for_each_format() {
        let dir = tempdir().unwrap();
        let want = vec!["one.txt".to_string(), "two.txt".to_string()];
        for format in [ArchiveFormat::Zip, ArchiveFormat::Tar, ArchiveFormat::TarGz] {
            let archive = sample(dir.path(), format);
            assert_eq!(list(&Location::new_local(&archive)).unwrap(), want);
        }
    }

    #[test]
    fn compress_writes_an_archive_that_extracts_again() {
        let dir = tempdir().unwrap();
        let mut sources = Vec::new();
        for (name, bytes) in [("one.txt", FIRST), ("two.txt", SECOND)] {
            let path = dir.path().join(name);
            std::fs::write(&path, bytes).unwrap();
            sources.push(Location::new_local(path));
        }
        for name in ["out.zip", "out.tar", "out.tar.gz"] {
            let archive = dir.path().join(name);
            let count = compress(&Location::new_local(&archive), &sources).unwrap();
            assert_eq!(count, 2);
            let target = dir.path().join(format!("into-{name}"));
            assert_two_files(&archive, &target);
        }
    }

    #[test]
    fn a_bad_archive_reports_a_parse_error() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("bad.zip");
        let noise = [0x9eu8, 0x37, 0x4b, 0x00, 0xd1, 0x62, 0x8c, 0x75];
        std::fs::write(&path, noise).unwrap();
        let archive = Location::new_local(&path);
        let error = list(&archive).unwrap_err();
        assert_eq!(error.kind, ErrorKind::Parse);
        assert!(error.message.contains("bad.zip"));
        let target = Location::new_local(dir.path().join("out"));
        let error = extract(&archive, &target).unwrap_err();
        assert_eq!(error.kind, ErrorKind::Parse);
    }

    #[test]
    fn an_entry_name_that_leaves_the_target_is_denied() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("escape.zip");
        let file = File::create(&path).unwrap();
        let mut zip = zip::ZipWriter::new(file);
        zip.start_file("../escape.txt", SimpleFileOptions::default())
            .unwrap();
        zip.write_all(b"no").unwrap();
        zip.finish().unwrap();
        let target = Location::new_local(dir.path().join("out"));
        let error = extract(&Location::new_local(&path), &target).unwrap_err();
        assert_eq!(error.kind, ErrorKind::Denied);
        assert!(error.message.contains("../escape.txt"));
    }

    // The read-only backend (R-121 to R-125, R-138).

    /// One file inside a nested folder of the sample archive.
    const NESTED: &[u8] = b"the nested file";

    /// Build one archive with a nested folder and a hidden file.
    fn nested(dir: &Path, format: ArchiveFormat) -> PathBuf {
        write_fixture(
            dir,
            "nested",
            format,
            &[
                ("dir/one.txt", FIRST),
                ("dir/sub/two.txt", NESTED),
                ("top.txt", SECOND),
                (".dot", FIRST),
            ],
        )
    }

    /// One location inside the archive at `container`.
    fn archive_at(container: &Path, inner: &str) -> Location {
        let scheme = Scheme::Archive {
            container: container.to_path_buf(),
        };
        Location::from_parts(scheme, PathBuf::from(inner))
    }

    fn names_of(listing: &Listing) -> Vec<String> {
        listing
            .entries
            .iter()
            .map(|entry| entry.name.to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn the_backend_lists_one_level_of_each_format() {
        let dir = tempdir().unwrap();
        for format in [ArchiveFormat::Zip, ArchiveFormat::Tar, ArchiveFormat::TarGz] {
            let archive = nested(dir.path(), format);
            let root = ArchiveStorage.read_dir(&archive_at(&archive, "/")).unwrap();
            assert_eq!(names_of(&root), vec![".dot", "dir", "top.txt"]);
            assert!(root.entries[0].hidden);
            assert_eq!(root.entries[1].kind, Kind::Dir);

            let inner = ArchiveStorage
                .read_dir(&archive_at(&archive, "/dir"))
                .unwrap();
            assert_eq!(names_of(&inner), vec!["one.txt", "sub"]);
            assert_eq!(inner.entries[1].kind, Kind::Dir);

            let deep = ArchiveStorage
                .read_dir(&archive_at(&archive, "/dir/sub"))
                .unwrap();
            assert_eq!(names_of(&deep), vec!["two.txt"]);
            assert_eq!(deep.entries[0].kind, Kind::File);
        }
    }

    #[test]
    fn the_backend_reads_one_entry_and_its_range() {
        let dir = tempdir().unwrap();
        for format in [ArchiveFormat::Zip, ArchiveFormat::Tar, ArchiveFormat::TarGz] {
            let archive = nested(dir.path(), format);
            let at = archive_at(&archive, "/dir/sub/two.txt");

            let mut reader = ArchiveStorage.read(&at, 0..u64::MAX).unwrap();
            let mut bytes = Vec::new();
            reader.read_to_end(&mut bytes).unwrap();
            assert_eq!(bytes, NESTED);

            let mut reader = ArchiveStorage.read(&at, 4..10).unwrap();
            let mut bytes = Vec::new();
            reader.read_to_end(&mut bytes).unwrap();
            assert_eq!(bytes, &NESTED[4..10]);

            assert_eq!(ArchiveStorage.read_prefix(&at, 3).unwrap(), &NESTED[..3]);
        }
    }

    #[test]
    fn a_name_that_leaves_the_archive_drops_out() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("escape.zip");
        let file = File::create(&path).unwrap();
        let mut zip = zip::ZipWriter::new(file);
        for name in [
            "../escape.txt",
            "/absolute.txt",
            "dir/../../up.txt",
            "ok.txt",
        ] {
            zip.start_file(name, SimpleFileOptions::default()).unwrap();
            zip.write_all(b"no").unwrap();
        }
        zip.finish().unwrap();

        let root = ArchiveStorage.read_dir(&archive_at(&path, "/")).unwrap();
        assert_eq!(names_of(&root), vec!["ok.txt"]);
        let error = ArchiveStorage
            .read_prefix(&archive_at(&path, "/../escape.txt"), 8)
            .unwrap_err();
        assert_eq!(error.kind, ErrorKind::NotFound);
    }

    #[test]
    fn a_damaged_container_gives_a_parse_error() {
        let dir = tempdir().unwrap();
        let noise = [0x9eu8, 0x37, 0x4b, 0x00, 0xd1, 0x62, 0x8c, 0x75];
        for name in ["bad.zip", "bad.tar", "bad.tar.gz", "bad.rar"] {
            let path = dir.path().join(name);
            std::fs::write(&path, noise).unwrap();
            let error = ArchiveStorage
                .read_dir(&archive_at(&path, "/"))
                .unwrap_err();
            assert_eq!(error.kind, ErrorKind::Parse, "{name}");
            let error = ArchiveStorage.stat(&archive_at(&path, "/x")).unwrap_err();
            assert_eq!(error.kind, ErrorKind::Parse, "{name}");
        }
    }

    #[test]
    fn a_stat_answers_mode_zero_and_the_owner_zero() {
        let dir = tempdir().unwrap();
        let archive = nested(dir.path(), ArchiveFormat::Zip);

        let entry = ArchiveStorage
            .stat(&archive_at(&archive, "/top.txt"))
            .unwrap();
        assert_eq!(entry.kind, Kind::File);
        assert_eq!(entry.size, SECOND.len() as u64);
        assert_eq!(entry.perms, Some(Perms::new(0)));
        assert_eq!((entry.uid, entry.gid), (0, 0));
        assert!(!entry.hidden);

        let root = ArchiveStorage.stat(&archive_at(&archive, "/")).unwrap();
        assert_eq!(root.kind, Kind::Dir);
        assert_eq!(root.name.to_string_lossy(), "nested.zip");

        let error = ArchiveStorage
            .stat(&archive_at(&archive, "/gone.txt"))
            .unwrap_err();
        assert_eq!(error.kind, ErrorKind::NotFound);
    }

    #[test]
    fn a_symlink_entry_shows_as_a_file_and_no_link() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("link.tar");
        let mut builder = tar::Builder::new(Vec::new());
        let mut header = tar_header(tar::EntryType::Symlink, 0o777);
        builder
            .append_link(&mut header, "link", "/etc/passwd")
            .unwrap();
        std::fs::write(&path, builder.into_inner().unwrap()).unwrap();

        let listing = ArchiveStorage.read_dir(&archive_at(&path, "/")).unwrap();
        assert_eq!(names_of(&listing), vec!["link"]);
        assert_eq!(listing.entries[0].kind, Kind::File);
        assert_eq!(listing.entries[0].link_to, None);
    }

    /// A tar header with one entry type and mode.
    fn tar_header(kind: tar::EntryType, mode: u32) -> tar::Header {
        let mut header = tar::Header::new_gnu();
        header.set_entry_type(kind);
        header.set_size(0);
        header.set_mode(mode);
        header.set_cksum();
        header
    }

    #[test]
    fn every_write_call_answers_not_supported() {
        let dir = tempdir().unwrap();
        let archive = nested(dir.path(), ArchiveFormat::Zip);
        let before = std::fs::read(&archive).unwrap();
        let at = archive_at(&archive, "/top.txt");
        let new = archive_at(&archive, "/new.txt");
        let local = Location::new_local(dir.path().join("out.txt"));
        let backend = ArchiveStorage;

        assert_eq!(
            backend.write(&at, b"no").unwrap_err().kind,
            ErrorKind::NotSupported
        );
        assert_eq!(
            backend.create_dir(&new).unwrap_err().kind,
            ErrorKind::NotSupported
        );
        assert_eq!(
            backend.create_file(&new).unwrap_err().kind,
            ErrorKind::NotSupported
        );
        assert_eq!(
            backend.remove(&at).unwrap_err().kind,
            ErrorKind::NotSupported
        );
        assert_eq!(
            backend.trash(&at).unwrap_err().kind,
            ErrorKind::NotSupported
        );
        assert_eq!(
            backend.rename(&at, &new).unwrap_err().kind,
            ErrorKind::NotSupported
        );
        assert_eq!(
            backend
                .copy(&at, &local, Progress::none(), &CancelToken::new())
                .unwrap_err()
                .kind,
            ErrorKind::NotSupported
        );

        assert_eq!(std::fs::read(&archive).unwrap(), before);
    }

    #[test]
    fn every_link_and_metadata_call_answers_not_supported() {
        let dir = tempdir().unwrap();
        let archive = nested(dir.path(), ArchiveFormat::Zip);
        let before = std::fs::read(&archive).unwrap();
        let at = archive_at(&archive, "/top.txt");
        let new = archive_at(&archive, "/new.txt");
        let backend = ArchiveStorage;

        assert_eq!(
            backend.symlink(&at, &new).unwrap_err().kind,
            ErrorKind::NotSupported
        );
        assert_eq!(
            backend.hard_link(&at, &new).unwrap_err().kind,
            ErrorKind::NotSupported
        );
        assert_eq!(
            backend.set_perms(&at, 0o644).unwrap_err().kind,
            ErrorKind::NotSupported
        );
        assert_eq!(
            backend.set_owner(&at, 0, 0).unwrap_err().kind,
            ErrorKind::NotSupported
        );
        assert_eq!(
            backend.set_times(&at, None, None).unwrap_err().kind,
            ErrorKind::NotSupported
        );

        assert_eq!(std::fs::read(&archive).unwrap(), before);
    }
}
