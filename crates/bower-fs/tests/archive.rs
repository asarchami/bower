// The fixtures need the file system. The crate ban covers bower-core and
// bower-ui only (design section 2).
#![allow(clippy::disallowed_methods)]

use std::fs::File;
use std::io::{Cursor, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use bower_fs::{ArchiveFormat, ArchiveStorage, Progress, Router, Storage};
use bower_shared::{ErrorKind, Kind, Listing, Location, Scheme};
use tempfile::tempdir;

/// The bytes of the top file of each fixture.
const TOP: &[u8] = b"the top file";
/// The bytes of the nested file of each fixture.
const NESTED: &[u8] = b"the nested file";

const ALL_FORMATS: [ArchiveFormat; 7] = [
    ArchiveFormat::Zip,
    ArchiveFormat::Tar,
    ArchiveFormat::TarGz,
    ArchiveFormat::TarZst,
    ArchiveFormat::TarXz,
    ArchiveFormat::TarBz2,
    ArchiveFormat::SevenZ,
];

fn format_extension(format: ArchiveFormat) -> &'static str {
    match format {
        ArchiveFormat::Zip => "zip",
        ArchiveFormat::Tar => "tar",
        ArchiveFormat::TarGz => "tar.gz",
        ArchiveFormat::TarZst => "tar.zst",
        ArchiveFormat::TarXz => "tar.xz",
        ArchiveFormat::TarBz2 => "tar.bz2",
        ArchiveFormat::SevenZ => "7z",
    }
}

/// One location inside the archive at `container`.
fn archive_at(container: &Path, inner: &str) -> Location {
    Location::from_parts(
        Scheme::Archive {
            container: container.to_path_buf(),
        },
        PathBuf::from(inner),
    )
}

/// The entry names of one listing, in listing order.
fn names_of(listing: &Listing) -> Vec<String> {
    listing
        .entries
        .iter()
        .map(|entry| entry.name_lossy().into_owned())
        .collect()
}

/// Append one plain file to a tar builder.
fn append_tar_file(builder: &mut tar::Builder<Vec<u8>>, name: &str, bytes: &[u8]) {
    let mut header = tar::Header::new_gnu();
    header.set_entry_type(tar::EntryType::Regular);
    header.set_size(bytes.len() as u64);
    header.set_mode(0o644);
    header.set_cksum();
    builder
        .append_data(&mut header, name, bytes)
        .expect("append the tar file");
}

/// Build one tar stream with a directory, a file, a symlink, and a top file.
fn tar_bytes() -> Vec<u8> {
    let mut builder = tar::Builder::new(Vec::new());

    let mut header = tar::Header::new_gnu();
    header.set_entry_type(tar::EntryType::Directory);
    header.set_size(0);
    header.set_mode(0o755);
    header.set_cksum();
    builder
        .append_data(&mut header, "dir/", std::io::empty())
        .expect("append the tar directory");

    append_tar_file(&mut builder, "dir/one.txt", NESTED);

    let mut header = tar::Header::new_gnu();
    header.set_entry_type(tar::EntryType::Symlink);
    header.set_size(0);
    header.set_mode(0o777);
    header.set_cksum();
    builder
        .append_link(&mut header, "dir/link", "one.txt")
        .expect("append the tar symlink");

    append_tar_file(&mut builder, "top.txt", TOP);
    builder.into_inner().expect("finish the tar fixture")
}

/// Write one fixture of `format` in `dir` and answer its path.
///
/// The fixture holds the directory `dir`, the file `dir/one.txt`, the symlink
/// `dir/link`, and the file `top.txt`.
fn build_fixture(dir: &Path, format: ArchiveFormat) -> PathBuf {
    match format {
        ArchiveFormat::Zip => {
            let path = dir.join("fixture.zip");
            let file = File::create(&path).expect("create the zip fixture");
            let mut zip = zip::ZipWriter::new(file);
            zip.add_directory("dir/", zip::write::SimpleFileOptions::default())
                .expect("add the zip directory");
            zip.start_file("dir/one.txt", zip::write::SimpleFileOptions::default())
                .expect("start the nested zip file");
            zip.write_all(NESTED).expect("write the nested zip file");
            zip.add_symlink(
                "dir/link",
                "one.txt",
                zip::write::SimpleFileOptions::default(),
            )
            .expect("add the zip symlink");
            zip.start_file("top.txt", zip::write::SimpleFileOptions::default())
                .expect("start the top zip file");
            zip.write_all(TOP).expect("write the top zip file");
            zip.finish().expect("finish the zip fixture");
            path
        }
        ArchiveFormat::Tar => {
            let path = dir.join("fixture.tar");
            std::fs::write(&path, tar_bytes()).expect("write the tar fixture");
            path
        }
        ArchiveFormat::TarGz => {
            let path = dir.join("fixture.tar.gz");
            let file = File::create(&path).expect("create the tar.gz fixture");
            let mut encoder = flate2::write::GzEncoder::new(file, flate2::Compression::default());
            encoder
                .write_all(&tar_bytes())
                .expect("write the tar.gz fixture");
            encoder.finish().expect("finish the tar.gz fixture");
            path
        }
        ArchiveFormat::TarZst => {
            let path = dir.join("fixture.tar.zst");
            let file = File::create(&path).expect("create the tar.zst fixture");
            let mut encoder =
                zstd::stream::write::Encoder::new(file, 0).expect("create the zstd encoder");
            encoder
                .write_all(&tar_bytes())
                .expect("write the tar.zst fixture");
            encoder.finish().expect("finish the tar.zst fixture");
            path
        }
        ArchiveFormat::TarXz => {
            let path = dir.join("fixture.tar.xz");
            let file = File::create(&path).expect("create the tar.xz fixture");
            let mut encoder = xz2::write::XzEncoder::new(file, 6);
            encoder
                .write_all(&tar_bytes())
                .expect("write the tar.xz fixture");
            encoder.finish().expect("finish the tar.xz fixture");
            path
        }
        ArchiveFormat::TarBz2 => {
            let path = dir.join("fixture.tar.bz2");
            let file = File::create(&path).expect("create the tar.bz2 fixture");
            let mut encoder = bzip2::write::BzEncoder::new(file, bzip2::Compression::default());
            encoder
                .write_all(&tar_bytes())
                .expect("write the tar.bz2 fixture");
            encoder.finish().expect("finish the tar.bz2 fixture");
            path
        }
        ArchiveFormat::SevenZ => {
            let path = dir.join("fixture.7z");
            let mut writer =
                sevenz_rust2::ArchiveWriter::create(&path).expect("create the 7z fixture");
            writer
                .push_archive_entry::<Cursor<&[u8]>>(
                    sevenz_rust2::ArchiveEntry::new_directory("dir"),
                    None,
                )
                .expect("add the 7z directory");
            writer
                .push_archive_entry(
                    sevenz_rust2::ArchiveEntry::new_file("dir/one.txt"),
                    Some(Cursor::new(NESTED)),
                )
                .expect("add the nested 7z file");
            writer
                .push_archive_entry(
                    sevenz_rust2::ArchiveEntry::new_file("dir/link"),
                    Some(Cursor::new(b"one.txt".as_slice())),
                )
                .expect("add the 7z symlink");
            writer
                .push_archive_entry(
                    sevenz_rust2::ArchiveEntry::new_file("top.txt"),
                    Some(Cursor::new(TOP)),
                )
                .expect("add the top 7z file");
            writer.finish().expect("finish the 7z fixture");
            path
        }
    }
}

#[test]
fn archive_fixtures_open_list_read_and_copy_out() {
    let dir = tempdir().expect("the fixture folder");
    for format in ALL_FORMATS {
        let container = build_fixture(dir.path(), format);

        let root = ArchiveStorage
            .read_dir(&archive_at(&container, "/"))
            .expect("read the archive root");
        assert_eq!(names_of(&root), vec!["dir", "top.txt"], "{format:?}");
        assert_eq!(root.entries[0].kind, Kind::Dir, "{format:?}");
        assert_eq!(root.entries[1].kind, Kind::File, "{format:?}");

        let nested = ArchiveStorage
            .read_dir(&archive_at(&container, "/dir"))
            .expect("read the nested folder");
        assert_eq!(names_of(&nested), vec!["link", "one.txt"], "{format:?}");
        // A symlink entry shows as a plain file (R-121).
        assert_eq!(nested.entries[0].kind, Kind::File, "{format:?}");

        let at = archive_at(&container, "/dir/one.txt");
        assert_eq!(
            ArchiveStorage
                .read_prefix(&at, 1024)
                .expect("read the entry"),
            NESTED,
            "{format:?}"
        );
        let mut reader = ArchiveStorage
            .read(&at, 0..u64::MAX)
            .expect("read the entry range");
        let mut bytes = Vec::new();
        reader
            .read_to_end(&mut bytes)
            .expect("read the entry bytes");
        assert_eq!(bytes, NESTED, "{format:?}");

        let out = tempdir().expect("the copy folder");
        let to = Location::new_local(out.path().join("copy.txt"));
        let before = std::fs::read(&container).expect("read the container");
        Router::new()
            .copy(
                &at,
                &to,
                Progress::none(),
                &bower_shared::CancelToken::new(),
            )
            .expect("copy the entry out");
        assert_eq!(
            std::fs::read(&to.path).expect("read the copy"),
            NESTED,
            "{format:?}"
        );
        assert_eq!(
            std::fs::read(&container).expect("read the container"),
            before,
            "{format:?}"
        );
    }
}

#[test]
fn archive_write_calls_keep_the_container() {
    let dir = tempdir().expect("the fixture folder");
    for format in ALL_FORMATS {
        let container = build_fixture(dir.path(), format);
        let before = std::fs::read(&container).expect("read the container");
        let at = archive_at(&container, "/top.txt");
        let new = archive_at(&container, "/new.txt");

        let error = ArchiveStorage
            .write(&at, b"no")
            .expect_err("the write call rejects");
        assert_eq!(error.kind, ErrorKind::NotSupported, "{format:?}");
        let error = ArchiveStorage
            .create_dir(&new)
            .expect_err("the folder call rejects");
        assert_eq!(error.kind, ErrorKind::NotSupported, "{format:?}");
        let error = ArchiveStorage
            .remove(&at)
            .expect_err("the remove call rejects");
        assert_eq!(error.kind, ErrorKind::NotSupported, "{format:?}");

        assert_eq!(
            std::fs::read(&container).expect("read the container"),
            before,
            "{format:?}"
        );
    }
}

#[test]
fn archive_round_trips_compress_list_and_extract_every_format() {
    let dir = tempdir().expect("the round trip folder");
    let source = dir.path().join("top.txt");
    std::fs::write(&source, TOP).expect("write the source file");
    for format in ALL_FORMATS {
        let container = dir
            .path()
            .join(format!("roundtrip.{}", format_extension(format)));
        let count = bower_fs::compress(
            &Location::new_local(&container),
            &[Location::new_local(&source)],
        )
        .expect("compress the archive");
        assert_eq!(count, 1, "{format:?}");
        let names = bower_fs::list(&Location::new_local(&container)).expect("list the archive");
        assert_eq!(names, vec!["top.txt".to_string()], "{format:?}");
        let target = dir.path().join(format!("roundtrip-out-{format:?}"));
        let extracted = bower_fs::extract(
            &Location::new_local(&container),
            &Location::new_local(&target),
        )
        .expect("extract the archive");
        assert_eq!(extracted, 1, "{format:?}");
        assert_eq!(
            std::fs::read(target.join("top.txt")).expect("read the extracted file"),
            TOP,
            "{format:?}"
        );
    }
}

#[test]
fn archive_perf_lists_ten_thousand_zip_entries_under_500_ms() {
    const COUNT: usize = 10_000;
    const LIMIT: Duration = Duration::from_millis(500);

    let dir = tempdir().expect("the large archive folder");
    let container = dir.path().join("large.zip");
    let file = File::create(&container).expect("create the large zip");
    let mut zip = zip::ZipWriter::new(file);
    for index in 0..COUNT {
        let name = format!("entry-{index:05}.txt");
        zip.start_file(name, zip::write::SimpleFileOptions::default())
            .expect("start one large zip entry");
    }
    zip.finish().expect("finish the large zip");

    let started = Instant::now();
    let listing = ArchiveStorage
        .read_dir(&archive_at(&container, "/"))
        .expect("read the large archive root");
    let elapsed = started.elapsed();

    assert_eq!(listing.entries.len(), COUNT);
    println!("the 10 000 entry root listing took {elapsed:?}");
    assert!(
        elapsed < LIMIT,
        "the 10 000 entry root listing took {elapsed:?}, and N-20 allows 500 ms"
    );
}

#[test]
fn archive_damaged_container_gives_a_parse_error() {
    let dir = tempdir().expect("the damaged archive folder");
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
        let container = dir.path().join(name);
        std::fs::write(&container, noise).expect("write the damaged archive");

        let error = ArchiveStorage
            .read_dir(&archive_at(&container, "/"))
            .expect_err("the damaged archive gives an error");
        assert_eq!(error.kind, ErrorKind::Parse, "{name}");

        let error = ArchiveStorage
            .stat(&archive_at(&container, "/top.txt"))
            .expect_err("the damaged archive gives an error");
        assert_eq!(error.kind, ErrorKind::Parse, "{name}");
    }
}
