//! File, paste, clipboard, duplicate, and trash commands.

use std::ffi::OsStr;
use std::path::PathBuf;

use bower_shared::{ErrorKind, Location};

use crate::notifier::{Notice, NoticeKind};
use crate::plan::{ConflictPolicy, Plan, PlanItem, PlanKind, PlanRequest, build_plan};
use crate::register::{Clipboard, WaylandClipboard, item_list, system_paste, uri_list};
use crate::task::Priority;
use crate::{CmdCtx, Command, CommandId, Group, Outcome};

use super::common::*;
use super::operation_cmds::item_plan;

/// Copy the item list into the register (R-109, D-83).
///
/// The default chord `y` lives in `keymap.toml` and in design section 9.1.
#[derive(Clone, Copy, Debug, Default)]
pub struct FileYank;

impl Command for FileYank {
    fn id(&self) -> CommandId {
        CommandId("file:yank")
    }

    fn title(&self) -> &'static str {
        "Yank"
    }

    fn group(&self) -> Group {
        Group::File
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &["y"]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        fill_register(cx, false, &WaylandClipboard)
    }
}

/// Cut the item list into the register (R-109, D-83).
///
/// The default chord `x` lives in `keymap.toml` and in design section 9.1.
#[derive(Clone, Copy, Debug, Default)]
pub struct FileCut;

impl Command for FileCut {
    fn id(&self) -> CommandId {
        CommandId("file:cut")
    }

    fn title(&self) -> &'static str {
        "Cut"
    }

    fn group(&self) -> Group {
        Group::File
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &["x"]
    }

    /// An archive rejects every write (R-122, R-132).
    fn archive_ok(&self) -> bool {
        false
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        if let Some(outcome) = no_archive(cx) {
            return outcome;
        }
        fill_register(cx, true, &WaylandClipboard)
    }
}

/// Fill the register from the item list (R-109).
///
/// A cut register holds the items for a move. The call writes the
/// `text/uri-list` of the list when the desktop holds `wl-copy` (R-111). A
/// write that fails answers the message and keeps the register.
pub(crate) fn fill_register(cx: &mut CmdCtx, cut: bool, clipboard: &dyn Clipboard) -> Outcome {
    let items = item_list(cx.state);
    if items.is_empty() {
        return Outcome::rejected("the pane holds no entry to act on");
    }
    let written = write_uri_list(&items, clipboard);
    if cut {
        cx.state.register.set_cut(items);
    } else {
        cx.state.register.set_yank(items);
    }
    written
}

/// Write the `text/uri-list` of one item list (R-111).
///
/// An item list with no local item gives no URI, so the call writes nothing.
/// `Ok(None)` from the adapter means that the desktop holds no `wl-copy`, and
/// the register stays the only source.
fn write_uri_list(items: &[Location], clipboard: &dyn Clipboard) -> Outcome {
    let text = uri_list(items);
    if text.is_empty() {
        return Outcome::Handled;
    }
    match clipboard.copy(&text) {
        Ok(_) => Outcome::Handled,
        Err(error) => Outcome::rejected(error.to_string()),
    }
}

/// Send the item list to the trash (R-27, R-130).
///
/// The default chords `d` and `D` live in `keymap.toml` and in design
/// section 9.1. Both chords run this one command, so every delete reaches the
/// freedesktop trash (D-96).
#[derive(Clone, Copy, Debug, Default)]
pub struct FileTrash;

impl Command for FileTrash {
    fn id(&self) -> CommandId {
        CommandId("file:trash")
    }

    fn title(&self) -> &'static str {
        "Move to trash"
    }

    fn group(&self) -> Group {
        Group::File
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &["d", "D"]
    }

    /// An archive rejects every write (R-122, R-132).
    fn archive_ok(&self) -> bool {
        false
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        if let Some(outcome) = no_archive(cx) {
            return outcome;
        }
        let count = item_list(cx.state).len();
        if count == 0 {
            return Outcome::rejected("the pane holds no entry to act on");
        }
        // A delete asks one centered yes/no question (R-130).
        let prompt = trash_prompt(count);
        let answer = match cx.confirm(&prompt, false) {
            Ok(answer) => answer,
            Err(outcome) => return outcome,
        };
        if !answer {
            return Outcome::Handled;
        }
        submit_plan(cx, PlanKind::Trash, false)
    }
}

/// The question of one trash confirm row (R-130).
fn trash_prompt(count: usize) -> String {
    if count == 1 {
        "Move 1 item to the trash? [y/N]".to_string()
    } else {
        format!("Move {count} items to the trash? [y/N]")
    }
}

/// Rename one entry under the cursor or the single mark (R-29).
///
/// The default chord `r` lives in `keymap.toml` and in design section 9.1.
#[derive(Clone, Copy, Debug, Default)]
pub struct FileRename;

impl Command for FileRename {
    fn id(&self) -> CommandId {
        CommandId("file:rename")
    }

    fn title(&self) -> &'static str {
        "Rename"
    }

    fn group(&self) -> Group {
        Group::File
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &["r"]
    }

    /// An archive rejects every write (R-122, R-132).
    fn archive_ok(&self) -> bool {
        false
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        if let Some(outcome) = no_archive(cx) {
            return outcome;
        }
        let items = item_list(cx.state);
        if items.is_empty() {
            return Outcome::rejected("the pane holds no entry to act on");
        }
        let Some(first_name) = items[0]
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
        else {
            return Outcome::rejected("the entry holds no name");
        };
        let prompt = if items.len() == 1 {
            format!("Rename {first_name} to:")
        } else {
            format!("Rename {} items to:", items.len())
        };
        let value = match cx.ask(&prompt, &first_name) {
            Ok(value) => value,
            Err(outcome) => return outcome,
        };
        let new_name = value.trim();
        if new_name.is_empty() || new_name == "." || new_name == ".." || new_name.contains('/') {
            return Outcome::rejected("the new name must be one path part");
        }
        let mut plan_items = Vec::new();
        if items.len() == 1 {
            let from = items[0].clone();
            let Some(parent) = from.parent() else {
                return Outcome::rejected("the entry has no folder");
            };
            let to = parent.join(new_name);
            if to == from {
                return Outcome::Handled;
            }
            if cx.storage.stat(&to).is_ok() {
                return Outcome::rejected("the target holds an entry with this name");
            }
            plan_items.push(PlanItem {
                from,
                to,
                policy: ConflictPolicy::Replace,
            });
        } else {
            // A mark set renames with numbered names in item order (R-29).
            for (index, from) in items.iter().enumerate() {
                let Some(parent) = from.parent() else {
                    return Outcome::rejected("the entry has no folder");
                };
                let numbered = numbered_name(new_name, index + 1);
                let mut to = parent.join(&numbered);
                let mut number = index + 1;
                while cx.storage.stat(&to).is_ok() {
                    number += 1;
                    to = parent.join(numbered_name(new_name, number));
                }
                plan_items.push(PlanItem {
                    from: from.clone(),
                    to,
                    policy: ConflictPolicy::Replace,
                });
            }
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

/// Open the user trash folder in the focused pane (R-115).
///
/// The default chord `,T` lives in `keymap.toml` and in design section 9.1.
#[derive(Clone, Copy, Debug, Default)]
pub struct TrashBrowse;

impl Command for TrashBrowse {
    fn id(&self) -> CommandId {
        CommandId("trash:browse")
    }

    fn title(&self) -> &'static str {
        "Browse the trash"
    }

    fn group(&self) -> Group {
        Group::File
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &[",T"]
    }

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
        let Some(pane) = focused_pane(cx.state) else {
            return Outcome::rejected("the pane is gone");
        };
        pane.move_to(at, listing);
        Outcome::Handled
    }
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

/// Restore the marked trash items (R-115).
///
/// The default chord `,u` lives in `keymap.toml` and in design section 9.1.
#[derive(Clone, Copy, Debug, Default)]
pub struct TrashRestore;

impl Command for TrashRestore {
    fn id(&self) -> CommandId {
        CommandId("trash:restore")
    }

    fn title(&self) -> &'static str {
        "Restore from trash"
    }

    fn group(&self) -> Group {
        Group::File
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &[",u"]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        let items = item_list(cx.state);
        if items.is_empty() {
            return Outcome::rejected("the pane holds no trash item to restore");
        }
        let plan = item_plan(PlanKind::RestoreTrash, items);
        cx.tasks.submit(plan, Priority::User);
        Outcome::Handled
    }
}

/// Remove every trash item after one confirm row (R-115, R-130).
///
/// The default chord `,E` lives in `keymap.toml` and in design section 9.1.
/// The call appends no journal record, because undo cannot revert it (NG-16).
#[derive(Clone, Copy, Debug, Default)]
pub struct TrashEmpty;

impl Command for TrashEmpty {
    fn id(&self) -> CommandId {
        CommandId("trash:empty")
    }

    fn title(&self) -> &'static str {
        "Empty the trash"
    }

    fn group(&self) -> Group {
        Group::File
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &[",E"]
    }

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

/// Copy or move the register into the focused pane directory (R-110).
///
/// The default chord `p` lives in `keymap.toml` and in design section 9.1.
#[derive(Clone, Copy, Debug, Default)]
pub struct FilePaste;

impl Command for FilePaste {
    fn id(&self) -> CommandId {
        CommandId("file:paste")
    }

    fn title(&self) -> &'static str {
        "Paste"
    }

    fn group(&self) -> Group {
        Group::File
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &["p"]
    }

    /// An archive rejects every write (R-122, R-132).
    fn archive_ok(&self) -> bool {
        false
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        if let Some(outcome) = no_archive(cx) {
            return outcome;
        }
        paste(cx, &WaylandClipboard)
    }
}

/// Paste the register, or the system clipboard when the register is empty
/// (R-110, R-136).
pub(crate) fn paste(cx: &mut CmdCtx, clipboard: &dyn Clipboard) -> Outcome {
    let Some(target) = target_dir(cx.state, false) else {
        return Outcome::rejected("the tab holds no focused pane");
    };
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
    let listed = match system_paste(clipboard) {
        Ok(Some(listed)) => listed,
        Ok(None) => return Outcome::rejected("the desktop holds no wl-paste program"),
        Err(error) => return Outcome::rejected(error.to_string()),
    };
    let (items, messages) = listed;
    for text in messages {
        cx.notify.push(Notice {
            kind: NoticeKind::Info,
            text,
            action: None,
        });
    }
    if items.is_empty() {
        return Outcome::rejected("the system clipboard holds no local file");
    }
    submit_paste(cx, items, false, target)
}

/// Build the paste plan and submit it (R-110).
///
/// A cut register builds a move. Its items stay until the task reports done,
/// so `AppState::finish_paste` clears the register (R-110).
fn submit_paste(cx: &mut CmdCtx, items: Vec<Location>, cut: bool, target: Location) -> Outcome {
    let kind = if cut { PlanKind::Move } else { PlanKind::Copy };
    let plan = match paste_plan(cx, kind, &items, &target, paste_policy(kind)) {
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

/// Empty the register and the system clipboard (R-109).
///
/// The default chord `,k` lives in `keymap.toml` and in design section 9.1.
#[derive(Clone, Copy, Debug, Default)]
pub struct ClipboardClear;

impl Command for ClipboardClear {
    fn id(&self) -> CommandId {
        CommandId("clipboard:clear")
    }

    fn title(&self) -> &'static str {
        "Clear the clipboard"
    }

    fn group(&self) -> Group {
        Group::File
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &[",k"]
    }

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

/// Copy each item of the list beside its source (R-112).
///
/// The default chord `,d` lives in `keymap.toml` and in design section 9.1.
#[derive(Clone, Copy, Debug, Default)]
pub struct FileDuplicate;

impl Command for FileDuplicate {
    fn id(&self) -> CommandId {
        CommandId("file:duplicate")
    }

    fn title(&self) -> &'static str {
        "Duplicate"
    }

    fn group(&self) -> Group {
        Group::File
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &[",d"]
    }

    /// An archive rejects every write (R-122, R-132).
    fn archive_ok(&self) -> bool {
        false
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        if let Some(outcome) = no_archive(cx) {
            return outcome;
        }
        duplicate(cx)
    }
}

/// Copy every item of the list into its own directory (R-112).
///
/// Each copy takes the first free name, so a duplicate of `notes.txt` gives
/// `notes (1).txt`. An item at the root of its scheme gives no copy.
fn duplicate(cx: &mut CmdCtx) -> Outcome {
    let sources = item_list(cx.state);
    if sources.is_empty() {
        return Outcome::rejected("the pane holds no entry to act on");
    }
    let mut items = Vec::new();
    for from in sources {
        let Some(parent) = from.parent() else {
            continue;
        };
        let request = PlanRequest {
            kind: PlanKind::Copy,
            sources: vec![from],
            target: parent,
            policy: ConflictPolicy::KeepBoth,
            storage: &**cx.storage,
        };
        match build_plan(&request) {
            Ok(plan) => items.extend(plan.items),
            Err(error) => return Outcome::rejected(error.to_string()),
        }
    }
    if items.is_empty() {
        return Outcome::rejected("the list holds no entry with a name");
    }
    let plan = Plan {
        kind: PlanKind::Copy,
        items,
        total_bytes: None,
    };
    cx.tasks.submit(plan, Priority::User);
    Outcome::Handled
}

/// Copy the item list into the other pane directory (R-14).
///
/// The default chord `yc` lives in `keymap.toml` and in design section 9.1.
#[derive(Clone, Copy, Debug, Default)]
pub struct PasteCopy;

impl Command for PasteCopy {
    fn id(&self) -> CommandId {
        CommandId("paste:copy")
    }

    fn title(&self) -> &'static str {
        "Copy to the other pane"
    }

    fn group(&self) -> Group {
        Group::File
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &["yc"]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        submit_plan(cx, PlanKind::Copy, true)
    }
}

/// Move the item list into the other pane directory (R-14).
///
/// The default chord `ym` lives in `keymap.toml` and in design section 9.1.
#[derive(Clone, Copy, Debug, Default)]
pub struct PasteMove;

impl Command for PasteMove {
    fn id(&self) -> CommandId {
        CommandId("paste:move")
    }

    fn title(&self) -> &'static str {
        "Move to the other pane"
    }

    fn group(&self) -> Group {
        Group::File
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &["ym"]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        submit_plan(cx, PlanKind::Move, true)
    }
}
