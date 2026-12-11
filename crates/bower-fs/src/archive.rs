//! The archive engine (R-38, D-27).
//!
//! One seam serves `file:extract` and `file:compress`. The suffix of the
//! archive selects the format (D-27). A bad archive returns
//! `ErrorKind::Parse`, and an entry that leaves the target returns
//! `ErrorKind::Denied`.

use std::fs::File;
use std::io::Write;
use std::path::{Component, Path, PathBuf};

use bower_shared::{BowerError, ErrorKind, Location, Result};

use crate::{WalkOptions, walk};

/// The archive formats of the engine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArchiveFormat {
    Zip,
    Tar,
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
    let file = File::open(&archive.path).map_err(|error| io_error(archive, error))?;
    let mut zip = zip::ZipArchive::new(file).map_err(|error| parse_error(archive, error))?;
    let mut names = Vec::new();
    for index in 0..zip.len() {
        let entry = zip
            .by_index(index)
            .map_err(|error| parse_error(archive, error))?;
        names.push(
            entry
                .name()
                .map_err(|error| parse_error(archive, error))?
                .to_string(),
        );
    }
    Ok(names)
}

fn list_tar(archive: &Location, format: ArchiveFormat) -> Result<Vec<String>> {
    let file = File::open(&archive.path).map_err(|error| io_error(archive, error))?;
    let mut tar = tar::Archive::new(tar_reader(file, format));
    let entries = tar.entries().map_err(|error| parse_error(archive, error))?;
    let mut names = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|error| parse_error(archive, error))?;
        let name = entry.path().map_err(|error| parse_error(archive, error))?;
        names.push(name.to_string_lossy().into_owned());
    }
    Ok(names)
}

fn extract_zip(archive: &Location, target: &Location) -> Result<usize> {
    let file = File::open(&archive.path).map_err(|error| io_error(archive, error))?;
    let mut zip = zip::ZipArchive::new(file).map_err(|error| parse_error(archive, error))?;
    let mut count = 0;
    for index in 0..zip.len() {
        let mut entry = zip
            .by_index(index)
            .map_err(|error| parse_error(archive, error))?;
        let name = entry
            .name()
            .map_err(|error| parse_error(archive, error))?
            .to_string();
        let path = target.path.join(safe_name(&name)?);
        if entry.is_dir() {
            std::fs::create_dir_all(&path).map_err(|error| io_error(target, error))?;
        } else {
            create_parent(&path, target)?;
            let mut out = File::create(&path).map_err(|error| io_error(target, error))?;
            std::io::copy(&mut entry, &mut out).map_err(|error| io_error(target, error))?;
        }
        count += 1;
    }
    Ok(count)
}

fn extract_tar(archive: &Location, target: &Location, format: ArchiveFormat) -> Result<usize> {
    let file = File::open(&archive.path).map_err(|error| io_error(archive, error))?;
    let mut tar = tar::Archive::new(tar_reader(file, format));
    let entries = tar.entries().map_err(|error| parse_error(archive, error))?;
    let mut count = 0;
    for entry in entries {
        let mut entry = entry.map_err(|error| parse_error(archive, error))?;
        let name = entry
            .path()
            .map_err(|error| parse_error(archive, error))?
            .to_string_lossy()
            .into_owned();
        let is_dir = matches!(entry.header().entry_type(), tar::EntryType::Directory);
        let path = target.path.join(safe_name(&name)?);
        if is_dir {
            std::fs::create_dir_all(&path).map_err(|error| io_error(target, error))?;
        } else {
            create_parent(&path, target)?;
            let mut out = File::create(&path).map_err(|error| io_error(target, error))?;
            std::io::copy(&mut entry, &mut out).map_err(|error| io_error(target, error))?;
        }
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

    /// Write one archive with two files in the asked format.
    fn sample(dir: &Path, format: ArchiveFormat) -> PathBuf {
        let path = match format {
            ArchiveFormat::Zip => dir.join("sample.zip"),
            ArchiveFormat::Tar => dir.join("sample.tar"),
            ArchiveFormat::TarGz => dir.join("sample.tar.gz"),
        };
        let data = [("one.txt", FIRST), ("two.txt", SECOND)];
        match format {
            ArchiveFormat::Zip => {
                let file = File::create(&path).unwrap();
                let mut zip = zip::ZipWriter::new(file);
                for (name, bytes) in data {
                    zip.start_file(name, SimpleFileOptions::default()).unwrap();
                    zip.write_all(bytes).unwrap();
                }
                zip.finish().unwrap();
            }
            ArchiveFormat::Tar => std::fs::write(&path, tar_bytes(&data)).unwrap(),
            ArchiveFormat::TarGz => {
                let file = File::create(&path).unwrap();
                let mut encoder =
                    flate2::write::GzEncoder::new(file, flate2::Compression::default());
                encoder.write_all(&tar_bytes(&data)).unwrap();
                encoder.finish().unwrap();
            }
        }
        path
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
            let count = extract(
                &Location::new_local(&archive),
                &Location::new_local(&target),
            )
            .unwrap();
            assert_eq!(count, 2);
            assert_eq!(std::fs::read(target.join("one.txt")).unwrap(), FIRST);
            assert_eq!(std::fs::read(target.join("two.txt")).unwrap(), SECOND);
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
            let count = extract(
                &Location::new_local(&archive),
                &Location::new_local(&target),
            )
            .unwrap();
            assert_eq!(count, 2);
            assert_eq!(std::fs::read(target.join("one.txt")).unwrap(), FIRST);
            assert_eq!(std::fs::read(target.join("two.txt")).unwrap(), SECOND);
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
}
