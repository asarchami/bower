//! The undo and redo plans over the journal (R-128, R-129, R-137).
//!
//! The journal is append-only (D-91). A builder reads the last record, checks
//! the fingerprint of each path (D-99, AG-15), and answers an `UndoAction`.
//! The command layer submits the action and moves the record state through
//! `UndoState` (W4-T2).
//!
//! The builders change nothing. They read the backends through the `Storage`
//! seam and start no child.

use std::ffi::OsString;
use std::os::unix::ffi::OsStringExt;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use bower_fs::Storage;
use bower_fs::undo::{
    Journal, JournalItem, JournalKind, JournalRecord, JournalState, NewRecord, OldMeta, SchemeTag,
    WireLocation,
};
use bower_shared::format::stamp_label;
use bower_shared::time::mtime_ns;
use bower_shared::{Entry, Location, Result, Scheme};

use crate::plan::{ConflictPolicy, Plan, PlanItem, PlanKind};

/// The row count of the history overlay (R-129).
pub const HISTORY_ROWS: usize = 20;

#[derive(Clone, Debug, Default, PartialEq)]
/// The journal as the app sees it (R-128, R-129).
///
/// `records` runs from the oldest kept record to the newest. `redos` is a
/// stack of undone record ids: the last id is the next redo.
pub struct UndoState {
    pub records: Vec<JournalRecord>,
    pub redos: Vec<u64>,
}

impl UndoState {
    /// Read the journal records (R-128).
    ///
    /// The loader skips a bad line and drops the old records. The redo stack
    /// holds the undone records, with the oldest undone id at its end.
    pub fn load(state_home: Option<PathBuf>) -> Result<Self> {
        Self::load_with_limits(
            state_home,
            bower_fs::undo::KEEP_RECORDS,
            bower_fs::undo::MAX_AGE_DAYS as u64,
        )
    }

    /// Read the journal records with the given limits (R-6, R-128).
    ///
    /// The loader skips a bad line and drops the old records. Only the last
    /// `max_records` records stay, and a record older than `max_age_days`
    /// days drops. The redo stack holds the undone records, with the oldest
    /// undone id at its end.
    pub fn load_with_limits(
        state_home: Option<PathBuf>,
        max_records: usize,
        max_age_days: u64,
    ) -> Result<Self> {
        let journal = Journal::load_with_limits(state_home, max_records, max_age_days)?;
        let records = journal.records().to_vec();
        let mut redos: Vec<u64> = records
            .iter()
            .filter(|record| record.state == JournalState::Undone)
            .map(|record| record.id)
            .collect();
        redos.reverse();
        Ok(Self { records, redos })
    }

    /// Append one completed operation and clear the redo list (D-104, R-128).
    ///
    /// A new operation starts a new timeline. The result is the new record
    /// id.
    pub fn record(&mut self, journal: &mut Journal, new: NewRecord) -> Result<u64> {
        let id = journal.append(new)?;
        self.records = journal.records().to_vec();
        self.redos.clear();
        Ok(id)
    }

    /// Move one record to `Undone` and put it on the redo stack (R-129).
    pub fn mark_undone(&mut self, journal: &mut Journal, id: u64) -> Result<()> {
        journal.set_state(id, JournalState::Undone)?;
        self.records = journal.records().to_vec();
        self.redos.retain(|entry| *entry != id);
        self.redos.push(id);
        Ok(())
    }

    /// Move one record back to `Done` and take it off the redo stack (R-129).
    pub fn mark_done(&mut self, journal: &mut Journal, id: u64) -> Result<()> {
        journal.set_state(id, JournalState::Done)?;
        self.records = journal.records().to_vec();
        self.redos.retain(|entry| *entry != id);
        Ok(())
    }

    /// The newest history rows, at most `limit` (R-129).
    ///
    /// A record with more than one item shows its first path.
    pub fn history_rows(&self, limit: usize) -> Vec<HistoryRow> {
        self.records
            .iter()
            .rev()
            .take(limit)
            .map(|record| HistoryRow {
                id: record.id,
                kind: record.kind,
                path: record
                    .items
                    .first()
                    .map(|item| path_text(&item.from))
                    .unwrap_or_default(),
                time: time_text(record.at),
                state: record.state,
            })
            .collect()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
/// One row of the history overlay (R-129).
pub struct HistoryRow {
    pub id: u64,
    pub kind: JournalKind,
    pub path: String,
    pub time: String,
    pub state: JournalState,
}

#[derive(Clone, Debug, PartialEq)]
/// One undo or redo step (R-128).
pub struct UndoStep {
    /// The record that the step moves (R-129).
    pub id: u64,
    pub action: UndoAction,
}

#[derive(Clone, Debug, PartialEq, Eq)]
/// One mode that a step writes (R-137).
///
/// `old` holds the old mode for an undo and the new mode for a redo.
pub struct ModeChange {
    pub at: Location,
    pub old: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
/// One owner and group that a step writes (R-137).
///
/// `uid` and `gid` hold the old pair for an undo and the new pair for a redo.
pub struct OwnerChange {
    pub at: Location,
    pub uid: u32,
    pub gid: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
/// One access and modification time that a step writes (R-137).
///
/// The times are the old pair for an undo and the new pair for a redo.
pub struct TimesChange {
    pub at: Location,
    pub atime_ns: i128,
    pub mtime_ns: i128,
}

#[derive(Clone, Debug, PartialEq)]
/// The action that one undo or redo step submits (R-128, R-137).
///
/// The command layer runs one variant at a time. `Refused` carries the text
/// of the message, and the step changes nothing.
pub enum UndoAction {
    /// Restore items from the freedesktop trash (R-130).
    RestoreTrash { items: Vec<Location> },
    /// Run a plan on the task engine (R-128).
    Plan(Plan),
    /// Write one old mode on each path (R-137).
    SetMode { items: Vec<ModeChange> },
    /// Write one old owner and group on each path (R-137).
    SetOwner { items: Vec<OwnerChange> },
    /// Write one old access and modification time on each path (R-137).
    SetTimes { items: Vec<TimesChange> },
    /// The path changed, or the record holds no value that the step needs.
    ///
    /// A path that changed after the operation refuses the step (AG-15).
    Refused { reason: String },
    /// The record holds no path that the step can act on.
    None,
}

/// The step that reverts the newest done record (R-128, AG-15).
///
/// The call checks the fingerprint of each path and changes nothing. A `None`
/// result means that the journal holds no done record.
pub fn undo_last(state: &UndoState, storage: &dyn Storage) -> Option<UndoStep> {
    let record = state
        .records
        .iter()
        .rev()
        .find(|record| record.state == JournalState::Done)?;
    let action = match check_fingerprint(storage, record) {
        Ok(()) => undo_action(record),
        Err(reason) => UndoAction::Refused { reason },
    };
    Some(UndoStep {
        id: record.id,
        action,
    })
}

/// The step that applies the newest undone record again (R-128).
///
/// The redo stack gives the record. The call checks that each source path is
/// present and changes nothing. A `None` result means that no record waits
/// for a redo.
pub fn redo_last(state: &UndoState, storage: &dyn Storage) -> Option<UndoStep> {
    let id = *state.redos.last()?;
    let record = state.records.iter().find(|record| record.id == id)?;
    let action = match check_sources(storage, record) {
        Ok(()) => redo_action(record),
        Err(reason) => UndoAction::Refused { reason },
    };
    Some(UndoStep {
        id: record.id,
        action,
    })
}

/// The location of one journal path (D-117).
///
/// A local path and an archive path both answer a `Location`. The journal
/// keeps no ssh alias, so a remote path answers `None`.
pub fn location_of(wire: &WireLocation) -> Option<Location> {
    let path = PathBuf::from(OsString::from_vec(wire.path.clone()));
    match wire.scheme {
        SchemeTag::Local => Some(Location::new_local(path)),
        SchemeTag::Archive => {
            let container = wire.container.as_ref()?;
            let container = PathBuf::from(OsString::from_vec(container.clone()));
            Some(Location::from_parts(Scheme::Archive { container }, path))
        }
        SchemeTag::Ssh => None,
    }
}

/// The text of one journal path, for a message or a history row.
fn path_text(wire: &WireLocation) -> String {
    match location_of(wire) {
        Some(at) => at.to_string(),
        None => String::from_utf8_lossy(&wire.path).into_owned(),
    }
}

/// The time of one record as `YYYY-MM-DD HH:MM` in UTC (R-129).
fn time_text(at: i64) -> String {
    let seconds = at.max(0) as u64;
    stamp_label(Some(SystemTime::UNIX_EPOCH + Duration::from_secs(seconds)))
}

/// The state of one path after the operation (D-99).
///
/// `Entry` answers no inode, so the check reads the size and the mtime only.
/// The record keeps the inode for a later seam call.
fn fingerprint_of(entry: &Entry) -> (u64, i128) {
    (entry.size, mtime_ns(entry))
}

/// The path that one record item leaves behind (D-99).
///
/// A trash record leaves no path, so it gives no fingerprint check.
fn checked_path<'a>(record: &JournalRecord, item: &'a JournalItem) -> Option<&'a WireLocation> {
    match record.kind {
        JournalKind::Move
        | JournalKind::Rename
        | JournalKind::Copy
        | JournalKind::Extract
        | JournalKind::Compress => item.to.as_ref(),
        JournalKind::Create => Some(&item.from),
        JournalKind::SetMode | JournalKind::SetOwner | JournalKind::SetTimes => Some(&item.from),
        JournalKind::Trash => None,
    }
}

/// True for a record that changes metadata only (R-137).
fn is_metadata(kind: JournalKind) -> bool {
    matches!(
        kind,
        JournalKind::SetMode | JournalKind::SetOwner | JournalKind::SetTimes
    )
}

/// Check each path of one record against its fingerprint (AG-15).
///
/// A metadata record compares the size only, because the operation changed
/// the time or the mode.
fn check_fingerprint(
    storage: &dyn Storage,
    record: &JournalRecord,
) -> std::result::Result<(), String> {
    for item in &record.items {
        let Some(wire) = checked_path(record, item) else {
            continue;
        };
        let Some(at) = location_of(wire) else {
            return Err(format!(
                "the journal holds no local form of {}",
                path_text(wire)
            ));
        };
        let entry = storage
            .stat(&at)
            .map_err(|error| format!("{at} does not answer a stat: {error}"))?;
        let (size, at_mtime) = fingerprint_of(&entry);
        let size_changed = size != item.size;
        let time_changed = !is_metadata(record.kind) && at_mtime != item.mtime_ns;
        if size_changed || time_changed {
            return Err(format!("{at} changed after the operation"));
        }
    }
    Ok(())
}

/// Check that each source path of one record is present (R-128).
fn check_sources(storage: &dyn Storage, record: &JournalRecord) -> std::result::Result<(), String> {
    for item in &record.items {
        let Some(at) = location_of(&item.from) else {
            return Err(format!(
                "the journal holds no local form of {}",
                path_text(&item.from)
            ));
        };
        if storage.stat(&at).is_err() {
            return Err(format!("{at} is gone, so the step cannot run"));
        }
    }
    Ok(())
}

/// The action that reverts one record (R-128, R-137).
fn undo_action(record: &JournalRecord) -> UndoAction {
    match record.kind {
        JournalKind::Trash => UndoAction::RestoreTrash {
            items: locations(record, false),
        },
        JournalKind::Move | JournalKind::Rename => {
            plan_action(PlanKind::Move, move_undo_items(record))
        }
        JournalKind::Copy | JournalKind::Extract | JournalKind::Compress => {
            undo_copy_action(record)
        }
        JournalKind::Create => {
            plan_action(PlanKind::Delete, remove_items(locations(record, false)))
        }
        JournalKind::SetMode | JournalKind::SetOwner | JournalKind::SetTimes => {
            undo_metadata_action(record)
        }
    }
}

/// The undo action of one copy, extract, or compress record (R-128, R-141).
fn undo_copy_action(record: &JournalRecord) -> UndoAction {
    let restore = restore_items(record);
    if restore.is_empty() {
        plan_action(PlanKind::Delete, remove_items(locations(record, true)))
    } else {
        plan_action(PlanKind::Move, restore)
    }
}

/// The undo action of one metadata record, or `None` when it holds no value (R-137).
fn undo_metadata_action(record: &JournalRecord) -> UndoAction {
    match record.kind {
        JournalKind::SetMode => {
            metadata_action(mode_changes(record), |items| UndoAction::SetMode { items })
        }
        JournalKind::SetOwner => metadata_action(owner_changes(record), |items| {
            UndoAction::SetOwner { items }
        }),
        JournalKind::SetTimes => metadata_action(times_changes(record), |items| {
            UndoAction::SetTimes { items }
        }),
        _ => UndoAction::None,
    }
}

/// One metadata action, or `None` when the changes are empty.
fn metadata_action<T>(items: Vec<T>, action: impl FnOnce(Vec<T>) -> UndoAction) -> UndoAction {
    if items.is_empty() {
        UndoAction::None
    } else {
        action(items)
    }
}

/// The action that applies one record again (R-128, R-137).
///
/// A created path answers `Refused`, because the journal holds no new value.
/// A metadata record uses its `new` value and answers `Refused` when the
/// record holds none.
fn redo_action(record: &JournalRecord) -> UndoAction {
    match record.kind {
        JournalKind::Trash => plan_action(PlanKind::Trash, trash_items(record)),
        JournalKind::Move | JournalKind::Rename => {
            plan_action(PlanKind::Move, redo_items(record, PlanKind::Move))
        }
        JournalKind::Copy => plan_action(PlanKind::Copy, redo_items(record, PlanKind::Copy)),
        JournalKind::Extract => plan_action(PlanKind::Extract, plan_items(record, false)),
        JournalKind::Compress => plan_action(PlanKind::Compress, plan_items(record, false)),
        JournalKind::Create => UndoAction::Refused {
            reason: "the journal holds no redo for a created path".to_string(),
        },
        JournalKind::SetMode | JournalKind::SetOwner | JournalKind::SetTimes => {
            redo_metadata_action(record)
        }
    }
}

/// The redo action of one metadata record, or a refusal (R-137).
fn redo_metadata_action(record: &JournalRecord) -> UndoAction {
    let action = match record.kind {
        JournalKind::SetMode => {
            redo_mode_changes(record).map(|items| UndoAction::SetMode { items })
        }
        JournalKind::SetOwner => {
            redo_owner_changes(record).map(|items| UndoAction::SetOwner { items })
        }
        JournalKind::SetTimes => {
            redo_times_changes(record).map(|items| UndoAction::SetTimes { items })
        }
        _ => None,
    };
    action.unwrap_or_else(|| UndoAction::Refused {
        reason: "the journal holds no new metadata for the redo".to_string(),
    })
}

/// One plan action, or `None` when the items are empty.
fn plan_action(kind: PlanKind, items: Vec<PlanItem>) -> UndoAction {
    if items.is_empty() {
        return UndoAction::None;
    }
    UndoAction::Plan(Plan {
        kind,
        items,
        total_bytes: None,
    })
}

/// The plan items of one record (R-128).
///
/// `swap` moves `to` back to `from`. A record item without both paths gives
/// no plan item.
fn plan_items(record: &JournalRecord, swap: bool) -> Vec<PlanItem> {
    let mut items = Vec::new();
    for item in &record.items {
        let (from, to) = if swap {
            (item.to.as_ref(), Some(&item.from))
        } else {
            (Some(&item.from), item.to.as_ref())
        };
        let (Some(from), Some(to)) = (from, to) else {
            continue;
        };
        let (Some(from), Some(to)) = (location_of(from), location_of(to)) else {
            continue;
        };
        items.push(PlanItem {
            from,
            to,
            policy: ConflictPolicy::Replace,
        });
    }
    items
}

/// The undo items of a move record (R-128, R-141).
///
/// The target moves back to the source. An item with a backup moves the
/// backup over the target after that.
fn move_undo_items(record: &JournalRecord) -> Vec<PlanItem> {
    let mut items = Vec::new();
    for item in &record.items {
        let Some(to) = item.to.as_ref().and_then(location_of) else {
            continue;
        };
        let Some(from) = location_of(&item.from) else {
            continue;
        };
        items.push(PlanItem {
            from: to.clone(),
            to: from,
            policy: ConflictPolicy::Replace,
        });
        if let Some(backup) = item.backup.as_ref().and_then(location_of) {
            items.push(PlanItem {
                from: backup,
                to,
                policy: ConflictPolicy::Replace,
            });
        }
    }
    items
}

/// The backup restore items of one record (R-141).
///
/// Each backup path moves back over the target that the plan wrote.
fn restore_items(record: &JournalRecord) -> Vec<PlanItem> {
    record
        .items
        .iter()
        .filter_map(|item| {
            let backup = item.backup.as_ref().and_then(location_of)?;
            let to = item.to.as_ref().and_then(location_of)?;
            Some(PlanItem {
                from: backup,
                to,
                policy: ConflictPolicy::Replace,
            })
        })
        .collect()
}

/// The redo items of one record (R-128, D-132).
///
/// A copy or move item with a backup first writes the current target back to
/// the backup path. The later item then writes the new bytes over the target.
fn redo_items(record: &JournalRecord, kind: PlanKind) -> Vec<PlanItem> {
    let mut items = Vec::new();
    for item in &record.items {
        let Some(from) = location_of(&item.from) else {
            continue;
        };
        let Some(to) = item.to.as_ref().and_then(location_of) else {
            continue;
        };
        let backup = if matches!(kind, PlanKind::Copy | PlanKind::Move) {
            item.backup.as_ref().and_then(location_of)
        } else {
            None
        };
        if let Some(backup) = backup {
            items.push(PlanItem {
                from: to.clone(),
                to: backup,
                policy: ConflictPolicy::Replace,
            });
        }
        items.push(PlanItem {
            from,
            to,
            policy: ConflictPolicy::Replace,
        });
    }
    items
}

/// The locations of one record, from the `from` side or the `to` side.
///
/// The `to` side drops repeated targets, so the undo of a multi-source
/// compress removes its archive one time (R-195).
fn locations(record: &JournalRecord, to_side: bool) -> Vec<Location> {
    let mut locations = Vec::new();
    for item in &record.items {
        let wire = if to_side {
            item.to.as_ref()
        } else {
            Some(&item.from)
        };
        let Some(at) = wire.and_then(location_of) else {
            continue;
        };
        if to_side && locations.contains(&at) {
            continue;
        }
        locations.push(at);
    }
    locations
}

/// One delete plan item per location (R-128).
fn remove_items(items: Vec<Location>) -> Vec<PlanItem> {
    items
        .into_iter()
        .map(|at| PlanItem {
            from: at.clone(),
            to: at,
            policy: ConflictPolicy::Replace,
        })
        .collect()
}

/// One trash plan item per source (R-130).
///
/// A trash plan reads the `from` path only, so the `to` path repeats it.
fn trash_items(record: &JournalRecord) -> Vec<PlanItem> {
    remove_items(locations(record, false))
}

/// The local items of one record that keep an old metadata value (R-137).
fn old_metadata(record: &JournalRecord) -> impl Iterator<Item = (Location, OldMeta)> + '_ {
    record.items.iter().filter_map(|item| {
        let at = location_of(&item.from)?;
        let old = item.old?;
        Some((at, old))
    })
}

/// The local items of one record that keep a new metadata value (R-137).
///
/// A local item without a new value gives `None`. An empty list gives `None`.
fn new_metadata(record: &JournalRecord) -> Option<impl Iterator<Item = (Location, OldMeta)> + '_> {
    let mut items = Vec::new();
    for item in &record.items {
        let Some(at) = location_of(&item.from) else {
            continue;
        };
        let new = item.new?;
        items.push((at, new));
    }
    (!items.is_empty()).then_some(items.into_iter())
}

/// The old modes of one record (R-137).
fn mode_changes(record: &JournalRecord) -> Vec<ModeChange> {
    old_metadata(record)
        .map(|(at, old)| ModeChange { at, old: old.mode })
        .collect()
}

/// The old owners and groups of one record (R-137).
fn owner_changes(record: &JournalRecord) -> Vec<OwnerChange> {
    old_metadata(record)
        .map(|(at, old)| OwnerChange {
            at,
            uid: old.uid,
            gid: old.gid,
        })
        .collect()
}

/// The old access and modification times of one record (R-137).
fn times_changes(record: &JournalRecord) -> Vec<TimesChange> {
    old_metadata(record)
        .map(|(at, old)| TimesChange {
            at,
            atime_ns: old.atime_ns,
            mtime_ns: old.mtime_ns,
        })
        .collect()
}

/// The new modes of one record (R-137).
///
/// A record without a new value for one local item gives `None`.
fn redo_mode_changes(record: &JournalRecord) -> Option<Vec<ModeChange>> {
    new_metadata(record).map(|items| {
        items
            .map(|(at, new)| ModeChange { at, old: new.mode })
            .collect()
    })
}

/// The new owners and groups of one record (R-137).
///
/// A record without a new value for one local item gives `None`.
fn redo_owner_changes(record: &JournalRecord) -> Option<Vec<OwnerChange>> {
    new_metadata(record).map(|items| {
        items
            .map(|(at, new)| OwnerChange {
                at,
                uid: new.uid,
                gid: new.gid,
            })
            .collect()
    })
}

/// The new access and modification times of one record (R-137).
///
/// A record without a new value for one local item gives `None`.
fn redo_times_changes(record: &JournalRecord) -> Option<Vec<TimesChange>> {
    new_metadata(record).map(|items| {
        items
            .map(|(at, new)| TimesChange {
                at,
                atime_ns: new.atime_ns,
                mtime_ns: new.mtime_ns,
            })
            .collect()
    })
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::Duration;

    use bower_fs::{Local, Storage};

    use crate::task::{Priority, TaskEngine, TaskState};

    use super::*;

    /// One local journal path.
    fn wire(path: &str) -> WireLocation {
        WireLocation {
            scheme: SchemeTag::Local,
            container: None,
            path: path.as_bytes().to_vec(),
        }
    }

    /// One local item with no fingerprint.
    fn plain_item(from: &str, to: Option<&str>) -> JournalItem {
        JournalItem {
            from: wire(from),
            to: to.map(wire),
            backup: None,
            size: 0,
            mtime_ns: 0,
            inode: 0,
            old: None,
            new: None,
        }
    }

    /// One local item with the fingerprint of `entry`.
    fn fingerprinted_item(from: &str, to: Option<&str>, entry: &Entry) -> JournalItem {
        JournalItem {
            from: wire(from),
            to: to.map(wire),
            backup: None,
            size: entry.size,
            mtime_ns: mtime_ns(entry),
            inode: 0,
            old: None,
            new: None,
        }
    }

    /// One item with the fingerprint of the file at `to`.
    fn moved_item(from: &str, to: &str) -> JournalItem {
        let entry = Local::new()
            .stat(&Location::new_local(to))
            .expect("the stat of the target");
        fingerprinted_item(from, Some(to), &entry)
    }

    /// One done record with the given kind and items.
    fn record(id: u64, kind: JournalKind, items: Vec<JournalItem>) -> JournalRecord {
        JournalRecord {
            id,
            at: 1_709_210_096,
            kind,
            state: JournalState::Done,
            elevated: false,
            partial: false,
            items,
        }
    }

    /// One state over the given records.
    fn state_of(records: Vec<JournalRecord>, redos: Vec<u64>) -> UndoState {
        UndoState { records, redos }
    }

    /// One temp file with the given bytes, and its path text.
    fn temp_file(dir: &std::path::Path, name: &str, bytes: &[u8]) -> String {
        let path = dir.join(name);
        Local::new()
            .write(&Location::new_local(&path), bytes)
            .expect("the test file");
        path.to_string_lossy().into_owned()
    }

    /// One temp file with a plain journal item and the stat of the file.
    fn item_with_stat(dir: &std::path::Path, name: &str) -> (String, JournalItem, Entry) {
        let at = temp_file(dir, name, b"the bytes");
        let item = plain_item(&at, None);
        let entry = Local::new()
            .stat(&Location::new_local(&at))
            .expect("the stat");
        (at, item, entry)
    }

    #[test]
    fn undo_state_record_clears_the_redos() {
        let dir = tempfile::tempdir().expect("the test directory");
        let home = Some(dir.path().to_path_buf());
        let mut journal = Journal::load(home.clone()).expect("the journal");
        let mut state = UndoState::load(home).expect("the state");
        assert!(state.records.is_empty());
        assert!(state.redos.is_empty());

        let first = state
            .record(
                &mut journal,
                NewRecord::done(
                    JournalKind::Move,
                    vec![plain_item("/tmp/a", Some("/tmp/b"))],
                ),
            )
            .expect("the first record");
        state
            .mark_undone(&mut journal, first)
            .expect("the undo state");
        assert_eq!(state.redos, vec![first]);
        assert_eq!(state.records[0].state, JournalState::Undone);

        let second = state
            .record(
                &mut journal,
                NewRecord::done(
                    JournalKind::Copy,
                    vec![plain_item("/tmp/c", Some("/tmp/d"))],
                ),
            )
            .expect("the second record");
        assert!(state.redos.is_empty());
        assert_eq!(state.records.len(), 2);
        assert_eq!(state.records[1].id, second);
    }

    #[test]
    fn undo_state_load_with_limits_keeps_the_last_records() {
        let dir = tempfile::tempdir().expect("the test directory");
        let home = Some(dir.path().to_path_buf());
        let mut journal = Journal::load(home.clone()).expect("the journal");
        for index in 0..5 {
            journal
                .append(NewRecord::done(
                    JournalKind::Move,
                    vec![plain_item(&format!("/tmp/{index}"), None)],
                ))
                .expect("the record");
        }
        drop(journal);

        let state = UndoState::load_with_limits(home, 2, 30).expect("the state");
        assert_eq!(state.records.len(), 2);
        assert_eq!(state.records[0].id, 4);
        assert_eq!(state.records[1].id, 5);
    }

    #[test]
    fn undo_state_load_keeps_an_undone_record() {
        let dir = tempfile::tempdir().expect("the test directory");
        let home = Some(dir.path().to_path_buf());
        let mut journal = Journal::load(home.clone()).expect("the journal");
        let id = journal
            .append(NewRecord::done(
                JournalKind::Move,
                vec![plain_item("/tmp/a", Some("/tmp/b"))],
            ))
            .expect("the record");
        journal
            .set_state(id, JournalState::Undone)
            .expect("the state change");
        drop(journal);

        let state = UndoState::load(home).expect("the state");
        assert_eq!(state.records.len(), 1);
        assert_eq!(state.records[0].state, JournalState::Undone);
        assert_eq!(state.redos, vec![id]);
    }

    #[test]
    fn undo_state_marks_a_record_done_again() {
        let dir = tempfile::tempdir().expect("the test directory");
        let home = Some(dir.path().to_path_buf());
        let mut journal = Journal::load(home.clone()).expect("the journal");
        let mut state = UndoState::load(home).expect("the state");
        let id = state
            .record(
                &mut journal,
                NewRecord::done(
                    JournalKind::Move,
                    vec![plain_item("/tmp/a", Some("/tmp/b"))],
                ),
            )
            .expect("the record");
        state.mark_undone(&mut journal, id).expect("the undo state");
        state.mark_done(&mut journal, id).expect("the redo state");
        assert_eq!(state.records[0].state, JournalState::Done);
        assert!(state.redos.is_empty());
    }

    #[test]
    fn undo_history_rows_limit_the_list() {
        let records = vec![
            record(
                1,
                JournalKind::Move,
                vec![plain_item("/tmp/a", Some("/tmp/b"))],
            ),
            record(2, JournalKind::Trash, vec![plain_item("/tmp/c", None)]),
            record(3, JournalKind::SetMode, vec![plain_item("/tmp/d", None)]),
        ];
        let state = state_of(records, Vec::new());
        let rows = state.history_rows(2);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].id, 3);
        assert_eq!(rows[0].kind, JournalKind::SetMode);
        assert_eq!(rows[0].path, "/tmp/d");
        assert_eq!(rows[0].time, "2024-02-29 12:34");
        assert_eq!(rows[0].state, JournalState::Done);
        assert_eq!(rows[1].id, 2);
        assert_eq!(rows[1].path, "/tmp/c");
    }

    #[test]
    fn undo_last_of_an_empty_journal_is_none() {
        let state = UndoState::default();
        assert!(undo_last(&state, &Local::new()).is_none());
        assert!(redo_last(&state, &Local::new()).is_none());
    }

    #[test]
    fn undo_last_moves_the_target_back() {
        let dir = tempfile::tempdir().expect("the test directory");
        let from = dir.path().join("a.txt").to_string_lossy().into_owned();
        let to = temp_file(dir.path(), "b.txt", b"the bytes");
        let state = state_of(
            vec![record(1, JournalKind::Move, vec![moved_item(&from, &to)])],
            Vec::new(),
        );

        let step = undo_last(&state, &Local::new()).expect("one step");
        assert_eq!(step.id, 1);
        let UndoAction::Plan(plan) = step.action else {
            panic!("the undo holds no plan");
        };
        assert_eq!(plan.kind, PlanKind::Move);
        assert_eq!(plan.items.len(), 1);
        assert_eq!(plan.items[0].from, Location::new_local(&to));
        assert_eq!(plan.items[0].to, Location::new_local(&from));
        assert_eq!(plan.items[0].policy, ConflictPolicy::Replace);
    }

    #[test]
    fn undo_last_refuses_a_changed_path() {
        let dir = tempfile::tempdir().expect("the test directory");
        let from = dir.path().join("a.txt").to_string_lossy().into_owned();
        let to = temp_file(dir.path(), "b.txt", b"the bytes");
        let mut item = moved_item(&from, &to);
        item.size += 1;
        let state = state_of(vec![record(1, JournalKind::Move, vec![item])], Vec::new());

        let step = undo_last(&state, &Local::new()).expect("one step");
        let UndoAction::Refused { reason } = step.action else {
            panic!("the undo is no refusal");
        };
        assert!(reason.contains("changed after the operation"));
    }

    #[test]
    fn undo_last_of_a_trash_record_restores_the_items() {
        let state = state_of(
            vec![record(
                1,
                JournalKind::Trash,
                vec![plain_item("/tmp/gone.txt", None)],
            )],
            Vec::new(),
        );
        let step = undo_last(&state, &Local::new()).expect("one step");
        assert_eq!(
            step.action,
            UndoAction::RestoreTrash {
                items: vec![Location::new_local("/tmp/gone.txt")],
            }
        );
    }

    #[test]
    fn undo_last_of_a_copy_deletes_the_target() {
        let dir = tempfile::tempdir().expect("the test directory");
        let from = dir.path().join("a.txt").to_string_lossy().into_owned();
        let to = temp_file(dir.path(), "b.txt", b"the bytes");
        let state = state_of(
            vec![record(1, JournalKind::Copy, vec![moved_item(&from, &to)])],
            Vec::new(),
        );

        let step = undo_last(&state, &Local::new()).expect("one step");
        let UndoAction::Plan(plan) = step.action else {
            panic!("the undo holds no plan");
        };
        assert_eq!(plan.kind, PlanKind::Delete);
        assert_eq!(plan.items[0].from, Location::new_local(&to));
    }

    #[test]
    fn undo_of_a_multi_source_compress_removes_the_archive_one_time() {
        let dir = tempfile::tempdir().expect("the test directory");
        let first = temp_file(dir.path(), "one.txt", b"one");
        let second = temp_file(dir.path(), "two.txt", b"two");
        let archive = temp_file(dir.path(), "bundle.zip", b"the archive bytes");
        let entry = Local::new()
            .stat(&Location::new_local(&archive))
            .expect("the archive stat");
        let items = vec![
            fingerprinted_item(&first, Some(&archive), &entry),
            fingerprinted_item(&second, Some(&archive), &entry),
        ];
        let state = state_of(vec![record(1, JournalKind::Compress, items)], Vec::new());

        let step = undo_last(&state, &Local::new()).expect("one step");
        let UndoAction::Plan(plan) = step.action else {
            panic!("the undo holds no plan");
        };
        assert_eq!(plan.kind, PlanKind::Delete);
        assert_eq!(plan.items.len(), 1);
        assert_eq!(plan.items[0].from, Location::new_local(&archive));
    }

    /// One replace copy and the paths in its journal record.
    struct ReplaceFixture {
        engine: TaskEngine,
        storage: Arc<dyn Storage>,
        from: Location,
        to: Location,
        backup: Location,
        records: Vec<JournalRecord>,
        _dir: tempfile::TempDir,
        _home: tempfile::TempDir,
    }

    /// Copy `new` over `old` through the task engine and check the backup.
    fn replace_fixture() -> ReplaceFixture {
        let dir = tempfile::tempdir().expect("the test directory");
        let home = tempfile::tempdir().expect("the state home");
        let storage: Arc<dyn Storage> = Arc::new(Local::new());
        let journal = Journal::load(Some(home.path().to_path_buf())).expect("the journal");
        let engine = TaskEngine::new(1, Arc::clone(&storage)).attach_journal(journal);
        let from = Location::new_local(dir.path().join("source.txt"));
        let to = Location::new_local(dir.path().join("target.txt"));
        storage.write(&from, b"new").expect("write the source");
        storage.write(&to, b"old").expect("write the target");

        let copy = Plan {
            kind: PlanKind::Copy,
            items: vec![PlanItem {
                from: from.clone(),
                to: to.clone(),
                policy: ConflictPolicy::Replace,
            }],
            total_bytes: None,
        };
        let id = engine.submit(copy, Priority::User);
        let view = engine
            .wait(id, Duration::from_secs(30))
            .expect("the copy ends");
        assert_eq!(view.state, TaskState::Done);
        let records = engine.journal_records().expect("the journal records");
        let backup_wire = records[0].items[0]
            .backup
            .clone()
            .expect("the record holds a backup path");
        let backup = location_of(&backup_wire).expect("the local backup path");
        assert_eq!(
            storage.read_prefix(&backup, 64).expect("the backup bytes"),
            b"old"
        );
        ReplaceFixture {
            engine,
            storage,
            from,
            to,
            backup,
            records,
            _dir: dir,
            _home: home,
        }
    }

    /// Wait for one plan task and check that it ends `Done`.
    fn wait_plan(engine: &TaskEngine, plan: Plan, label: &str) {
        let id = engine.submit_step(plan, Priority::User);
        let view = engine.wait(id, Duration::from_secs(30)).expect(label);
        assert_eq!(view.state, TaskState::Done);
    }

    /// Read the bytes at `at` and assert that they equal `expected`.
    fn assert_bytes(storage: &dyn Storage, at: &Location, expected: &[u8], label: &str) {
        assert_eq!(
            storage.read_prefix(at, 64).expect(label),
            expected,
            "{}",
            label
        );
    }

    #[test]
    fn undo_replace_restores_the_old_bytes_and_redo_makes_a_new_backup() {
        let fixture = replace_fixture();
        let storage = &*fixture.storage;
        let mut state = UndoState {
            records: fixture.records,
            redos: Vec::new(),
        };
        let step = undo_last(&state, storage).expect("one undo step");
        let UndoAction::Plan(plan) = step.action else {
            panic!("the undo holds no plan");
        };
        assert_eq!(plan.kind, PlanKind::Move, "the undo moves the backup back");
        wait_plan(&fixture.engine, plan, "the undo task ends");
        assert_bytes(storage, &fixture.to, b"old", "the old bytes return");
        assert!(
            storage.stat(&fixture.backup).is_err(),
            "the backup left its path"
        );

        fixture
            .engine
            .with_journal(|journal| state.mark_undone(journal, step.id))
            .expect("the engine holds a journal")
            .expect("the undo state change");
        let redo = redo_last(&state, storage).expect("one redo step");
        let UndoAction::Plan(plan) = redo.action else {
            panic!("the redo holds no plan");
        };
        assert_eq!(plan.kind, PlanKind::Copy);
        wait_plan(&fixture.engine, plan, "the redo task ends");
        assert_bytes(
            storage,
            &fixture.to,
            b"new",
            "the redo writes the new bytes",
        );
        assert_bytes(
            storage,
            &fixture.backup,
            b"old",
            "the redo makes a new backup",
        );
        assert_bytes(storage, &fixture.from, b"new", "the source stays");
    }

    #[test]
    fn undo_last_of_a_set_mode_writes_the_old_mode() {
        let dir = tempfile::tempdir().expect("the test directory");
        let (at, mut item, entry) = item_with_stat(dir.path(), "a.txt");
        item.size = entry.size;
        item.mtime_ns = mtime_ns(&entry);
        item.old = Some(OldMeta {
            mode: 0o640,
            uid: 1000,
            gid: 1000,
            atime_ns: 5,
            mtime_ns: 6,
        });
        let state = state_of(
            vec![record(1, JournalKind::SetMode, vec![item])],
            Vec::new(),
        );

        let step = undo_last(&state, &Local::new()).expect("one step");
        assert_eq!(
            step.action,
            UndoAction::SetMode {
                items: vec![ModeChange {
                    at: Location::new_local(&at),
                    old: 0o640,
                }],
            }
        );
    }

    #[test]
    fn undo_last_of_a_set_time_ignores_a_changed_time() {
        let dir = tempfile::tempdir().expect("the test directory");
        let (_at, mut item, entry) = item_with_stat(dir.path(), "a.txt");
        item.size = entry.size;
        item.mtime_ns = 1;
        item.old = Some(OldMeta {
            mode: 0o644,
            uid: 1000,
            gid: 1000,
            atime_ns: 5,
            mtime_ns: 6,
        });
        let state = state_of(
            vec![record(1, JournalKind::SetTimes, vec![item])],
            Vec::new(),
        );

        let step = undo_last(&state, &Local::new()).expect("one step");
        let UndoAction::SetTimes { items } = step.action else {
            panic!("the undo holds no time change");
        };
        assert_eq!(items[0].atime_ns, 5);
        assert_eq!(items[0].mtime_ns, 6);
    }

    #[test]
    fn undo_redo_last_applies_the_undone_move() {
        let dir = tempfile::tempdir().expect("the test directory");
        let from = temp_file(dir.path(), "a.txt", b"the bytes");
        let to = dir.path().join("b.txt").to_string_lossy().into_owned();
        let mut done = record(1, JournalKind::Move, vec![plain_item(&from, Some(&to))]);
        done.state = JournalState::Undone;
        let state = state_of(vec![done], vec![1]);

        let step = redo_last(&state, &Local::new()).expect("one step");
        assert_eq!(step.id, 1);
        let UndoAction::Plan(plan) = step.action else {
            panic!("the redo holds no plan");
        };
        assert_eq!(plan.kind, PlanKind::Move);
        assert_eq!(plan.items[0].from, Location::new_local(&from));
        assert_eq!(plan.items[0].to, Location::new_local(&to));
    }

    #[test]
    fn undo_redo_last_refuses_a_gone_source() {
        let dir = tempfile::tempdir().expect("the test directory");
        let from = dir.path().join("a.txt").to_string_lossy().into_owned();
        let to = dir.path().join("b.txt").to_string_lossy().into_owned();
        let mut done = record(1, JournalKind::Move, vec![plain_item(&from, Some(&to))]);
        done.state = JournalState::Undone;
        let state = state_of(vec![done], vec![1]);

        let step = redo_last(&state, &Local::new()).expect("one step");
        let UndoAction::Refused { reason } = step.action else {
            panic!("the redo is no refusal");
        };
        assert!(reason.contains("is gone"));
    }
}
