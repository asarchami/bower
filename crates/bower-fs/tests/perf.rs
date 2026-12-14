// The fixtures need the file system. The crate ban covers bower-core and
// bower-ui only (design section 2).
#![allow(clippy::disallowed_methods)]

//! The performance gates of design section 15 (N-20, N-21).
//!
//! The tests run in the debug profile, so each number is above a release
//! build. The bounds come from the requirements and the test does not loosen
//! them. N-22 lives in `crates/bower-core/tests/archive.rs`, because the
//! preview cap refusal runs in the command layer.

use std::fs::File;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use bower_fs::undo::{
    Journal, JournalItem, JournalKind, JournalRecord, JournalState, SchemeTag, WireLocation, frame,
};
use bower_fs::{ArchiveStorage, Storage};
use bower_shared::{Location, Scheme};
use tempfile::tempdir;

/// The entry count of the large archive (N-20).
const ARCHIVE_COUNT: usize = 10_000;

/// The record count of the undo journal (N-21).
const JOURNAL_RECORDS: usize = 100;

/// The path count of the one undo step (N-21).
const UNDO_PATHS: usize = 1_000;

/// The bound of N-20 and N-21.
const LIMIT: Duration = Duration::from_millis(500);

/// One location inside the archive at `container`.
fn archive_at(container: &Path, inner: &str) -> Location {
    Location::from_parts(
        Scheme::Archive {
            container: container.to_path_buf(),
        },
        PathBuf::from(inner),
    )
}

/// Build one zip with 10 000 empty entries and answer its path.
fn build_large_zip(dir: &Path) -> PathBuf {
    let container = dir.join("large.zip");
    let file = File::create(&container).expect("create the large zip");
    let mut zip = zip::ZipWriter::new(file);
    for index in 0..ARCHIVE_COUNT {
        let name = format!("entry-{index:05}.txt");
        zip.start_file(name, zip::write::SimpleFileOptions::default())
            .expect("start one large zip entry");
    }
    zip.finish().expect("finish the large zip");
    container
}

/// One local wire path.
fn wire(path: &str) -> WireLocation {
    WireLocation {
        scheme: SchemeTag::Local,
        container: None,
        path: path.as_bytes().to_vec(),
    }
}

/// One moved item with a fixed fingerprint.
fn journal_item(prefix: &str, index: usize) -> JournalItem {
    let from = format!("{prefix}/source-{index:05}.txt");
    let to = format!("{prefix}/target-{index:05}.txt");
    JournalItem {
        from: wire(&from),
        to: Some(wire(&to)),
        backup: None,
        size: 12,
        mtime_ns: 1,
        inode: index as u64,
        old: None,
        new: None,
    }
}

/// One done move record.
fn record(id: u64, items: Vec<JournalItem>, at: i64) -> JournalRecord {
    JournalRecord {
        id,
        at,
        kind: JournalKind::Move,
        state: JournalState::Done,
        elevated: false,
        partial: false,
        items,
    }
}

/// Write records as frames, and no other bytes.
fn write_records(path: &Path, records: &[JournalRecord]) {
    let mut bytes = Vec::new();
    for one in records {
        let payload = postcard::to_allocvec(one).expect("the record encodes");
        bytes.extend_from_slice(&frame(&payload).expect("the record frame"));
    }
    std::fs::write(path, bytes).expect("write the journal file");
}

/// The seconds since the Unix epoch.
fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs() as i64)
        .unwrap_or(0)
}

/// N-20: a 10 000 entry archive opens its root listing under 500 ms.
#[test]
fn archive_perf_lists_ten_thousand_entries_under_500_ms() {
    let dir = tempdir().expect("the large archive folder");
    let container = build_large_zip(dir.path());

    let started = Instant::now();
    let listing = ArchiveStorage
        .read_dir(&archive_at(&container, "/"))
        .expect("read the large archive root");
    let elapsed = started.elapsed();

    assert_eq!(listing.entries.len(), ARCHIVE_COUNT);
    println!(
        "N-20 archive root listing of {ARCHIVE_COUNT} entries: {:.3} ms, budget \
         {:.0} ms",
        elapsed.as_secs_f64() * 1_000.0,
        LIMIT.as_secs_f64() * 1_000.0
    );
    assert!(
        elapsed < LIMIT,
        "the 10 000 entry root listing took {elapsed:?}, and N-20 allows 500 ms"
    );
}

/// N-21: 100 journal records load and one undo step of 1 000 paths under
/// 500 ms.
#[test]
fn undo_perf_loads_hundred_records_and_steps_thousand_paths_under_500_ms() {
    let dir = tempdir().expect("the journal folder");
    let state_home = Some(dir.path().to_path_buf());
    let journal_path = Journal::load(state_home.clone())
        .expect("the empty journal")
        .path();
    let now = unix_now();

    let mut records = Vec::with_capacity(JOURNAL_RECORDS);
    for id in 1..JOURNAL_RECORDS as u64 {
        records.push(record(
            id,
            vec![journal_item("/home/ali/one", id as usize)],
            now,
        ));
    }
    let items = (0..UNDO_PATHS)
        .map(|index| journal_item("/home/ali/bulk", index))
        .collect();
    records.push(record(JOURNAL_RECORDS as u64, items, now));
    write_records(&journal_path, &records);

    let started = Instant::now();
    let mut journal = Journal::load(state_home).expect("the full journal loads");
    let load = started.elapsed();
    assert_eq!(journal.records().len(), JOURNAL_RECORDS);
    println!(
        "N-21 undo journal load of {JOURNAL_RECORDS} records: {:.3} ms, budget \
         {:.0} ms",
        load.as_secs_f64() * 1_000.0,
        LIMIT.as_secs_f64() * 1_000.0
    );
    assert!(
        load < LIMIT,
        "the journal load took {load:?}, and N-21 allows 500 ms"
    );

    let last = journal.records().last().expect("the newest record");
    assert_eq!(last.items.len(), UNDO_PATHS);
    let id = last.id;
    let started = Instant::now();
    journal
        .set_state(id, JournalState::Undone)
        .expect("the undo state writes");
    let step = started.elapsed();
    assert_eq!(
        journal.records().last().expect("the newest record").state,
        JournalState::Undone
    );
    println!(
        "N-21 undo step of {UNDO_PATHS} paths: {:.3} ms, budget {:.0} ms",
        step.as_secs_f64() * 1_000.0,
        LIMIT.as_secs_f64() * 1_000.0
    );
    assert!(
        step < LIMIT,
        "the undo step took {step:?}, and N-21 allows 500 ms"
    );
}
