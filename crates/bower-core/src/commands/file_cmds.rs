//! File, paste, clipboard, duplicate, and trash commands.

use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use bower_fs::Storage;
use bower_shared::{Entry, ErrorKind, Kind, Listing, Location, Scheme};

use crate::command::SchemeClass;
use crate::notifier::{Notice, NoticeKind};
use crate::plan::{
    ConflictPolicy, Plan, PlanItem, PlanKind, PlanRequest, build_plan, keep_both_name,
};
use crate::preview;
use crate::register::{
    Clipboard, WaylandClipboard, item_list, rebind_items, rebind_register, uri_list,
};
use crate::state::AppState;
use crate::task::Priority;
use crate::{CmdCtx, Command, CommandId, Group, Outcome};

use super::common::*;
use super::nav_cmds::extract_target_with;
use super::operation_cmds::item_plan;
use super::ssh_cmds::{MIXED_SCHEMES, REMOTE_TRASH};

/// The byte count that makes one delete large (R-27, A-4).
pub(crate) const BIG_DELETE_BYTES: u64 = 100 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Default)]
/// Copy the item list into the register (R-109, D-83).
///
/// The default chord `y` lives in `keymap.toml` and in design section 9.1.
pub struct FileYank;

impl Command for FileYank {
    command_meta!("file:yank", "Copy", Group::File, &["y"]);

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        fill_register(cx, false, &WaylandClipboard)
    }
}

#[derive(Clone, Copy, Debug, Default)]
/// Cut the item list into the register (R-109, D-83).
///
/// The default chord `x` lives in `keymap.toml` and in design section 9.1.
pub struct FileCut;

impl Command for FileCut {
    command_meta!("file:cut", "Cut", Group::File, &["x"]);

    /// An archive rejects every write (R-122, R-132).
    fn archive_ok(&self) -> bool {
        false
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        guarded(cx, |cx| fill_register(cx, true, &WaylandClipboard))
    }
}

/// Fill the register from the item list (R-109).
///
/// A cut register holds the items for a move. The call writes the
/// `text/uri-list` of the list when the desktop holds `wl-copy` (R-111). A
/// write that fails answers the message and keeps the register.
pub(crate) fn fill_register(cx: &mut CmdCtx, cut: bool, clipboard: &dyn Clipboard) -> Outcome {
    let mut items = item_list(cx.state);
    if items.is_empty() {
        return Outcome::rejected("the pane holds no entry to act on");
    }
    rebind_items(cx.state, &mut items);
    let written = write_uri_list(&items, cut, clipboard);
    if cut {
        cx.state.register.set_cut(items);
    } else {
        cx.state.register.set_yank(items);
    }
    written
}

/// Write one item list through the clipboard (R-111, D-2).
///
/// An item list with no local item gives no URI, so the call writes nothing.
/// `Ok(None)` from the adapter means that the desktop holds no `wl-copy`, and
/// the register stays the only source.
fn write_uri_list(items: &[Location], cut: bool, clipboard: &dyn Clipboard) -> Outcome {
    if uri_list(items).is_empty() {
        return Outcome::Handled;
    }
    match clipboard.copy_files(items, cut) {
        Ok(_) => Outcome::Handled,
        Err(error) => Outcome::rejected(error.to_string()),
    }
}

#[derive(Clone, Copy, Debug, Default)]
/// Send the item list to the trash (R-27, R-130).
///
/// The default chords `d` and `D` live in `keymap.toml` and in design
/// section 9.1. Both chords run this one command, so every delete reaches the
/// freedesktop trash (D-96).
pub struct FileTrash;

impl Command for FileTrash {
    command_meta!("file:trash", "Move to trash", Group::File, &["d", "D"]);

    /// An archive rejects every write (R-122, R-132).
    fn archive_ok(&self) -> bool {
        false
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        guarded(cx, trash_items)
    }
}

/// Ask the trash confirm row and submit the trash plan (R-27, R-130).
///
/// The trash takes local entries only. A remote entry gives the permanent
/// Delete command (R-10, D-5), and a mixed-scheme mark set rejects the whole
/// set (D-15).
fn trash_items(cx: &mut CmdCtx) -> Outcome {
    let items = item_list(cx.state);
    if items.is_empty() {
        return Outcome::rejected("the pane holds no entry to act on");
    }
    if mixed_scheme(&items) {
        return Outcome::rejected(MIXED_SCHEMES);
    }
    if items
        .iter()
        .any(|item| matches!(item.scheme, Scheme::Ssh { .. }))
    {
        return Outcome::rejected(REMOTE_TRASH);
    }
    if !all_scheme(&items, SchemeClass::Local) {
        return Outcome::rejected("the trash works on local entries only");
    }
    if needs_delete_confirm(cx.state, &items) {
        let count = items.len();
        // A delete asks one centered yes/no question (R-130).
        let prompt = trash_prompt(count);
        let answer = match cx.confirm(&prompt, false) {
            Ok(answer) => answer,
            Err(outcome) => return outcome,
        };
        if !answer {
            return Outcome::Handled;
        }
    }
    submit_plan(cx, PlanKind::Trash, false)
}

/// True when the delete confirm rule asks one question (R-27, A-4).
pub(super) fn needs_delete_confirm(state: &AppState, items: &[Location]) -> bool {
    match state.config.confirm_delete {
        bower_config::ConfirmDelete::Always => true,
        bower_config::ConfirmDelete::Never => false,
        bower_config::ConfirmDelete::Big => {
            let total = items
                .iter()
                .map(|item| cached_size(state, item))
                .fold(0u64, u64::saturating_add);
            total >= BIG_DELETE_BYTES
        }
    }
}

/// The cached byte size of one item across open panes (R-27, A-4).
fn cached_size(state: &AppState, item: &Location) -> u64 {
    state
        .tabs
        .iter()
        .flat_map(|tab| tab.panes.values())
        .find_map(|pane| {
            pane.listing
                .entries
                .iter()
                .chain(pane.full.iter())
                .find(|entry| &pane.at.join(&entry.name) == item)
                .map(|entry| entry.size)
        })
        .unwrap_or(0)
}

/// The question of one trash confirm row (R-130).
fn trash_prompt(count: usize) -> String {
    if count == 1 {
        "Move 1 item to the trash? [y/N]".to_string()
    } else {
        format!("Move {count} items to the trash? [y/N]")
    }
}

#[derive(Clone, Copy, Debug, Default)]
/// Rename one entry under the cursor or the single mark (R-29).
///
/// The default chord `r` lives in `keymap.toml` and in design section 9.1.
pub struct FileRename;

impl Command for FileRename {
    command_meta!("file:rename", "Rename", Group::File, &["r"]);

    /// An archive rejects every write (R-122, R-132).
    fn archive_ok(&self) -> bool {
        false
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        guarded(cx, rename_entry)
    }
}

/// Rename the item list under the cursor or the single mark (R-29).
fn rename_entry(cx: &mut CmdCtx) -> Outcome {
    let mut items = item_list(cx.state);
    if items.is_empty() {
        return Outcome::rejected("the pane holds no entry to act on");
    }
    rebind_items(cx.state, &mut items);
    let Some(first_name) = items[0]
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
    else {
        return Outcome::rejected("the entry holds no name");
    };
    let prompt = rename_prompt(&first_name, items.len());
    let value = match cx.ask(&prompt, &first_name) {
        Ok(value) => value,
        Err(outcome) => return outcome,
    };
    let new_name = value.trim();
    if !valid_rename_name(new_name) {
        return Outcome::rejected("the new name must be one path part");
    }
    if items.len() == 1
        && items[0]
            .parent()
            .is_some_and(|parent| parent.join(new_name) == items[0])
    {
        return Outcome::Handled;
    }
    if items.iter().any(is_remote_scheme) {
        let (tab, pane, generation) = match active_tab_target(cx.state) {
            Ok(target) => target,
            Err(outcome) => return outcome,
        };
        let Some(session) = first_remote_session(&items) else {
            return Outcome::rejected("the remote location holds no tab session");
        };
        let owned = items.clone();
        let name = new_name.to_string();
        cx.state.marks.clear();
        return submit_remote_plan(cx, tab, pane, session, generation, move |storage| {
            let plan_items = rename_plan_items(storage, &owned, &name)?;
            Ok(Plan {
                kind: PlanKind::Move,
                items: plan_items,
                total_bytes: None,
            })
        });
    }
    let plan_items = match rename_plan_items(cx.storage.as_ref(), &items, new_name) {
        Ok(items) => items,
        Err(outcome) => return outcome,
    };
    if plan_items.is_empty() {
        return Outcome::Handled;
    }
    let plan = Plan {
        kind: PlanKind::Move,
        items: plan_items,
        total_bytes: None,
    };
    cx.state.marks.clear();
    cx.tasks.submit(plan, Priority::User);
    Outcome::Handled
}

/// The question of one rename row (R-29).
fn rename_prompt(first_name: &str, count: usize) -> String {
    if count == 1 {
        format!("Rename {first_name} to:")
    } else {
        format!("Rename {count} items to:")
    }
}

/// True when the new name is one path part (R-29).
fn valid_rename_name(name: &str) -> bool {
    !name.is_empty() && name != "." && name != ".." && !name.contains('/')
}

/// Build the move items of one rename (R-29).
///
/// An empty list means that the single item keeps its name.
fn rename_plan_items(
    storage: &dyn Storage,
    items: &[Location],
    new_name: &str,
) -> std::result::Result<Vec<PlanItem>, Outcome> {
    if items.len() == 1 {
        return rename_single_item(storage, &items[0], new_name);
    }
    rename_many_items(storage, items, new_name)
}

/// Build the move item of one single rename (R-29).
fn rename_single_item(
    storage: &dyn Storage,
    from: &Location,
    new_name: &str,
) -> std::result::Result<Vec<PlanItem>, Outcome> {
    let Some(parent) = from.parent() else {
        return Err(Outcome::rejected("the entry has no folder"));
    };
    let to = parent.join(new_name);
    if to == *from {
        return Ok(Vec::new());
    }
    if storage.stat(&to).is_ok() {
        return Err(Outcome::rejected(
            "the target holds an entry with this name",
        ));
    }
    Ok(vec![PlanItem {
        from: from.clone(),
        to,
        policy: ConflictPolicy::Replace,
    }])
}

/// Build the numbered move items of one bulk rename (R-29).
fn rename_many_items(
    storage: &dyn Storage,
    items: &[Location],
    new_name: &str,
) -> std::result::Result<Vec<PlanItem>, Outcome> {
    let mut plan_items = Vec::new();
    for (index, from) in items.iter().enumerate() {
        let Some(parent) = from.parent() else {
            return Err(Outcome::rejected("the entry has no folder"));
        };
        let mut to = parent.join(numbered_name(new_name, index + 1));
        let mut number = index + 1;
        while storage.stat(&to).is_ok() {
            number += 1;
            to = parent.join(numbered_name(new_name, number));
        }
        plan_items.push(PlanItem {
            from: from.clone(),
            to,
            policy: ConflictPolicy::Replace,
        });
    }
    Ok(plan_items)
}

/// The numbered name of one bulk rename: `base (n).ext` (R-29).
fn numbered_name(name: &str, number: usize) -> String {
    let path = std::path::Path::new(name);
    let stem = path
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_else(|| name.to_string());
    match path.extension() {
        Some(extension) => format!("{stem} ({number}).{}", extension.to_string_lossy()),
        None => format!("{stem} ({number})"),
    }
}

#[derive(Clone, Copy, Debug, Default)]
/// Open the user trash folder in the focused pane (R-115).
///
/// The default chord `,T` lives in `keymap.toml` and in design section 9.1.
pub struct TrashBrowse;

impl Command for TrashBrowse {
    command_meta!("trash:browse", "Browse the trash", Group::File, &[",T"]);

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        let Some(at) = trash_files_dir() else {
            return Outcome::rejected("the trash folder does not exist");
        };
        let listing = match cx.storage.read_dir(&at) {
            Ok(listing) => listing,
            Err(error) if error.kind == ErrorKind::NotFound => {
                return Outcome::rejected("the trash folder does not exist");
            }
            Err(error) => return Outcome::rejected(error.to_string()),
        };
        let (listing, meta) = trash_listing(cx.storage.as_ref(), &at, listing);
        let Some(pane) = focused_pane(cx.state) else {
            return Outcome::rejected("the pane is gone");
        };
        pane.move_to(at, listing);
        cx.state.trash_meta = meta;
        Outcome::Handled
    }
}

/// One Trash listing and the metadata of each item (R-9).
type TrashListing = (Listing, HashMap<Location, (Option<Location>, Option<SystemTime>)>);

/// Merge every trash root into one listing and keep the item metadata (R-9).
fn trash_listing(
    storage: &dyn Storage,
    at: &Location,
    mut listing: Listing,
) -> TrashListing {
    let items = storage.trash_items().unwrap_or_default();
    let mut meta = HashMap::new();
    let mut entries: Vec<Entry> = listing.entries.iter().cloned().collect();
    for item in items {
        let path = item.path.clone();
        let deleted_at = item.deleted_at;
        meta.insert(path.clone(), (item.original, deleted_at));
        if entries.iter().any(|entry| at.join(&entry.name) == path) {
            continue;
        }
        let mut entry = Entry::file(trash_entry_name(at, &path));
        entry.modified = deleted_at;
        entries.push(entry);
    }
    listing.entries = entries.into();
    (listing, meta)
}

/// The entry name of one trash item in the Trash pane (R-9).
///
/// A home trash item uses its base name. A per-mount item keeps its absolute
/// path, so the pane path resolves to the real item.
fn trash_entry_name(at: &Location, path: &Location) -> OsString {
    let relative = path
        .path
        .strip_prefix(&at.path)
        .unwrap_or(path.path.as_path());
    relative.as_os_str().to_os_string()
}

/// The trash `files` folder of the user (R-115).
///
/// `$XDG_DATA_HOME/Trash/files` wins when it has a value. The fallback is
/// `~/.local/share/Trash/files`.
pub(crate) fn trash_files_dir() -> Option<Location> {
    let xdg = std::env::var_os("XDG_DATA_HOME");
    let home = std::env::var_os("HOME");
    trash_files_dir_of(xdg.as_deref(), home.as_deref())
}

/// Build the trash `files` location from two environment values (R-115).
pub(crate) fn trash_files_dir_of(xdg: Option<&OsStr>, home: Option<&OsStr>) -> Option<Location> {
    let base = match xdg.filter(|value| !value.is_empty()) {
        Some(value) => PathBuf::from(value).join("Trash"),
        None => PathBuf::from(home.filter(|value| !value.is_empty())?)
            .join(".local")
            .join("share")
            .join("Trash"),
    };
    Some(Location::new_local(base.join("files")))
}

#[derive(Clone, Copy, Debug, Default)]
/// Restore the marked trash items (R-115).
///
/// The default chord `,u` lives in `keymap.toml` and in design section 9.1.
pub struct TrashRestore;

impl Command for TrashRestore {
    command_meta!("trash:restore", "Restore from trash", Group::File, &[",u"]);

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        let items = item_list(cx.state);
        if items.is_empty() {
            return Outcome::rejected("the pane holds no trash item to restore");
        }
        if let Some(outcome) = reject_remote_scheme(&items) {
            return outcome;
        }
        let plan = item_plan(PlanKind::RestoreTrash, items);
        cx.tasks.submit(plan, Priority::User);
        Outcome::Handled
    }
}

#[derive(Clone, Copy, Debug, Default)]
/// Remove every trash item after one confirm row (R-115, R-130).
///
/// The default chord `,E` lives in `keymap.toml` and in design section 9.1.
/// The call appends no journal record, because undo cannot revert it (NG-16).
pub struct TrashEmpty;

impl Command for TrashEmpty {
    command_meta!("trash:empty", "Empty the trash", Group::File, &[",E"]);

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        let answer = match cx.confirm("Empty the trash? [y/N]", false) {
            Ok(answer) => answer,
            Err(outcome) => return outcome,
        };
        if !answer {
            return Outcome::Handled;
        }
        let plan = Plan {
            kind: PlanKind::EmptyTrash,
            items: Vec::new(),
            total_bytes: None,
        };
        cx.tasks.submit(plan, Priority::User);
        Outcome::Handled
    }
}

#[derive(Clone, Copy, Debug, Default)]
/// Decompress each archive of the item list beside itself (R-38, R-195).
///
/// The default chord `Ctrl+e` lives in `keymap.toml` and in design section
/// 9.1.
pub struct FileExtract;

impl Command for FileExtract {
    command_meta!("file:extract", "Decompress", Group::File, &["Ctrl+e"]);

    /// An archive rejects every write (R-122, R-132).
    fn archive_ok(&self) -> bool {
        false
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        guarded(cx, extract_items)
    }
}

/// Build one `Extract` plan for every archive of the item list (R-38, R-195).
fn extract_items(cx: &mut CmdCtx) -> Outcome {
    let sources = item_list(cx.state);
    if sources.is_empty() {
        return Outcome::rejected("the pane holds no entry to act on");
    }
    let beside = cx.state.config.extract_beside;
    let targets = match extract_targets(cx.storage.as_ref(), &sources, beside) {
        Ok(targets) => targets,
        Err(outcome) => return outcome,
    };
    let Some((source, to, _)) = targets.iter().find(|(_, _, exists)| *exists) else {
        let items = choose_extract_items(cx.storage.as_ref(), targets, ConflictPolicy::Replace);
        return submit_extract_plan(cx, items);
    };
    let remaining = targets.iter().filter(|(_, _, exists)| *exists).count();
    let policy = match conflict_choice(cx, source, to, remaining) {
        Ok(choice) => choice.policy,
        Err(outcome) => return outcome,
    };
    let items = choose_extract_items(cx.storage.as_ref(), targets, policy);
    submit_extract_plan(cx, items)
}

/// Submit one extract plan for the chosen items (R-38, R-195).
fn submit_extract_plan(cx: &mut CmdCtx, items: Vec<PlanItem>) -> Outcome {
    if items.is_empty() {
        return Outcome::Handled;
    }
    let plan = Plan {
        kind: PlanKind::Extract,
        items,
        total_bytes: None,
    };
    cx.tasks.submit(plan, Priority::User);
    Outcome::Handled
}

/// Validate each archive source and answer its source, target, and existence.
fn extract_targets(
    storage: &dyn Storage,
    sources: &[Location],
    beside: bool,
) -> std::result::Result<Vec<(Location, Location, bool)>, Outcome> {
    let mut targets = Vec::with_capacity(sources.len());
    for source in sources {
        validate_extract_source(storage, source)?;
        let to = extract_target_with(source, beside);
        let exists = beside && storage.stat(&to).is_ok();
        targets.push((source.clone(), to, exists));
    }
    Ok(targets)
}

/// Reject one source that is not a local archive file.
fn validate_extract_source(
    storage: &dyn Storage,
    source: &Location,
) -> std::result::Result<(), Outcome> {
    if source.scheme != Scheme::Local || !preview::is_archive(source) {
        return Err(Outcome::rejected("the entry is no archive"));
    }
    match storage.stat(source) {
        Ok(entry) if entry.kind == Kind::File => Ok(()),
        Ok(_) => Err(Outcome::rejected("the entry is no archive file")),
        Err(error) => Err(Outcome::rejected(error.to_string())),
    }
}

/// Apply the conflict policy to each extract target and answer its items.
fn choose_extract_items(
    storage: &dyn Storage,
    targets: Vec<(Location, Location, bool)>,
    policy: ConflictPolicy,
) -> Vec<PlanItem> {
    let mut items = Vec::with_capacity(targets.len());
    for (source, to, exists) in targets {
        let to = if !exists {
            to
        } else {
            match policy {
                ConflictPolicy::Replace | ConflictPolicy::Ask => to,
                ConflictPolicy::KeepBoth => keep_both_path(storage, &to),
                ConflictPolicy::Skip => continue,
            }
        };
        items.push(PlanItem {
            from: source,
            to,
            policy: ConflictPolicy::Replace,
        });
    }
    items
}

/// The next free path beside `to` with the same parent (R-8, A-6).
fn keep_both_path(storage: &dyn Storage, to: &Location) -> Location {
    let Some(name) = to.file_name() else {
        return to.clone();
    };
    let Some(parent) = to.parent() else {
        return to.clone();
    };
    let taken = |candidate: &OsStr| storage.stat(&parent.join(candidate)).is_ok();
    parent.join(keep_both_name(name, &taken))
}

#[derive(Clone, Copy, Debug, Default)]
/// Build one archive from the item list in the focused folder (R-38, R-195).
///
/// The default chord `Ctrl+Shift+e` lives in `keymap.toml` and in design
/// section 9.1.
pub struct FileCompress;

impl Command for FileCompress {
    command_meta!("file:compress", "Compress", Group::File, &["Ctrl+Shift+e"]);

    /// An archive rejects every write (R-122, R-132).
    fn archive_ok(&self) -> bool {
        false
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        guarded(cx, compress_items)
    }
}

/// The focused folder, sources, and default name of one compress run.
fn compress_inputs(cx: &CmdCtx) -> std::result::Result<(Location, Vec<Location>, String), Outcome> {
    let Some(folder) = target_dir(cx.state, false) else {
        return Err(Outcome::rejected("the tab holds no focused pane"));
    };
    let sources = item_list(cx.state);
    if sources.is_empty() {
        return Err(Outcome::rejected("the pane holds no entry to act on"));
    }
    if let Some(outcome) = reject_remote_scheme(std::slice::from_ref(&folder)) {
        return Err(outcome);
    }
    if let Some(outcome) = reject_remote_scheme(&sources) {
        return Err(outcome);
    }
    let default = compress_default_name(&sources, &folder);
    Ok((folder, sources, default))
}

/// Ask for one archive name and submit one `Compress` plan (R-38, R-195).
fn compress_items(cx: &mut CmdCtx) -> Outcome {
    let (folder, sources, default) = match compress_inputs(cx) {
        Ok(inputs) => inputs,
        Err(outcome) => return outcome,
    };
    let (value, name_answered) = match compress_name_input(cx, &default) {
        Ok(value) => value,
        Err(outcome) => return outcome,
    };
    let name = value.trim().to_string();
    if !valid_rename_name(&name) {
        return Outcome::rejected("the archive name must be one path part");
    }
    let archive = folder.join(&name);
    if !preview::is_archive(&archive) {
        return Outcome::rejected("the archive name must use an archive suffix");
    }
    let archive = match resolve_compress_archive(cx, &archive, &sources, name_answered) {
        Ok(Some(archive)) => archive,
        Ok(None) => return Outcome::Handled,
        Err(outcome) => return outcome,
    };
    let items = sources
        .into_iter()
        .map(|from| PlanItem {
            from,
            to: archive.clone(),
            policy: ConflictPolicy::Replace,
        })
        .collect();
    let plan = Plan {
        kind: PlanKind::Compress,
        items,
        total_bytes: None,
    };
    cx.tasks.submit(plan, Priority::User);
    Outcome::Handled
}

/// Apply the conflict policy to one existing compress archive (R-8, A-6).
fn resolve_compress_archive(
    cx: &mut CmdCtx,
    archive: &Location,
    sources: &[Location],
    name_answered: bool,
) -> std::result::Result<Option<Location>, Outcome> {
    if cx.storage.stat(archive).is_err() {
        return Ok(Some(archive.clone()));
    }
    let source = sources.first().cloned().unwrap_or_else(|| archive.clone());
    let prompt = conflict_prompt_of(cx.storage.as_ref(), &source, archive, 1);
    if name_answered || cx.answer.is_none() {
        return Err(Outcome::Conflict(prompt));
    }
    let Some(choice) = cx
        .answer
        .and_then(|answer| conflict_choice_of(&answer.text))
    else {
        return Err(Outcome::rejected("the answer names no conflict policy"));
    };
    match choice.policy {
        ConflictPolicy::Replace => Ok(Some(archive.clone())),
        ConflictPolicy::KeepBoth => Ok(Some(keep_both_archive(cx.storage.as_ref(), archive))),
        ConflictPolicy::Skip => Ok(None),
        ConflictPolicy::Ask => Err(Outcome::rejected("the answer names no conflict policy")),
    }
}

/// The archive name of one compress run (R-197, D-192).
///
/// The first call asks for the name. A conflict re-invocation recovers the
/// chosen archive name from the conflict prompt, so a custom name stays.
fn compress_name_input(cx: &CmdCtx, default: &str) -> std::result::Result<(String, bool), Outcome> {
    let Some(answer) = cx.answer else {
        return cx.ask("Archive name", default).map(|name| (name, true));
    };
    if answer.prompt == "Archive name" {
        return Ok((answer.text.clone(), true));
    }
    let name =
        archive_name_from_conflict_prompt(&answer.prompt).unwrap_or_else(|| default.to_string());
    Ok((name, false))
}

/// The archive name held by one conflict answer prompt (R-8).
fn archive_name_from_conflict_prompt(prompt: &str) -> Option<String> {
    let candidate = prompt
        .rsplit_once(" -> ")
        .map_or(prompt, |(_, target)| target);
    let candidate = candidate.strip_prefix("conflict: ").unwrap_or(candidate);
    let archive = Location::new_local(candidate);
    if !preview::is_archive(&archive) {
        return None;
    }
    Path::new(candidate)
        .file_name()
        .and_then(|name| name.to_str())
        .map(str::to_string)
}

/// The next free archive path beside `archive` with its archive suffix (R-8).
fn keep_both_archive(storage: &dyn Storage, archive: &Location) -> Location {
    let Some(parent) = archive.parent() else {
        return archive.clone();
    };
    let Some(name) = archive.file_name() else {
        return archive.clone();
    };
    let name = name.to_string_lossy();
    let (stem, suffix) = split_archive_suffix(&name);
    let mut number = 1u64;
    loop {
        let mut candidate = OsString::from(format!("{stem} ({number})"));
        candidate.push(suffix);
        let path = parent.join(&candidate);
        if storage.stat(&path).is_err() {
            return path;
        }
        number += 1;
    }
}

/// The archive stem and suffix of one archive name (R-8, A-6).
pub(super) fn split_archive_suffix(name: &str) -> (&str, &str) {
    let lower = name.to_ascii_lowercase();
    for suffix in [
        ".tar.zst", ".tzst", ".tar.xz", ".txz", ".tar.bz2", ".tbz2", ".tar.gz", ".tgz", ".7z",
        ".zip", ".tar",
    ] {
        if lower.ends_with(suffix) {
            let at = name.len() - suffix.len();
            return (&name[..at], &name[at..]);
        }
    }
    (name, "")
}

/// The default archive name of one compress prompt (R-197, D-192).
///
/// One entry keeps its full name including the extension. Several entries use
/// the focused folder name. A missing or empty base name falls back to
/// `archive.tar.gz`.
fn compress_default_name(sources: &[Location], folder: &Location) -> String {
    let base = if sources.len() == 1 {
        sources[0].file_name()
    } else {
        folder.file_name()
    };
    match base {
        Some(name) if !name.is_empty() => format!("{}.tar.gz", name.to_string_lossy()),
        _ => "archive.tar.gz".to_string(),
    }
}

#[derive(Clone, Copy, Debug, Default)]
/// Copy or move the register into the focused pane directory (R-110).
///
/// The default chord `p` lives in `keymap.toml` and in design section 9.1.
pub struct FilePaste;

impl Command for FilePaste {
    command_meta!("file:paste", "Paste", Group::File, &["p"]);

    /// An archive rejects every write (R-122, R-132).
    fn archive_ok(&self) -> bool {
        false
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        guarded(cx, |cx| paste(cx, &WaylandClipboard))
    }
}

/// Paste the register, or the system clipboard when the register is empty
/// (R-110, R-136).
pub(crate) fn paste(cx: &mut CmdCtx, clipboard: &dyn Clipboard) -> Outcome {
    let Some(target) = target_dir(cx.state, false) else {
        return Outcome::rejected("the tab holds no focused pane");
    };
    rebind_register(cx.state);
    if cx.state.register.is_empty() {
        return paste_system(cx, clipboard, target);
    }
    let cut = cx.state.register.cut;
    let items = cx.state.register.items.clone();
    submit_paste(cx, items, cut, target)
}

/// Copy the items of the system clipboard into `target` (R-136, D-113).
///
/// A URI that names no local file gives one notice, and the other items still
/// paste. A desktop with no `wl-paste` gives a message and no plan.
fn paste_system(cx: &mut CmdCtx, clipboard: &dyn Clipboard, target: Location) -> Outcome {
    let files = match clipboard.paste_files() {
        Ok(Some(files)) => files,
        Ok(None) => return Outcome::rejected("the desktop holds no wl-paste program"),
        Err(error) => return Outcome::rejected(error.to_string()),
    };
    for text in files.skipped {
        cx.notify.push(Notice {
            kind: NoticeKind::Info,
            text,
            action: None,
        });
    }
    if files.items.is_empty() {
        return Outcome::rejected("the system clipboard holds no local file");
    }
    submit_paste(cx, files.items, files.cut, target)
}

/// Build the paste plan and submit it (R-110).
///
/// A cut register builds a move. Its items stay until the task reports done,
/// so `AppState::finish_paste` clears the register (R-110).
fn submit_paste(cx: &mut CmdCtx, mut items: Vec<Location>, cut: bool, target: Location) -> Outcome {
    rebind_items(cx.state, &mut items);
    let target = crate::ssh::rebind(cx.state, &target);
    let kind = if cut { PlanKind::Move } else { PlanKind::Copy };
    let call = PasteCall {
        kind,
        sources: &items,
        target: &target,
        policy: paste_policy(kind),
    };
    if plan_touches_remote(&call) {
        return submit_remote_paste(cx, call);
    }
    let plan = match paste_plan(cx, call) {
        Ok(plan) => plan,
        Err(outcome) => return outcome,
    };
    if plan.is_empty() {
        return Outcome::rejected("the register holds no entry with a name");
    }
    let id = cx.tasks.submit(plan, Priority::User);
    // A finished paste clears the register and its cut or copy tag (R-110).
    cx.state.paste_task = Some(id);
    Outcome::Handled
}

#[derive(Clone, Copy, Debug, Default)]
/// Empty the register and the system clipboard (R-109).
///
/// The default chord `,k` lives in `keymap.toml` and in design section 9.1.
pub struct ClipboardClear;

impl Command for ClipboardClear {
    command_meta!(
        "clipboard:clear",
        "Clear the clipboard",
        Group::File,
        &[",k"]
    );

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        clear_clipboard(cx, &WaylandClipboard)
    }
}

/// Empty the register and write an empty text to the system clipboard
/// (R-109).
fn clear_clipboard(cx: &mut CmdCtx, clipboard: &dyn Clipboard) -> Outcome {
    cx.state.register.clear();
    match clipboard.copy("") {
        Ok(_) => Outcome::Handled,
        Err(error) => Outcome::rejected(error.to_string()),
    }
}

#[derive(Clone, Copy, Debug, Default)]
/// Copy each item of the list beside its source (R-112).
///
/// The default chord `,d` lives in `keymap.toml` and in design section 9.1.
pub struct FileDuplicate;

impl Command for FileDuplicate {
    command_meta!("file:duplicate", "Duplicate", Group::File, &[",d"]);

    /// An archive rejects every write (R-122, R-132).
    fn archive_ok(&self) -> bool {
        false
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        guarded(cx, duplicate)
    }
}

/// Copy every item of the list into its own directory (R-112).
///
/// Each copy takes the first free name, so a duplicate of `notes.txt` gives
/// `notes (1).txt`. An item at the root of its scheme gives no copy.
fn duplicate(cx: &mut CmdCtx) -> Outcome {
    let mut sources = item_list(cx.state);
    if sources.is_empty() {
        return Outcome::rejected("the pane holds no entry to act on");
    }
    rebind_items(cx.state, &mut sources);
    if sources.iter().any(is_remote_scheme) {
        let (tab, pane, generation) = match active_tab_target(cx.state) {
            Ok(target) => target,
            Err(outcome) => return outcome,
        };
        let Some(session) = first_remote_session(&sources) else {
            return Outcome::rejected("the remote location holds no tab session");
        };
        let owned = sources.clone();
        return submit_remote_plan(cx, tab, pane, session, generation, move |storage| {
            duplicate_plan(storage, &owned)
        });
    }
    let plan = match duplicate_plan(cx.storage.as_ref(), &sources) {
        Ok(plan) => plan,
        Err(outcome) => return outcome,
    };
    cx.tasks.submit(plan, Priority::User);
    Outcome::Handled
}

/// Build the copy plan that duplicates each source beside itself (R-112).
fn duplicate_plan(
    storage: &dyn Storage,
    sources: &[Location],
) -> std::result::Result<Plan, Outcome> {
    let mut items = Vec::new();
    for from in sources {
        let Some(parent) = from.parent() else {
            continue;
        };
        let request = PlanRequest {
            kind: PlanKind::Copy,
            sources: vec![from.clone()],
            target: parent,
            policy: ConflictPolicy::KeepBoth,
            storage,
        };
        match build_plan(&request) {
            Ok(plan) => items.extend(plan.items),
            Err(error) => return Err(Outcome::rejected(error.to_string())),
        }
    }
    if items.is_empty() {
        return Err(Outcome::rejected("the list holds no entry with a name"));
    }
    Ok(Plan {
        kind: PlanKind::Copy,
        items,
        total_bytes: None,
    })
}

#[derive(Clone, Copy, Debug, Default)]
/// Copy the item list into the other pane directory (R-14).
///
/// The default chord `yc` lives in `keymap.toml` and in design section 9.1.
pub struct PasteCopy;

impl Command for PasteCopy {
    command_meta!("paste:copy", "Copy to the other pane", Group::File, &["yc"]);

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        submit_plan(cx, PlanKind::Copy, true)
    }
}

#[derive(Clone, Copy, Debug, Default)]
/// Move the item list into the other pane directory (R-14).
///
/// The default chord `ym` lives in `keymap.toml` and in design section 9.1.
pub struct PasteMove;

impl Command for PasteMove {
    command_meta!("paste:move", "Move to the other pane", Group::File, &["ym"]);

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        submit_plan(cx, PlanKind::Move, true)
    }
}
