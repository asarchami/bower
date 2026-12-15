//! Command tests.

use super::*;

#[test]
fn metadata_octal_parse() {
    assert_eq!(parse_mode("755", 0o644), Some(0o755));
    assert_eq!(parse_mode("0640", 0), Some(0o640));
    assert_eq!(parse_mode("7777", 0), Some(0o7777));
}

#[test]
fn metadata_symbolic_parse() {
    assert_eq!(parse_mode("u+x,go-w", 0o666), Some(0o744));
    assert_eq!(parse_mode("a=r", 0o777), Some(0o444));
    assert_eq!(parse_mode("o=rx", 0o640), Some(0o645));
}

#[test]
fn metadata_bad_chmod_text() {
    assert!(parse_mode("u+q", 0).is_none());
    assert!(parse_mode("888", 0).is_none());
    assert!(parse_mode("", 0).is_none());
    assert!(parse_mode("u+x,", 0).is_none());

    let dir = tempfile::tempdir().expect("the test directory");
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    let tasks = TaskEngine::new(1, Arc::clone(&storage));
    let at = write_file(&*storage, dir.path(), "a.txt", 3);
    storage.set_perms(&at, 0o644).expect("the file mode");
    let mut state = local_state(dir.path(), &storage);
    put_cursor_on(&mut state, "a.txt");
    assert_eq!(
        run_answered_on(&FileChmod, &mut state, &storage, &tasks, "Mode", "u+q"),
        Outcome::rejected(MODE_FORMS)
    );
    let entry = storage.stat(&at).expect("the file stat");
    assert_eq!(entry.perms.map(|perms| perms.mode), Some(0o644));
}

#[test]
fn metadata_user_group_parse() {
    let uid = nix::unistd::getuid();
    let gid = nix::unistd::getgid();
    let user = nix::unistd::User::from_uid(uid)
        .expect("the user lookup")
        .expect("the current user");
    let group = nix::unistd::Group::from_gid(gid)
        .expect("the group lookup")
        .expect("the current group");
    let pair = format!("{}:{}", user.name, group.name);
    let (parsed_uid, parsed_gid) = parse_owner_spec(&pair).expect("the pair parses");
    assert_eq!(parsed_uid.map(Uid::as_raw), Some(uid.as_raw()));
    assert_eq!(parsed_gid.map(Gid::as_raw), Some(gid.as_raw()));
    let (parsed_uid, parsed_gid) = parse_owner_spec(&user.name).expect("the user parses");
    assert_eq!(parsed_uid.map(Uid::as_raw), Some(uid.as_raw()));
    assert!(parsed_gid.is_none());
    let only_group = format!(":{}", group.name);
    let (parsed_uid, parsed_gid) = parse_owner_spec(&only_group).expect("the group parses");
    assert!(parsed_uid.is_none());
    assert_eq!(parsed_gid.map(Gid::as_raw), Some(gid.as_raw()));
}

#[test]
fn metadata_bad_chown() {
    assert!(parse_owner_spec("no_such_user_xyz:no_such_group_xyz").is_none());
    assert!(parse_owner_spec(":").is_none());
    assert!(parse_owner_spec("").is_none());
    assert!(parse_owner_spec("a:b:c").is_none());

    let dir = tempfile::tempdir().expect("the test directory");
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    let tasks = TaskEngine::new(1, Arc::clone(&storage));
    let at = write_file(&*storage, dir.path(), "a.txt", 3);
    let before = storage.stat(&at).expect("the file stat");
    let mut state = local_state(dir.path(), &storage);
    put_cursor_on(&mut state, "a.txt");
    assert_eq!(
        run_answered_on(
            &FileChown,
            &mut state,
            &storage,
            &tasks,
            "Owner",
            "no_such_user_xyz"
        ),
        Outcome::rejected(OWNER_FORMS)
    );
    let after = storage.stat(&at).expect("the file stat");
    assert_eq!((after.uid, after.gid), (before.uid, before.gid));
}

#[test]
fn metadata_chmod_journal_records_the_old_mode_and_undo_restores_it() {
    let dir = tempfile::tempdir().expect("the test directory");
    let home = tempfile::tempdir().expect("the state home");
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    let tasks = engine_with_journal(&storage, home.path());
    let at = write_file(&*storage, dir.path(), "a.txt", 3);
    storage.set_perms(&at, 0o644).expect("the old mode");
    let mut state = local_state(dir.path(), &storage);
    put_cursor_on(&mut state, "a.txt");
    assert_eq!(
        run_answered_on(&FileChmod, &mut state, &storage, &tasks, "Mode", "755"),
        Outcome::Handled
    );
    wait_last_done(&tasks);
    assert_eq!(
        storage.stat(&at).expect("the stat").perms.map(|p| p.mode),
        Some(0o755)
    );
    let records = tasks.journal_records().expect("the journal records");
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].kind, JournalKind::SetMode);
    let old = records[0].items[0].old.expect("the old metadata");
    assert_eq!(old.mode, 0o644);
    assert_eq!(
        records[0].items[0].new.expect("the new metadata").mode,
        0o755
    );
    assert_eq!(
        run_command(&FileUndo, &mut state, &storage, &tasks),
        Outcome::Handled
    );
    wait_last_done(&tasks);
    assert_eq!(
        storage.stat(&at).expect("the stat").perms.map(|p| p.mode),
        Some(0o644)
    );
}

#[test]
fn metadata_chown_journal_records_the_old_owner() {
    let dir = tempfile::tempdir().expect("the test directory");
    let home = tempfile::tempdir().expect("the state home");
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    let tasks = engine_with_journal(&storage, home.path());
    let at = write_file(&*storage, dir.path(), "a.txt", 3);
    let before = storage.stat(&at).expect("the stat");
    let uid = nix::unistd::getuid();
    let gid = nix::unistd::getgid();
    let user = nix::unistd::User::from_uid(uid)
        .expect("the user lookup")
        .expect("the current user");
    let group = nix::unistd::Group::from_gid(gid)
        .expect("the group lookup")
        .expect("the current group");
    let pair = format!("{}:{}", user.name, group.name);
    let mut state = local_state(dir.path(), &storage);
    put_cursor_on(&mut state, "a.txt");
    assert_eq!(
        run_answered_on(&FileChown, &mut state, &storage, &tasks, "Owner", &pair),
        Outcome::Handled
    );
    wait_last_done(&tasks);
    let records = tasks.journal_records().expect("the journal records");
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].kind, JournalKind::SetOwner);
    let old = records[0].items[0].old.expect("the old metadata");
    assert_eq!((old.uid, old.gid), (before.uid, before.gid));
    let new = records[0].items[0].new.expect("the new metadata");
    assert_eq!((new.uid, new.gid), (uid.as_raw(), gid.as_raw()));
}

#[test]
fn metadata_touch_journal_records_the_old_times_and_undo_restores_them() {
    let dir = tempfile::tempdir().expect("the test directory");
    let home = tempfile::tempdir().expect("the state home");
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    let tasks = engine_with_journal(&storage, home.path());
    let at = write_file(&*storage, dir.path(), "a.txt", 3);
    let old_time = SystemTime::UNIX_EPOCH + Duration::from_secs(1_600_000_000);
    storage
        .set_times(&at, Some(old_time), Some(old_time))
        .expect("the old time");
    let mut state = local_state(dir.path(), &storage);
    put_cursor_on(&mut state, "a.txt");
    assert_eq!(
        run_answered_on(&FileTouch, &mut state, &storage, &tasks, "Time", "now"),
        Outcome::Handled
    );
    wait_last_done(&tasks);
    let records = tasks.journal_records().expect("the journal records");
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].kind, JournalKind::SetTimes);
    let old = records[0].items[0].old.expect("the old metadata");
    assert_eq!(old.mtime_ns, 1_600_000_000_000_000_000);
    assert_eq!(old.atime_ns, old.mtime_ns);
    assert!(
        records[0].items[0].new.is_some(),
        "the record holds the new times"
    );
    assert_eq!(
        run_command(&FileUndo, &mut state, &storage, &tasks),
        Outcome::Handled
    );
    wait_last_done(&tasks);
    assert_eq!(
        storage.stat(&at).expect("the stat").modified,
        Some(old_time)
    );
}

#[test]
fn metadata_chmod_undo_then_redo_applies_the_new_mode() {
    let dir = tempfile::tempdir().expect("the test directory");
    let home = tempfile::tempdir().expect("the state home");
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    let tasks = engine_with_journal(&storage, home.path());
    let at = write_file(&*storage, dir.path(), "a.txt", 3);
    storage.set_perms(&at, 0o644).expect("the old mode");
    let mut state = local_state(dir.path(), &storage);
    put_cursor_on(&mut state, "a.txt");
    assert_eq!(
        run_answered_on(&FileChmod, &mut state, &storage, &tasks, "Mode", "755"),
        Outcome::Handled
    );
    wait_last_done(&tasks);
    assert_eq!(
        run_command(&FileUndo, &mut state, &storage, &tasks),
        Outcome::Handled
    );
    wait_last_done(&tasks);
    assert_eq!(
        storage.stat(&at).expect("the stat").perms.map(|p| p.mode),
        Some(0o644)
    );
    assert_eq!(
        run_command(&FileRedo, &mut state, &storage, &tasks),
        Outcome::Handled
    );
    wait_last_done(&tasks);
    assert_eq!(
        storage.stat(&at).expect("the stat").perms.map(|p| p.mode),
        Some(0o755)
    );
    let records = tasks.journal_records().expect("the journal records");
    assert_eq!(records[0].state, JournalState::Done);
}

#[test]
fn metadata_chown_undo_then_redo_applies_the_new_owner() {
    let dir = tempfile::tempdir().expect("the test directory");
    let home = tempfile::tempdir().expect("the state home");
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    let tasks = engine_with_journal(&storage, home.path());
    let at = write_file(&*storage, dir.path(), "a.txt", 3);
    let before = storage.stat(&at).expect("the stat");
    let uid = nix::unistd::getuid();
    let gid = nix::unistd::getgid();
    let user = nix::unistd::User::from_uid(uid)
        .expect("the user lookup")
        .expect("the current user");
    let other_gid = nix::unistd::getgroups()
        .expect("the group list")
        .into_iter()
        .find(|group| *group != gid);
    let target = other_gid
        .and_then(|group| UnixGroup::from_gid(group).ok().flatten())
        .or_else(|| UnixGroup::from_gid(gid).ok().flatten())
        .expect("a group name");
    let pair = format!("{}:{}", user.name, target.name);
    let new_gid = target.gid.as_raw();
    let mut state = local_state(dir.path(), &storage);
    put_cursor_on(&mut state, "a.txt");
    assert_eq!(
        run_answered_on(&FileChown, &mut state, &storage, &tasks, "Owner", &pair),
        Outcome::Handled
    );
    wait_last_done(&tasks);
    assert_eq!(
        run_command(&FileUndo, &mut state, &storage, &tasks),
        Outcome::Handled
    );
    wait_last_done(&tasks);
    let undone = storage.stat(&at).expect("the stat");
    assert_eq!((undone.uid, undone.gid), (before.uid, before.gid));
    assert_eq!(
        run_command(&FileRedo, &mut state, &storage, &tasks),
        Outcome::Handled
    );
    wait_last_done(&tasks);
    let redone = storage.stat(&at).expect("the stat");
    assert_eq!((redone.uid, redone.gid), (uid.as_raw(), new_gid));
}

#[test]
fn metadata_touch_undo_then_redo_applies_the_new_time() {
    let dir = tempfile::tempdir().expect("the test directory");
    let home = tempfile::tempdir().expect("the state home");
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    let tasks = engine_with_journal(&storage, home.path());
    let at = write_file(&*storage, dir.path(), "a.txt", 3);
    let old_time = SystemTime::UNIX_EPOCH + Duration::from_secs(1_600_000_000);
    let new_time =
        parse_touch_time("2024-02-29 12:34", SystemTime::now()).expect("the touch time parses");
    storage
        .set_times(&at, Some(old_time), Some(old_time))
        .expect("the old time");
    let mut state = local_state(dir.path(), &storage);
    put_cursor_on(&mut state, "a.txt");
    assert_eq!(
        run_answered_on(
            &FileTouch,
            &mut state,
            &storage,
            &tasks,
            "Time",
            "2024-02-29 12:34"
        ),
        Outcome::Handled
    );
    wait_last_done(&tasks);
    assert_eq!(
        run_command(&FileUndo, &mut state, &storage, &tasks),
        Outcome::Handled
    );
    wait_last_done(&tasks);
    assert_eq!(
        storage.stat(&at).expect("the stat").modified,
        Some(old_time)
    );
    assert_eq!(
        run_command(&FileRedo, &mut state, &storage, &tasks),
        Outcome::Handled
    );
    wait_last_done(&tasks);
    assert_eq!(
        storage.stat(&at).expect("the stat").modified,
        Some(new_time)
    );
}

#[test]
fn metadata_item_reads_the_entry_access_time() {
    let dir = tempfile::tempdir().expect("the test directory");
    let home = tempfile::tempdir().expect("the state home");
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    let tasks = engine_with_journal(&storage, home.path());
    let at = write_file(&*storage, dir.path(), "a.txt", 3);
    let atime = SystemTime::UNIX_EPOCH + Duration::from_secs(1_500_000_000);
    let mtime = SystemTime::UNIX_EPOCH + Duration::from_secs(1_600_000_000);
    storage
        .set_times(&at, Some(atime), Some(mtime))
        .expect("the two times");
    let mut state = local_state(dir.path(), &storage);
    put_cursor_on(&mut state, "a.txt");
    assert_eq!(
        run_answered_on(&FileChmod, &mut state, &storage, &tasks, "Mode", "755"),
        Outcome::Handled
    );
    wait_last_done(&tasks);
    let records = tasks.journal_records().expect("the journal records");
    let old = records[0].items[0].old.expect("the old metadata");
    assert_eq!(old.atime_ns, 1_500_000_000_000_000_000);
    assert_eq!(old.mtime_ns, 1_600_000_000_000_000_000);
}
