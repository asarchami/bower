//! Create operations and open-with commands.

use std::path::Path;

use bower_config::config::OpenerRule;
use bower_fs::Storage;
use bower_fs::undo::{JournalItem, JournalKind, NewRecord};
use bower_shared::{BowerError, Entry, ErrorKind, Location};

use crate::opener::{self, OpenAction};
use crate::process::{ProcessSpec, SpawnMode};
use crate::task::{mtime_ns, wire_of};
use crate::{CmdCtx, Command, CommandId, Group, Outcome};

use super::common::*;
use super::nav_cmds::cursor_entry;
use super::operation_cmds::quote_path;
use super::undo_cmds::refresh_undo;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// The entry that a create command makes (R-28, design section 21).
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
pub fn apply_create(storage: &dyn Storage, spec: CreateSpec<'_>) -> bower_shared::Result<Location> {
    let at = spec.dir.join(spec.name);
    match spec.kind {
        CreateKind::Dir => storage.create_dir(&at)?,
        CreateKind::File => storage.create_file(&at)?,
        CreateKind::Symlink => {
            let Some(source) = spec.link_from else {
                return Err(link_without_source());
            };
            storage.symlink(source, &at)?;
        }
        CreateKind::HardLink => {
            let Some(source) = spec.link_from else {
                return Err(link_without_source());
            };
            storage.hard_link(source, &at)?;
        }
    }
    Ok(at)
}

/// One entry that a create command makes (R-28, design section 21).
pub struct CreateSpec<'a> {
    /// The kind of entry to make.
    pub kind: CreateKind,
    /// The directory that holds the new entry.
    pub dir: &'a Location,
    /// The name of the new entry.
    pub name: &'a str,
    /// The source path of a symlink or a hard link.
    pub link_from: Option<&'a Location>,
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
    match apply_create(
        cx.storage.as_ref(),
        CreateSpec {
            kind,
            dir: &dir,
            name: &name,
            link_from: link_from.as_ref(),
        },
    ) {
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

#[derive(Clone, Copy, Debug, Default)]
/// Ask for the name of a new directory (R-28).
pub struct FileCreateDir;

impl Command for FileCreateDir {
    command_meta!("file:create-dir", "New directory", Group::File, &[]);

    /// An archive rejects every write (R-122, R-132).
    fn archive_ok(&self) -> bool {
        false
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        guarded(cx, |cx| {
            ask_create(cx, CreateKind::Dir, "New directory name")
        })
    }
}

#[derive(Clone, Copy, Debug, Default)]
/// Ask for the name of a new file (R-28).
pub struct FileCreateFile;

impl Command for FileCreateFile {
    command_meta!("file:create-file", "New file", Group::File, &[]);

    /// An archive rejects every write (R-122, R-132).
    fn archive_ok(&self) -> bool {
        false
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        guarded(cx, |cx| ask_create(cx, CreateKind::File, "New file name"))
    }
}

#[derive(Clone, Copy, Debug, Default)]
/// Ask for the name of a new symlink (R-28).
pub struct FileCreateSymlink;

impl Command for FileCreateSymlink {
    command_meta!("file:create-symlink", "New symlink", Group::File, &[]);

    /// An archive rejects every write (R-122, R-132).
    fn archive_ok(&self) -> bool {
        false
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        guarded(cx, |cx| {
            ask_create(cx, CreateKind::Symlink, "New symlink name")
        })
    }
}

#[derive(Clone, Copy, Debug, Default)]
/// Ask for the name of a new hard link (R-28).
pub struct FileCreateHardlink;

impl Command for FileCreateHardlink {
    command_meta!("file:create-hardlink", "New hard link", Group::File, &[]);

    /// An archive rejects every write (R-122, R-132).
    fn archive_ok(&self) -> bool {
        false
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        guarded(cx, |cx| {
            ask_create(cx, CreateKind::HardLink, "New hard link name")
        })
    }
}

#[derive(Clone, Copy, Debug, Default)]
/// Ask for the program that opens the entry (R-36).
///
/// The command holds no rule of its own. The view reads `[opener]` and calls
/// `opener_action`.
pub struct FileOpenWith;

impl Command for FileOpenWith {
    command_meta!("file:open-with", "Open with", Group::File, &[]);

    /// An archive rejects every write (R-138, R-132).
    fn archive_ok(&self) -> bool {
        false
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        guarded(cx, open_with)
    }
}

/// Ask for the program that opens the cursor entry (R-10, D-4).
///
/// A command with `{path}` gets the POSIX-quoted path substituted. Another
/// command passes the raw path as positional `$1`, so the shell interpolates
/// no filename text.
fn open_with(cx: &mut CmdCtx) -> Outcome {
    let Some((at, _)) = cursor_entry(cx.state) else {
        return Outcome::rejected("the pane holds no entry to act on");
    };
    let cmd = match cx.ask("Open with", "") {
        Ok(cmd) => cmd.trim().to_string(),
        Err(need) => return need,
    };
    if cmd.is_empty() {
        return Outcome::rejected("the command is empty");
    }
    let raw_path = at.to_string();
    let args = if cmd.contains("{path}") {
        vec![
            "-c".to_string(),
            cmd.replace("{path}", &quote_path(&raw_path)),
        ]
    } else {
        vec![
            "-c".to_string(),
            format!("{cmd} \"$1\""),
            "sh".to_string(),
            raw_path,
        ]
    };
    cx.state.open_request = Some(ProcessSpec {
        program: "sh".to_string(),
        args,
        cwd: at.parent().unwrap_or_else(|| at.clone()).path,
        mode: SpawnMode::Detached,
        temp_path: None,
    });
    Outcome::Handled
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
    let path = quote_path(&at.join(&entry.name).to_string());
    Some(OpenAction::of(&open, &path))
}
