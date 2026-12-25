//! Chmod, chown, touch, and metadata parsers.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use bower_fs::Storage;
use bower_fs::undo::{JournalItem, JournalKind, NewRecord, OldMeta};
use bower_shared::{BowerError, Entry, ErrorKind, Location};
use nix::unistd::{Gid, Group as UnixGroup, Uid, User};

use crate::register::item_list;
use crate::task::{TaskEngine, mtime_ns, wire_of};
use crate::{CmdCtx, Command, CommandId, Group, Outcome};

use super::common::*;
use super::nav_cmds::{ELEVATION_DISABLED, elevated_from_config};

/// The accepted forms of a chmod value (R-113, D-92).
pub(crate) const MODE_FORMS: &str = "the mode is not octal or symbolic (use 755 or u+x,go-w)";

/// The accepted forms of a chown value (R-113, D-92).
pub(crate) const OWNER_FORMS: &str = "the owner is not user:group, user, or :group";

/// The accepted form of a remote chown value (R-12, D-10).
pub(crate) const REMOTE_OWNER_FORMS: &str =
    "the remote owner is not numeric number:number (use 1000:1000)";

/// The accepted forms of a touch value (R-113).
const TIME_FORMS: &str = "the time is not now or a date (use now or 2024-02-29 12:34)";

/// Parse one chmod value against the current mode (R-113, D-92).
///
/// A text of octal digits sets the mode and keeps no other bit. A symbolic
/// text holds clauses of who, operator, and permission bits. A clause without
/// who changes all classes. The result is `None` for a bad value.
pub fn parse_mode(text: &str, current: u32) -> Option<u32> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    if text.bytes().all(|byte| byte.is_ascii_digit()) {
        return parse_octal_mode(text);
    }
    let mut out = current & 0o7777;
    for clause in text.split(',') {
        out = apply_mode_clause(out, clause.trim())?;
    }
    Some(out)
}

/// Parse one octal mode value (R-113, D-92).
fn parse_octal_mode(text: &str) -> Option<u32> {
    if text.len() > 4 {
        return None;
    }
    let mode = u32::from_str_radix(text, 8).ok()?;
    (mode <= 0o7777).then_some(mode)
}

/// Apply one symbolic mode clause to the current mode (R-113, D-92).
fn apply_mode_clause(current: u32, clause: &str) -> Option<u32> {
    if clause.is_empty() {
        return None;
    }
    let (operator, shifts, perms) = parse_mode_clause(clause)?;
    let (target_mask, set_bits) = mode_bits(&shifts, perms);
    match operator {
        b'+' => Some(current | set_bits),
        b'-' => Some(current & !set_bits),
        b'=' => Some((current & !target_mask) | set_bits),
        _ => None,
    }
}

/// Parse one symbolic mode clause into its parts (R-113, D-92).
fn parse_mode_clause(clause: &str) -> Option<(u8, Vec<u32>, u32)> {
    let bytes = clause.as_bytes();
    let mut index = 0usize;
    let shifts = parse_mode_shifts(bytes, &mut index);
    let operator = *bytes.get(index)?;
    if !matches!(operator, b'+' | b'-' | b'=') {
        return None;
    }
    index += 1;
    let (has_perm, perms) = parse_mode_perms(bytes, &mut index)?;
    if !has_perm && operator != b'=' {
        return None;
    }
    Some((operator, shifts, perms))
}

/// Parse the who classes of one symbolic mode clause (R-113, D-92).
fn parse_mode_shifts(bytes: &[u8], index: &mut usize) -> Vec<u32> {
    let mut shifts: Vec<u32> = Vec::new();
    while *index < bytes.len() {
        match bytes[*index] {
            b'u' => shifts.push(6),
            b'g' => shifts.push(3),
            b'o' => shifts.push(0),
            b'a' => {
                shifts.extend([6, 3, 0]);
            }
            _ => break,
        }
        *index += 1;
    }
    if shifts.is_empty() {
        shifts.extend([6, 3, 0]);
    }
    shifts
}

/// Parse the permission bits of one symbolic mode clause (R-113, D-92).
fn parse_mode_perms(bytes: &[u8], index: &mut usize) -> Option<(bool, u32)> {
    let mut perms = 0u32;
    let mut has_perm = false;
    while *index < bytes.len() {
        match bytes[*index] {
            b'r' => perms |= 0o4,
            b'w' => perms |= 0o2,
            b'x' => perms |= 0o1,
            _ => return None,
        }
        has_perm = true;
        *index += 1;
    }
    Some((has_perm, perms))
}

/// The target mask and set bits of one mode clause (R-113, D-92).
fn mode_bits(shifts: &[u32], perms: u32) -> (u32, u32) {
    let mut target_mask = 0u32;
    let mut set_bits = 0u32;
    for shift in shifts {
        target_mask |= 0o7 << shift;
        set_bits |= perms << shift;
    }
    (target_mask, set_bits)
}

/// Resolve one user name or numeric id with nix (R-113).
fn resolve_user(text: &str) -> Option<Uid> {
    if let Ok(Some(user)) = User::from_name(text) {
        return Some(user.uid);
    }
    text.parse::<u32>().ok().map(Uid::from_raw)
}

/// Resolve one group name or numeric id with nix (R-113).
fn resolve_group(text: &str) -> Option<Gid> {
    if let Ok(Some(group)) = UnixGroup::from_name(text) {
        return Some(group.gid);
    }
    text.parse::<u32>().ok().map(Gid::from_raw)
}

/// Parse one chown value into a user and a group (R-113, D-92).
///
/// The value is `user:group`, `user`, or `:group`. A missing side keeps the
/// old value. A bad value gives `None`.
pub fn parse_owner_spec(text: &str) -> Option<(Option<Uid>, Option<Gid>)> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    let (user_text, group_text) = match text.split_once(':') {
        Some((user, group)) => {
            if group.contains(':') {
                return None;
            }
            (Some(user), Some(group))
        }
        None => (Some(text), None),
    };
    let uid = match user_text {
        Some("") | None => None,
        Some(name) => Some(resolve_user(name)?),
    };
    let gid = match group_text {
        Some("") | None => None,
        Some(name) => Some(resolve_group(name)?),
    };
    if uid.is_none() && gid.is_none() {
        return None;
    }
    Some((uid, gid))
}

/// Parse one remote chown value into a numeric user and group (R-12, D-10).
///
/// The value must be exactly `number:number`. A name or a partial value
/// gives `None`.
pub fn parse_remote_owner_spec(text: &str) -> Option<(Uid, Gid)> {
    let text = text.trim();
    let (user, group) = text.split_once(':')?;
    if user.is_empty() || group.is_empty() || group.contains(':') {
        return None;
    }
    let uid = parse_numeric_id(user)?;
    let gid = parse_numeric_id(group)?;
    Some((Uid::from_raw(uid), Gid::from_raw(gid)))
}

/// Parse one decimal numeric account id (R-12, D-10).
fn parse_numeric_id(text: &str) -> Option<u32> {
    if !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    text.parse::<u32>().ok()
}

/// Parse one touch value (R-113).
///
/// The value is `now` or a UTC date text `YYYY-MM-DD` with an optional time
/// `HH:MM` or `HH:MM:SS`. A bad value gives `None`.
pub fn parse_touch_time(text: &str, now: SystemTime) -> Option<SystemTime> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    if text.eq_ignore_ascii_case("now") {
        return Some(now);
    }
    let (date, clock) = split_touch_text(text);
    let (year, month, day) = parse_touch_date(date)?;
    let (hour, minute, second) = parse_touch_clock(clock)?;
    if !(0..24).contains(&hour) || !(0..60).contains(&minute) || !(0..60).contains(&second) {
        return None;
    }
    let days = days_from_civil(year, month, day)?;
    let seconds = days
        .checked_mul(86_400)?
        .checked_add(hour * 3600 + minute * 60 + second)?;
    Some(unix_time(seconds))
}

/// Split one touch text into its date and optional clock (R-113).
fn split_touch_text(text: &str) -> (&str, Option<&str>) {
    match text.split_once('T').or_else(|| text.split_once(' ')) {
        Some((date, clock)) => (date, Some(clock)),
        None => (text, None),
    }
}

/// Parse one touch date into its parts (R-113).
fn parse_touch_date(date: &str) -> Option<(i64, i64, i64)> {
    let mut date_parts = date.split('-');
    let year: i64 = date_parts.next()?.parse().ok()?;
    let month: i64 = date_parts.next()?.parse().ok()?;
    let day: i64 = date_parts.next()?.parse().ok()?;
    if date_parts.next().is_some() {
        return None;
    }
    Some((year, month, day))
}

/// Parse one optional touch clock into its parts (R-113).
fn parse_touch_clock(clock: Option<&str>) -> Option<(i64, i64, i64)> {
    let Some(clock) = clock else {
        return Some((0, 0, 0));
    };
    let mut parts = clock.split(':');
    let hour: i64 = parts.next()?.parse().ok()?;
    let minute: i64 = parts.next()?.parse().ok()?;
    let second: i64 = match parts.next() {
        Some(text) => text.parse().ok()?,
        None => 0,
    };
    if parts.next().is_some() {
        return None;
    }
    Some((hour, minute, second))
}

/// The system time of one signed Unix time in seconds (R-113).
fn unix_time(seconds: i64) -> SystemTime {
    if seconds >= 0 {
        SystemTime::UNIX_EPOCH + Duration::from_secs(seconds as u64)
    } else {
        SystemTime::UNIX_EPOCH - Duration::from_secs(seconds.unsigned_abs())
    }
}

/// The days from 1970-01-01 to one civil date (R-113).
fn days_from_civil(year: i64, month: i64, day: i64) -> Option<i64> {
    if !(1..=12).contains(&month) {
        return None;
    }
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let days_in_month = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return None,
    };
    if !(1..=days_in_month).contains(&day) {
        return None;
    }
    let adjusted = if month <= 2 { year - 1 } else { year };
    let era = if adjusted >= 0 {
        adjusted
    } else {
        adjusted - 399
    } / 400;
    let year_of_era = adjusted - era * 400;
    let month_of_year = (month + 9) % 12;
    let day_of_year = (153 * month_of_year + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    Some(era * 146_097 + day_of_era - 719_468)
}

/// The nanoseconds of one time since the Unix epoch (R-137).
fn time_ns(at: SystemTime) -> i128 {
    match at.duration_since(SystemTime::UNIX_EPOCH) {
        Ok(since) => since.as_nanos() as i128,
        Err(error) => -(error.duration().as_nanos() as i128),
    }
}

/// The access time of one entry in nanoseconds since the Unix epoch (R-137).
///
/// The call keeps the modified time when the entry holds no access time.
pub(super) fn atime_ns(entry: &Entry) -> i128 {
    match entry.atime {
        Some(at) => time_ns(at),
        None => mtime_ns(entry),
    }
}

/// The metadata of one entry as the journal keeps it (R-137, D-115).
fn meta_of(entry: &Entry) -> OldMeta {
    OldMeta {
        mode: entry.perms.map(|perms| perms.mode).unwrap_or(0),
        uid: entry.uid,
        gid: entry.gid,
        atime_ns: atime_ns(entry),
        mtime_ns: mtime_ns(entry),
    }
}

/// The journal item of one metadata change (R-137, D-115).
///
/// `entry` gives the old metadata. `new` gives the metadata that the
/// operation writes.
fn metadata_item(at: &Location, entry: &Entry, new: OldMeta) -> Option<JournalItem> {
    let from = wire_of(at)?;
    let old = meta_of(entry);
    Some(JournalItem {
        from,
        to: None,
        backup: None,
        size: entry.size,
        mtime_ns: old.mtime_ns,
        inode: 0,
        old: Some(old),
        new: Some(new),
    })
}

/// The journal target of one metadata change (R-137, D-115).
#[derive(Clone, Copy)]
struct JournalAppend<'a> {
    tasks: &'a TaskEngine,
    kind: JournalKind,
    elevated: bool,
}

/// Append one metadata journal record (R-137, D-115).
///
/// The call runs on a worker, so the UI thread writes no journal file. A
/// missing journal leaves the write in place with no record.
fn append_metadata(
    append: JournalAppend<'_>,
    items: Vec<JournalItem>,
    partial: bool,
) -> bower_shared::Result<()> {
    if items.is_empty() {
        return Ok(());
    }
    let new = NewRecord {
        kind: append.kind,
        state: bower_fs::undo::JournalState::Done,
        elevated: append.elevated,
        partial,
        items,
    };
    match append.tasks.with_journal(|journal| journal.append(new)) {
        Some(result) => result.map(|_| ()),
        None => Ok(()),
    }
}

/// Apply planned metadata writes in order and append the journal record
/// (R-137, D-115).
fn apply_metadata_items(
    planned: &[(Location, Entry, OldMeta)],
    append: JournalAppend<'_>,
    mut write: impl FnMut(&Location, &OldMeta) -> bower_shared::Result<()>,
) -> bower_shared::Result<()> {
    let mut recorded = Vec::new();
    for (at, entry, new) in planned {
        if let Err(error) = write(at, new) {
            append_metadata(append, recorded, true)?;
            return Err(error);
        }
        if let Some(item) = metadata_item(at, entry, *new) {
            recorded.push(item);
        }
    }
    append_metadata(append, recorded, false)?;
    Ok(())
}

#[derive(Clone, Copy, Debug, Default)]
/// Change the mode of the item list (R-113, D-92).
///
/// The default chord `,p` lives in `keymap.toml` and in design section 9.1.
pub struct FileChmod;

impl Command for FileChmod {
    command_meta!("file:chmod", "Change mode", Group::File, &[",p"]);

    /// An archive rejects every write (R-122, R-132).
    fn archive_ok(&self) -> bool {
        false
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        guarded(cx, change_mode)
    }
}

/// The storage of one metadata command (R-139, R-6).
///
/// A root-mode pane stats and writes through the elevated storage, so it can
/// act on an entry that the user cannot reach. A normal pane uses the user
/// storage. A root-mode pane rejects when the config disables elevation.
fn metadata_storage(cx: &CmdCtx) -> std::result::Result<Arc<dyn Storage>, Outcome> {
    if root_mode_pane(cx.state) {
        if !cx.state.config.elevation_enabled {
            return Err(Outcome::rejected(ELEVATION_DISABLED));
        }
        Ok(Arc::new(elevated_from_config(&cx.state.config)))
    } else {
        Ok(Arc::clone(cx.storage))
    }
}

/// Apply one chmod value to the item list (R-113).
fn change_mode(cx: &mut CmdCtx) -> Outcome {
    let sources = item_list(cx.state);
    if sources.is_empty() {
        return Outcome::rejected("the pane holds no entry to act on");
    }
    let value = match cx.ask("Mode", "") {
        Ok(value) => value,
        Err(need) => return need,
    };
    let text = value.trim().to_string();
    if parse_mode(&text, 0).is_none() {
        return Outcome::rejected(MODE_FORMS);
    }
    let storage = match metadata_storage(cx) {
        Ok(storage) => storage,
        Err(outcome) => return outcome,
    };
    let elevated = root_mode_pane(cx.state);
    let tasks = cx.tasks.clone();
    write_metadata(cx, "file:chmod", move || {
        let mut planned = Vec::with_capacity(sources.len());
        for at in &sources {
            let entry = storage.stat(at)?;
            let current = entry.perms.map(|perms| perms.mode).unwrap_or(0);
            let Some(mode) = parse_mode(&text, current) else {
                return Err(BowerError::new(ErrorKind::Parse, MODE_FORMS));
            };
            let new = OldMeta {
                mode,
                ..meta_of(&entry)
            };
            planned.push((at.clone(), entry, new));
        }
        let append = JournalAppend {
            tasks: &tasks,
            kind: JournalKind::SetMode,
            elevated,
        };
        apply_metadata_items(&planned, append, |at, new| storage.set_perms(at, new.mode))?;
        Ok("the mode changes".to_string())
    });
    Outcome::Handled
}

#[derive(Clone, Copy, Debug, Default)]
/// Change the owner and group of the item list (R-113, D-92).
///
/// The default chord `,o` lives in `keymap.toml` and in design section 9.1.
pub struct FileChown;

impl Command for FileChown {
    command_meta!("file:chown", "Change owner", Group::File, &[",o"]);

    /// An archive rejects every write (R-122, R-132).
    fn archive_ok(&self) -> bool {
        false
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        guarded(cx, change_owner)
    }
}

/// Apply one chown value to the item list (R-113).
fn change_owner(cx: &mut CmdCtx) -> Outcome {
    let sources = item_list(cx.state);
    if sources.is_empty() {
        return Outcome::rejected("the pane holds no entry to act on");
    }
    let value = match cx.ask("Owner", "") {
        Ok(value) => value,
        Err(need) => return need,
    };
    let (uid, gid) = if sources.iter().any(is_remote_scheme) {
        match parse_remote_owner_spec(&value) {
            Some((uid, gid)) => (Some(uid.as_raw()), Some(gid.as_raw())),
            None => return Outcome::rejected(REMOTE_OWNER_FORMS),
        }
    } else {
        match parse_owner_spec(&value) {
            Some((uid, gid)) => (uid.map(|id| id.as_raw()), gid.map(|id| id.as_raw())),
            None => return Outcome::rejected(OWNER_FORMS),
        }
    };
    let storage = match metadata_storage(cx) {
        Ok(storage) => storage,
        Err(outcome) => return outcome,
    };
    let elevated = root_mode_pane(cx.state);
    let tasks = cx.tasks.clone();
    write_metadata(cx, "file:chown", move || {
        let mut planned = Vec::with_capacity(sources.len());
        for at in &sources {
            let entry = storage.stat(at)?;
            let new = OldMeta {
                uid: uid.unwrap_or(entry.uid),
                gid: gid.unwrap_or(entry.gid),
                ..meta_of(&entry)
            };
            planned.push((at.clone(), entry, new));
        }
        let append = JournalAppend {
            tasks: &tasks,
            kind: JournalKind::SetOwner,
            elevated,
        };
        apply_metadata_items(&planned, append, |at, new| {
            storage.set_owner(at, new.uid, new.gid)
        })?;
        Ok("the owner changes".to_string())
    });
    Outcome::Handled
}

#[derive(Clone, Copy, Debug, Default)]
/// Set both times of the item list (R-113).
///
/// The default chord `,t` lives in `keymap.toml` and in design section 9.1.
pub struct FileTouch;

impl Command for FileTouch {
    command_meta!("file:touch", "Touch", Group::File, &[",t"]);

    /// An archive rejects every write (R-122, R-132).
    fn archive_ok(&self) -> bool {
        false
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        guarded(cx, touch_times)
    }
}

/// Apply one touch value to the item list (R-113).
fn touch_times(cx: &mut CmdCtx) -> Outcome {
    let sources = item_list(cx.state);
    if sources.is_empty() {
        return Outcome::rejected("the pane holds no entry to act on");
    }
    let value = match cx.ask("Time", "") {
        Ok(value) => value,
        Err(need) => return need,
    };
    let Some(when) = parse_touch_time(&value, SystemTime::now()) else {
        return Outcome::rejected(TIME_FORMS);
    };
    let when_ns = time_ns(when);
    let storage = match metadata_storage(cx) {
        Ok(storage) => storage,
        Err(outcome) => return outcome,
    };
    let elevated = root_mode_pane(cx.state);
    let tasks = cx.tasks.clone();
    write_metadata(cx, "file:touch", move || {
        let mut planned = Vec::with_capacity(sources.len());
        for at in &sources {
            let entry = storage.stat(at)?;
            let new = OldMeta {
                atime_ns: when_ns,
                mtime_ns: when_ns,
                ..meta_of(&entry)
            };
            planned.push((at.clone(), entry, new));
        }
        let append = JournalAppend {
            tasks: &tasks,
            kind: JournalKind::SetTimes,
            elevated,
        };
        apply_metadata_items(&planned, append, |at, _| {
            storage.set_times(at, Some(when), Some(when))
        })?;
        Ok("the times change".to_string())
    });
    Outcome::Handled
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::Arc;

    use bower_shared::{Listing, PaneId, Scheme, SshSession, TabId};

    use super::*;
    use crate::commands::test_support::TestRun;
    use crate::layout::{Pane, Tab};
    use crate::state::AppState;

    #[test]
    fn remote_owner_parse_accepts_only_a_numeric_pair() {
        let parsed = parse_remote_owner_spec("1000:1001").expect("the numeric pair parses");
        assert_eq!((parsed.0.as_raw(), parsed.1.as_raw()), (1000, 1001));
        let padded = parse_remote_owner_spec("  7:8  ").expect("the trimmed pair parses");
        assert_eq!((padded.0.as_raw(), padded.1.as_raw()), (7, 8));
        for bad in [
            "alice:staff",
            "alice:1001",
            "1000:staff",
            "1000",
            "1000:",
            ":1001",
            ":",
            "",
            "1000:1001:1002",
            "-1:2",
            "+1:2",
            "1:2.0",
            "1000 :1001",
            "99999999999:1001",
        ] {
            assert!(parse_remote_owner_spec(bad).is_none(), "{bad} rejects");
        }
    }

    #[test]
    fn remote_owner_chown_rejects_a_name_on_a_remote_pane() {
        let at = Location::from_parts(
            Scheme::Ssh {
                destination: "box".to_string(),
                session: SshSession(7),
            },
            PathBuf::from("/home/alice"),
        );
        let listing = Listing {
            at: at.clone(),
            entries: Arc::from([Entry::file("notes.txt")]),
            generation: 3,
            readable: true,
            truncated: false,
        };
        let state = AppState::new(Tab::new(TabId(1), Pane::new(PaneId(1), listing)));
        let mut run = TestRun::new(state);
        for name in ["alice:staff", "alice", ":staff"] {
            assert_eq!(
                run.with_answer(&FileChown, "Owner", name),
                Outcome::rejected(REMOTE_OWNER_FORMS),
                "{name} rejects on a remote pane"
            );
        }
        assert_eq!(
            run.with_answer(&FileChown, "Owner", "1000:1001"),
            Outcome::Handled
        );
    }

    #[test]
    fn remote_owner_chown_keeps_the_local_name_lookup() {
        let (uid, gid, user, group) = {
            let uid = nix::unistd::getuid();
            let gid = nix::unistd::getgid();
            let user = User::from_uid(uid)
                .expect("the user lookup")
                .expect("the current user");
            let group = UnixGroup::from_gid(gid)
                .expect("the group lookup")
                .expect("the current group");
            (uid, gid, user.name, group.name)
        };
        let pair = format!("{user}:{group}");
        let (parsed_uid, parsed_gid) = parse_owner_spec(&pair).expect("the pair parses");
        assert_eq!(parsed_uid.map(Uid::as_raw), Some(uid.as_raw()));
        assert_eq!(parsed_gid.map(Gid::as_raw), Some(gid.as_raw()));
    }
}
