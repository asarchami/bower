//! The plan builder and the conflict policy (design section 21, DR-9).
//!
//! A request becomes a `Plan`. The task engine runs the plan (design section
//! 3.5). This module reads the backend through the `Storage` seam and holds no
//! file system call of its own.

use std::ffi::{OsStr, OsString};
use std::path::Path;
use std::time::SystemTime;

use bower_fs::{Progress, Storage};
use bower_shared::{CancelToken, ErrorKind, Location, Result, Scheme, SshSession};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// The operation of one plan.
pub enum PlanKind {
    Copy,
    Move,
    Trash,
    Delete,
    Extract,
    Compress,
    /// Compute the SHA-256 digest of each item (R-117).
    Checksum,
    /// Compute the total size of each item (R-126).
    FolderSize,
    /// Restore the trash items named by the plan (R-115).
    RestoreTrash,
    /// Remove every trash item (R-115, R-130).
    EmptyTrash,
}

impl PlanKind {
    /// The short label of one plan kind, for a task row.
    pub fn label(self) -> &'static str {
        match self {
            PlanKind::Copy => "copy",
            PlanKind::Move => "move",
            PlanKind::Trash => "trash",
            PlanKind::Delete => "delete",
            PlanKind::Extract => "extract",
            PlanKind::Compress => "compress",
            PlanKind::Checksum => "checksum",
            PlanKind::FolderSize => "folder size",
            PlanKind::RestoreTrash => "restore trash",
            PlanKind::EmptyTrash => "empty trash",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// The answer to a conflict (R-27, DR-9).
///
/// The caller asks once for the whole plan. `Ask` marks the item and the
/// caller builds the plan again with one answer.
pub enum ConflictPolicy {
    Ask,
    Replace,
    KeepBoth,
    Skip,
}

#[derive(Clone, Debug, PartialEq, Eq)]
/// The structured question of one conflict (R-6, D-3).
pub struct ConflictPrompt {
    /// The source entry of the conflict.
    pub source: Location,
    /// The target entry that already exists.
    pub target: Location,
    /// The source size when the backend can read it.
    pub source_size: Option<u64>,
    /// The source modification time when the backend can read it.
    pub source_mtime: Option<SystemTime>,
    /// The target size when the backend can read it.
    pub target_size: Option<u64>,
    /// The target modification time when the backend can read it.
    pub target_mtime: Option<SystemTime>,
    /// The number of conflicts that remain in the plan.
    pub remaining: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// The answer to one conflict prompt (R-6, D-3).
pub struct ConflictChoice {
    /// The policy for the conflict.
    pub policy: ConflictPolicy,
    /// True when the policy applies to every remaining conflict.
    pub apply_all: bool,
}

#[derive(Clone, Debug, PartialEq)]
/// One step of a plan.
pub struct PlanItem {
    pub from: Location,
    pub to: Location,
    pub policy: ConflictPolicy,
}

impl PlanItem {
    /// True when either path of the item uses SSH (D-11).
    pub fn touches_ssh(&self) -> bool {
        matches!(&self.from.scheme, Scheme::Ssh { .. })
            || matches!(&self.to.scheme, Scheme::Ssh { .. })
    }
}

#[derive(Clone, Debug, PartialEq)]
/// One operation over a list of items (design section 3.5).
///
/// `total_bytes` stays `None` here. The task engine fills it from its stat
/// walk (W4-T4).
pub struct Plan {
    pub kind: PlanKind,
    pub items: Vec<PlanItem>,
    pub total_bytes: Option<u64>,
}

impl Plan {
    /// The number of plan items.
    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// True when the plan holds no item.
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Build the plan for the items that a denied task kept (R-102, D-111).
    ///
    /// The call keeps the original kind and the exact items. It reads no
    /// source, so a retry does not run an item that completed before.
    pub fn retry(kind: PlanKind, items: Vec<PlanItem>) -> Self {
        plan_with(kind, items)
    }

    /// The distinct SSH session ids that the plan paths use (R-5, D-13).
    pub fn ssh_sessions(&self) -> Vec<SshSession> {
        let mut sessions = Vec::new();
        for item in &self.items {
            for at in [&item.from, &item.to] {
                if let Scheme::Ssh { session, .. } = &at.scheme
                    && !sessions.contains(session)
                {
                    sessions.push(*session);
                }
            }
        }
        sessions
    }
}

/// One plan of `kind` over `items`.
fn plan_with(kind: PlanKind, items: Vec<PlanItem>) -> Plan {
    Plan {
        kind,
        items,
        total_bytes: None,
    }
}

/// One plan item from `from` to `to` with `policy`.
fn plan_item(from: &Location, to: Location, policy: ConflictPolicy) -> PlanItem {
    PlanItem {
        from: from.clone(),
        to,
        policy,
    }
}

/// One request for a plan.
pub struct PlanRequest<'a> {
    pub kind: PlanKind,
    pub sources: Vec<Location>,
    pub target: Location,
    pub policy: ConflictPolicy,
    pub storage: &'a dyn Storage,
}

/// A free name beside the taken name.
///
/// `notes.txt` gives `notes (1).txt`, then `notes (2).txt`. A name without a
/// dot, or with a dot at the first character, gives `notes (1)` or
/// `.bashrc (1)`.
pub fn keep_both_name(name: &OsStr, taken: &dyn Fn(&OsStr) -> bool) -> OsString {
    let path = Path::new(name);
    let stem = match path.file_stem() {
        Some(stem) => stem,
        None => name,
    };
    let suffix = path.extension().map(|extension| {
        let mut suffix = OsString::from(".");
        suffix.push(extension);
        suffix
    });
    let mut number = 1u64;
    loop {
        let mut candidate = OsString::from(stem);
        candidate.push(format!(" ({number})"));
        if let Some(suffix) = &suffix {
            candidate.push(suffix);
        }
        if !taken(&candidate) {
            return candidate;
        }
        number += 1;
    }
}

/// Move one replaced target into the undo backup (R-141, D-123).
///
/// The call answers the backup path. A plan kind, a policy, an SSH path, or a
/// missing target that needs no backup gives `Ok(None)`. A failed move gives
/// the error, so the caller stops before the write. A cross-device move copies
/// the target and removes it (R-5).
pub fn backup_target(
    storage: &dyn Storage,
    kind: PlanKind,
    item: &PlanItem,
    backup_dir: &Location,
) -> Result<Option<Location>> {
    if item.touches_ssh()
        || !matches!(kind, PlanKind::Copy | PlanKind::Move)
        || item.policy != ConflictPolicy::Replace
        || item.from == item.to
    {
        return Ok(None);
    }
    let Some(name) = item.to.file_name().map(|name| name.to_os_string()) else {
        return Ok(None);
    };
    if storage.stat(&item.to).is_err() {
        return Ok(None);
    }
    let backup = backup_dir.join(&name);
    match storage.rename(&item.to, &backup) {
        Ok(()) => Ok(Some(backup)),
        Err(error) if error.kind == ErrorKind::CrossDevice => {
            storage.copy(&item.to, &backup, Progress::none(), &CancelToken::new())?;
            storage.remove(&item.to)?;
            Ok(Some(backup))
        }
        Err(error) => Err(error),
    }
}

/// Build the plan for one request (design section 21).
///
/// A source without a file name drops from the plan. A conflict reads the
/// request policy. `KeepBoth` takes the first free name from
/// `keep_both_name`.
pub fn build_plan(req: &PlanRequest) -> Result<Plan> {
    let mut items = Vec::new();
    for from in &req.sources {
        let name = match from.file_name() {
            Some(name) => name,
            None => continue,
        };
        let candidate = req.target.join(name);
        if req.storage.stat(&candidate).is_err() {
            items.push(plan_item(from, candidate, ConflictPolicy::Replace));
            continue;
        }
        match req.policy {
            ConflictPolicy::Skip => {}
            ConflictPolicy::Replace => {
                items.push(plan_item(from, candidate, ConflictPolicy::Replace));
            }
            ConflictPolicy::KeepBoth => {
                let target = &req.target;
                let storage = req.storage;
                let taken = |name: &OsStr| storage.stat(&target.join(name)).is_ok();
                let to = req.target.join(keep_both_name(name, &taken));
                items.push(plan_item(from, to, ConflictPolicy::Replace));
            }
            ConflictPolicy::Ask => {
                items.push(plan_item(from, candidate, ConflictPolicy::Ask));
            }
        }
    }
    Ok(plan_with(req.kind, items))
}

#[cfg(test)]
mod tests {
    use bower_fs::Local;

    use super::*;

    /// A target directory that holds `a.txt` and a source directory that holds
    /// `a.txt` and `b.txt`.
    fn fixture() -> (tempfile::TempDir, tempfile::TempDir, Local) {
        let target = tempfile::tempdir().expect("target directory");
        let sources = tempfile::tempdir().expect("source directory");
        let storage = Local::new();
        for name in ["a.txt", "b.txt"] {
            let at = Location::new_local(sources.path().join(name));
            storage.write(&at, b"source").expect("write the source");
        }
        let at = Location::new_local(target.path().join("a.txt"));
        storage.write(&at, b"target").expect("write the target");
        (target, sources, storage)
    }

    fn request<'a>(
        storage: &'a Local,
        policy: ConflictPolicy,
        target: &tempfile::TempDir,
        sources: &tempfile::TempDir,
    ) -> PlanRequest<'a> {
        PlanRequest {
            kind: PlanKind::Copy,
            sources: vec![
                Location::new_local(sources.path().join("a.txt")),
                Location::new_local(sources.path().join("b.txt")),
            ],
            target: Location::new_local(target.path()),
            policy,
            storage,
        }
    }

    fn name_at(item: &PlanItem) -> Option<&OsStr> {
        item.to.path.file_name()
    }

    #[test]
    fn replace_policy_keeps_the_target_name() {
        let (target, sources, storage) = fixture();
        let req = request(&storage, ConflictPolicy::Replace, &target, &sources);
        let plan = build_plan(&req).expect("build the plan");
        assert_eq!(plan.kind, PlanKind::Copy);
        assert_eq!(plan.len(), 2);
        assert_eq!(plan.items[0].policy, ConflictPolicy::Replace);
        assert_eq!(name_at(&plan.items[0]), Some(OsStr::new("a.txt")));
        assert_eq!(name_at(&plan.items[1]), Some(OsStr::new("b.txt")));
        assert_eq!(plan.total_bytes, None);
    }

    #[test]
    fn skip_policy_drops_the_conflict() {
        let (target, sources, storage) = fixture();
        let req = request(&storage, ConflictPolicy::Skip, &target, &sources);
        let plan = build_plan(&req).expect("build the plan");
        assert_eq!(plan.len(), 1);
        assert_eq!(name_at(&plan.items[0]), Some(OsStr::new("b.txt")));
    }

    #[test]
    fn keep_both_policy_takes_a_free_name() {
        let (target, sources, storage) = fixture();
        let req = request(&storage, ConflictPolicy::KeepBoth, &target, &sources);
        let plan = build_plan(&req).expect("build the plan");
        assert_eq!(plan.len(), 2);
        assert_eq!(plan.items[0].policy, ConflictPolicy::Replace);
        assert_eq!(name_at(&plan.items[0]), Some(OsStr::new("a (1).txt")));
        assert_eq!(name_at(&plan.items[1]), Some(OsStr::new("b.txt")));
    }

    #[test]
    fn ask_policy_marks_the_conflict_for_the_caller() {
        let (target, sources, storage) = fixture();
        let req = request(&storage, ConflictPolicy::Ask, &target, &sources);
        let plan = build_plan(&req).expect("build the plan");
        assert_eq!(plan.len(), 2);
        assert_eq!(plan.items[0].policy, ConflictPolicy::Ask);
        assert_eq!(
            plan.items[0].to,
            Location::new_local(target.path().join("a.txt"))
        );
        assert_eq!(plan.items[1].policy, ConflictPolicy::Replace);
    }

    /// One copy item from `sources/a.txt` to `target/a.txt`.
    fn replace_item(target: &tempfile::TempDir, sources: &tempfile::TempDir) -> PlanItem {
        PlanItem {
            from: Location::new_local(sources.path().join("a.txt")),
            to: Location::new_local(target.path().join("a.txt")),
            policy: ConflictPolicy::Replace,
        }
    }

    #[test]
    fn a_replace_moves_the_old_target_into_the_backup() {
        let (target, sources, storage) = fixture();
        let backup_dir = Location::new_local(sources.path().join("backup"));
        storage
            .create_dir(&backup_dir)
            .expect("make the backup directory");
        let item = replace_item(&target, &sources);

        let backup = backup_target(&storage, PlanKind::Copy, &item, &backup_dir)
            .expect("the backup")
            .expect("one backup path");
        assert_eq!(backup, backup_dir.join("a.txt"));
        assert_eq!(
            storage.read_prefix(&backup, 64).expect("the backup bytes"),
            b"target"
        );
        assert!(storage.stat(&item.to).is_err(), "the target left the way");
    }

    #[test]
    fn a_missing_target_gives_no_backup() {
        let (target, sources, storage) = fixture();
        let backup_dir = Location::new_local(sources.path().join("backup"));
        let item = PlanItem {
            from: Location::new_local(sources.path().join("b.txt")),
            to: Location::new_local(target.path().join("b.txt")),
            policy: ConflictPolicy::Replace,
        };
        assert_eq!(
            backup_target(&storage, PlanKind::Copy, &item, &backup_dir).expect("no backup"),
            None
        );
        assert!(
            storage.stat(&backup_dir).is_err(),
            "the call made no backup directory"
        );
    }

    #[test]
    fn a_trash_plan_keeps_no_backup() {
        let (target, sources, storage) = fixture();
        let backup_dir = Location::new_local(sources.path().join("backup"));
        let item = replace_item(&target, &sources);
        assert_eq!(
            backup_target(&storage, PlanKind::Trash, &item, &backup_dir).expect("no backup"),
            None
        );
        assert!(storage.stat(&item.to).is_ok(), "the target stayed");
    }

    #[test]
    fn ssh_task_backup_skips_an_ssh_target() {
        let (target, sources, storage) = fixture();
        let backup_dir = Location::new_local(sources.path().join("backup"));
        storage
            .create_dir(&backup_dir)
            .expect("make the backup directory");
        let item = PlanItem {
            from: Location::new_local(sources.path().join("a.txt")),
            to: Location::from_parts(
                Scheme::Ssh {
                    destination: "box".to_string(),
                    session: SshSession(3),
                },
                target.path().join("a.txt"),
            ),
            policy: ConflictPolicy::Replace,
        };
        assert_eq!(
            backup_target(&storage, PlanKind::Copy, &item, &backup_dir).expect("no backup"),
            None
        );
        assert!(storage.stat(&item.to).is_ok(), "the remote target stayed");
        assert!(
            storage.stat(&backup_dir.join("a.txt")).is_err(),
            "the call made no backup file"
        );
    }

    #[test]
    fn ssh_task_backup_skips_an_ssh_source() {
        let (target, sources, storage) = fixture();
        let backup_dir = Location::new_local(sources.path().join("backup"));
        storage
            .create_dir(&backup_dir)
            .expect("make the backup directory");
        let item = PlanItem {
            from: Location::from_parts(
                Scheme::Ssh {
                    destination: "box".to_string(),
                    session: SshSession(3),
                },
                sources.path().join("a.txt"),
            ),
            to: Location::new_local(target.path().join("a.txt")),
            policy: ConflictPolicy::Replace,
        };
        assert_eq!(
            backup_target(&storage, PlanKind::Copy, &item, &backup_dir).expect("no backup"),
            None
        );
        assert!(storage.stat(&item.to).is_ok(), "the local target stayed");
        assert!(
            storage.stat(&backup_dir.join("a.txt")).is_err(),
            "the call made no backup file"
        );
    }

    #[test]
    fn ssh_task_plan_lists_each_ssh_session_once() {
        let ssh = |session: u64, path: &str| {
            Location::from_parts(
                Scheme::Ssh {
                    destination: "box".to_string(),
                    session: SshSession(session),
                },
                Path::new(path).to_path_buf(),
            )
        };
        let local = Location::new_local("/tmp/local.txt");
        let plan = Plan {
            kind: PlanKind::Copy,
            items: vec![
                PlanItem {
                    from: local.clone(),
                    to: ssh(3, "/home/one.txt"),
                    policy: ConflictPolicy::Replace,
                },
                PlanItem {
                    from: ssh(4, "/home/two.txt"),
                    to: ssh(3, "/home/three.txt"),
                    policy: ConflictPolicy::Replace,
                },
                PlanItem {
                    from: local.clone(),
                    to: Location::new_local("/tmp/other.txt"),
                    policy: ConflictPolicy::Replace,
                },
            ],
            total_bytes: None,
        };
        assert_eq!(plan.ssh_sessions(), vec![SshSession(3), SshSession(4)]);
        assert!(plan.items[0].touches_ssh());
        assert!(plan.items[1].touches_ssh());
        assert!(!plan.items[2].touches_ssh());
    }

    #[test]
    fn retry_plan_keeps_the_given_items() {
        let items = vec![PlanItem {
            from: Location::new_local("/tmp/source.txt"),
            to: Location::new_local("/tmp/target.txt"),
            policy: ConflictPolicy::Replace,
        }];
        let plan = Plan::retry(PlanKind::Copy, items.clone());
        assert_eq!(plan.kind, PlanKind::Copy);
        assert_eq!(plan.items, items);
        assert_eq!(plan.total_bytes, None);
    }

    #[test]
    fn keep_both_name_adds_a_number_before_the_suffix() {
        let free = |_: &OsStr| false;
        assert_eq!(
            keep_both_name(OsStr::new("notes.txt"), &free),
            OsString::from("notes (1).txt")
        );
        assert_eq!(
            keep_both_name(OsStr::new("notes"), &free),
            OsString::from("notes (1)")
        );
        assert_eq!(
            keep_both_name(OsStr::new(".bashrc"), &free),
            OsString::from(".bashrc (1)")
        );
        let taken = |name: &OsStr| name == OsStr::new("notes (1).txt");
        assert_eq!(
            keep_both_name(OsStr::new("notes.txt"), &taken),
            OsString::from("notes (2).txt")
        );
    }
}
