//! The undo journal at `$XDG_STATE_HOME/bower/undo/journal.jsonl` (R-128,
//! R-129, R-137, R-140 to R-142).
//!
//! One record describes one completed plan. The journal appends one record
//! and syncs it per plan, so a crash loses at most the last one (D-100). A
//! record holds the scheme and the archive container of each path, and a size,
//! an mtime, and an inode beside it (D-99, D-117).
//!
//! The loader skips a bad record with one warning, drops the old records, and
//! compacts the file when it changed (D-116, R-140). Every call is
//! synchronous, so a caller runs it on the io pool.

use std::io::Write;
use std::path::{Path, PathBuf};

use bower_shared::{BowerError, ErrorKind, Result};
use serde::{Deserialize, Serialize};

/// The journal file name inside the undo directory.
pub const JOURNAL_FILE: &str = "journal.jsonl";

/// The backup directory name inside the undo directory (R-141).
pub const BACKUP_DIR: &str = "backup";

/// The number of records that stay after a load (R-140).
pub const KEEP_RECORDS: usize = 100;

/// The age in days of a record that stays after a load (R-140).
pub const MAX_AGE_DAYS: i64 = 30;

/// The bytes of a frame header (D-84).
pub const FRAME_HEADER: usize = 4;

/// The seconds of one day.
const SECONDS_PER_DAY: i64 = 24 * 60 * 60;

/// The operation that one record reverts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum JournalKind {
    /// The plan moved items to the trash.
    Trash,
    /// The plan moved items.
    Move,
    /// The plan copied items.
    Copy,
    /// The plan renamed items.
    Rename,
    /// The plan created items.
    Create,
    /// The plan extracted an archive.
    Extract,
    /// The plan compressed entries.
    Compress,
    /// The plan changed permission bits.
    SetMode,
    /// The plan changed owners.
    SetOwner,
    /// The plan changed times.
    SetTimes,
}

/// The position of a record in the undo and redo walk (R-128).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum JournalState {
    /// The plan finished.
    Done,
    /// The user undid the plan.
    Undone,
}

/// One completed plan (R-128, R-142).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct JournalRecord {
    /// The record id in the journal.
    pub id: u64,
    /// The seconds since the Unix epoch.
    pub at: i64,
    /// The operation that the record reverts.
    pub kind: JournalKind,
    /// The position of the record in the undo and redo walk.
    pub state: JournalState,
    /// True when the plan ran through the elevated backend.
    pub elevated: bool,
    /// True when the plan failed partway (R-142).
    pub partial: bool,
    /// The changed paths of the plan.
    pub items: Vec<JournalItem>,
}

/// The backend of one path (D-117).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SchemeTag {
    /// The local file system.
    Local,
    /// An archive file.
    Archive,
    /// A remote host.
    Ssh,
}

/// One path as bytes, with its scheme and its archive container (D-117).
///
/// The path travels as bytes, so a name that is not UTF-8 stays exact.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WireLocation {
    /// The backend that holds the path.
    pub scheme: SchemeTag,
    /// The archive container path as bytes.
    pub container: Option<Vec<u8>>,
    /// The path as bytes.
    pub path: Vec<u8>,
}

/// One changed path of a record (D-99).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct JournalItem {
    /// The path before the operation.
    pub from: WireLocation,
    /// The path after the operation.
    pub to: Option<WireLocation>,
    /// The old target of a replace (R-141).
    pub backup: Option<WireLocation>,
    /// The size in bytes.
    pub size: u64,
    /// The nanoseconds of the mtime since the Unix epoch.
    pub mtime_ns: i128,
    /// The inode number.
    pub inode: u64,
    /// The old metadata of a metadata operation (R-137).
    pub old: Option<OldMeta>,
    /// The new metadata of a metadata operation (R-137).
    ///
    /// A redo writes this value. A record from an older build has no value,
    /// so its line fails to decode and the loader skips it.
    pub new: Option<OldMeta>,
}

/// The metadata before a metadata operation (R-137, D-115).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OldMeta {
    /// The permission bits.
    pub mode: u32,
    /// The owner id.
    pub uid: u32,
    /// The group id.
    pub gid: u32,
    /// The nanoseconds of the access time since the Unix epoch.
    pub atime_ns: i128,
    /// The nanoseconds of the modification time since the Unix epoch.
    pub mtime_ns: i128,
}

/// The fields of a record that a caller sets.
///
/// The journal fills the id and the time (D-100).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewRecord {
    /// The operation that the record reverts.
    pub kind: JournalKind,
    /// The position of the record in the undo and redo walk.
    pub state: JournalState,
    /// True when the plan ran through the elevated backend.
    pub elevated: bool,
    /// True when the plan failed partway.
    pub partial: bool,
    /// The changed paths of the plan.
    pub items: Vec<JournalItem>,
}

impl NewRecord {
    /// A done record with no elevated flag and no partial flag.
    pub fn done(kind: JournalKind, items: Vec<JournalItem>) -> Self {
        Self {
            kind,
            state: JournalState::Done,
            elevated: false,
            partial: false,
            items,
        }
    }
}

/// Add one `u32` little endian length header before `payload` (D-84).
///
/// The header lets a loader skip a record that it cannot decode.
pub fn frame(payload: &[u8]) -> Result<Vec<u8>> {
    let len = u32::try_from(payload.len()).map_err(|_| {
        BowerError::new(ErrorKind::Io, "the journal record is larger than four GiB")
    })?;
    let mut out = Vec::with_capacity(FRAME_HEADER + payload.len());
    out.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(payload);
    Ok(out)
}

/// Split the first frame off `bytes`.
///
/// The result holds the payload and the bytes after the frame. A `None` result
/// means that the bytes end inside a frame, which a crash can leave behind
/// (D-100).
pub fn unframe(bytes: &[u8]) -> Option<(&[u8], &[u8])> {
    if bytes.len() < FRAME_HEADER {
        return None;
    }
    let mut header = [0u8; FRAME_HEADER];
    header.copy_from_slice(&bytes[..FRAME_HEADER]);
    let len = u32::from_le_bytes(header) as usize;
    let end = FRAME_HEADER.checked_add(len)?;
    if bytes.len() < end {
        return None;
    }
    Some((&bytes[FRAME_HEADER..end], &bytes[end..]))
}

/// The undo directory of one user: `<state_home>/bower/undo`.
///
/// A `None` value reads `$XDG_STATE_HOME`. A missing value falls back to
/// `$HOME/.local/state`. The rule matches `crash::log_path`.
pub fn undo_dir(state_home: Option<PathBuf>) -> PathBuf {
    bower_shared::paths::state_home(state_home)
        .join("bower")
        .join("undo")
}

/// The append-only journal of one user (R-128).
pub struct Journal {
    undo_dir: PathBuf,
    next_id: u64,
    records: Vec<JournalRecord>,
    warnings: Vec<String>,
}

impl Journal {
    /// Load the journal under `state_home` with the default limits (R-128,
    /// R-140).
    ///
    /// Only the last `KEEP_RECORDS` records stay, and a record older than
    /// `MAX_AGE_DAYS` days drops.
    pub fn load(state_home: Option<PathBuf>) -> Result<Journal> {
        Self::load_with_limits(state_home, KEEP_RECORDS, MAX_AGE_DAYS as u64)
    }

    /// Load the journal under `state_home` with the given limits (R-128,
    /// R-140).
    ///
    /// The call creates the undo directory. The loader skips each bad record
    /// and gives one warning. A record older than `max_age_days` days drops,
    /// and only the last `max_records` records stay. The file compacts when a
    /// record dropped or the bytes changed (D-116). The next id sits above the
    /// highest kept id.
    pub fn load_with_limits(
        state_home: Option<PathBuf>,
        max_records: usize,
        max_age_days: u64,
    ) -> Result<Journal> {
        let undo_dir = undo_dir(state_home);
        std::fs::create_dir_all(&undo_dir).map_err(io_error)?;
        let path = undo_dir.join(JOURNAL_FILE);
        let bytes = read_or_empty(&path)?;

        let (decoded, warnings, clean) = decode_records(&bytes);
        let (kept, dropped) = keep_recent(&decoded, max_records, max_age_days);
        let next_id = next_record_id(&kept);
        let mut journal = Journal {
            undo_dir,
            next_id,
            records: kept,
            warnings,
        };
        if !clean || journal.records.len() != decoded.len() {
            journal.rewrite()?;
        }
        for id in dropped {
            journal.remove_backup(id);
        }
        Ok(journal)
    }

    /// The records, from the oldest kept one to the newest (R-129).
    pub fn records(&self) -> &[JournalRecord] {
        &self.records
    }

    /// The warnings of the last load, one for each bad record.
    pub fn warnings(&self) -> &[String] {
        &self.warnings
    }

    /// The id that the next record takes.
    pub fn next_id(&self) -> u64 {
        self.next_id
    }

    /// The undo directory.
    pub fn dir(&self) -> &Path {
        &self.undo_dir
    }

    /// The journal file.
    pub fn path(&self) -> PathBuf {
        self.undo_dir.join(JOURNAL_FILE)
    }

    /// The backup directory of one record: `undo/backup/<id>/` (R-141).
    pub fn backup_dir(&self, id: u64) -> PathBuf {
        self.undo_dir.join(BACKUP_DIR).join(id.to_string())
    }

    /// Create the backup directory of one record (R-141).
    ///
    /// A replace moves the old target here before the write.
    pub fn create_backup_dir(&self, id: u64) -> Result<PathBuf> {
        let dir = self.backup_dir(id);
        std::fs::create_dir_all(&dir).map_err(io_error)?;
        Ok(dir)
    }

    /// Append one record and sync the file (D-100, R-142).
    ///
    /// The journal gives the record the next id and the current time. The
    /// result is that id.
    pub fn append(&mut self, new: NewRecord) -> Result<u64> {
        let id = self.next_id;
        let record = JournalRecord {
            id,
            at: unix_now(),
            kind: new.kind,
            state: new.state,
            elevated: new.elevated,
            partial: new.partial,
            items: new.items,
        };
        let bytes = record_frame(&record)?;
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.path())
            .map_err(io_error)?;
        file.write_all(&bytes).map_err(io_error)?;
        file.sync_data().map_err(io_error)?;
        self.next_id = id.saturating_add(1);
        self.records.push(record);
        Ok(id)
    }

    /// Move one record between `Done` and `Undone` (R-129).
    ///
    /// The call updates the record in memory and rewrites the file with one
    /// atomic rename, so an undone record stays undone after a restart
    /// (D-91). A record that the journal does not hold gives `NotFound`.
    pub fn set_state(&mut self, id: u64, state: JournalState) -> Result<()> {
        let Some(record) = self.records.iter_mut().find(|record| record.id == id) else {
            return Err(BowerError::new(
                ErrorKind::NotFound,
                format!("the journal holds no record {id}"),
            ));
        };
        if record.state == state {
            return Ok(());
        }
        record.state = state;
        self.rewrite()
    }

    /// Write the kept records and drop the rest of the file (D-116).
    fn rewrite(&self) -> Result<()> {
        let mut bytes = Vec::new();
        for record in &self.records {
            bytes.extend_from_slice(&record_frame(record)?);
        }
        let path = self.path();
        let temp = path.with_file_name(format!("{JOURNAL_FILE}.tmp"));
        let mut file = std::fs::File::create(&temp).map_err(io_error)?;
        file.write_all(&bytes).map_err(io_error)?;
        file.sync_data().map_err(io_error)?;
        drop(file);
        std::fs::rename(&temp, &path).map_err(io_error)?;
        Ok(())
    }

    /// Remove the backup directory of a dropped record (R-141).
    ///
    /// The loader dropped the record, so no undo can restore that backup. A
    /// failed removal gives one warning.
    fn remove_backup(&mut self, id: u64) {
        let dir = self.backup_dir(id);
        if !dir.exists() {
            return;
        }
        if let Err(error) = std::fs::remove_dir_all(&dir) {
            self.warnings.push(format!(
                "the journal keeps the backup of record {id}: {error}"
            ));
        }
    }
}

/// The whole file, or no bytes when the file does not exist.
fn read_or_empty(path: &Path) -> Result<Vec<u8>> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(bytes),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(error) => Err(io_error(error)),
    }
}

/// The decoded records, the load warnings, and true when every byte decoded.
fn decode_records(bytes: &[u8]) -> (Vec<JournalRecord>, Vec<String>, bool) {
    let mut warnings = Vec::new();
    let mut decoded = Vec::new();
    let mut clean = true;
    let mut rest = bytes;
    while let Some((payload, after)) = unframe(rest) {
        rest = after;
        match postcard::from_bytes::<JournalRecord>(payload) {
            Ok(record) => decoded.push(record),
            Err(error) => {
                clean = false;
                warnings.push(format!("the journal skips a bad record: {error}"));
            }
        }
    }
    if !rest.is_empty() {
        clean = false;
        warnings.push("the journal ends inside a record".to_string());
    }
    (decoded, warnings, clean)
}

/// The recent records and the ids of the records that drop.
fn keep_recent(
    decoded: &[JournalRecord],
    max_records: usize,
    max_age_days: u64,
) -> (Vec<JournalRecord>, Vec<u64>) {
    let age = i64::try_from(max_age_days)
        .unwrap_or(i64::MAX)
        .saturating_mul(SECONDS_PER_DAY);
    let oldest = unix_now().saturating_sub(age);
    let mut dropped = Vec::new();
    let mut kept = Vec::new();
    for record in decoded {
        if record.at >= oldest {
            kept.push(record.clone());
        } else {
            dropped.push(record.id);
        }
    }
    if kept.len() > max_records {
        let over = kept.len() - max_records;
        dropped.extend(kept.drain(..over).map(|record| record.id));
    }
    (kept, dropped)
}

/// The id above the highest kept record.
fn next_record_id(records: &[JournalRecord]) -> u64 {
    records
        .iter()
        .map(|record| record.id)
        .max()
        .unwrap_or(0)
        .saturating_add(1)
}

/// One framed record.
fn record_frame(record: &JournalRecord) -> Result<Vec<u8>> {
    let payload = postcard::to_allocvec(record).map_err(encode_error)?;
    frame(&payload)
}

/// The seconds since the Unix epoch.
fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs() as i64)
        .unwrap_or(0)
}

fn io_error(error: std::io::Error) -> BowerError {
    BowerError::new(ErrorKind::Io, error.to_string())
}

fn encode_error(error: postcard::Error) -> BowerError {
    BowerError::new(
        ErrorKind::Io,
        format!("the journal record does not encode: {error}"),
    )
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    /// One local item with a fixed path.
    fn item(name: &str) -> JournalItem {
        JournalItem {
            from: WireLocation {
                scheme: SchemeTag::Local,
                container: None,
                path: name.as_bytes().to_vec(),
            },
            to: Some(WireLocation {
                scheme: SchemeTag::Local,
                container: None,
                path: format!("{name}.done").into_bytes(),
            }),
            backup: None,
            size: 12,
            mtime_ns: -7,
            inode: 9,
            old: Some(OldMeta {
                mode: 0o640,
                uid: 1000,
                gid: 1000,
                atime_ns: 5,
                mtime_ns: 6,
            }),
            new: None,
        }
    }

    /// One done record with a fixed time and no items.
    fn record(id: u64, at: i64) -> JournalRecord {
        JournalRecord {
            id,
            at,
            kind: JournalKind::Move,
            state: JournalState::Done,
            elevated: false,
            partial: false,
            items: vec![item("/home/ali/a.txt")],
        }
    }

    /// Write records as frames, and no other bytes.
    fn write_records(path: &Path, records: &[JournalRecord]) {
        let mut bytes = Vec::new();
        for one in records {
            let payload = postcard::to_allocvec(one).expect("the record bytes");
            bytes.extend_from_slice(&frame(&payload).expect("the frame"));
        }
        fs::write(path, bytes).expect("the journal file");
    }

    fn load_at(dir: &Path) -> Journal {
        Journal::load(Some(dir.to_path_buf())).expect("the journal load")
    }

    #[test]
    fn a_frame_round_trip_keeps_the_payload() {
        let bytes = frame(b"the record").expect("the frame");
        assert_eq!(&bytes[..FRAME_HEADER], &10u32.to_le_bytes());
        let (payload, rest) = unframe(&bytes).expect("one frame");
        assert_eq!(payload, b"the record");
        assert!(rest.is_empty());
        assert!(unframe(&bytes[..2]).is_none());
        assert!(unframe(&bytes[..FRAME_HEADER + 3]).is_none());
    }

    #[test]
    fn one_append_gives_one_record() {
        let dir = tempfile::tempdir().expect("the test directory");
        let mut journal = load_at(dir.path());
        assert_eq!(journal.next_id(), 1);
        let id = journal
            .append(NewRecord::done(
                JournalKind::Move,
                vec![item("/home/ali/a.txt")],
            ))
            .expect("the append");
        assert_eq!(id, 1);
        assert_eq!(journal.records().len(), 1);
        assert_eq!(journal.next_id(), 2);
        let kept = &journal.records()[0];
        assert_eq!(kept.kind, JournalKind::Move);
        assert_eq!(kept.state, JournalState::Done);
        assert_eq!(kept.items[0].from.path, b"/home/ali/a.txt");
        assert_eq!(kept.items[0].old.expect("the old metadata").mode, 0o640);
        assert!(journal.warnings().is_empty());
        assert_eq!(
            journal.path(),
            dir.path().join("bower").join("undo").join(JOURNAL_FILE)
        );
        let size = fs::metadata(journal.path())
            .expect("the journal file")
            .len();
        assert!(size > FRAME_HEADER as u64);
    }

    #[test]
    fn a_reload_keeps_the_record() {
        let dir = tempfile::tempdir().expect("the test directory");
        let mut journal = load_at(dir.path());
        journal
            .append(NewRecord::done(JournalKind::Copy, vec![item("/tmp/b")]))
            .expect("the append");
        let written = journal.records()[0].clone();
        drop(journal);

        let journal = load_at(dir.path());
        assert_eq!(journal.records().len(), 1);
        assert_eq!(journal.records()[0], written);
        assert_eq!(journal.next_id(), 2);
        assert!(journal.warnings().is_empty());
    }

    #[test]
    fn a_bad_record_gives_one_warning() {
        let dir = tempfile::tempdir().expect("the test directory");
        let journal = load_at(dir.path());
        let mut bytes = Vec::new();
        bytes.extend_from_slice(
            &frame(&postcard::to_allocvec(&record(1, unix_now())).expect("one"))
                .expect("the frame"),
        );
        bytes.extend_from_slice(&frame(&[0xff, 0xff, 0xff]).expect("the frame"));
        bytes.extend_from_slice(
            &frame(&postcard::to_allocvec(&record(2, unix_now())).expect("two"))
                .expect("the frame"),
        );
        fs::write(journal.path(), bytes).expect("the journal file");

        let journal = load_at(dir.path());
        assert_eq!(journal.records().len(), 2);
        assert_eq!(journal.records()[0].id, 1);
        assert_eq!(journal.records()[1].id, 2);
        assert_eq!(journal.warnings().len(), 1);
        assert_eq!(journal.next_id(), 3);
        let kept = fs::read(journal.path()).expect("the journal file");
        assert!(unframe(&kept).is_some());
    }

    #[test]
    fn a_prune_keeps_the_last_hundred_records() {
        let dir = tempfile::tempdir().expect("the test directory");
        let journal = load_at(dir.path());
        let records: Vec<JournalRecord> = (1..=120).map(|id| record(id, unix_now())).collect();
        write_records(&journal.path(), &records);

        let journal = load_at(dir.path());
        assert_eq!(journal.records().len(), KEEP_RECORDS);
        assert_eq!(journal.records()[0].id, 21);
        assert_eq!(journal.records()[KEEP_RECORDS - 1].id, 120);
        assert!(journal.warnings().is_empty());
    }

    #[test]
    fn a_custom_limit_keeps_the_last_three_records() {
        let dir = tempfile::tempdir().expect("the test directory");
        let journal = load_at(dir.path());
        let records: Vec<JournalRecord> = (1..=5).map(|id| record(id, unix_now())).collect();
        write_records(&journal.path(), &records);

        let journal =
            Journal::load_with_limits(Some(dir.path().to_path_buf()), 3, MAX_AGE_DAYS as u64)
                .expect("the journal load");
        assert_eq!(journal.records().len(), 3);
        assert_eq!(journal.records()[0].id, 3);
        assert_eq!(journal.records()[2].id, 5);
        assert_eq!(journal.next_id(), 6);
        assert!(journal.warnings().is_empty());
    }

    #[test]
    fn the_largest_age_limit_keeps_an_old_record() {
        let dir = tempfile::tempdir().expect("the test directory");
        let journal = load_at(dir.path());
        let old = unix_now() - 365 * SECONDS_PER_DAY;
        write_records(&journal.path(), &[record(1, old), record(2, unix_now())]);

        let journal =
            Journal::load_with_limits(Some(dir.path().to_path_buf()), KEEP_RECORDS, u64::MAX)
                .expect("the journal load");
        assert_eq!(journal.records().len(), 2);
        assert_eq!(journal.records()[0].id, 1);
        assert_eq!(journal.records()[1].id, 2);
        assert!(journal.warnings().is_empty());
    }

    #[test]
    fn a_prune_drops_a_record_older_than_thirty_days() {
        let dir = tempfile::tempdir().expect("the test directory");
        let journal = load_at(dir.path());
        let old = unix_now() - (MAX_AGE_DAYS + 10) * SECONDS_PER_DAY;
        write_records(&journal.path(), &[record(1, old), record(2, unix_now())]);

        let journal = load_at(dir.path());
        assert_eq!(journal.records().len(), 1);
        assert_eq!(journal.records()[0].id, 2);
        assert_eq!(journal.next_id(), 3);
        let kept = fs::read(journal.path()).expect("the journal file");
        assert_eq!(unframe(&kept).map(|(_, rest)| rest.len()), Some(0));
    }

    #[test]
    fn a_prune_drops_the_backup_of_its_record() {
        let dir = tempfile::tempdir().expect("the test directory");
        let journal = load_at(dir.path());
        let old = unix_now() - (MAX_AGE_DAYS + 10) * SECONDS_PER_DAY;
        write_records(&journal.path(), &[record(1, old), record(2, unix_now())]);
        let gone = journal.create_backup_dir(1).expect("the backup directory");
        fs::write(gone.join("old.txt"), b"the old target").expect("the old target");
        let kept = journal.create_backup_dir(2).expect("the backup directory");
        drop(journal);

        let journal = load_at(dir.path());
        assert_eq!(journal.records().len(), 1);
        assert_eq!(journal.records()[0].id, 2);
        assert!(!gone.exists());
        assert!(kept.exists());
        assert!(journal.warnings().is_empty());
    }

    #[test]
    fn a_state_change_survives_a_reload() {
        let dir = tempfile::tempdir().expect("the test directory");
        let mut journal = load_at(dir.path());
        let first = journal
            .append(NewRecord::done(
                JournalKind::Move,
                vec![item("/home/ali/a.txt")],
            ))
            .expect("the first append");
        let second = journal
            .append(NewRecord::done(
                JournalKind::Trash,
                vec![item("/home/ali/b.txt")],
            ))
            .expect("the second append");
        journal
            .set_state(first, JournalState::Undone)
            .expect("the state change");
        drop(journal);

        let journal = load_at(dir.path());
        assert_eq!(journal.records().len(), 2);
        assert_eq!(journal.records()[0].id, first);
        assert_eq!(journal.records()[0].state, JournalState::Undone);
        assert_eq!(journal.records()[1].id, second);
        assert_eq!(journal.records()[1].state, JournalState::Done);
        assert_eq!(journal.next_id(), second + 1);
        assert!(journal.warnings().is_empty());
    }

    #[test]
    fn an_id_after_a_prune_is_above_the_kept_ids() {
        let dir = tempfile::tempdir().expect("the test directory");
        let journal = load_at(dir.path());
        let records: Vec<JournalRecord> = (1..=120).map(|id| record(id, unix_now())).collect();
        write_records(&journal.path(), &records);

        let mut journal = load_at(dir.path());
        assert_eq!(journal.next_id(), 121);
        let id = journal
            .append(NewRecord::done(JournalKind::Trash, Vec::new()))
            .expect("the append");
        assert_eq!(id, 121);
        assert_eq!(journal.records().len(), KEEP_RECORDS + 1);
        assert_eq!(journal.records()[KEEP_RECORDS].id, 121);
    }
}
