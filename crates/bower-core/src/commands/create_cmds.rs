//! Create operations and open-with commands.

use std::path::Path;

use bower_config::config::OpenerRule;
use bower_fs::Storage;
use bower_fs::undo::{JournalItem, JournalKind, NewRecord};
use bower_shared::{BowerError, Entry, ErrorKind, Location};

use crate::opener::{self, OpenAction};
use crate::task::{mtime_ns, wire_of};
use crate::{CmdCtx, Command, CommandId, Group, InputSpec, Outcome};

use super::common::*;
use super::undo_cmds::refresh_undo;

/// The entry that a create command makes (R-28, design section 21).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CreateKind {
    Dir,
    File,
    Symlink,
    HardLink,
}

/// The failure of a link create without a source path.
fn link_without_source() -> BowerError {
    BowerError::new(ErrorKind::Conflict, "the link needs a source entry")
}

/// Build one entry in `dir` through the `Storage` seam (R-28).
///
/// The call answers the location of the new entry. A symlink and a hard link
/// take their source path from `link_from`. A missing source path rejects the
/// call with `ErrorKind::Conflict`.
pub fn apply_create(
    storage: &dyn Storage,
    kind: CreateKind,
    dir: &Location,
    name: &str,
    link_from: Option<&Location>,
) -> bower_shared::Result<Location> {
    let at = dir.join(name);
    match kind {
        CreateKind::Dir => storage.create_dir(&at)?,
        CreateKind::File => storage.create_file(&at)?,
        CreateKind::Symlink => {
            let Some(source) = link_from else {
                return Err(link_without_source());
            };
            storage.symlink(source, &at)?;
        }
        CreateKind::HardLink => {
            let Some(source) = link_from else {
                return Err(link_without_source());
            };
            storage.hard_link(source, &at)?;
        }
    }
    Ok(at)
}

/// Ask for the name of one new entry, then create it (R-28, design section 21).
///
/// The call reads the directory of the focused pane and rejects a state
/// without one. A link takes the entry under the cursor as its source.
fn ask_create(cx: &mut CmdCtx, kind: CreateKind, prompt: &str) -> Outcome {
    let Some(dir) = target_dir(cx.state, false) else {
        return Outcome::rejected("the tab holds no focused pane");
    };
    let name = match cx.ask(prompt, "") {
        Ok(name) => name.trim().to_string(),
        Err(need) => return need,
    };
    if name.is_empty() {
        return Outcome::rejected("the name is empty");
    }
    let link_from = match kind {
        CreateKind::Symlink | CreateKind::HardLink => focused_pane(cx.state).and_then(|pane| {
            let entry = pane.listing.get(pane.cursor)?;
            Some(pane.at.join(&entry.name))
        }),
        CreateKind::Dir | CreateKind::File => None,
    };
    match apply_create(cx.storage.as_ref(), kind, &dir, &name, link_from.as_ref()) {
        Ok(at) => match append_create(cx, &at) {
            Ok(()) => Outcome::Handled,
            Err(message) => Outcome::rejected(message),
        },
        Err(error) => Outcome::rejected(error.to_string()),
    }
}

/// Append one `Create` journal record for a new entry (R-128).
///
/// The record holds the new location and its fingerprint. A missing journal
/// leaves the entry in place with no record.
fn append_create(cx: &mut CmdCtx, at: &Location) -> std::result::Result<(), String> {
    let entry = cx.storage.stat(at).map_err(|error| error.to_string())?;
    let Some(from) = wire_of(at) else {
        return Ok(());
    };
    let new = NewRecord {
        kind: JournalKind::Create,
        state: bower_fs::undo::JournalState::Done,
        elevated: false,
        partial: false,
        items: vec![JournalItem {
            from,
            to: None,
            backup: None,
            size: entry.size,
            mtime_ns: mtime_ns(&entry),
            inode: 0,
            old: None,
            new: None,
        }],
    };
    match cx.tasks.with_journal(|journal| journal.append(new)) {
        Some(Err(error)) => Err(error.to_string()),
        Some(Ok(_)) => {
            refresh_undo(cx);
            Ok(())
        }
        None => Ok(()),
    }
}

/// Ask for the name of a new directory (R-28).
#[derive(Clone, Copy, Debug, Default)]
pub struct FileCreateDir;

impl Command for FileCreateDir {
    fn id(&self) -> CommandId {
        CommandId("file:create-dir")
    }

    fn title(&self) -> &'static str {
        "New directory"
    }

    fn group(&self) -> Group {
        Group::File
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &[]
    }

    /// An archive rejects every write (R-122, R-132).
    fn archive_ok(&self) -> bool {
        false
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        if let Some(outcome) = no_archive(cx) {
            return outcome;
        }
        ask_create(cx, CreateKind::Dir, "New directory name")
    }
}

/// Ask for the name of a new file (R-28).
#[derive(Clone, Copy, Debug, Default)]
pub struct FileCreateFile;

impl Command for FileCreateFile {
    fn id(&self) -> CommandId {
        CommandId("file:create-file")
    }

    fn title(&self) -> &'static str {
        "New file"
    }

    fn group(&self) -> Group {
        Group::File
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &[]
    }

    /// An archive rejects every write (R-122, R-132).
    fn archive_ok(&self) -> bool {
        false
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        if let Some(outcome) = no_archive(cx) {
            return outcome;
        }
        ask_create(cx, CreateKind::File, "New file name")
    }
}

/// Ask for the name of a new symlink (R-28).
#[derive(Clone, Copy, Debug, Default)]
pub struct FileCreateSymlink;

impl Command for FileCreateSymlink {
    fn id(&self) -> CommandId {
        CommandId("file:create-symlink")
    }

    fn title(&self) -> &'static str {
        "New symlink"
    }

    fn group(&self) -> Group {
        Group::File
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &[]
    }

    /// An archive rejects every write (R-122, R-132).
    fn archive_ok(&self) -> bool {
        false
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        if let Some(outcome) = no_archive(cx) {
            return outcome;
        }
        ask_create(cx, CreateKind::Symlink, "New symlink name")
    }
}

/// Ask for the name of a new hard link (R-28).
#[derive(Clone, Copy, Debug, Default)]
pub struct FileCreateHardlink;

impl Command for FileCreateHardlink {
    fn id(&self) -> CommandId {
        CommandId("file:create-hardlink")
    }

    fn title(&self) -> &'static str {
        "New hard link"
    }

    fn group(&self) -> Group {
        Group::File
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &[]
    }

    /// An archive rejects every write (R-122, R-132).
    fn archive_ok(&self) -> bool {
        false
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        if let Some(outcome) = no_archive(cx) {
            return outcome;
        }
        ask_create(cx, CreateKind::HardLink, "New hard link name")
    }
}

/// Ask for the program that opens the entry (R-36).
///
/// The command holds no rule of its own. The view reads `[opener]` and calls
/// `opener_action`.
#[derive(Clone, Copy, Debug, Default)]
pub struct FileOpenWith;

impl Command for FileOpenWith {
    fn id(&self) -> CommandId {
        CommandId("file:open-with")
    }

    fn title(&self) -> &'static str {
        "Open with"
    }

    fn group(&self) -> Group {
        Group::File
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &[]
    }

    /// An archive rejects every write (R-138, R-132).
    fn archive_ok(&self) -> bool {
        false
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        if let Some(outcome) = no_archive(cx) {
            return outcome;
        }
        Outcome::NeedsInput(InputSpec::with_initial("Open with", ""))
    }
}

/// Build the action of `file:open-with` for one entry (R-36).
///
/// The caller reads the MIME value, because `bower-core` holds no MIME table.
/// A rule without a match gives `None`.
pub fn opener_action(
    rules: &[OpenerRule],
    entry: &Entry,
    at: &Location,
    mime: Option<&str>,
) -> Option<OpenAction> {
    let suffix = Path::new(&entry.name)
        .extension()
        .and_then(|extension| extension.to_str());
    let open = opener::resolve(rules, suffix, mime)?;
    let path = at.join(&entry.name).to_string();
    Some(OpenAction::of(&open, &path))
}
