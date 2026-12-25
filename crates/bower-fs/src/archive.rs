//! The archive engine (R-38, D-27).
//!
//! One seam serves `file:extract` and `file:compress`. The suffix of the
//! archive selects the format (D-27). A bad archive returns
//! `ErrorKind::Parse`, and an entry that leaves the target returns
//! `ErrorKind::Denied`.

use std::cell::Cell;
use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::fs::{File, Metadata};
use std::io::{Cursor, Read, Write};
use std::ops::Range;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use zip::ZipWriter;

use bower_shared::{
    BowerError, CancelToken, ErrorKind, Kind, Listing, Location, Perms, Result, Scheme,
};

use crate::copy_stream::copy_chunked;
use crate::storage::{BoxReader, Mount, Progress, ProgressMsg, Storage, WatchSink, WatcherHandle};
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
    /// A zstd-compressed tar archive.
    TarZst,
    /// An xz-compressed tar archive.
    TarXz,
    /// A bzip2-compressed tar archive.
    TarBz2,
    /// A 7z archive.
    SevenZ,
}

/// Read the format from the file suffix.
///
/// A capital suffix reads the same. Any other suffix gives `None` (D-27).
pub fn format_of(path: &Path) -> Option<ArchiveFormat> {
    let name = path.file_name()?.to_str()?.to_ascii_lowercase();
    if name.ends_with(".tar.gz") || name.ends_with(".tgz") {
        Some(ArchiveFormat::TarGz)
    } else if name.ends_with(".tar.zst") || name.ends_with(".tzst") {
        Some(ArchiveFormat::TarZst)
    } else if name.ends_with(".tar.xz") || name.ends_with(".txz") {
        Some(ArchiveFormat::TarXz)
    } else if name.ends_with(".tar.bz2") || name.ends_with(".tbz2") {
        Some(ArchiveFormat::TarBz2)
    } else if name.ends_with(".7z") {
        Some(ArchiveFormat::SevenZ)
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
        ArchiveFormat::Tar
        | ArchiveFormat::TarGz
        | ArchiveFormat::TarZst
        | ArchiveFormat::TarXz
        | ArchiveFormat::TarBz2 => list_tar(archive, format),
        ArchiveFormat::SevenZ => list_sevenz(archive),
    }
}

/// The total uncompressed bytes that one extraction can write (A-2).
pub const ARCHIVE_EXTRACT_MAX_BYTES: u64 = 4 * 1024 * 1024 * 1024;

/// Extract every entry under `target` and answer the count.
///
/// The default call uses `ARCHIVE_EXTRACT_MAX_BYTES` and reports no progress.
pub fn extract(archive: &Location, target: &Location) -> Result<usize> {
    extract_with(
        archive,
        target,
        ARCHIVE_EXTRACT_MAX_BYTES,
        Progress::none(),
        &CancelToken::new(),
    )
}

/// Extract every entry under `target` and answer the count (R-7).
///
/// The written bytes stop at `max_bytes`. A pre-existing symlink in the
/// target path and a tar link that leaves the target answer
/// `ErrorKind::Denied`. An error or cancel removes each path that this call
/// created.
pub fn extract_with(
    archive: &Location,
    target: &Location,
    max_bytes: u64,
    progress: Progress,
    cancel: &CancelToken,
) -> Result<usize> {
    let (format, target_existed) = format_and_existence(archive, target, cancel)?;
    std::fs::create_dir_all(&target.path).map_err(|error| io_error(target, error))?;
    let mut state = ExtractState::new(target, max_bytes, progress, cancel);
    if !target_existed {
        state.created.push(target.path.clone());
    }
    let outcome = match format {
        ArchiveFormat::Zip => extract_zip(archive, &mut state),
        ArchiveFormat::Tar
        | ArchiveFormat::TarGz
        | ArchiveFormat::TarZst
        | ArchiveFormat::TarXz
        | ArchiveFormat::TarBz2 => extract_tar(archive, &mut state, format),
        ArchiveFormat::SevenZ => extract_sevenz(archive, &mut state),
    };
    let outcome = outcome.and_then(|count| {
        state.finish()?;
        Ok(count)
    });
    if outcome.is_err() {
        state.cleanup();
    }
    outcome
}

/// Write one archive of the suffix format at `archive` and answer the count.
///
/// One entry comes from each source. A source directory also gives one entry
/// for each path that `crate::walk` finds.
pub fn compress(archive: &Location, sources: &[Location]) -> Result<usize> {
    compress_with(archive, sources, Progress::none(), &CancelToken::new())
}

/// Write one archive of the suffix format at `archive` and answer the count
/// (R-6).
///
/// A cancel or error removes the archive when this call created it.
pub fn compress_with(
    archive: &Location,
    sources: &[Location],
    progress: Progress,
    cancel: &CancelToken,
) -> Result<usize> {
    let (format, existed) = format_and_existence(archive, archive, cancel)?;
    let compressor = Compressor::new(archive, &progress, cancel);
    let outcome = compressor.write(format, sources);
    if outcome.is_err() && !existed {
        let _ = std::fs::remove_file(&archive.path);
    }
    outcome
}

/// Read the format at `format_at` and whether `existence_at` exists (R-6, R-7).
fn format_and_existence(
    format_at: &Location,
    existence_at: &Location,
    cancel: &CancelToken,
) -> Result<(ArchiveFormat, bool)> {
    let format = format_or_error(format_at)?;
    if cancel.is_cancelled() {
        return Err(cancelled_error());
    }
    let existed = std::fs::symlink_metadata(&existence_at.path).is_ok();
    Ok((format, existed))
}

/// The compression codec of one tar archive (R-8).
#[derive(Clone, Copy)]
enum TarCompression {
    Gz,
    Zstd,
    Xz,
    Bz2,
}

/// One archive writer with its progress, cancel, and byte base (R-6).
struct Compressor<'a> {
    archive: &'a Location,
    progress: &'a Progress,
    cancel: &'a CancelToken,
    base: Cell<u64>,
}

impl<'a> Compressor<'a> {
    fn new(archive: &'a Location, progress: &'a Progress, cancel: &'a CancelToken) -> Self {
        Self {
            archive,
            progress,
            cancel,
            base: Cell::new(0),
        }
    }

    fn write(&self, format: ArchiveFormat, sources: &[Location]) -> Result<usize> {
        let entries = collect(sources)?;
        let count = match format {
            ArchiveFormat::Zip => self.zip(&entries)?,
            ArchiveFormat::Tar => {
                self.tar(&entries, None)?;
                entries.len()
            }
            ArchiveFormat::TarGz => {
                self.tar(&entries, Some(TarCompression::Gz))?;
                entries.len()
            }
            ArchiveFormat::TarZst => {
                self.tar(&entries, Some(TarCompression::Zstd))?;
                entries.len()
            }
            ArchiveFormat::TarXz => {
                self.tar(&entries, Some(TarCompression::Xz))?;
                entries.len()
            }
            ArchiveFormat::TarBz2 => {
                self.tar(&entries, Some(TarCompression::Bz2))?;
                entries.len()
            }
            ArchiveFormat::SevenZ => self.sevenz(&entries)?,
        };
        self.progress.send(ProgressMsg::Done);
        Ok(count)
    }

    fn zip(&self, entries: &[Entry]) -> Result<usize> {
        let file =
            File::create(&self.archive.path).map_err(|error| io_error(self.archive, error))?;
        let mut zip = ZipWriter::new(file);
        for entry in entries {
            check_cancel(self.cancel)?;
            match &entry.kind {
                EntryKind::Dir => {
                    zip.add_directory(entry.name.clone(), zip_options(entry))
                        .map_err(|error| write_error(self.archive, error))?;
                }
                EntryKind::Symlink(link) => {
                    zip.add_symlink(
                        entry.name.clone(),
                        link.to_string_lossy().into_owned(),
                        zip_options(entry),
                    )
                    .map_err(|error| write_error(self.archive, error))?;
                }
                EntryKind::File => self.zip_file(&mut zip, entry)?,
            }
        }
        zip.finish()
            .map_err(|error| write_error(self.archive, error))?;
        Ok(entries.len())
    }

    fn zip_file(&self, zip: &mut ZipWriter<File>, entry: &Entry) -> Result<()> {
        zip.start_file(entry.name.clone(), zip_options(entry))
            .map_err(|error| write_error(self.archive, error))?;
        let mut source = File::open(&entry.path).map_err(|error| io_error(self.archive, error))?;
        let offset = self.base.get();
        let file_progress = self.progress.clone();
        let adapter = Progress::new(move |message| {
            if let ProgressMsg::Bytes(count) = message {
                file_progress.send(ProgressMsg::Bytes(offset + count));
            }
        });
        let copied = copy_chunked(&mut source, zip, self.cancel, &adapter)?;
        self.base.set(offset + copied);
        Ok(())
    }

    fn tar(&self, entries: &[Entry], compression: Option<TarCompression>) -> Result<()> {
        let file =
            File::create(&self.archive.path).map_err(|error| io_error(self.archive, error))?;
        match compression {
            None => {
                self.tar_with(file, entries)?;
            }
            Some(TarCompression::Gz) => {
                let encoder = flate2::write::GzEncoder::new(file, flate2::Compression::default());
                let encoder = self.tar_with(encoder, entries)?;
                encoder
                    .finish()
                    .map_err(|error| io_error(self.archive, error))?;
            }
            Some(TarCompression::Zstd) => {
                let encoder = zstd::stream::write::Encoder::new(file, 0)
                    .map_err(|error| io_error(self.archive, error))?;
                let encoder = self.tar_with(encoder, entries)?;
                encoder
                    .finish()
                    .map_err(|error| io_error(self.archive, error))?;
            }
            Some(TarCompression::Xz) => {
                let encoder = xz2::write::XzEncoder::new(file, 6);
                let encoder = self.tar_with(encoder, entries)?;
                encoder
                    .finish()
                    .map_err(|error| io_error(self.archive, error))?;
            }
            Some(TarCompression::Bz2) => {
                let encoder = bzip2::write::BzEncoder::new(file, bzip2::Compression::default());
                let encoder = self.tar_with(encoder, entries)?;
                encoder
                    .finish()
                    .map_err(|error| io_error(self.archive, error))?;
            }
        }
        Ok(())
    }

    fn sevenz(&self, entries: &[Entry]) -> Result<usize> {
        let file =
            File::create(&self.archive.path).map_err(|error| io_error(self.archive, error))?;
        let mut writer = sevenz_rust2::ArchiveWriter::new(file)
            .map_err(|error| self.sevenz_write_error(error))?;
        for entry in entries {
            check_cancel(self.cancel)?;
            self.append_sevenz_entry(&mut writer, entry)?;
        }
        writer
            .finish()
            .map_err(|error| self.sevenz_write_error(error))?;
        Ok(entries.len())
    }

    fn append_sevenz_entry(
        &self,
        writer: &mut sevenz_rust2::ArchiveWriter<File>,
        entry: &Entry,
    ) -> Result<()> {
        let archive_entry = match &entry.kind {
            EntryKind::Dir | EntryKind::File => {
                sevenz_rust2::ArchiveEntry::from_path(&entry.path, entry.name.clone())
            }
            EntryKind::Symlink(_) => sevenz_rust2::ArchiveEntry::new_file(&entry.name),
        };
        match &entry.kind {
            EntryKind::Dir => {
                writer
                    .push_archive_entry(archive_entry, Option::<std::io::Empty>::None)
                    .map_err(|error| self.sevenz_write_error(error))?;
            }
            EntryKind::Symlink(link) => {
                let target = link.as_os_str().as_encoded_bytes().to_vec();
                let reader = CountingReader {
                    inner: Cursor::new(target),
                    cancel: self.cancel,
                    progress: self.progress,
                    base: self.base.get(),
                    done: 0,
                };
                let size = writer
                    .push_archive_entry(archive_entry, Some(reader))
                    .map_err(|error| self.sevenz_write_error(error))?
                    .size();
                self.base.set(self.base.get() + size);
            }
            EntryKind::File => {
                let source =
                    File::open(&entry.path).map_err(|error| io_error(self.archive, error))?;
                let reader = CountingReader {
                    inner: source,
                    cancel: self.cancel,
                    progress: self.progress,
                    base: self.base.get(),
                    done: 0,
                };
                let size = writer
                    .push_archive_entry(archive_entry, Some(reader))
                    .map_err(|error| self.sevenz_write_error(error))?
                    .size();
                self.base.set(self.base.get() + size);
            }
        }
        Ok(())
    }

    fn sevenz_write_error(&self, error: impl std::fmt::Display) -> BowerError {
        if self.cancel.is_cancelled() {
            cancelled_error()
        } else {
            write_error(self.archive, error)
        }
    }

    fn tar_with<W: Write>(&self, writer: W, entries: &[Entry]) -> Result<W> {
        let mut builder = tar::Builder::new(writer);
        builder.follow_symlinks(false);
        for entry in entries {
            check_cancel(self.cancel)?;
            match &entry.kind {
                EntryKind::Dir | EntryKind::Symlink(_) => {
                    builder
                        .append_path_with_name(&entry.path, &entry.name)
                        .map_err(|error| write_error(self.archive, error))?;
                }
                EntryKind::File => self.append_tar_file(&mut builder, entry)?,
            }
        }
        builder
            .finish()
            .map_err(|error| write_error(self.archive, error))?;
        builder
            .into_inner()
            .map_err(|error| write_error(self.archive, error))
    }

    fn append_tar_file<W: Write>(
        &self,
        builder: &mut tar::Builder<W>,
        entry: &Entry,
    ) -> Result<()> {
        let meta = std::fs::symlink_metadata(&entry.path)
            .map_err(|error| io_error(self.archive, error))?;
        let len = meta.len();
        let mut header = tar::Header::new_gnu();
        header.set_metadata_in_mode(&meta, tar::HeaderMode::Complete);
        header.set_entry_type(tar::EntryType::Regular);
        header.set_cksum();
        let source = File::open(&entry.path).map_err(|error| io_error(self.archive, error))?;
        let reader = CountingReader {
            inner: source,
            cancel: self.cancel,
            progress: self.progress,
            base: self.base.get(),
            done: 0,
        };
        builder
            .append_data(&mut header, &entry.name, reader)
            .map_err(|error| {
                if self.cancel.is_cancelled() {
                    cancelled_error()
                } else {
                    write_error(self.archive, error)
                }
            })?;
        self.base.set(self.base.get() + len);
        Ok(())
    }
}

/// The zip options and mode of one entry.
fn zip_options(entry: &Entry) -> zip::write::SimpleFileOptions {
    zip::write::SimpleFileOptions::default().unix_permissions(entry.mode & 0o0777)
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

fn list_sevenz(archive: &Location) -> Result<Vec<String>> {
    let file = File::open(&archive.path).map_err(|error| io_error(archive, error))?;
    let reader = sevenz_rust2::ArchiveReader::new(file, sevenz_rust2::Password::empty())
        .map_err(|error| parse_error(archive, error))?;
    Ok(reader
        .archive()
        .files
        .iter()
        .map(|entry| entry.name().to_string())
        .collect())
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
    Ok(tar::Archive::new(tar_reader(file, format, at)?))
}

/// The name of one tar entry.
fn tar_entry_name<R: Read>(entry: &tar::Entry<'_, R>, at: &Location) -> Result<String> {
    let path = entry.path().map_err(|error| parse_error(at, error))?;
    Ok(path.to_string_lossy().into_owned())
}

/// The role of one path component during extraction (R-7).
#[derive(Clone, Copy)]
enum PartKind {
    Parent,
    FinalFile,
    FinalDir,
}

/// The state of one extraction: budget, progress, and created paths (R-7, R-8).
struct ExtractState<'a> {
    target: &'a Location,
    max_bytes: u64,
    used: u64,
    progress: Progress,
    cancel: &'a CancelToken,
    created: Vec<PathBuf>,
    dir_modes: Vec<(PathBuf, u32)>,
}

impl<'a> ExtractState<'a> {
    fn new(
        target: &'a Location,
        max_bytes: u64,
        progress: Progress,
        cancel: &'a CancelToken,
    ) -> Self {
        Self {
            target,
            max_bytes,
            used: 0,
            progress,
            cancel,
            created: Vec::new(),
            dir_modes: Vec::new(),
        }
    }

    /// Stop before the next entry or chunk after a cancel.
    fn check_cancel(&self) -> Result<()> {
        check_cancel(self.cancel)
    }

    /// Reject a symlink on any component under the target. Create each
    /// missing folder and record it. Answer the full path and whether the
    /// final path already existed.
    fn prepare_path(&mut self, relative: &Path, create_final_dir: bool) -> Result<(PathBuf, bool)> {
        let parts = normal_parts(relative)?;
        let mut cursor = self.target.path.clone();
        let last = parts.len() - 1;
        let mut existed = false;
        for (index, part) in parts.iter().enumerate() {
            cursor.push(part);
            let kind = if index != last {
                PartKind::Parent
            } else if create_final_dir {
                PartKind::FinalDir
            } else {
                PartKind::FinalFile
            };
            existed = self.prepare_component(&cursor, kind)?;
        }
        Ok((cursor, existed))
    }

    /// Check or create one component of the target path.
    fn prepare_component(&mut self, path: &Path, kind: PartKind) -> Result<bool> {
        match std::fs::symlink_metadata(path) {
            Ok(meta) => self.check_existing(path, &meta, kind),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                self.create_component(path, kind)?;
                Ok(false)
            }
            Err(error) => Err(io_error(self.target, error)),
        }
    }

    /// Validate one existing component of the target path.
    fn check_existing(&self, path: &Path, meta: &Metadata, kind: PartKind) -> Result<bool> {
        if meta.file_type().is_symlink() {
            return Err(BowerError::new(
                ErrorKind::Denied,
                format!("the extraction path passes a symlink: {}", path.display()),
            ));
        }
        let must_be_dir = matches!(kind, PartKind::Parent | PartKind::FinalDir);
        if must_be_dir && !meta.is_dir() {
            return Err(BowerError::new(
                ErrorKind::Io,
                format!("the extraction path is not a folder: {}", path.display()),
            ));
        }
        Ok(matches!(kind, PartKind::FinalFile | PartKind::FinalDir))
    }

    /// Create one missing component folder and record it for cleanup.
    fn create_component(&mut self, path: &Path, kind: PartKind) -> Result<()> {
        if matches!(kind, PartKind::Parent | PartKind::FinalDir) {
            std::fs::create_dir(path).map_err(|error| io_error(self.target, error))?;
            self.created.push(path.to_path_buf());
        }
        Ok(())
    }

    /// Create one folder and keep its mode for the end of the extraction.
    fn create_dir(&mut self, relative: &Path, mode: Option<u32>) -> Result<()> {
        self.check_cancel()?;
        let (path, _) = self.prepare_path(relative, true)?;
        if let Some(mode) = mode {
            self.dir_modes.push((path, mode & 0o0777));
        }
        Ok(())
    }

    /// Stream one regular file through the byte budget and the chunked copy.
    fn write_file(&mut self, relative: &Path, mode: Option<u32>, source: impl Read) -> Result<()> {
        self.check_cancel()?;
        let (path, existed) = self.prepare_path(relative, false)?;
        if !existed {
            self.created.push(path.clone());
        }
        let target = self.target;
        let mut out = File::create(&path).map_err(|error| io_error(target, error))?;
        let base = self.used;
        let max_bytes = self.max_bytes;
        let cancel = self.cancel.clone();
        let progress = self.progress.clone();
        let adapter = Progress::new(move |message| {
            if let ProgressMsg::Bytes(count) = message {
                progress.send(ProgressMsg::Bytes(base + count));
            }
        });
        let mut reader = BudgetReader {
            source,
            used: &mut self.used,
            max_bytes,
            exceeded: false,
        };
        let copied = copy_chunked(&mut reader, &mut out, &cancel, &adapter);
        let exceeded = reader.exceeded;
        if exceeded {
            return Err(BowerError::new(
                ErrorKind::Denied,
                format!("the archive exceeds the extraction limit of {max_bytes} bytes"),
            ));
        }
        copied?;
        if let Some(mode) = mode {
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode & 0o0777))
                .map_err(|error| io_error(target, error))?;
        }
        Ok(())
    }

    /// Create one tar symlink when its target stays inside the target folder.
    fn create_symlink(&mut self, relative: &Path, link: &Path) -> Result<()> {
        self.check_cancel()?;
        validate_link_target(relative, link)?;
        let (path, existed) = self.prepare_path(relative, false)?;
        if !existed {
            self.created.push(path.clone());
        }
        std::os::unix::fs::symlink(link, &path).map_err(|error| io_error(self.target, error))
    }

    /// Create one tar hard link when its source stays inside the target folder.
    fn create_hard_link(&mut self, relative: &Path, link: &Path) -> Result<()> {
        self.check_cancel()?;
        let source_relative = safe_name(&link.to_string_lossy())?;
        reject_symlink_components(self.target, &source_relative)?;
        let source = self.target.path.join(&source_relative);
        let meta =
            std::fs::symlink_metadata(&source).map_err(|error| io_error(self.target, error))?;
        if meta.file_type().is_symlink() {
            return Err(BowerError::new(
                ErrorKind::Denied,
                format!("the hard link source is a symlink: {}", source.display()),
            ));
        }
        let (path, existed) = self.prepare_path(relative, false)?;
        if !existed {
            self.created.push(path.clone());
        }
        std::fs::hard_link(&source, &path).map_err(|error| io_error(self.target, error))
    }

    /// Apply the folder modes and send the closing progress message.
    fn finish(&mut self) -> Result<()> {
        for (path, mode) in &self.dir_modes {
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(*mode))
                .map_err(|error| io_error(self.target, error))?;
        }
        self.progress.send(ProgressMsg::Done);
        Ok(())
    }

    /// Remove each path that this extraction created, newest first.
    fn cleanup(&mut self) {
        while let Some(path) = self.created.pop() {
            match std::fs::symlink_metadata(&path) {
                Ok(meta) if meta.is_dir() && !meta.file_type().is_symlink() => {
                    let _ = std::fs::remove_dir(&path);
                }
                Ok(_) => {
                    let _ = std::fs::remove_file(&path);
                }
                Err(_) => {}
            }
        }
    }
}

/// Read at most the remaining extraction budget (A-2).
struct BudgetReader<'a, R: Read> {
    source: R,
    used: &'a mut u64,
    max_bytes: u64,
    exceeded: bool,
}

impl<R: Read> Read for BudgetReader<'_, R> {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        if buffer.is_empty() {
            return Ok(0);
        }
        if *self.used == self.max_bytes {
            let mut probe = [0u8; 1];
            if self.source.read(&mut probe)? == 0 {
                return Ok(0);
            }
            self.exceeded = true;
            return Err(std::io::Error::other("the archive exceeds the byte limit"));
        }
        let left = self.max_bytes - *self.used;
        let cap = usize::try_from(left)
            .unwrap_or(usize::MAX)
            .min(buffer.len());
        let read = self.source.read(&mut buffer[..cap])?;
        *self.used += read as u64;
        Ok(read)
    }
}

/// The normal components of an archive entry name (R-7).
fn normal_parts(relative: &Path) -> Result<Vec<&OsStr>> {
    let parts: Vec<&OsStr> = relative
        .components()
        .filter_map(|part| match part {
            Component::Normal(name) => Some(name),
            _ => None,
        })
        .collect();
    if parts.is_empty() {
        return Err(BowerError::new(
            ErrorKind::Denied,
            format!("the entry name names the target: {}", relative.display()),
        ));
    }
    Ok(parts)
}

/// Reject a symlink target that resolves outside the target folder (R-7).
fn validate_link_target(relative: &Path, link: &Path) -> Result<()> {
    if link.is_absolute() {
        return Err(link_escape(link));
    }
    let mut stack = parent_stack(relative);
    for part in link.components() {
        apply_link_part(&mut stack, part, link)?;
    }
    Ok(())
}

/// The target relative folders above one symlink entry name.
fn parent_stack(relative: &Path) -> Vec<OsString> {
    let mut stack = Vec::new();
    if let Some(parent) = relative.parent() {
        for part in parent.components() {
            if let Component::Normal(name) = part {
                stack.push(name.to_os_string());
            }
        }
    }
    stack
}

/// Apply one link component to the resolved target stack.
fn apply_link_part(stack: &mut Vec<OsString>, part: Component<'_>, link: &Path) -> Result<()> {
    match part {
        Component::Normal(name) => {
            stack.push(name.to_os_string());
            Ok(())
        }
        Component::CurDir => Ok(()),
        Component::ParentDir => stack.pop().map(|_| ()).ok_or_else(|| link_escape(link)),
        Component::RootDir | Component::Prefix(_) => Err(link_escape(link)),
    }
}

fn link_escape(link: &Path) -> BowerError {
    BowerError::new(
        ErrorKind::Denied,
        format!("the symlink leaves the target: {}", link.display()),
    )
}

/// Reject a symlink on any existing component of `relative` under `target`.
fn reject_symlink_components(target: &Location, relative: &Path) -> Result<()> {
    let mut cursor = target.path.clone();
    for part in relative.components() {
        let Component::Normal(name) = part else {
            continue;
        };
        cursor.push(name);
        match std::fs::symlink_metadata(&cursor) {
            Ok(meta) if meta.file_type().is_symlink() => {
                return Err(BowerError::new(
                    ErrorKind::Denied,
                    format!("the path passes a symlink: {}", cursor.display()),
                ));
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => break,
            Err(error) => return Err(io_error(target, error)),
        }
    }
    Ok(())
}

fn check_cancel(cancel: &CancelToken) -> Result<()> {
    if cancel.is_cancelled() {
        Err(cancelled_error())
    } else {
        Ok(())
    }
}

fn cancelled_error() -> BowerError {
    BowerError::new(ErrorKind::Cancelled, "the archive operation stopped")
}

fn extract_zip(archive: &Location, state: &mut ExtractState<'_>) -> Result<usize> {
    let mut zip = open_zip(&archive.path, archive)?;
    let mut count = 0;
    for index in 0..zip.len() {
        state.check_cancel()?;
        let (entry, name) = zip_entry(&mut zip, index, archive)?;
        let relative = safe_name(&name)?;
        let mode = entry.unix_mode();
        if entry.is_dir() {
            state.create_dir(&relative, mode)?;
        } else {
            state.write_file(&relative, mode, entry)?;
        }
        count += 1;
    }
    Ok(count)
}

fn extract_tar(
    archive: &Location,
    state: &mut ExtractState<'_>,
    format: ArchiveFormat,
) -> Result<usize> {
    let mut tar = open_tar(&archive.path, format, archive)?;
    let entries = tar.entries().map_err(|error| parse_error(archive, error))?;
    let mut count = 0;
    for entry in entries {
        state.check_cancel()?;
        let entry = entry.map_err(|error| parse_error(archive, error))?;
        let name = tar_entry_name(&entry, archive)?;
        let relative = safe_name(&name)?;
        let kind = entry.header().entry_type();
        let mode = entry
            .header()
            .mode()
            .map_err(|error| parse_error(archive, error))?;
        match kind {
            tar::EntryType::Directory => state.create_dir(&relative, Some(mode))?,
            tar::EntryType::Symlink => {
                let link = entry
                    .link_name()
                    .map_err(|error| parse_error(archive, error))?
                    .ok_or_else(|| parse_error(archive, "the symlink holds no target"))?;
                state.create_symlink(&relative, &link)?;
            }
            tar::EntryType::Link => {
                let link = entry
                    .link_name()
                    .map_err(|error| parse_error(archive, error))?
                    .ok_or_else(|| parse_error(archive, "the hard link holds no target"))?;
                state.create_hard_link(&relative, &link)?;
            }
            _ => state.write_file(&relative, Some(mode), entry)?,
        }
        count += 1;
    }
    Ok(count)
}

fn extract_sevenz(archive: &Location, state: &mut ExtractState<'_>) -> Result<usize> {
    let file = File::open(&archive.path).map_err(|error| io_error(archive, error))?;
    let mut seven = sevenz_rust2::ArchiveReader::new(file, sevenz_rust2::Password::empty())
        .map_err(|error| parse_error(archive, error))?;
    let mut count = 0;
    let mut failure: Option<BowerError> = None;
    let result = seven.for_each_entries(|entry, input| {
        if let Err(error) = extract_sevenz_entry(entry, input, &mut *state) {
            failure = Some(error);
            return Err(sevenz_rust2::Error::Other(std::borrow::Cow::Borrowed(
                "the 7z extraction stopped",
            )));
        }
        count += 1;
        Ok(true)
    });
    if let Some(error) = failure {
        return Err(error);
    }
    result.map_err(|error| parse_error(archive, error))?;
    Ok(count)
}

fn extract_sevenz_entry(
    entry: &sevenz_rust2::ArchiveEntry,
    input: &mut dyn Read,
    state: &mut ExtractState<'_>,
) -> Result<()> {
    state.check_cancel()?;
    let relative = safe_name(&sevenz_name(entry.name()))?;
    let mode = sevenz_perms(entry);
    if entry.is_directory() {
        state.create_dir(&relative, mode)?;
    } else {
        state.write_file(&relative, mode, input)?;
    }
    Ok(())
}

/// The masked Unix mode of one 7z entry, when the archive stores it.
fn sevenz_perms(entry: &sevenz_rust2::ArchiveEntry) -> Option<u32> {
    if entry.has_windows_attributes && entry.windows_attributes & 0x8000 != 0 {
        Some((entry.windows_attributes >> 16) & 0o0777)
    } else {
        None
    }
}

/// A 7z entry name with Windows separators turned into `/`.
fn sevenz_name(name: &str) -> String {
    name.replace('\\', "/")
}
/// Stream one source file with cancel checks and byte progress (R-6).
struct CountingReader<'a, R: Read> {
    inner: R,
    cancel: &'a CancelToken,
    progress: &'a Progress,
    base: u64,
    done: u64,
}

impl<R: Read> Read for CountingReader<'_, R> {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        if self.cancel.is_cancelled() {
            return Err(std::io::Error::other("the compression stopped"));
        }
        let read = self.inner.read(buffer)?;
        if read > 0 {
            self.done += read as u64;
            self.progress
                .send(ProgressMsg::Bytes(self.base + self.done));
        }
        Ok(read)
    }
}

/// The kind of one archive entry.
enum EntryKind {
    /// A regular file.
    File,
    /// A folder.
    Dir,
    /// A symbolic link and its target.
    Symlink(PathBuf),
}

/// One entry of a new archive.
struct Entry {
    name: String,
    path: PathBuf,
    kind: EntryKind,
    mode: u32,
}

fn collect(sources: &[Location]) -> Result<Vec<Entry>> {
    let mut rows = Vec::new();
    for source in sources {
        collect_source(source, &mut rows)?;
    }
    Ok(rows)
}

/// Add the entries of one source and its tree to `rows` (R-6).
fn collect_source(source: &Location, rows: &mut Vec<Entry>) -> Result<()> {
    let name = source_name(source)?;
    let (kind, mode) = entry_metadata(&source.path, source)?;
    if !matches!(kind, EntryKind::Dir) {
        rows.push(Entry {
            name,
            path: source.path.clone(),
            kind,
            mode,
        });
        return Ok(());
    }
    let parent = source.path.parent().ok_or_else(|| {
        BowerError::new(
            ErrorKind::Denied,
            format!("the source has no parent: {source}"),
        )
    })?;
    rows.push(Entry {
        name,
        path: source.path.clone(),
        kind: EntryKind::Dir,
        mode,
    });
    let options = WalkOptions {
        max_depth: usize::MAX,
        max_rows: usize::MAX,
    };
    for row in walk(source, options)? {
        let relative = row.path.strip_prefix(parent).map_err(|_| {
            BowerError::new(
                ErrorKind::Denied,
                format!("the entry leaves the source: {row}"),
            )
        })?;
        let (kind, mode) = entry_metadata(&row.path, source)?;
        rows.push(Entry {
            name: relative.to_string_lossy().replace('\\', "/"),
            path: row.path,
            kind,
            mode,
        });
    }
    Ok(())
}

/// The file name of one source location.
fn source_name(source: &Location) -> Result<String> {
    source
        .file_name()
        .and_then(|name| name.to_str())
        .map(str::to_string)
        .ok_or_else(|| {
            BowerError::new(
                ErrorKind::Denied,
                format!("the source has no name: {source}"),
            )
        })
}

/// The kind and masked Unix mode of one source path.
fn entry_metadata(path: &Path, source: &Location) -> Result<(EntryKind, u32)> {
    let meta = std::fs::symlink_metadata(path).map_err(|error| io_error(source, error))?;
    let mode = meta.mode() & 0o0777;
    if meta.file_type().is_symlink() {
        let link = std::fs::read_link(path).map_err(|error| io_error(source, error))?;
        Ok((EntryKind::Symlink(link), mode))
    } else if meta.is_dir() {
        Ok((EntryKind::Dir, mode))
    } else {
        Ok((EntryKind::File, mode))
    }
}

fn tar_reader(file: File, format: ArchiveFormat, at: &Location) -> Result<Box<dyn std::io::Read>> {
    match format {
        ArchiveFormat::TarGz => Ok(Box::new(flate2::read::GzDecoder::new(file))),
        ArchiveFormat::TarZst => {
            let decoder =
                zstd::stream::read::Decoder::new(file).map_err(|error| parse_error(at, error))?;
            Ok(Box::new(decoder))
        }
        ArchiveFormat::TarXz => Ok(Box::new(xz2::read::XzDecoder::new(file))),
        ArchiveFormat::TarBz2 => Ok(Box::new(bzip2::read::BzDecoder::new(file))),
        ArchiveFormat::Zip | ArchiveFormat::Tar | ArchiveFormat::SevenZ => Ok(Box::new(file)),
    }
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
            ArchiveFormat::Tar
            | ArchiveFormat::TarGz
            | ArchiveFormat::TarZst
            | ArchiveFormat::TarXz
            | ArchiveFormat::TarBz2 => read_tar(&container, format, at),
            ArchiveFormat::SevenZ => read_sevenz(&container, at),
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
        ArchiveFormat::Tar
        | ArchiveFormat::TarGz
        | ArchiveFormat::TarZst
        | ArchiveFormat::TarXz
        | ArchiveFormat::TarBz2 => read_tar_entry(&read, format),
        ArchiveFormat::SevenZ => read_sevenz_entry(&read),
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

fn read_sevenz_entry(read: &TarRead) -> Result<Vec<u8>> {
    let file = File::open(read.container).map_err(|error| io_error(read.at, error))?;
    let mut seven = sevenz_rust2::ArchiveReader::new(file, sevenz_rust2::Password::empty())
        .map_err(|error| parse_error(read.at, error))?;
    let mut found: Option<Vec<u8>> = None;
    let mut failure: Option<BowerError> = None;
    let result = seven.for_each_entries_with_decision(|entry, input| {
        if !names_match(&sevenz_name(entry.name()), read.parts) {
            return Ok(sevenz_rust2::EntryDecision::Continue);
        }
        match read_limited(input, read.limit, read.at) {
            Ok(bytes) => {
                found = Some(bytes);
                Ok(sevenz_rust2::EntryDecision::Stop)
            }
            Err(error) => {
                failure = Some(error);
                Err(sevenz_rust2::Error::Other(std::borrow::Cow::Borrowed(
                    "the 7z read stopped",
                )))
            }
        }
    });
    if let Some(error) = failure {
        return Err(error);
    }
    result.map_err(|error| parse_error(read.at, error))?;
    found.ok_or_else(|| not_found(read.at))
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

fn read_sevenz(container: &Path, at: &Location) -> Result<Node> {
    let file = File::open(container).map_err(|error| io_error(at, error))?;
    let reader = sevenz_rust2::ArchiveReader::new(file, sevenz_rust2::Password::empty())
        .map_err(|error| parse_error(at, error))?;
    let mut root = Node::dir();
    for entry in &reader.archive().files {
        let kind = if entry.is_directory() {
            Kind::Dir
        } else {
            Kind::File
        };
        insert(&mut root, &sevenz_name(entry.name()), kind, entry.size());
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

    const ALL_FORMATS: [ArchiveFormat; 7] = [
        ArchiveFormat::Zip,
        ArchiveFormat::Tar,
        ArchiveFormat::TarGz,
        ArchiveFormat::TarZst,
        ArchiveFormat::TarXz,
        ArchiveFormat::TarBz2,
        ArchiveFormat::SevenZ,
    ];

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

    /// Compress one tar stream with the codec of `format`.
    fn encode_tar(bytes: &[u8], format: ArchiveFormat) -> Vec<u8> {
        match format {
            ArchiveFormat::Tar => bytes.to_vec(),
            ArchiveFormat::TarGz => {
                let mut encoder =
                    flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
                encoder.write_all(bytes).unwrap();
                encoder.finish().unwrap()
            }
            ArchiveFormat::TarZst => {
                let mut encoder = zstd::stream::write::Encoder::new(Vec::new(), 0).unwrap();
                encoder.write_all(bytes).unwrap();
                encoder.finish().unwrap()
            }
            ArchiveFormat::TarXz => {
                let mut encoder = xz2::write::XzEncoder::new(Vec::new(), 6);
                encoder.write_all(bytes).unwrap();
                encoder.finish().unwrap()
            }
            ArchiveFormat::TarBz2 => {
                let mut encoder =
                    bzip2::write::BzEncoder::new(Vec::new(), bzip2::Compression::default());
                encoder.write_all(bytes).unwrap();
                encoder.finish().unwrap()
            }
            ArchiveFormat::Zip | ArchiveFormat::SevenZ => panic!("not a tar format"),
        }
    }

    /// Build one tar stream with a raw entry name that `tar::Builder` rejects.
    fn raw_tar_bytes(name: &str, bytes: &[u8]) -> Vec<u8> {
        let mut header = tar::Header::new_gnu();
        header.set_size(bytes.len() as u64);
        header.set_mode(0o644);
        header.set_entry_type(tar::EntryType::Regular);
        {
            let old = header.as_old_mut();
            old.name[..name.len()].copy_from_slice(name.as_bytes());
        }
        header.set_cksum();
        let mut builder = tar::Builder::new(Vec::new());
        builder.append(&header, bytes).unwrap();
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
            ArchiveFormat::TarZst => dir.join(format!("{stem}.tar.zst")),
            ArchiveFormat::TarXz => dir.join(format!("{stem}.tar.xz")),
            ArchiveFormat::TarBz2 => dir.join(format!("{stem}.tar.bz2")),
            ArchiveFormat::SevenZ => dir.join(format!("{stem}.7z")),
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
            ArchiveFormat::Tar
            | ArchiveFormat::TarGz
            | ArchiveFormat::TarZst
            | ArchiveFormat::TarXz
            | ArchiveFormat::TarBz2 => {
                std::fs::write(&path, encode_tar(&tar_bytes(data), format)).unwrap();
            }
            ArchiveFormat::SevenZ => {
                let file = File::create(&path).unwrap();
                let mut writer = sevenz_rust2::ArchiveWriter::new(file).unwrap();
                for &(name, bytes) in data {
                    let entry = sevenz_rust2::ArchiveEntry::new_file(name);
                    writer
                        .push_archive_entry(entry, Some(Cursor::new(bytes.to_vec())))
                        .unwrap();
                }
                writer.finish().unwrap();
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
        assert_eq!(
            format_of(Path::new("/tmp/a.tar.zst")),
            Some(ArchiveFormat::TarZst)
        );
        assert_eq!(
            format_of(Path::new("/tmp/a.tzst")),
            Some(ArchiveFormat::TarZst)
        );
        assert_eq!(
            format_of(Path::new("/tmp/a.tar.xz")),
            Some(ArchiveFormat::TarXz)
        );
        assert_eq!(
            format_of(Path::new("/tmp/a.txz")),
            Some(ArchiveFormat::TarXz)
        );
        assert_eq!(
            format_of(Path::new("/tmp/a.tar.bz2")),
            Some(ArchiveFormat::TarBz2)
        );
        assert_eq!(
            format_of(Path::new("/tmp/a.tbz2")),
            Some(ArchiveFormat::TarBz2)
        );
        assert_eq!(
            format_of(Path::new("/tmp/a.7z")),
            Some(ArchiveFormat::SevenZ)
        );
        assert_eq!(
            format_of(Path::new("/tmp/A.7Z")),
            Some(ArchiveFormat::SevenZ)
        );
        assert_eq!(format_of(Path::new("/tmp/a.txt")), None);
    }

    #[test]
    fn each_format_extracts_its_two_files() {
        let dir = tempdir().unwrap();
        for format in ALL_FORMATS {
            let archive = sample(dir.path(), format);
            let target = dir.path().join(format!("out-{format:?}"));
            assert_two_files(&archive, &target);
        }
    }

    #[test]
    fn list_answers_both_names_for_each_format() {
        let dir = tempdir().unwrap();
        let want = vec!["one.txt".to_string(), "two.txt".to_string()];
        for format in ALL_FORMATS {
            let archive = sample(dir.path(), format);
            assert_eq!(
                list(&Location::new_local(&archive)).unwrap(),
                want,
                "{format:?}"
            );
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
        for name in [
            "out.zip",
            "out.tar",
            "out.tar.gz",
            "out.tar.zst",
            "out.tzst",
            "out.tar.xz",
            "out.txz",
            "out.tar.bz2",
            "out.tbz2",
            "out.7z",
        ] {
            let archive = dir.path().join(name);
            let count = compress(&Location::new_local(&archive), &sources).unwrap();
            assert_eq!(count, 2, "{name}");
            let target = dir.path().join(format!("into-{name}"));
            assert_two_files(&archive, &target);
        }
    }

    #[test]
    fn a_bad_archive_reports_a_parse_error() {
        let dir = tempdir().unwrap();
        let noise = [0x9eu8, 0x37, 0x4b, 0x00, 0xd1, 0x62, 0x8c, 0x75];
        for name in [
            "bad.zip",
            "bad.tar",
            "bad.tar.gz",
            "bad.tar.zst",
            "bad.tar.xz",
            "bad.tar.bz2",
            "bad.7z",
        ] {
            let path = dir.path().join(name);
            std::fs::write(&path, noise).unwrap();
            let archive = Location::new_local(&path);
            let error = list(&archive).unwrap_err();
            assert_eq!(error.kind, ErrorKind::Parse, "{name}");
            assert!(error.message.contains(name), "{name}");
            let target = Location::new_local(dir.path().join(format!("out-{name}")));
            let error = extract(&archive, &target).unwrap_err();
            assert_eq!(error.kind, ErrorKind::Parse, "{name}");
        }
    }

    #[test]
    fn an_entry_name_that_leaves_the_target_is_denied() {
        let dir = tempdir().unwrap();
        for format in ALL_FORMATS {
            let path = match format {
                ArchiveFormat::Zip => {
                    let path = dir.path().join("escape.zip");
                    let file = File::create(&path).unwrap();
                    let mut zip = zip::ZipWriter::new(file);
                    zip.start_file("../escape.txt", SimpleFileOptions::default())
                        .unwrap();
                    zip.write_all(b"no").unwrap();
                    zip.finish().unwrap();
                    path
                }
                ArchiveFormat::Tar
                | ArchiveFormat::TarGz
                | ArchiveFormat::TarZst
                | ArchiveFormat::TarXz
                | ArchiveFormat::TarBz2 => {
                    let name = match format {
                        ArchiveFormat::Tar => "escape.tar",
                        ArchiveFormat::TarGz => "escape.tar.gz",
                        ArchiveFormat::TarZst => "escape.tar.zst",
                        ArchiveFormat::TarXz => "escape.tar.xz",
                        ArchiveFormat::TarBz2 => "escape.tar.bz2",
                        _ => unreachable!(),
                    };
                    let path = dir.path().join(name);
                    std::fs::write(
                        &path,
                        encode_tar(&raw_tar_bytes("../escape.txt", b"no"), format),
                    )
                    .unwrap();
                    path
                }
                ArchiveFormat::SevenZ => {
                    let path = dir.path().join("escape.7z");
                    let file = File::create(&path).unwrap();
                    let mut writer = sevenz_rust2::ArchiveWriter::new(file).unwrap();
                    let entry = sevenz_rust2::ArchiveEntry::new_file("../escape.txt");
                    writer
                        .push_archive_entry(entry, Some(Cursor::new(b"no".to_vec())))
                        .unwrap();
                    writer.finish().unwrap();
                    path
                }
            };
            let target = Location::new_local(dir.path().join(format!("out-{format:?}")));
            let error = extract(&Location::new_local(&path), &target).unwrap_err();
            assert_eq!(error.kind, ErrorKind::Denied, "{format:?}");
            assert!(error.message.contains("../escape.txt"), "{format:?}");
        }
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
        for format in ALL_FORMATS {
            let archive = nested(dir.path(), format);
            let root = ArchiveStorage.read_dir(&archive_at(&archive, "/")).unwrap();
            assert_eq!(
                names_of(&root),
                vec![".dot", "dir", "top.txt"],
                "{format:?}"
            );
            assert!(root.entries[0].hidden);
            assert_eq!(root.entries[1].kind, Kind::Dir);

            let inner = ArchiveStorage
                .read_dir(&archive_at(&archive, "/dir"))
                .unwrap();
            assert_eq!(names_of(&inner), vec!["one.txt", "sub"], "{format:?}");
            assert_eq!(inner.entries[1].kind, Kind::Dir);

            let deep = ArchiveStorage
                .read_dir(&archive_at(&archive, "/dir/sub"))
                .unwrap();
            assert_eq!(names_of(&deep), vec!["two.txt"], "{format:?}");
            assert_eq!(deep.entries[0].kind, Kind::File);
        }
    }

    #[test]
    fn the_backend_reads_one_entry_and_its_range() {
        let dir = tempdir().unwrap();
        for format in ALL_FORMATS {
            let archive = nested(dir.path(), format);
            let at = archive_at(&archive, "/dir/sub/two.txt");

            let mut reader = ArchiveStorage.read(&at, 0..u64::MAX).unwrap();
            let mut bytes = Vec::new();
            reader.read_to_end(&mut bytes).unwrap();
            assert_eq!(bytes, NESTED, "{format:?}");

            let mut reader = ArchiveStorage.read(&at, 4..10).unwrap();
            let mut bytes = Vec::new();
            reader.read_to_end(&mut bytes).unwrap();
            assert_eq!(bytes, &NESTED[4..10], "{format:?}");

            assert_eq!(
                ArchiveStorage.read_prefix(&at, 3).unwrap(),
                &NESTED[..3],
                "{format:?}"
            );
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
        for name in [
            "bad.zip",
            "bad.tar",
            "bad.tar.gz",
            "bad.tar.zst",
            "bad.tar.xz",
            "bad.tar.bz2",
            "bad.7z",
            "bad.rar",
        ] {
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

    #[test]
    fn compress_keeps_a_tree_deeper_than_eight_levels() {
        let dir = tempdir().unwrap();
        let root = dir.path().join("tree");
        let mut deep = root.clone();
        for level in 0..10 {
            deep.push(format!("d{level}"));
        }
        std::fs::create_dir_all(&deep).unwrap();
        let payload = b"the deepest file";
        std::fs::write(deep.join("deep.txt"), payload).unwrap();
        let relative = deep.strip_prefix(dir.path()).unwrap();
        for name in [
            "deep.zip",
            "deep.tar",
            "deep.tar.gz",
            "deep.tar.zst",
            "deep.tar.xz",
            "deep.tar.bz2",
            "deep.7z",
        ] {
            let archive = dir.path().join(name);
            let count = compress(
                &Location::new_local(&archive),
                &[Location::new_local(&root)],
            )
            .unwrap();
            assert_eq!(count, 12, "{name}");
            let target = dir.path().join(format!("into-{name}"));
            extract(
                &Location::new_local(&archive),
                &Location::new_local(&target),
            )
            .unwrap();
            let extracted = target.join(relative).join("deep.txt");
            assert_eq!(std::fs::read(extracted).unwrap(), payload, "{name}");
        }
    }

    #[test]
    fn compress_and_extract_restore_the_executable_bit() {
        let dir = tempdir().unwrap();
        let source = dir.path().join("run.sh");
        std::fs::write(&source, b"#!/bin/sh\n").unwrap();
        std::fs::set_permissions(&source, std::fs::Permissions::from_mode(0o755)).unwrap();
        for name in [
            "mode.zip",
            "mode.tar",
            "mode.tar.gz",
            "mode.tar.zst",
            "mode.tar.xz",
            "mode.tar.bz2",
            "mode.7z",
        ] {
            let archive = dir.path().join(name);
            compress(
                &Location::new_local(&archive),
                &[Location::new_local(&source)],
            )
            .unwrap();
            let target = dir.path().join(format!("into-{name}"));
            extract(
                &Location::new_local(&archive),
                &Location::new_local(&target),
            )
            .unwrap();
            let mode = std::fs::metadata(target.join("run.sh"))
                .unwrap()
                .permissions()
                .mode()
                & 0o7777;
            assert_eq!(mode, 0o755, "{name}");
        }
    }

    #[test]
    fn a_tar_symlink_stays_inside_the_target_or_is_denied() {
        let dir = tempdir().unwrap();
        let mut builder = tar::Builder::new(Vec::new());
        let mut file = tar::Header::new_gnu();
        file.set_size(FIRST.len() as u64);
        file.set_mode(0o644);
        file.set_cksum();
        builder.append_data(&mut file, "one.txt", FIRST).unwrap();
        let mut root_link = tar_header(tar::EntryType::Symlink, 0o777);
        builder
            .append_link(&mut root_link, "one-link", "one.txt")
            .unwrap();
        let mut inner_link = tar_header(tar::EntryType::Symlink, 0o777);
        builder
            .append_link(&mut inner_link, "sub/inner", "../one.txt")
            .unwrap();
        let inside = dir.path().join("inside.tar");
        std::fs::write(&inside, builder.into_inner().unwrap()).unwrap();
        let target = dir.path().join("out");
        extract(&Location::new_local(&inside), &Location::new_local(&target)).unwrap();
        for (name, want) in [("one-link", "one.txt"), ("sub/inner", "../one.txt")] {
            let link = target.join(name);
            let meta = std::fs::symlink_metadata(&link).unwrap();
            assert!(meta.file_type().is_symlink(), "{name}");
            assert_eq!(std::fs::read_link(&link).unwrap(), PathBuf::from(want));
            assert_eq!(std::fs::read(&link).unwrap(), FIRST);
        }

        for (index, escape) in ["../outside.txt", "/etc/passwd"].into_iter().enumerate() {
            let mut builder = tar::Builder::new(Vec::new());
            let mut header = tar_header(tar::EntryType::Symlink, 0o777);
            builder.append_link(&mut header, "escape", escape).unwrap();
            let archive = dir.path().join(format!("escape-{index}.tar"));
            std::fs::write(&archive, builder.into_inner().unwrap()).unwrap();
            let target = dir.path().join(format!("escape-out-{index}"));
            let error = extract(
                &Location::new_local(&archive),
                &Location::new_local(&target),
            )
            .unwrap_err();
            assert_eq!(error.kind, ErrorKind::Denied, "{escape}");
            assert!(!target.join("escape").exists());
        }
    }

    #[test]
    fn a_preexisting_symlink_in_the_target_is_denied() {
        let dir = tempdir().unwrap();
        for format in ALL_FORMATS {
            let base = dir.path().join(format!("case-{format:?}"));
            std::fs::create_dir_all(&base).unwrap();
            let outside = base.join("outside");
            std::fs::create_dir_all(&outside).unwrap();
            let target = base.join("out");
            std::fs::create_dir_all(&target).unwrap();
            std::os::unix::fs::symlink(&outside, target.join("escape")).unwrap();
            let archive = write_fixture(&base, "through", format, &[("escape/file.txt", FIRST)]);
            let error = extract(
                &Location::new_local(&archive),
                &Location::new_local(&target),
            )
            .unwrap_err();
            assert_eq!(error.kind, ErrorKind::Denied, "{format:?}");
            assert!(!outside.join("file.txt").exists(), "{format:?}");
            assert!(target.exists(), "{format:?}");
            assert!(
                std::fs::symlink_metadata(target.join("escape"))
                    .unwrap()
                    .file_type()
                    .is_symlink(),
                "{format:?}"
            );
        }
    }

    #[test]
    fn an_archive_over_max_bytes_aborts_and_removes_partial_files() {
        let dir = tempdir().unwrap();
        let big = vec![b'x'; 64 * 1024];
        let big_bytes: &[u8] = &big;
        let entries: &[(&str, &[u8])] = &[("small.txt", b"ok"), ("big.txt", big_bytes)];
        for format in ALL_FORMATS {
            let base = dir.path().join(format!("case-{format:?}"));
            std::fs::create_dir_all(&base).unwrap();
            let archive = write_fixture(&base, "bomb", format, entries);
            let target = base.join("out");
            std::fs::create_dir_all(&target).unwrap();
            let error = extract_with(
                &Location::new_local(&archive),
                &Location::new_local(&target),
                1024,
                Progress::none(),
                &CancelToken::new(),
            )
            .unwrap_err();
            assert_eq!(error.kind, ErrorKind::Denied, "{format:?}");
            assert!(target.exists(), "{format:?}");
            assert!(!target.join("small.txt").exists(), "{format:?}");
            assert!(!target.join("big.txt").exists(), "{format:?}");
        }
    }

    #[test]
    fn a_cancel_mid_extract_removes_the_partial_file() {
        let dir = tempdir().unwrap();
        let big = vec![7u8; crate::copy_stream::CHUNK + 64 * 1024];
        let big_bytes: &[u8] = &big;
        let entries: &[(&str, &[u8])] = &[("big.bin", big_bytes)];
        for format in ALL_FORMATS {
            let base = dir.path().join(format!("case-{format:?}"));
            std::fs::create_dir_all(&base).unwrap();
            let archive = write_fixture(&base, "cancel-extract", format, entries);
            let target = base.join("out");
            std::fs::create_dir_all(&target).unwrap();
            let token = CancelToken::new();
            let trigger = token.clone();
            let progress = Progress::new(move |message| {
                if matches!(message, ProgressMsg::Bytes(_)) {
                    trigger.cancel();
                }
            });
            let error = extract_with(
                &Location::new_local(&archive),
                &Location::new_local(&target),
                ARCHIVE_EXTRACT_MAX_BYTES,
                progress,
                &token,
            )
            .unwrap_err();
            assert_eq!(error.kind, ErrorKind::Cancelled, "{format:?}");
            assert!(target.exists(), "{format:?}");
            assert!(!target.join("big.bin").exists(), "{format:?}");
        }
    }

    #[test]
    fn a_cancel_mid_compress_removes_the_archive() {
        let dir = tempdir().unwrap();
        let source = dir.path().join("big.bin");
        std::fs::write(&source, vec![7u8; crate::copy_stream::CHUNK + 64 * 1024]).unwrap();
        for name in [
            "cancel.zip",
            "cancel.tar",
            "cancel.tar.gz",
            "cancel.tar.zst",
            "cancel.tar.xz",
            "cancel.tar.bz2",
            "cancel.7z",
        ] {
            let archive = dir.path().join(name);
            let token = CancelToken::new();
            let trigger = token.clone();
            let progress = Progress::new(move |message| {
                if matches!(message, ProgressMsg::Bytes(_)) {
                    trigger.cancel();
                }
            });
            let error = compress_with(
                &Location::new_local(&archive),
                &[Location::new_local(&source)],
                progress,
                &token,
            )
            .unwrap_err();
            assert_eq!(error.kind, ErrorKind::Cancelled, "{name}");
            assert!(!archive.exists(), "{name}");
        }
    }
}
